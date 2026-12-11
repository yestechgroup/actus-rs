//! Primitives shared by the contract type implementations (extracted from
//! the PAM implementation; the LAM and NAM implementations reuse them
//! unchanged).

use chrono::{Duration, NaiveDateTime};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

use actus_model::{
    BusinessDayConvention, Calendar, ContractRole, ContractTerms, Cycle, CyclePeriod, CycleStub,
    EndOfMonthConvention, InterestCalculationBase,
};

use crate::num::ck;
use crate::schedule::{cycle_step, generate_schedule, shift_business_day, MAX_SCHEDULE_ROLLS};
use crate::state::ContractState;
use crate::EngineError;

/// The contract role sign `R(CNTRL)` of the terms' role (see
/// [`contract_role_sign`]).
pub fn role_sign(terms: &ContractTerms) -> Decimal {
    contract_role_sign(terms.contract_role)
}

/// The contract role sign function `R(CNTRL)` (techspec section "Contract
/// Role Sign Convention", table `tbl:cntrl`): `+1` for a claim, `-1` for an
/// obligation. Every engine uses this one mapping.
///
/// - `-1`: `RPL`, `PFL`, `SEL`, `UDLM` (techspec table) and `PF` (pay fix);
/// - `+1`: `RPA`, `RFL`, `BUY`, `COL`, `CNO`, `UDL`, `UDLP` (techspec table),
///   `RF` (receive fix), and an unset role.
///
/// `RF`/`PF` are v1.4 dictionary roles the techspec table does not list;
/// they sign like `RFL`/`PFL`, as in actus-core `ContractRoleConvention`.
#[must_use]
pub fn contract_role_sign(role: Option<ContractRole>) -> Decimal {
    match role {
        Some(
            ContractRole::Rpl
            | ContractRole::Pfl
            | ContractRole::Pf
            | ContractRole::Sel
            | ContractRole::Udlm,
        ) => -Decimal::ONE,
        _ => Decimal::ONE,
    }
}

/// Whether the business day convention calculates before shifting (`CS*`).
///
/// `CS*` conventions calculate the payoff on the unshifted schedule date and
/// emit the event at the shifted date; `SC*` conventions shift first and
/// calculate on the shifted date (techspec section "Business Day Shift
/// Convention").
pub fn calculate_first(bdc: BusinessDayConvention) -> bool {
    matches!(
        bdc,
        BusinessDayConvention::Csf | BusinessDayConvention::Csmf | BusinessDayConvention::Csp
    )
}

/// The i-th unrolled cycle increment from the anchor (i starts at 1) with
/// the End Of Month Shift Convention applied.
pub fn roll(
    anchor: NaiveDateTime,
    index: u64,
    cycle: &Cycle,
    eomc: EndOfMonthConvention,
) -> Result<NaiveDateTime, EngineError> {
    cycle_step(anchor, index, cycle, eomc)
}

/// The start `s` of a cyclic schedule row (SI-037): the anchor when set,
/// else the first roll `base + cycle` (`IED + XXCL` in the fixed-income
/// rows of the techspec, `PRD + FECL` in the CEG `FP` row), and `None`
/// when neither the anchor nor the cycle is set.
///
/// # Errors
/// As [`roll`].
pub(crate) fn anchor_or_default(
    anchor: Option<NaiveDateTime>,
    cycle: Option<&Cycle>,
    base: NaiveDateTime,
    eomc: EndOfMonthConvention,
) -> Result<Option<NaiveDateTime>, EngineError> {
    match (anchor, cycle) {
        (Some(anchor), _) => Ok(Some(anchor)),
        (None, Some(cycle)) => roll(base, 1, cycle, eomc).map(Some),
        (None, None) => Ok(None),
    }
}

/// Unrolls one cyclic series into (calculation time, emission time) pairs
/// where the schedule end always belongs to the schedule.
///
/// The series rolls from `anchor` by `cycle` while the rolled date is
/// strictly before `termination`, then appends `termination` without stub
/// correction and without business day shifting (the techspec schedule
/// element `t_m = T` is not adjusted). All other dates are shifted per `bdc`
/// into the emission time, keeping the unshifted date as calculation time, so
/// `CS*` conventions calculate on the raw schedule date and emit at the
/// shifted date. A termination at or before the anchor yields the
/// single-element schedule `[termination]`: the schedule end belongs to the
/// schedule even when the anchor rolled past it.
///
/// # Errors
/// [`EngineError::InvalidSchedule`] under the same limits as
/// [`generate_schedule`].
pub fn anchored_series(
    anchor: NaiveDateTime,
    cycle: &Cycle,
    termination: NaiveDateTime,
    eomc: EndOfMonthConvention,
    bdc: BusinessDayConvention,
    cal: Calendar,
) -> Result<Vec<(NaiveDateTime, NaiveDateTime)>, EngineError> {
    if termination <= anchor {
        return Ok(vec![(termination, termination)]);
    }
    let mut calc = vec![anchor];
    let mut index: u64 = 0;
    loop {
        // Bounded by the MAX_SCHEDULE_ROLLS check below, so never saturates.
        index = index.saturating_add(1);
        let next = roll(anchor, index, cycle, eomc)?;
        if next >= termination {
            break;
        }
        calc.push(next);
        if index > MAX_SCHEDULE_ROLLS {
            return Err(EngineError::InvalidSchedule(format!(
                "cycle {cycle} from {anchor} to {termination} needs more than \
                 {MAX_SCHEDULE_ROLLS} schedule elements"
            )));
        }
    }
    calc.push(termination);
    // `calc` holds at least the anchor and the termination.
    let last = calc.len().saturating_sub(1);
    Ok(calc
        .into_iter()
        .enumerate()
        .map(|(position, t)| {
            let emit = if position < last {
                shift_business_day(t, bdc, cal)
            } else {
                t
            };
            (t, emit)
        })
        .collect())
}

/// The state transition input time of one schedule element under `bdc`.
///
/// `CS*` conventions calculate on the unshifted schedule date and emit at
/// the shifted date; `SC*` conventions shift first and calculate on the
/// shifted date (techspec section "Business Day Shift Convention"). The two
/// times coincide whenever the element is a business day.
pub fn calculation_time(
    bdc: BusinessDayConvention,
    unshifted: NaiveDateTime,
    shifted: NaiveDateTime,
) -> NaiveDateTime {
    if calculate_first(bdc) {
        unshifted
    } else {
        shifted
    }
}

/// Unrolls one cyclic series with the cycle stub indicator applied into
/// (unshifted schedule date, emission time) pairs (techspec section
/// "Schedule").
///
/// The unshifted dates come from the schedule generated under `NOS`, the
/// emission times from the schedule generated under `bdc`; the two schedules
/// pair positionally because the business day shift moves each rolled date
/// independently and never moves the schedule end. The unshifted dates are
/// the identity keys of the schedule elements: series that must not
/// duplicate a date (the `IP` series against the `IPCI` capitalization
/// dates) deduplicate on them, independent of the convention.
///
/// # Errors
/// As [`generate_schedule`].
pub fn stub_series_unshifted(
    anchor: NaiveDateTime,
    cycle: &Cycle,
    termination: NaiveDateTime,
    eomc: EndOfMonthConvention,
    bdc: BusinessDayConvention,
    cal: Calendar,
) -> Result<Vec<(NaiveDateTime, NaiveDateTime)>, EngineError> {
    let unshifted = generate_schedule(
        anchor,
        cycle,
        termination,
        eomc,
        BusinessDayConvention::Nos,
        cal,
    )?;
    let emit = generate_schedule(anchor, cycle, termination, eomc, bdc, cal)?;
    Ok(unshifted.into_iter().zip(emit).collect())
}

/// Unrolls one cyclic series into (calculation time, emission time) pairs
/// with the cycle stub indicator applied (techspec section "Schedule").
///
/// The shared schedule primitive generates the emission times: a long last
/// stub (dictionary `0`) removes the overshooting roll so the final period is
/// extended to `termination`, a short last stub (`1`) keeps it and appends
/// the termination. Under `CS*` conventions the calculation times are the
/// unshifted schedule (generated with `NOS`) paired with the shifted emission
/// times; every other convention calculates where it emits.
///
/// # Errors
/// As [`generate_schedule`].
pub fn stub_series(
    anchor: NaiveDateTime,
    cycle: &Cycle,
    termination: NaiveDateTime,
    eomc: EndOfMonthConvention,
    bdc: BusinessDayConvention,
    cal: Calendar,
) -> Result<Vec<(NaiveDateTime, NaiveDateTime)>, EngineError> {
    Ok(
        stub_series_unshifted(anchor, cycle, termination, eomc, bdc, cal)?
            .into_iter()
            .map(|(unshifted, shifted)| (calculation_time(bdc, unshifted, shifted), shifted))
            .collect(),
    )
}

/// Whether the interest calculation base amount tracks the notional.
///
/// `NT` (and, per the reference behaviour the testbed fixtures expose, the
/// otherwise static `NTIED`) re-fix the base amount to the notional at every
/// principal redemption; `NTL` keeps the fixed amount until an `IPCB`
/// schedule point re-fixes it (techspec LAM states table, `Ipcb`).
pub fn base_tracks_notional(terms: &ContractTerms) -> bool {
    !matches!(
        terms.interest_calculation_base,
        Some(InterestCalculationBase::Ntl)
    )
}

/// Whether the interest calculation base semantics is `NT` (the default).
///
/// `NT` re-fixes the base amount to the notional at `IED`, `IPCI` and (per
/// the reference behaviour the testbed fixtures expose) tracks it through
/// the `PR` series together with `NTIED`.
pub fn base_is_nt(terms: &ContractTerms) -> bool {
    matches!(
        terms.interest_calculation_base,
        None | Some(InterestCalculationBase::Nt)
    )
}

/// The scaling multipliers carried by the terms (`SCIP`/`SCNT`), defaulting
/// to the unscaled unit multiplier (techspec states tables, `Isc`/`Nsc`).
pub fn term_scaling_multipliers(terms: &ContractTerms) -> (Decimal, Decimal) {
    (
        terms.interest_scaling_multiplier.unwrap_or(Decimal::ONE),
        terms.notional_scaling_multiplier.unwrap_or(Decimal::ONE),
    )
}

/// The interest calculation base amount at `IED` (techspec states tables,
/// `Ipcb`): the signed notional for `NT` semantics (the default), otherwise
/// the signed terms amount.
///
/// # Errors
/// [`EngineError::Arithmetic`] on decimal overflow.
pub fn initial_base_amount(
    terms: &ContractTerms,
    notional: Decimal,
    sgn: Decimal,
) -> Result<Decimal, EngineError> {
    match terms.interest_calculation_base {
        None | Some(InterestCalculationBase::Nt) => (ck(sgn) * notional).get(),
        Some(_) => (ck(sgn) * terms.interest_calculation_base_amount.unwrap_or(notional)).get(),
    }
}

/// The `PR` payoff and state transition shared by NAM and ANN (techspec
/// NAM functions table, PR row: `pof/stf PR NAM`).
///
/// The net redemption is `Prnxt - Ipac(t+)` after the period accrual has
/// been added to `Ipac` by the caller, capped at the remaining notional
/// magnitude: ann13 redeems only the outstanding principal once the fixed
/// annuity exceeds it and pays zero redemptions afterwards, while every NAM
/// fixture is unaffected because their net redemptions never exceed the
/// notional (nam17's negative redemptions pass the cap unchanged). The
/// notional reduces by the unscaled net redemption (techspec NAM `STF_PR`)
/// and the payoff is `Nsc` times it (`POF_PR_NAM`, SI-016); the `NT`/`NTIED`
/// base semantics re-fixes the calculation base to the reduced notional. `Prnxt` is never
/// recalculated here (nam17 pays negative redemptions while the notional
/// grows).
///
/// # Errors
/// [`EngineError::Arithmetic`] on decimal overflow.
pub fn apply_principal_redemption(
    state: &mut ContractState,
    base_tracks_notional: bool,
) -> Result<Decimal, EngineError> {
    let net = (ck(state.next_principal_redemption_payment) - state.accrued_interest).get()?;
    let net = if net.abs() > state.notional_principal.abs() {
        state.notional_principal
    } else {
        net
    };
    state.notional_principal = (ck(state.notional_principal) - net).get()?;
    if base_tracks_notional {
        state.interest_calculation_base_amount = state.notional_principal;
    }
    (ck(net) * state.notional_scaling_multiplier).get()
}

/// The variable rate reset transition `STF_RR` (techspec PAM functions
/// table, shared by LAM, LAX, NAM, ANN, and by CLM and UMP as "Same as
/// PAM"): the observation `observed` becomes `observed x RRMLT + spread`,
/// the change from the `previous` rate is bounded by the period floor and
/// cap, and the new rate by the life floor and cap,
///
/// - `Δr = min(max(observed x RRMLT + spread - Ipnr⁻, RRPF), RRPC)`
/// - `Ipnr⁺ = min(max(Ipnr⁻ + Δr, RRLF), RRLC)`
///
/// An absent bound does not apply (`RRPF`/`RRLF` default to minus and
/// `RRPC`/`RRLC` to plus infinity). `RRPF` is signed as the formula uses
/// it: a period floor of `-0.01` limits a decrease to one point. `spread`
/// is `RRSP` except for LAX variable array segments (`ARRATE[i]`). Without
/// period bounds the target rate is returned as is, so the unbounded path
/// is the plain affine reset.
pub(crate) fn reset_rate(
    terms: &ContractTerms,
    previous: Decimal,
    observed: Decimal,
    spread: Decimal,
) -> Result<Decimal, EngineError> {
    let multiplier = terms.rate_multiplier.unwrap_or(Decimal::ONE);
    let target = (ck(observed) * multiplier + spread).get()?;
    let mut rate = if terms.period_floor.is_none() && terms.period_cap.is_none() {
        target
    } else {
        let mut delta = (ck(target) - previous).get()?;
        if let Some(floor) = terms.period_floor {
            delta = delta.max(floor);
        }
        if let Some(cap) = terms.period_cap {
            delta = delta.min(cap);
        }
        (ck(previous) + delta).get()?
    };
    if let Some(floor) = terms.life_floor {
        rate = rate.max(floor);
    }
    if let Some(cap) = terms.life_cap {
        rate = rate.min(cap);
    }
    Ok(rate)
}

/// The number of redemptions `ceil(NT / PRNXT)` that amortize the notional
/// when no maturity date is given (techspec LAM/ANN states tables, `Md`).
///
/// `None` when the notional is not redeemable that way: a zero `PRNXT`
/// never redeems it, and a negative, unrepresentable or `u64`-overflowing
/// quotient has no redemption count. (Before checked arithmetic, a zero
/// `PRNXT` was a division-by-zero panic.)
pub(crate) fn redemption_count(notional: Decimal, prnxt: Decimal) -> Option<u64> {
    if prnxt.is_zero() {
        return None;
    }
    (ck(notional) / prnxt).get().ok()?.ceil().to_u64()
}

/// How far an open schedule (one with no maturity or termination to end
/// it) rolls past the status date when the environment sets no analysis
/// horizon: ten years, the actus-core default for open-ended contracts.
pub(crate) const OPEN_SCHEDULE_CAP_MONTHS: u32 = 120;

/// The inclusive end of an open schedule: the environment's analysis
/// horizon ([`crate::risk::RiskFactorProvider::analysis_horizon`], a testbed case's
/// `to`), else the status date plus [`OPEN_SCHEDULE_CAP_MONTHS`].
pub(crate) fn open_schedule_end(
    risk: &dyn crate::risk::RiskFactorProvider,
    t0: NaiveDateTime,
) -> NaiveDateTime {
    risk.analysis_horizon().unwrap_or_else(|| {
        t0.checked_add_months(chrono::Months::new(OPEN_SCHEDULE_CAP_MONTHS))
            .unwrap_or(NaiveDateTime::MAX)
    })
}

/// The anchor followed by every cycle roll strictly before `end`, without
/// stub correction and without business day shifting (the CLM, UMP and STK
/// series idiom). An anchor after `end` yields no element (SI-038).
///
/// # Errors
/// [`EngineError::InvalidSchedule`] past [`MAX_SCHEDULE_ROLLS`] elements,
/// like [`generate_schedule`], instead of silently cutting the series short.
pub(crate) fn rolls_before(
    anchor: NaiveDateTime,
    cycle: &Cycle,
    eomc: EndOfMonthConvention,
    end: NaiveDateTime,
) -> Result<Vec<NaiveDateTime>, EngineError> {
    if anchor > end {
        return Ok(Vec::new());
    }
    let mut rolls = vec![anchor];
    let mut index: u64 = 0;
    loop {
        // Bounded by the MAX_SCHEDULE_ROLLS check below, so never saturates.
        index = index.saturating_add(1);
        let next = cycle_step(anchor, index, cycle, eomc)?;
        if next >= end {
            return Ok(rolls);
        }
        rolls.push(next);
        if index > MAX_SCHEDULE_ROLLS {
            return Err(EngineError::InvalidSchedule(format!(
                "cycle {cycle} from {anchor} to {end} needs more than \
                 {MAX_SCHEDULE_ROLLS} schedule elements"
            )));
        }
    }
}

/// Adds an ISO 8601 period term (`PnD`, `PnW`, `PnM`, `PnY`) to `time`: the
/// CLM notice period `XDN` and the grace and delinquency periods `GRP` and
/// `DQP` (SI-015). `attribute` names the term in errors.
///
/// Day and week periods shift by whole days (the CLM testbed uses `P0D` and
/// `P31D`); month and year periods roll one cycle step with the End Of Month
/// Shift Convention of the terms.
pub(crate) fn add_period(
    time: NaiveDateTime,
    raw: &str,
    terms: &ContractTerms,
    attribute: &str,
) -> Result<NaiveDateTime, EngineError> {
    let invalid = || EngineError::InvalidTransition(format!("invalid {attribute}: {raw}"));
    let overflow = || EngineError::InvalidTransition(format!("{attribute} overflow"));
    let upper = raw.trim().to_ascii_uppercase();
    let body = upper.strip_prefix('P').ok_or_else(invalid)?;
    let digits: String = body.chars().take_while(|c| c.is_ascii_digit()).collect();
    let period = &body[digits.len()..];
    let n: i64 = digits.parse().map_err(|_| invalid())?;
    match period {
        "D" => time
            .checked_add_signed(Duration::days(n))
            .ok_or_else(overflow),
        "W" => time
            .checked_add_signed(Duration::weeks(n))
            .ok_or_else(overflow),
        "M" | "Y" => {
            let cycle_period = if period == "M" {
                CyclePeriod::Month
            } else {
                CyclePeriod::Year
            };
            let steps = u32::try_from(n.max(1)).map_err(|_| overflow())?;
            let cycle = Cycle::new(steps, cycle_period, CycleStub::Short, 0)
                .map_err(|e| EngineError::InvalidTransition(e.to_string()))?;
            let eomc = terms
                .end_of_month_convention
                .unwrap_or(EndOfMonthConvention::Sd);
            Ok(cycle_step(time, 1, &cycle, eomc)?)
        }
        _ => Err(EngineError::InvalidTransition(format!(
            "invalid {attribute} period: {raw}"
        ))),
    }
}
