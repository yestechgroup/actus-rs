//! Schedule and state building blocks shared by the fixed-income family
//! (PAM, LAM, NAM, ANN, LAX).
//!
//! The shared event loop [`evaluate_schedule`] also replays the events the
//! environment observed ([`RiskFactorProvider::observed_events`]): analysis
//! dates (`AD`, techspec PAM schedule "with `t_i` a custom input") and
//! principal prepayments (`PP`, the PAM `PP` row), merged into the schedule
//! at their dictionary sequence (SI-012). Each replayed prepayment carries a
//! penalty payment (`PY`, the PAM `PY` row, `t^PY = t^PP`) when the terms set
//! a `penaltyType` other than `N` (SI-013).
//!
//! [`RiskFactorProvider::observed_events`]: crate::RiskFactorProvider::observed_events
//!
//! Each engine keeps its own slot and event-kind types; the helpers here
//! return plain [`Timing`]s that the engines map onto their slots. Where the
//! engines differ on purpose (for example the sign applied to a carried
//! `accruedInterest` term), the difference is an explicit parameter, so
//! every divergence is visible at the call site. Unset cycle anchors are
//! defaulted to `IED + cycle` once, before evaluation (SI-037).

use std::borrow::Cow;
use std::collections::BTreeSet;

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::enums::{FeeBasis, PenaltyType, PrepaymentEffect};
use actus_model::{
    BusinessDayConvention, Calendar, ContractPerformance, ContractTerms, Cycle, DayCountConvention,
    EndOfMonthConvention, EventType, InterestCalculationBase, ScalingEffect,
};

use crate::common::{
    anchor_or_default, anchored_series, calculation_time, stub_series, stub_series_unshifted,
};
use crate::daycount::{day_count_fraction, normalize_timestamp};
use crate::event::ContractEvent;
use crate::num::ck;
use crate::performance::{self, PerformanceChange};
use crate::risk::{ObservedEvent, RiskFactorProvider};
use crate::schedule::shift_business_day;
use crate::state::ContractState;
use crate::EngineError;

/// The resolved dates and conventions that schedule generation depends on.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Conventions {
    /// Status date `t0`.
    pub t0: NaiveDateTime,
    /// Maturity date (given or inferred).
    pub maturity: NaiveDateTime,
    /// Day count convention.
    pub dcc: DayCountConvention,
    /// End-of-month convention.
    pub eomc: EndOfMonthConvention,
    /// Business day convention.
    pub bdc: BusinessDayConvention,
    /// Business day calendar.
    pub cal: Calendar,
}

/// When a schedule element is calculated and when it is emitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Timing {
    /// Calculation time (input of the accrual).
    pub calc: NaiveDateTime,
    /// Emission time (the reported event time).
    pub emit: NaiveDateTime,
}

/// The interest schedule: `IPCI` capitalization elements up to `IPCED`,
/// then the `IP` payment elements that are not capitalization dates.
#[derive(Debug, Default)]
pub(crate) struct InterestSchedule {
    /// `IPCI` elements, in schedule order.
    pub capitalization: Vec<Timing>,
    /// `IP` elements, in schedule order.
    pub payment: Vec<Timing>,
}

/// The kind of a rate reset schedule element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RateReset {
    /// `RRF`: applies the fixed `RRNXT` rate.
    Fixed,
    /// `RR`: observes the market object.
    Variable,
}

/// The terms with every unset cycle anchor of the fixed-income schedule
/// rows defaulted to `IED + cycle` (techspec PAM schedule rows `IP`,
/// `IPCI`, `RR`, `RRF`, `SC`, the LAM rows `PR` and `IPCB` and the `t^-`
/// rules of the LAM/NAM `Md` and the LAM `Prnxt` states, all "Same as
/// PAM/LAM" for NAM, ANN and LAX; SI-037): `IPANX`, `PRANX`, `RRANX`,
/// `SCANX` and `IPCBANX`. An anchor stays unset when its cycle is unset,
/// and the terms are returned unchanged without `IED`. The `FP` anchor is
/// defaulted by [`fee_schedule`] itself.
pub(crate) fn with_default_anchors(
    terms: &ContractTerms,
) -> Result<Cow<'_, ContractTerms>, EngineError> {
    let Some(ied) = terms.initial_exchange_date.map(normalize_timestamp) else {
        return Ok(Cow::Borrowed(terms));
    };
    let eomc = terms
        .end_of_month_convention
        .unwrap_or(EndOfMonthConvention::Sd);
    let mut resolved = terms.clone();
    for (anchor, cycle) in [
        (
            &mut resolved.cycle_anchor_date_of_interest_payment,
            &terms.cycle_of_interest_payment,
        ),
        (
            &mut resolved.cycle_anchor_date_of_principal_redemption,
            &terms.cycle_of_principal_redemption,
        ),
        (
            &mut resolved.cycle_anchor_date_of_rate_reset,
            &terms.cycle_of_rate_reset,
        ),
        (
            &mut resolved.cycle_anchor_date_of_scaling_index,
            &terms.cycle_of_scaling_index,
        ),
        (
            &mut resolved.cycle_anchor_date_of_interest_calculation_base,
            &terms.cycle_of_interest_calculation_base,
        ),
    ] {
        *anchor = anchor_or_default(*anchor, cycle.as_ref(), ied, eomc)?;
    }
    Ok(Cow::Owned(resolved))
}

/// The `IP`/`IPCI` series from `IPANX` with cycle `IPCL` up to maturity.
///
/// Elements up to `IPCED` become capitalizations; the payment series skips
/// those dates. Empty when the anchor or the cycle is absent.
pub(crate) fn interest_schedule(
    c: &Conventions,
    terms: &ContractTerms,
) -> Result<InterestSchedule, EngineError> {
    let (Some(anchor), Some(cycle)) = (
        terms
            .cycle_anchor_date_of_interest_payment
            .map(normalize_timestamp),
        terms.cycle_of_interest_payment.as_ref(),
    ) else {
        return Ok(InterestSchedule::default());
    };
    let mut schedule = InterestSchedule::default();
    let capitalized: BTreeSet<NaiveDateTime> =
        match terms.capitalization_end_date.map(normalize_timestamp) {
            Some(ipced) if ipced < c.maturity => {
                let series = anchored_series(anchor, cycle, ipced, c.eomc, c.bdc, c.cal)?;
                let anchors = series.iter().map(|(unshifted, _)| *unshifted).collect();
                schedule.capitalization = series
                    .into_iter()
                    .map(|(unshifted, emit)| Timing {
                        calc: calculation_time(c.bdc, unshifted, emit),
                        emit,
                    })
                    .collect();
                anchors
            }
            _ => BTreeSet::new(),
        };
    schedule.payment = stub_series_unshifted(anchor, cycle, c.maturity, c.eomc, c.bdc, c.cal)?
        .into_iter()
        .filter(|(unshifted, _)| !capitalized.contains(unshifted))
        .map(|(unshifted, emit)| Timing {
            calc: calculation_time(c.bdc, unshifted, emit),
            emit,
        })
        .collect();
    Ok(schedule)
}

/// The `RR`/`RRF` series from `RRANX` with cycle `RRCL`, without the
/// maturity element.
///
/// With `RRNXT` set, the first element after the status date is a fixed
/// reset. Empty when the anchor or the cycle is absent.
pub(crate) fn rate_reset_schedule(
    c: &Conventions,
    terms: &ContractTerms,
) -> Result<Vec<(RateReset, Timing)>, EngineError> {
    let (Some(anchor), Some(cycle)) = (
        terms
            .cycle_anchor_date_of_rate_reset
            .map(normalize_timestamp),
        terms.cycle_of_rate_reset.as_ref(),
    ) else {
        return Ok(Vec::new());
    };
    let mut series = stub_series(anchor, cycle, c.maturity, c.eomc, c.bdc, c.cal)?;
    if series.last().map(|(_, emit)| *emit) == Some(c.maturity) {
        series.pop();
    }
    let mut fixed_pending = terms.next_reset_rate.is_some();
    Ok(series
        .into_iter()
        .map(|(calc, emit)| {
            let kind = if fixed_pending && calc > c.t0 {
                fixed_pending = false;
                RateReset::Fixed
            } else {
                RateReset::Variable
            };
            (kind, Timing { calc, emit })
        })
        .collect())
}

/// A series `S(anchor, cycle, MD)` without the maturity element (shared
/// shape of the `PR`, `SC` and `IPCB` schedule rows).
fn fixing_schedule(
    c: &Conventions,
    anchor: Option<NaiveDateTime>,
    cycle: Option<&Cycle>,
) -> Result<Vec<Timing>, EngineError> {
    let (Some(anchor), Some(cycle)) = (anchor.map(normalize_timestamp), cycle) else {
        return Ok(Vec::new());
    };
    Ok(
        stub_series(anchor, cycle, c.maturity, c.eomc, c.bdc, c.cal)?
            .into_iter()
            .filter(|(calc, _)| *calc != c.maturity)
            .map(|(calc, emit)| Timing { calc, emit })
            .collect(),
    )
}

/// The `PR` redemption series `S(PRANX, PRCL, MD)` without the maturity
/// element (the final redemption belongs to `MD`).
pub(crate) fn principal_redemption_schedule(
    c: &Conventions,
    terms: &ContractTerms,
) -> Result<Vec<Timing>, EngineError> {
    fixing_schedule(
        c,
        terms.cycle_anchor_date_of_principal_redemption,
        terms.cycle_of_principal_redemption.as_ref(),
    )
}

/// The `IPCB` fixing series: defined only for `IPCB = NTL`, from `IPCBANX`
/// with cycle `IPCBCL`, without the maturity element.
pub(crate) fn interest_calculation_base_schedule(
    c: &Conventions,
    terms: &ContractTerms,
) -> Result<Vec<Timing>, EngineError> {
    if terms.interest_calculation_base != Some(InterestCalculationBase::Ntl) {
        return Ok(Vec::new());
    }
    fixing_schedule(
        c,
        terms.cycle_anchor_date_of_interest_calculation_base,
        terms.cycle_of_interest_calculation_base.as_ref(),
    )
}

/// The `SC` scaling index series: defined only when the scaling effect
/// scales the notional or the interest, from `SCANX` with cycle `SCCL`,
/// without the maturity element.
pub(crate) fn scaling_index_schedule(
    c: &Conventions,
    terms: &ContractTerms,
) -> Result<Vec<Timing>, EngineError> {
    if !scales_notional(terms.scaling_effect) && !scales_interest(terms.scaling_effect) {
        return Ok(Vec::new());
    }
    fixing_schedule(
        c,
        terms.cycle_anchor_date_of_scaling_index,
        terms.cycle_of_scaling_index.as_ref(),
    )
}

/// The `SC` scaling index fixing (techspec LAM/NAM functions table, SC
/// row): accrues the period interest into `IPAC` and re-fixes the scaling
/// multipliers to `index(SCMO, t) / SCCDD`, the notional multiplier when
/// the scaling effect scales the notional and the interest multiplier when
/// it scales the interest. The payoff is zero.
///
/// A missing index observation is [`EngineError::RiskFactorMissing`], as
/// for rate resets; a missing `SCMO` or `SCCDD` is
/// [`EngineError::MissingAttribute`].
pub(crate) fn apply_scaling_index_fixing(
    state: &mut ContractState,
    accrual: Decimal,
    calc: NaiveDateTime,
    terms: &ContractTerms,
    risk: &dyn RiskFactorProvider,
) -> Result<Decimal, EngineError> {
    state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
    let code = terms.market_object_code_of_scaling_index.as_deref().ok_or(
        EngineError::MissingAttribute("marketObjectCodeOfScalingIndex"),
    )?;
    let observed = risk
        .index(code, calc)
        .ok_or(EngineError::RiskFactorMissing {
            code: code.to_string(),
            at: calc.to_string(),
        })?;
    let deal_date_index =
        terms
            .scaling_index_at_contract_deal_date
            .ok_or(EngineError::MissingAttribute(
                "scalingIndexAtContractDealDate",
            ))?;
    let factor = (ck(observed) / deal_date_index).get()?;
    if scales_notional(terms.scaling_effect) {
        state.notional_scaling_multiplier = factor;
    }
    if scales_interest(terms.scaling_effect) {
        state.interest_scaling_multiplier = factor;
    }
    Ok(Decimal::ZERO)
}

/// Whether the scaling effect drives the notional scaling multiplier
/// (techspec `SCEF = [x]N[x]`).
pub(crate) fn scales_notional(effect: Option<ScalingEffect>) -> bool {
    matches!(
        effect,
        Some(ScalingEffect::Notional) | Some(ScalingEffect::InterestAndNotional)
    )
}

/// Whether the scaling effect drives the interest scaling multiplier
/// (techspec `SCEF = I[x][x]`).
pub(crate) fn scales_interest(effect: Option<ScalingEffect>) -> bool {
    matches!(
        effect,
        Some(ScalingEffect::Interest) | Some(ScalingEffect::InterestAndNotional)
    )
}

/// Whether an event at `t` is reported, given the status date and the
/// purchase/termination window.
///
/// `sequence` is the dictionary sequence number of the event. Events at the
/// purchase date that precede `PRD` in the sequence (an `IP` or `PR` due
/// that day) still change the state but are not reported: they settle with
/// the seller (the official lam02 fixture pins this).
pub(crate) fn observed(
    t0: NaiveDateTime,
    t: NaiveDateTime,
    sequence: u8,
    terms: &ContractTerms,
) -> bool {
    if t < t0 {
        return false;
    }
    if let Some(prd) = terms.purchase_date {
        let precedes_purchase = t == prd && sequence < EventType::Purchase.priority();
        if t < prd || precedes_purchase {
            return false;
        }
    }
    if let Some(td) = terms.termination_date {
        if t > td {
            return false;
        }
    }
    true
}

/// One schedule element of a fixed-income engine, as the shared event loop
/// needs to see it. Each engine keeps its own slot type and implements this.
pub(crate) trait ScheduledEvent: Copy {
    /// The dictionary event type the element reports as.
    fn event_type(&self) -> EventType;
    /// The same-timestamp sequence number (see [`observed`]).
    fn sequence(&self) -> u8;
    /// The emission (reported) time.
    fn emit(&self) -> NaiveDateTime;
    /// The calculation time (the accrual end of the state transition).
    fn calc(&self) -> NaiveDateTime;
    /// The slot replaying an observed event at its observation time `time`
    /// (both the calculation and the emission time).
    fn observed(observation: Observation, time: NaiveDateTime) -> Self;
}

/// An observed event the fixed-income family replays (SI-012).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Observation {
    /// `AD`: an analysis date. Payoff zero; the accrual folds into `IPAC`.
    Analysis,
    /// `PP`: a principal prepayment of the given unsigned observed amount.
    Prepayment(Decimal),
    /// `PY`: the penalty a prepayment triggers (techspec `t^PY = t^PP`).
    /// Never returned by [`observation`]; [`merge_observed`] adds one per
    /// replayed prepayment when [`penalty_applies`].
    Penalty,
    /// `CE`: a change of the contract performance (SI-015). Payoff zero; the
    /// accrual folds into `IPAC` (`STF_AD`), and the shared loop then sets
    /// `Prf` and `NPD`.
    Credit,
}

/// The event kinds an engine replays the [`Observation`]s as. Each
/// fixed-income engine implements it for its own kind enum.
pub(crate) trait ObservedKind: Sized {
    /// The `AD` kind.
    const MONITORING: Self;
    /// The `PY` kind.
    const PENALTY_PAYMENT: Self;
    /// The `CE` kind.
    const CREDIT_EVENT: Self;
    /// The `PP` kind of an unsigned observed amount.
    fn principal_prepayment(amount: Decimal) -> Self;

    /// The kind `observation` replays as.
    fn from_observation(observation: Observation) -> Self {
        match observation {
            Observation::Analysis => Self::MONITORING,
            Observation::Prepayment(amount) => Self::principal_prepayment(amount),
            Observation::Penalty => Self::PENALTY_PAYMENT,
            Observation::Credit => Self::CREDIT_EVENT,
        }
    }
}

/// How a merged schedule slot came about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// A slot of the contract's own schedule.
    Scheduled,
    /// A replayed observed event (`AD`, `PP`, `PY`).
    Observed,
    /// A change of the contract performance.
    Credit(PerformanceChange),
}

/// Whether a prepayment triggers a penalty payment: `penaltyType` is set
/// and is not `N` (no penalty; the techspec's `'O'`, SI-013).
pub(crate) fn penalty_applies(terms: &ContractTerms) -> bool {
    terms
        .penalty_type
        .is_some_and(|kind| kind != PenaltyType::NoPenalty)
}

/// The observation an observed event stands for, or `None` for event types
/// the family does not replay. Prepayments are not replayed when the terms
/// rule them out (`PPEF = N`, the techspec `t^PP` is undefined).
pub(crate) fn observation(event: &ObservedEvent, terms: &ContractTerms) -> Option<Observation> {
    match event.event_type {
        EventType::Monitoring => Some(Observation::Analysis),
        EventType::PrincipalPrepayment
            if terms.prepayment_effect != Some(PrepaymentEffect::NoPrepayment) =>
        {
            Some(Observation::Prepayment(event.payoff))
        }
        _ => None,
    }
}

/// Merges the replayed observed events into a schedule sorted by
/// (calculation time, sequence). The sort is stable, so the schedule's own
/// order of same-key slots is kept and an observed event follows the
/// scheduled slots sharing its key.
///
/// The observation time is kept as given and the replayed event is reported
/// at it: an analysis date at `23:59:59` sorts before the next day's `00:00`
/// events (also after the registry's final sort), while the day count, which
/// normalises timestamps, accrues it up to that midnight (testbed ad0: the
/// `AD` at `2013-03-31T23:59:59` precedes the `PR`/`IP` of 2013-04-01 and
/// carries the full March accrual).
///
/// Observations after the last scheduled slot (the maturity) are dropped.
/// A replayed prepayment brings its penalty payment (`PY`) at the same time
/// when [`penalty_applies`]; the dictionary sequence puts it before the `PP`,
/// so it sees the notional and accrual period before the prepayment.
/// The performance changes (SI-015) join as `CE` slots under the same
/// after-maturity rule.
/// Returns each slot with its origin.
fn merge_observed<S: ScheduledEvent>(
    slots: Vec<S>,
    observed: &[ObservedEvent],
    changes: &[PerformanceChange],
    terms: &ContractTerms,
) -> Vec<(S, Origin)> {
    // The schedule ends with the contract (`MD`); later observations
    // concern no outstanding contract.
    let end = slots
        .iter()
        .map(|slot| normalize_timestamp(slot.calc()))
        .max();
    let mut steps: Vec<(S, Origin)> = slots
        .into_iter()
        .map(|slot| (slot, Origin::Scheduled))
        .collect();
    let within = |time: NaiveDateTime| end.is_some_and(|end| normalize_timestamp(time) <= end);
    let before = steps.len();
    let penalised = penalty_applies(terms);
    for event in observed.iter().filter(|event| within(event.time)) {
        let Some(kind) = observation(event, terms) else {
            continue;
        };
        if penalised && matches!(kind, Observation::Prepayment(_)) {
            steps.push((
                S::observed(Observation::Penalty, event.time),
                Origin::Observed,
            ));
        }
        steps.push((S::observed(kind, event.time), Origin::Observed));
    }
    for change in changes.iter().filter(|change| within(change.time)) {
        steps.push((
            S::observed(Observation::Credit, change.time),
            Origin::Credit(*change),
        ));
    }
    if steps.len() > before {
        steps.sort_by_key(|(slot, _)| (slot.calc(), slot.sequence()));
    }
    steps
}

/// `STF_AD` (techspec PAM functions): the period accrual joins `IPAC`; the
/// payoff is zero. The caller advances `SD`.
pub(crate) fn apply_analysis(
    state: &mut ContractState,
    accrual: Decimal,
) -> Result<Decimal, EngineError> {
    state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
    Ok(Decimal::ZERO)
}

/// `POF_PP`/`STF_PP` (techspec PAM and LAM functions): the period accrual
/// joins `IPAC` and the notional falls by the observed amount, role-signed
/// and capped at the outstanding notional (as the redemptions are); with
/// `base_tracks_notional` (`IPCB = NT`) the interest calculation base follows
/// the notional. Returns the role-signed payoff: a lender (`RPA`) receives
/// the prepayment. The caller advances `SD`.
pub(crate) fn apply_prepayment(
    state: &mut ContractState,
    accrual: Decimal,
    amount: Decimal,
    sgn: Decimal,
    base_tracks_notional: bool,
) -> Result<Decimal, EngineError> {
    state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
    let amount = amount.abs().min(state.notional_principal.abs());
    let signed = (ck(sgn) * amount).get()?;
    state.notional_principal = (ck(state.notional_principal) - signed).get()?;
    if base_tracks_notional {
        state.interest_calculation_base_amount = state.notional_principal;
    }
    Ok(signed)
}

/// Whether a prepayment keeps the maturity and lowers the redemptions that
/// follow it (`prepaymentEffect = A`, SI-014). `M` and an absent attribute
/// keep `Prnxt`, so the amortisation ends early instead.
pub(crate) fn reduces_redemption(terms: &ContractTerms) -> bool {
    terms.prepayment_effect == Some(PrepaymentEffect::ReducesRedemptionAmount)
}

/// The factor `|Nt⁺| / |Nt⁻|` a prepayment lowers the notional by: one when
/// nothing was outstanding (SI-014).
pub(crate) fn prepayment_ratio(before: Decimal, after: Decimal) -> Result<Decimal, EngineError> {
    if before.is_zero() {
        return Ok(Decimal::ONE);
    }
    (ck(after.abs()) / before.abs()).get()
}

/// Under `prepaymentEffect = A`, scales the carried `Prnxt` by the
/// prepayment ratio, so the redemption profile keeps its shape at the lower
/// notional and the maturity holds (LAM, NAM; SI-014). `before` is the
/// notional before the prepayment. Returns the ratio applied.
pub(crate) fn rescale_redemption(
    state: &mut ContractState,
    before: Decimal,
    terms: &ContractTerms,
) -> Result<Decimal, EngineError> {
    if !reduces_redemption(terms) {
        return Ok(Decimal::ONE);
    }
    let ratio = prepayment_ratio(before, state.notional_principal)?;
    state.next_principal_redemption_payment =
        (ck(state.next_principal_redemption_payment) * ratio).get()?;
    Ok(ratio)
}

/// `POF_PY`/`STF_PY` (techspec PAM functions, LAM `STF_PY`; SI-013): the
/// penalty a prepayment at `time` triggers, from the state before the
/// prepayment. `yf` is `Y(Sd⁻, t)` and `accrual` the period accrual on the
/// engine's accrual base, which joins `IPAC`. The payoff by `penaltyType`:
///
/// - `A` (fixed): `sgn × PYRT`;
/// - `R` (relative, the techspec's `'N'`): `Y × Nt⁻ × PYRT`;
/// - `I` (rate differential): `Y × Nt⁻ × max(0, Ipnr⁻ − O^rf(RRMO, t))`.
///
/// `Nt` is role-signed, so a lender receives and a borrower pays the
/// penalty in every case. `PYRT` defaults to 0. The caller advances `SD`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_penalty(
    state: &mut ContractState,
    accrual: Decimal,
    yf: Decimal,
    sgn: Decimal,
    terms: &ContractTerms,
    risk: &dyn RiskFactorProvider,
    time: NaiveDateTime,
) -> Result<Decimal, EngineError> {
    let rate = terms.penalty_rate.unwrap_or(Decimal::ZERO);
    let payoff = match terms.penalty_type {
        Some(PenaltyType::FixedPenalty) => (ck(sgn) * rate).get()?,
        Some(PenaltyType::RelativePenalty) => (ck(yf) * state.notional_principal * rate).get()?,
        Some(PenaltyType::InterestRateDifferential) => {
            let code = terms
                .market_object_code_of_rate_reset
                .as_deref()
                .ok_or(EngineError::MissingAttribute("marketObjectCodeOfRateReset"))?;
            let market = risk
                .rate(code, time)
                .ok_or(EngineError::RiskFactorMissing {
                    code: code.to_string(),
                    at: time.to_string(),
                })?;
            let differential = (ck(state.nominal_interest_rate) - market)
                .get()?
                .max(Decimal::ZERO);
            (ck(yf) * state.notional_principal * differential).get()?
        }
        Some(PenaltyType::NoPenalty) | None => Decimal::ZERO,
    };
    apply_analysis(state, accrual)?;
    Ok(payoff)
}

/// The `FP` fee payment series (techspec PAM schedule row FP, "Same as PAM"
/// for LAM, NAM, ANN and LAX): `S(s, FECL, MD)` with `s = FEANX`, else
/// `IED + FECL`, including the maturity element (SI-021). Undefined when
/// `FER` is unset or zero, or when neither `FEANX` nor `FECL` is set; an
/// anchor without a cycle yields `(FEANX, MD)` (techspec `S(s, ∅, T)`).
/// Elements before `IED` or after maturity are dropped.
pub(crate) fn fee_schedule(
    c: &Conventions,
    ied: NaiveDateTime,
    terms: &ContractTerms,
) -> Result<Vec<Timing>, EngineError> {
    if terms.fee_rate.is_none_or(|rate| rate.is_zero()) {
        return Ok(Vec::new());
    }
    let cycle = terms.cycle_of_fee.as_ref();
    let Some(anchor) = anchor_or_default(
        terms.cycle_anchor_date_of_fee.map(normalize_timestamp),
        cycle,
        ied,
        c.eomc,
    )?
    else {
        return Ok(Vec::new());
    };
    let series = match cycle {
        Some(cycle) => stub_series(anchor, cycle, c.maturity, c.eomc, c.bdc, c.cal)?,
        None => {
            let emit = shift_business_day(anchor, c.bdc, c.cal);
            let mut series = vec![(calculation_time(c.bdc, anchor, emit), emit)];
            if anchor < c.maturity {
                series.push((c.maturity, c.maturity));
            }
            series
        }
    };
    Ok(series
        .into_iter()
        .filter(|(calc, _)| *calc >= ied && *calc <= c.maturity)
        .map(|(calc, emit)| Timing { calc, emit })
        .collect())
}

/// The fee state machinery of one evaluation (techspec PAM states table
/// row `Feac` and the `Feac` lines of every `STF`, SI-021).
///
/// [`evaluate_schedule`] initialises `Feac` at the status date and accrues
/// it before every state transition, so each engine's `FP` arm only pays
/// and resets it ([`apply_fee_payment`]):
///
/// - `FEB = N` (also when `FEB` is unset): `Feac⁺ = Feac⁻ + Y(Sd⁻, t) ×
///   Nt⁻ × FER`;
/// - `FEB = A`: `Feac⁺ = Y(t^FP⁻, t) / Y(t^FP⁻, t^FP⁺) × sgn × FER`, with
///   `t^FP⁻` the last `FP` applied (else `IED`) and `t^FP⁺` the next `FP`
///   after `t`; without a next `FP` (or on a zero-length period) `Feac` is
///   left unchanged.
///
/// Nothing accrues at or before `IED`. Without `FER` every step is a no-op.
pub(crate) struct Fees {
    rate: Option<Decimal>,
    absolute: bool,
    sgn: Decimal,
    dcc: DayCountConvention,
    ied: NaiveDateTime,
    /// The `FP` calculation times, ascending.
    payments: Vec<NaiveDateTime>,
    /// The calculation time of the last `FP` applied, else `IED`.
    last_payment: NaiveDateTime,
}

impl Fees {
    /// The fee machinery of a contract with conventions `c`, initial
    /// exchange `ied` and role sign `sgn`.
    pub(crate) fn new(
        c: &Conventions,
        ied: NaiveDateTime,
        sgn: Decimal,
        terms: &ContractTerms,
    ) -> Result<Fees, EngineError> {
        let mut payments: Vec<NaiveDateTime> = fee_schedule(c, ied, terms)?
            .into_iter()
            .map(|timing| timing.calc)
            .collect();
        payments.sort();
        Ok(Fees {
            rate: terms.fee_rate,
            absolute: is_absolute_fee(terms),
            sgn,
            dcc: c.dcc,
            ied,
            payments,
            last_payment: ied,
        })
    }

    /// `Y(t^FP⁻, t) / Y(t^FP⁻, t^FP⁺)`, the elapsed share of the fee period
    /// around `t` starting at `from`; `None` without a next `FP` or on a
    /// zero-length period.
    fn elapsed_share(
        &self,
        from: NaiveDateTime,
        t: NaiveDateTime,
    ) -> Result<Option<Decimal>, EngineError> {
        let Some(next) = self.payments.iter().copied().find(|p| *p > t) else {
            return Ok(None);
        };
        let period = day_count_fraction(from, next, self.dcc)?;
        if period.is_zero() {
            return Ok(None);
        }
        let elapsed = day_count_fraction(from, t, self.dcc)?;
        Ok(Some((ck(elapsed) / period).get()?))
    }

    /// Sets `Feac` at the status date `t0` (techspec PAM states table): 0
    /// without `FER`, else the role-signed `FEAC` when carried, else for a
    /// contract `progressed` past `IED` the accrual since the last `FP`
    /// before `t0` (else `IED`), otherwise 0.
    fn initialise(
        &mut self,
        state: &mut ContractState,
        t0: NaiveDateTime,
        progressed: bool,
        terms: &ContractTerms,
    ) -> Result<(), EngineError> {
        let Some(rate) = self.rate else {
            return Ok(());
        };
        self.last_payment = self
            .payments
            .iter()
            .copied()
            .filter(|p| *p < t0)
            .max()
            .unwrap_or(self.ied);
        state.fee_accrued = if let Some(carried) = terms.fee_accrued {
            (ck(self.sgn) * carried).get()?
        } else if !progressed {
            Decimal::ZERO
        } else if self.absolute {
            match self.elapsed_share(self.last_payment, t0)? {
                Some(share) => (ck(share) * self.sgn * rate).get()?,
                None => Decimal::ZERO,
            }
        } else {
            let yf = day_count_fraction(self.last_payment, t0, self.dcc)?;
            (ck(yf) * state.notional_principal * rate).get()?
        };
        Ok(())
    }

    /// Accrues `Feac` from the state before the transition at `t`.
    fn accrue(&self, state: &mut ContractState, t: NaiveDateTime) -> Result<(), EngineError> {
        let Some(rate) = self.rate else {
            return Ok(());
        };
        if t <= self.ied {
            return Ok(());
        }
        if self.absolute {
            if let Some(share) = self.elapsed_share(self.last_payment, t)? {
                state.fee_accrued = (ck(share) * self.sgn * rate).get()?;
            }
        } else {
            let yf = day_count_fraction(state.status_date, t, self.dcc)?;
            state.fee_accrued =
                (ck(state.fee_accrued) + ck(yf) * state.notional_principal * rate).get()?;
        }
        Ok(())
    }
}

/// Whether the fee rate is an absolute amount (`FEB = A`); an unset basis
/// reads as `N` (SI-021).
fn is_absolute_fee(terms: &ContractTerms) -> bool {
    terms.fee_basis == Some(FeeBasis::AbsoluteValue)
}

/// The `FP` fee payment (techspec PAM functions table, FP row): accrues the
/// period interest into `IPAC`, pays `sgn × FER` (`FEB = A`) or `Feac⁻ +
/// Y(Sd⁻, t) × Nt⁻ × FER` (`FEB = N`; the shared loop has already accrued
/// `Feac` to `t`, see [`Fees`]) and resets `Feac` to zero. The caller
/// advances `SD`.
pub(crate) fn apply_fee_payment(
    state: &mut ContractState,
    accrual: Decimal,
    sgn: Decimal,
    terms: &ContractTerms,
) -> Result<Decimal, EngineError> {
    state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
    let payoff = if is_absolute_fee(terms) {
        (ck(sgn) * terms.fee_rate.unwrap_or(Decimal::ZERO)).get()?
    } else {
        state.fee_accrued
    };
    state.fee_accrued = Decimal::ZERO;
    Ok(payoff)
}

/// The event loop shared by PAM, LAM, NAM, ANN and LAX.
///
/// The observed events the family replays (`AD`, `PP`; see
/// [`observation`]), with the `PY` penalty a prepayment triggers, and the
/// contract performance changes (`CE`, SI-015) are merged into `slots`
/// first, so they pass through the same status date, purchase and
/// termination filters as scheduled slots.
///
/// A `CE` applies the engine's `AD` transition and then sets `Prf` and
/// `NPD`. A default is absorbing: after the `CE` to `DF` no later slot is
/// applied or reported, and a contract that is in default at the status
/// date reports nothing.
///
/// The starting state is `progressed()` for a contract already running at
/// the status date (`IED` before `t0`), otherwise `pre_ied()`. Every slot is
/// then applied in schedule order through `apply` (the engine's state
/// transition and payoff functions), and the events that are observable are
/// reported: emitted at or after `IED`, after the status date, and inside
/// the purchase/termination window.
///
/// The fee machinery `fees` initialises `Feac` at the status date and
/// accrues it before every applied slot; after an `FP` slot it records the
/// payment as the start of the next fee period (see [`Fees`], SI-021).
///
/// Slots whose calculation time precedes the status date are skipped
/// entirely: the starting state already holds the `t0` values, so those
/// transitions are history. This covers the `IED` slot of a progressed
/// contract and every cyclic schedule element before `t0` when terms are
/// re-issued mid-life with their original cycle anchors (issue #7); applying
/// them would accrue over a negative period.
#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_schedule<S: ScheduledEvent>(
    ied: NaiveDateTime,
    t0: NaiveDateTime,
    slots: Vec<S>,
    risk: &dyn RiskFactorProvider,
    terms: &ContractTerms,
    mut fees: Fees,
    progressed: impl FnOnce() -> Result<ContractState, EngineError>,
    pre_ied: impl FnOnce() -> Result<ContractState, EngineError>,
    mut apply: impl FnMut(&mut ContractState, S) -> Result<Decimal, EngineError>,
) -> Result<Vec<ContractEvent>, EngineError> {
    if performance::defaulted_at_start(terms) {
        return Ok(Vec::new());
    }
    let changes = performance::performance_changes(terms, risk, t0)?;
    let is_progressed = ied < t0;
    let mut state = if is_progressed {
        progressed()?
    } else {
        pre_ied()?
    };
    let mut events = Vec::new();
    let t0 = normalize_timestamp(t0);
    fees.initialise(&mut state, t0, is_progressed, terms)?;
    for (slot, origin) in merge_observed(slots, &risk.observed_events(), &changes, terms) {
        if normalize_timestamp(slot.calc()) < t0 {
            continue;
        }
        fees.accrue(&mut state, slot.calc())?;
        let payoff = apply(&mut state, slot)?;
        if slot.event_type() == EventType::FeePayment {
            fees.last_payment = slot.calc();
        }
        let defaulted = match origin {
            Origin::Credit(change) => {
                performance::apply_performance(&mut state, &change);
                change.performance == ContractPerformance::Default
            }
            Origin::Scheduled | Origin::Observed => false,
        };
        let emit = slot.emit();
        if emit >= ied && observed(t0, emit, slot.sequence(), terms) {
            events.push(ContractEvent {
                delivery: None,
                event_type: slot.event_type(),
                time: match origin {
                    Origin::Scheduled => normalize_timestamp(emit),
                    Origin::Observed | Origin::Credit(_) => emit,
                },
                payoff,
                currency: terms.currency.clone(),
                state: state.clone(),
            });
        }
        if defaulted {
            break;
        }
    }
    Ok(events)
}

/// The accrued interest state at `IED`: the carried `accruedInterest` term
/// with the role sign `sgn` applied (it is an unsigned attribute; the state
/// is role-signed, as the official nam04 fixture pins), otherwise the
/// accrual since `IPANX` when the anchor precedes the initial exchange,
/// otherwise zero. The accrual is already signed through the notional.
pub(crate) fn initial_accrued(
    terms: &ContractTerms,
    state: &ContractState,
    ied: NaiveDateTime,
    dcc: DayCountConvention,
    sgn: Decimal,
) -> Result<Decimal, EngineError> {
    if let Some(accrued) = terms.accrued_interest {
        return (ck(sgn) * accrued).get();
    }
    if let Some(anchor) = terms.cycle_anchor_date_of_interest_payment {
        if anchor < ied {
            let yf = day_count_fraction(anchor, ied, dcc)?;
            return (ck(yf) * state.notional_principal * state.nominal_interest_rate).get();
        }
    }
    Ok(Decimal::ZERO)
}

/// The accrued interest of a progressed contract on `base_amount`, from the
/// last interest schedule point before the status date; `None` when no
/// schedule point precedes the status date.
pub(crate) fn progressed_accrued(
    c: &Conventions,
    terms: &ContractTerms,
    base_amount: Decimal,
) -> Result<Option<Decimal>, EngineError> {
    let (Some(anchor), Some(cycle)) = (
        terms
            .cycle_anchor_date_of_interest_payment
            .map(normalize_timestamp),
        terms.cycle_of_interest_payment.as_ref(),
    ) else {
        return Ok(None);
    };
    let previous = stub_series(anchor, cycle, c.maturity, c.eomc, c.bdc, c.cal)?
        .into_iter()
        .map(|(calc, _)| calc)
        .filter(|t| *t < c.t0)
        .max();
    match previous {
        Some(t_minus) => {
            let yf = day_count_fraction(t_minus, c.t0, c.dcc)?;
            Ok(Some(
                (ck(yf) * base_amount * terms.nominal_interest_rate.unwrap_or(Decimal::ZERO))
                    .get()?,
            ))
        }
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    fn conventions(t0: &str, maturity: &str) -> Conventions {
        Conventions {
            t0: t(t0),
            maturity: t(maturity),
            dcc: DayCountConvention::A365,
            eomc: EndOfMonthConvention::Sd,
            bdc: BusinessDayConvention::Nos,
            cal: Calendar::Nc,
        }
    }

    fn quarterly_loan(extra: serde_json::Value) -> ContractTerms {
        let mut raw = json!({
            "contractType": "LAM",
            "contractRole": "RPA",
            "statusDate": "2013-01-01T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2014-01-01T00:00:00",
            "notionalPrincipal": "1000",
            "nominalInterestRate": "0.05",
            "dayCountConvention": "A365",
            "cycleAnchorDateOfInterestPayment": "2013-04-01T00:00:00",
            "cycleOfInterestPayment": "P3ML0"
        });
        for (key, value) in extra.as_object().expect("object") {
            raw[key] = value.clone();
        }
        terms(raw)
    }

    fn emits(timings: &[Timing]) -> Vec<NaiveDateTime> {
        timings.iter().map(|timing| timing.emit).collect()
    }

    #[test]
    fn interest_schedule_runs_from_the_anchor_to_maturity() {
        let c = conventions("2013-01-01T00:00:00", "2014-01-01T00:00:00");
        let schedule = interest_schedule(&c, &quarterly_loan(json!({}))).unwrap();
        assert!(schedule.capitalization.is_empty());
        assert_eq!(
            emits(&schedule.payment),
            vec![
                t("2013-04-01T00:00:00"),
                t("2013-07-01T00:00:00"),
                t("2013-10-01T00:00:00"),
                t("2014-01-01T00:00:00"),
            ]
        );
    }

    #[test]
    fn capitalization_dates_are_removed_from_the_payment_series() {
        let c = conventions("2013-01-01T00:00:00", "2014-01-01T00:00:00");
        let terms = quarterly_loan(json!({ "capitalizationEndDate": "2013-07-01T00:00:00" }));
        let schedule = interest_schedule(&c, &terms).unwrap();
        assert_eq!(
            emits(&schedule.capitalization),
            vec![t("2013-04-01T00:00:00"), t("2013-07-01T00:00:00")]
        );
        assert_eq!(
            emits(&schedule.payment),
            vec![t("2013-10-01T00:00:00"), t("2014-01-01T00:00:00")]
        );
    }

    #[test]
    fn capitalization_end_at_or_after_maturity_capitalizes_nothing() {
        let c = conventions("2013-01-01T00:00:00", "2014-01-01T00:00:00");
        let terms = quarterly_loan(json!({ "capitalizationEndDate": "2014-01-01T00:00:00" }));
        let schedule = interest_schedule(&c, &terms).unwrap();
        assert!(schedule.capitalization.is_empty());
        assert_eq!(schedule.payment.len(), 4);
    }

    #[test]
    fn interest_schedule_needs_both_anchor_and_cycle() {
        let c = conventions("2013-01-01T00:00:00", "2014-01-01T00:00:00");
        let mut terms = quarterly_loan(json!({}));
        terms.cycle_of_interest_payment = None;
        let schedule = interest_schedule(&c, &terms).unwrap();
        assert!(schedule.payment.is_empty() && schedule.capitalization.is_empty());
    }

    #[test]
    fn rate_resets_drop_the_maturity_element_and_fix_the_first_reset_after_t0() {
        let c = conventions("2013-05-01T00:00:00", "2014-01-01T00:00:00");
        let terms = quarterly_loan(json!({
            "cycleAnchorDateOfRateReset": "2013-04-01T00:00:00",
            "cycleOfRateReset": "P3ML0",
            "nextResetRate": "0.07"
        }));
        let resets = rate_reset_schedule(&c, &terms).unwrap();
        let kinds: Vec<(RateReset, NaiveDateTime)> = resets
            .iter()
            .map(|(kind, timing)| (*kind, timing.emit))
            .collect();
        assert_eq!(
            kinds,
            vec![
                // Before t0: stays a market observation.
                (RateReset::Variable, t("2013-04-01T00:00:00")),
                // First element after t0 applies RRNXT.
                (RateReset::Fixed, t("2013-07-01T00:00:00")),
                (RateReset::Variable, t("2013-10-01T00:00:00")),
            ]
        );
    }

    #[test]
    fn rate_resets_without_next_reset_rate_are_all_variable() {
        let c = conventions("2013-01-01T00:00:00", "2014-01-01T00:00:00");
        let terms = quarterly_loan(json!({
            "cycleAnchorDateOfRateReset": "2013-04-01T00:00:00",
            "cycleOfRateReset": "P3ML0"
        }));
        let resets = rate_reset_schedule(&c, &terms).unwrap();
        assert_eq!(resets.len(), 3);
        assert!(resets.iter().all(|(kind, _)| *kind == RateReset::Variable));
        assert!(rate_reset_schedule(&c, &quarterly_loan(json!({})))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn interest_calculation_base_fixings_exist_only_for_ntl() {
        let c = conventions("2013-01-01T00:00:00", "2014-01-01T00:00:00");
        let base = json!({
            "cycleAnchorDateOfInterestCalculationBase": "2013-07-01T00:00:00",
            "cycleOfInterestCalculationBase": "P6ML0"
        });
        let mut ntl = base.clone();
        ntl["interestCalculationBase"] = json!("NTL");
        let mut nt = base;
        nt["interestCalculationBase"] = json!("NT");
        assert_eq!(
            emits(&interest_calculation_base_schedule(&c, &quarterly_loan(ntl)).unwrap()),
            // The maturity element belongs to MD.
            vec![t("2013-07-01T00:00:00")]
        );
        assert!(interest_calculation_base_schedule(&c, &quarterly_loan(nt))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn scaling_fixings_follow_the_scaling_effect() {
        let c = conventions("2013-01-01T00:00:00", "2014-01-01T00:00:00");
        let scaled = |effect: &str| {
            quarterly_loan(json!({
                "scalingEffect": effect,
                "cycleAnchorDateOfScalingIndex": "2013-04-01T00:00:00",
                "cycleOfScalingIndex": "P3ML0"
            }))
        };
        for effect in ["INO", "ONO", "IOO"] {
            assert_eq!(
                scaling_index_schedule(&c, &scaled(effect)).unwrap().len(),
                3,
                "{effect}"
            );
        }
        assert!(scaling_index_schedule(&c, &scaled("OOO"))
            .unwrap()
            .is_empty());
        assert!(scales_notional(Some(ScalingEffect::Notional)));
        assert!(!scales_notional(Some(ScalingEffect::Interest)));
        assert!(scales_interest(Some(ScalingEffect::InterestAndNotional)));
        assert!(!scales_interest(None));
    }

    #[test]
    fn observed_respects_status_purchase_and_termination_dates() {
        let terms = quarterly_loan(json!({
            "purchaseDate": "2013-04-01T00:00:00",
            "terminationDate": "2013-10-01T00:00:00"
        }));
        let t0 = t("2013-01-01T00:00:00");
        let ip = EventType::InterestPayment.priority();
        assert!(!observed(t0, t("2012-12-31T00:00:00"), ip, &terms));
        assert!(!observed(t0, t("2013-03-31T00:00:00"), ip, &terms));
        assert!(observed(t0, t("2013-07-01T00:00:00"), ip, &terms));
        assert!(observed(t0, t("2013-10-01T00:00:00"), ip, &terms));
        assert!(!observed(t0, t("2013-10-02T00:00:00"), ip, &terms));
    }

    #[test]
    fn events_preceding_the_purchase_at_its_date_are_not_reported() {
        let terms = quarterly_loan(json!({ "purchaseDate": "2013-04-01T00:00:00" }));
        let t0 = t("2013-01-01T00:00:00");
        let prd = t("2013-04-01T00:00:00");
        let ip = EventType::InterestPayment.priority();
        let pr = EventType::PrincipalRedemption.priority();
        let purchase = EventType::Purchase.priority();
        let maturity = EventType::Maturity.priority();
        assert!(ip < purchase && pr < purchase && maturity > purchase);
        // An IP or PR due on the purchase date settles with the seller.
        assert!(!observed(t0, prd, ip, &terms));
        assert!(!observed(t0, prd, pr, &terms));
        // The purchase itself, and anything after it in the sequence, is reported.
        assert!(observed(t0, prd, purchase, &terms));
        assert!(observed(t0, prd, maturity, &terms));
        // Later dates are unaffected by the sequence.
        assert!(observed(t0, t("2013-07-01T00:00:00"), ip, &terms));
    }

    #[test]
    fn initial_accrued_role_signs_only_the_carried_term() {
        let mut state = ContractState::initial(&quarterly_loan(json!({})));
        state.notional_principal = dec!(1000);
        state.nominal_interest_rate = dec!(0.05);
        let ied = t("2013-01-01T00:00:00");
        let carried = quarterly_loan(json!({ "accruedInterest": "12" }));
        let dcc = DayCountConvention::A365;
        assert_eq!(
            initial_accrued(&carried, &state, ied, dcc, Decimal::ONE).unwrap(),
            dec!(12)
        );
        assert_eq!(
            initial_accrued(&carried, &state, ied, dcc, Decimal::NEGATIVE_ONE).unwrap(),
            dec!(-12)
        );
        // Anchor before IED: accrue from the anchor, sign not applied.
        let early_anchor =
            quarterly_loan(json!({ "cycleAnchorDateOfInterestPayment": "2012-10-01T00:00:00" }));
        let accrued =
            initial_accrued(&early_anchor, &state, ied, dcc, Decimal::NEGATIVE_ONE).unwrap();
        assert_eq!(accrued, dec!(92) / dec!(365) * dec!(1000) * dec!(0.05));
        // Anchor after IED: nothing accrued yet.
        assert_eq!(
            initial_accrued(&quarterly_loan(json!({})), &state, ied, dcc, Decimal::ONE).unwrap(),
            Decimal::ZERO
        );
    }

    #[test]
    fn prepayment_ratio_is_one_without_an_outstanding_notional() {
        assert_eq!(prepayment_ratio(dec!(0), dec!(0)).unwrap(), Decimal::ONE);
        assert_eq!(
            prepayment_ratio(dec!(-1000), dec!(-800)).unwrap(),
            dec!(0.8)
        );
        let mut state = ContractState::initial(&quarterly_loan(json!({})));
        state.notional_principal = dec!(800);
        state.next_principal_redemption_payment = dec!(100);
        let kept = quarterly_loan(json!({ "prepaymentEffect": "M" }));
        assert_eq!(
            rescale_redemption(&mut state, dec!(1000), &kept).unwrap(),
            Decimal::ONE
        );
        assert_eq!(state.next_principal_redemption_payment, dec!(100));
        let reduced = quarterly_loan(json!({ "prepaymentEffect": "A" }));
        assert_eq!(
            rescale_redemption(&mut state, dec!(1000), &reduced).unwrap(),
            dec!(0.8)
        );
        assert_eq!(state.next_principal_redemption_payment, dec!(80));
    }

    #[test]
    fn progressed_accrual_starts_at_the_last_interest_date_before_t0() {
        let c = conventions("2013-05-01T00:00:00", "2014-01-01T00:00:00");
        let terms = quarterly_loan(json!({}));
        let accrued = progressed_accrued(&c, &terms, dec!(1000)).unwrap();
        // 2013-04-01 .. 2013-05-01 is 30 days.
        assert_eq!(
            accrued,
            Some(dec!(30) / dec!(365) * dec!(1000) * dec!(0.05))
        );
        let before_first = conventions("2013-02-01T00:00:00", "2014-01-01T00:00:00");
        assert_eq!(
            progressed_accrued(&before_first, &terms, dec!(1000)).unwrap(),
            None
        );
        let mut no_cycle = terms;
        no_cycle.cycle_of_interest_payment = None;
        assert_eq!(progressed_accrued(&c, &no_cycle, dec!(1000)).unwrap(), None);
    }
}
