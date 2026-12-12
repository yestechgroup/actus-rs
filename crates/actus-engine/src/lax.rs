//! LAX: Exotic Linear Amortizer (paper §7.3 "LAX: Exotic Linear Amortizer"
//! and the array schedule machinery of paper §3.2 "Array Schedule").
//!
//! A LAX contract is a LAM whose principal redemption, interest payment and
//! rate reset schedules may be array schedules: vector-valued anchors and
//! cycles define consecutive segments, each unrolled with the regular cycle
//! machinery (`S̃(s̃, c̃, T) = (S(s_0, c_0, s_1 - c_0), ..., S(s_m, c_m, T))`).
//! Each principal segment carries its own payment `ARPRNXT[i]` and direction
//! `ARINCDEC[i]`:
//!
//! - `DEC` segments redeem linearly like LAM (`PR`, capped at the remaining
//!   notional);
//! - `INC` segments increase the principal: each element pays
//!   `-sgn x Nsc x Prnxt` and grows the notional, reported as `PI`.
//!
//! Each rate segment applies `ARRATE[i]` by `ARFIXVAR[i]`: an `F` segment
//! emits `RRF` setting the rate, a `V` segment emits `RR` adding it as a
//! spread to the observation. Without a maturity date the maturity is the
//! first principal element at which the notional reaches zero. Everything
//! else (`IED`, `MD`, `IPCB`, `SC`, `PRD`/`TD`, the same-timestamp order,
//! progressed contracts) mirrors [`crate::lam`]. The same machinery runs
//! ANX and NAX with a level-payment redemption row (`Redemption`, SI-053).
//!
//! Spec readings (docs/spec-interpretations.md): `INC` segments, array
//! defaults, the interest and rate schedules and maturity inference SI-005,
//! SI-006 (superseding SI-002); prepayments SI-012 to SI-014; fees SI-021;
//! default anchors SI-037; cycle arrays of another length SI-046; the array
//! schedule end SI-047; the LAM readings it inherits are listed in
//! [`crate::lam`].

use std::cell::{Cell, RefCell};

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::enums::{ArrayFixVar, ArrayIncDec};
use actus_model::{
    BusinessDayConvention, Calendar, ContractTerms, ContractType, Cycle, DayCountConvention,
    EndOfMonthConvention, EventType,
};

use crate::common::{
    apply_principal_redemption, base_is_nt, base_tracks_notional, calculation_time,
    initial_base_amount, redemption_count, reset_rate, role_sign, stub_series,
    term_scaling_multipliers,
};
use crate::daycount::{day_count_fraction, normalize_timestamp};
use crate::engine::ContractEngine;
use crate::event::ContractEvent;
use crate::fixed_income::{
    self, interest_calculation_base_schedule, interest_schedule, rate_reset_schedule,
    scaling_index_schedule, Conventions, Observation, ObservedKind, RateReset, ScheduledEvent,
    Timing,
};
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::schedule::{array_series, cycle_step};
use crate::state::{ContractState, ContractStatus};
use crate::EngineError;

/// Implementation of the LAX contract type.
#[derive(Debug, Clone, Copy, Default)]
pub struct LaxEngine;

/// The principal redemption row of an array-schedule amortizer: LAX
/// redeems linearly, ANX and NAX (preview readings, SI-053) redeem the
/// residual `PRNXT - IPAC` of a level payment, the NAM row
/// ([`crate::common::apply_principal_redemption`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Redemption {
    /// LAX: `PR` redeems `ARPRNXT[i]` (else `PRNXT`), capped at `NT`.
    Linear,
    /// ANX: the level payment is `ARPRNXT[i]`, else `PRNXT`, else the
    /// annuity re-dimensioned at the first `PR` of each segment and after
    /// every rate reset.
    Annuity,
    /// NAX: the level payment is `ARPRNXT[i]`, else `PRNXT`, never
    /// recalculated, so interest above it grows the notional.
    Negative,
}

/// Evaluates an array-schedule amortizer (LAX, ANX, NAX) with the given
/// principal redemption row.
pub(crate) fn evaluate_array(
    terms: &ContractTerms,
    risk: &dyn RiskFactorProvider,
    redemption: Redemption,
) -> Result<Vec<ContractEvent>, EngineError> {
    let resolved = fixed_income::with_default_anchors(terms)?;
    let terms = resolved.as_ref();
    let ctx = Context::new(terms, redemption)?;
    let schedule = ctx.schedule(terms)?;
    ctx.redemption_times.replace(
        schedule
            .iter()
            .filter(|slot| slot.kind == Kind::PrincipalRedemption)
            .map(|slot| slot.calc)
            .chain(std::iter::once(ctx.maturity))
            .collect(),
    );
    fixed_income::evaluate_schedule(
        ctx.ied,
        ctx.t0,
        schedule,
        risk,
        terms,
        fixed_income::Fees::new(&ctx.conventions(), ctx.ied, ctx.sgn, terms)?,
        || progressed_initial(&ctx, terms),
        || initial_state(&ctx, terms),
        |state, slot| ctx.apply(state, slot, terms, risk),
    )
}

/// Schedule entry of the LAX skeleton: one event slot with its calculation
/// time (accrual anchor input), its emission time (event time) and the
/// schedule segment it belongs to (`0` for slots outside an array schedule).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slot {
    kind: Kind,
    calc: NaiveDateTime,
    emit: NaiveDateTime,
    segment: usize,
}

impl ScheduledEvent for Slot {
    fn event_type(&self) -> EventType {
        self.kind.event_type()
    }

    fn sequence(&self) -> u8 {
        self.kind.priority()
    }

    fn emit(&self) -> NaiveDateTime {
        self.emit
    }

    fn calc(&self) -> NaiveDateTime {
        self.calc
    }

    fn observed(observation: Observation, time: NaiveDateTime) -> Slot {
        let kind = Kind::from_observation(observation);
        Slot {
            kind,
            calc: time,
            emit: time,
            segment: 0,
        }
    }
}

impl Slot {
    fn at(kind: Kind, calc: NaiveDateTime, emit: NaiveDateTime) -> Slot {
        Slot {
            kind,
            calc,
            emit,
            segment: 0,
        }
    }

    /// A slot of `kind` at the calculation and emission times of `timing`.
    fn timed(kind: Kind, timing: Timing) -> Slot {
        Slot::at(kind, timing.calc, timing.emit)
    }

    fn in_segment(kind: Kind, calc: NaiveDateTime, emit: NaiveDateTime, segment: usize) -> Slot {
        Slot {
            kind,
            calc,
            emit,
            segment,
        }
    }
}

/// LAX event kinds, mapped onto the dictionary event types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    InitialExchange,
    FeePayment,
    PrincipalRedemption,
    PrincipalIncrease,
    InterestPayment,
    InterestCapitalization,
    InterestCalculationBaseFixing,
    RateReset,
    ArrayRateReset,
    ArrayRateResetFixed,
    RateResetFixed,
    ScalingIndexFixing,
    Purchase,
    Termination,
    Monitoring,
    PrincipalPrepayment(Decimal),
    PenaltyPayment,
    CreditEvent,
    Maturity,
}

impl ObservedKind for Kind {
    const MONITORING: Kind = Kind::Monitoring;
    const PENALTY_PAYMENT: Kind = Kind::PenaltyPayment;
    const CREDIT_EVENT: Kind = Kind::CreditEvent;

    fn principal_prepayment(amount: Decimal) -> Kind {
        Kind::PrincipalPrepayment(amount)
    }
}

impl Kind {
    /// The dictionary event type of the slot.
    fn event_type(self) -> EventType {
        match self {
            Kind::InitialExchange => EventType::InitialExchange,
            Kind::FeePayment => EventType::FeePayment,
            Kind::PrincipalRedemption => EventType::PrincipalRedemption,
            Kind::PrincipalIncrease => EventType::PrincipalIncrease,
            Kind::InterestPayment => EventType::InterestPayment,
            Kind::InterestCapitalization => EventType::InterestCapitalization,
            Kind::InterestCalculationBaseFixing => EventType::InterestCalculationBaseFixing,
            Kind::RateReset | Kind::ArrayRateReset => EventType::RateResetVariable,
            Kind::ArrayRateResetFixed => EventType::RateResetFixed,
            Kind::RateResetFixed => EventType::RateResetFixed,
            Kind::ScalingIndexFixing => EventType::ScalingIndexFixing,
            Kind::Purchase => EventType::Purchase,
            Kind::Termination => EventType::Termination,
            Kind::Monitoring => EventType::Monitoring,
            Kind::PrincipalPrepayment(_) => EventType::PrincipalPrepayment,
            Kind::PenaltyPayment => EventType::PenalytPayment,
            Kind::CreditEvent => EventType::CreditEvent,
            Kind::Maturity => EventType::Maturity,
        }
    }

    /// The dictionary event sequence number driving same-timestamp order.
    fn priority(self) -> u8 {
        self.event_type().priority()
    }
}

/// Maps a shared rate reset element onto this engine's event kind.
fn rate_reset_kind(reset: RateReset) -> Kind {
    match reset {
        RateReset::Fixed => Kind::RateResetFixed,
        RateReset::Variable => Kind::RateReset,
    }
}

impl ContractEngine for LaxEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Lax
    }

    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        evaluate_array(terms, risk, Redemption::Linear)
    }
}

/// Resolved attributes and conventions of one LAX evaluation.
struct Context {
    t0: NaiveDateTime,
    ied: NaiveDateTime,
    maturity: NaiveDateTime,
    dcc: DayCountConvention,
    eomc: EndOfMonthConvention,
    bdc: BusinessDayConvention,
    cal: Calendar,
    sgn: Decimal,
    next_principal_redemption: Decimal,
    base_tracks_notional: bool,
    principal_array: Option<(Vec<NaiveDateTime>, Vec<Cycle>)>,
    interest_array: Option<(Vec<NaiveDateTime>, Vec<Cycle>)>,
    rate_array: Option<(Vec<NaiveDateTime>, Vec<Cycle>)>,
    payments: Option<Vec<Decimal>>,
    increase_decrease: Option<Vec<ArrayIncDec>>,
    /// The product of the prepayment ratios so far under
    /// `prepaymentEffect = A` (SI-014); scales the `ARPRNXT` redemptions.
    prepaid: Cell<Decimal>,
    /// The principal redemption row (LAX, ANX or NAX).
    redemption: Redemption,
    /// Whether `PRNXT` is a term (no ANX re-dimensioning when set).
    fixed_payment: bool,
    /// The `PR` calculation times and the maturity: the remaining annuity
    /// payments of an ANX fixing.
    redemption_times: RefCell<Vec<NaiveDateTime>>,
    /// The segment of the last ANX fixing, `None` before the first and
    /// after a rate reset (a new fixing is due).
    fixed_segment: Cell<Option<usize>>,
}

impl Context {
    /// The schedule conventions shared with [`crate::fixed_income`].
    fn conventions(&self) -> Conventions {
        Conventions {
            t0: self.t0,
            maturity: self.maturity,
            dcc: self.dcc,
            eomc: self.eomc,
            bdc: self.bdc,
            cal: self.cal,
        }
    }

    /// Resolves the attributes every LAX evaluation depends on, including
    /// the maturity inference and the default redemption amount (both the
    /// LAM conventions; the scalar `PRANX`/`PRCL` pair is required only when
    /// the array attributes are absent).
    fn new(terms: &ContractTerms, redemption: Redemption) -> Result<Context, EngineError> {
        let ied = terms
            .initial_exchange_date
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute("initialExchangeDate"))?;
        let notional = terms
            .notional_principal
            .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?;
        let dcc = terms
            .day_count_convention
            .ok_or(EngineError::MissingAttribute("dayCountConvention"))?;
        let eomc = terms
            .end_of_month_convention
            .unwrap_or(EndOfMonthConvention::Sd);
        let bdc = terms
            .business_day_convention
            .unwrap_or(BusinessDayConvention::Nos);
        let cal = terms.calendar.unwrap_or(Calendar::Nc);
        let principal_array = array_attributes(
            terms
                .array_cycle_anchor_date_of_principal_redemption
                .as_deref(),
            terms.array_cycle_of_principal_redemption.as_deref(),
        );
        let scalar_anchor = terms
            .cycle_anchor_date_of_principal_redemption
            .map(normalize_timestamp);
        let scalar_cycle = terms.cycle_of_principal_redemption;
        if principal_array.is_none() {
            scalar_anchor.ok_or(EngineError::MissingAttribute(
                "cycleAnchorDateOfPrincipalRedemption",
            ))?;
            scalar_cycle
                .as_ref()
                .ok_or(EngineError::MissingAttribute("cycleOfPrincipalRedemption"))?;
        }
        if redemption != Redemption::Linear && terms.maturity_date.is_none() {
            // The preview readings do not infer a maturity under level
            // payments (SI-053).
            return Err(EngineError::MissingAttribute("maturityDate"));
        }
        let has_payments = terms
            .array_next_principal_redemption_payment
            .as_ref()
            .is_some_and(|payments| !payments.is_empty());
        if redemption == Redemption::Negative
            && !has_payments
            && terms.next_principal_redemption_payment.is_none()
        {
            return Err(EngineError::MissingAttribute(
                "nextPrincipalRedemptionPayment",
            ));
        }
        let maturity = match (
            terms.maturity_date.map(normalize_timestamp),
            &principal_array,
        ) {
            (Some(maturity), _) => maturity,
            (None, Some((anchors, cycles))) => {
                infer_array_maturity(terms, notional, anchors, cycles, eomc, cal)?
            }
            (None, None) => {
                let prnxt = terms.next_principal_redemption_payment.ok_or(
                    EngineError::MissingAttribute("nextPrincipalRedemptionPayment"),
                )?;
                let anchor = scalar_anchor.ok_or(EngineError::MissingAttribute(
                    "cycleAnchorDateOfPrincipalRedemption",
                ))?;
                let cycle = scalar_cycle
                    .as_ref()
                    .ok_or(EngineError::MissingAttribute("cycleOfPrincipalRedemption"))?;
                let redemptions = redemption_count(notional, prnxt)
                    .ok_or(EngineError::InvalidTransition(
                    "notional principal is not redeemable by the next principal redemption payment"
                        .to_string(),
                ))?;
                let steps = redemptions.saturating_sub(1);
                normalize_timestamp(cycle_step(anchor, steps, cycle, eomc)?)
            }
        };
        let next_principal_redemption = match terms.next_principal_redemption_payment {
            Some(prnxt) => prnxt,
            None => {
                // The LAM default: the notional divided by the number of
                // redemption schedule elements including the maturity
                // element (lam27 to lam31). The array schedule replaces the
                // scalar series in the element count when present.
                let elements = match (&principal_array, &scalar_anchor, &scalar_cycle) {
                    (Some((anchors, cycles)), _, _) => array_series(
                        anchors,
                        cycles,
                        maturity,
                        eomc,
                        BusinessDayConvention::Nos,
                        cal,
                    )?
                    .len(),
                    (_, Some(anchor), Some(cycle)) => {
                        stub_series(*anchor, cycle, maturity, eomc, bdc, cal)?.len()
                    }
                    _ => {
                        return Err(EngineError::MissingAttribute(
                            "nextPrincipalRedemptionPayment",
                        ))
                    }
                };
                if elements == 0 {
                    return Err(EngineError::InvalidTransition(
                        "principal redemption schedule is empty".to_string(),
                    ));
                }
                (ck(notional) / Decimal::from(elements as u64)).get()?
            }
        };
        let interest_array = array_attributes(
            terms.array_cycle_anchor_date_of_interest_payment.as_deref(),
            terms.array_cycle_of_interest_payment.as_deref(),
        );
        let rate_array = array_attributes(
            terms.array_cycle_anchor_date_of_rate_reset.as_deref(),
            terms.array_cycle_of_rate_reset.as_deref(),
        );
        Ok(Context {
            t0: ContractState::initial(terms).status_date,
            ied,
            maturity,
            dcc,
            eomc,
            bdc,
            cal,
            sgn: role_sign(terms),
            next_principal_redemption,
            base_tracks_notional: base_tracks_notional(terms),
            principal_array,
            interest_array,
            rate_array,
            payments: terms.array_next_principal_redemption_payment.clone(),
            increase_decrease: terms.array_increase_decrease.clone(),
            prepaid: Cell::new(Decimal::ONE),
            redemption,
            fixed_payment: terms.next_principal_redemption_payment.is_some(),
            redemption_times: RefCell::new(Vec::new()),
            fixed_segment: Cell::new(None),
        })
    }

    /// Builds the LAX event skeleton in deterministic (calculation time,
    /// dictionary sequence) order.
    fn schedule(&self, terms: &ContractTerms) -> Result<Vec<Slot>, EngineError> {
        let mut slots = vec![
            Slot::at(Kind::InitialExchange, self.ied, self.ied),
            Slot::at(Kind::Maturity, self.maturity, self.maturity),
        ];
        if let Some(prd) = terms.purchase_date {
            slots.push(Slot::at(Kind::Purchase, prd, prd));
        }
        if let Some(td) = terms.termination_date {
            slots.push(Slot::at(Kind::Termination, td, td));
        }
        let principal_pairs = self.principal_redemption_slots(terms, &mut slots)?;
        if terms.nominal_interest_rate.is_some() {
            self.interest_slots(terms, &principal_pairs, &mut slots)?;
            self.rate_reset_slots(terms, &mut slots)?;
        }
        self.scaling_index_slots(terms, &mut slots)?;
        // The `FP` series (techspec PAM schedule row FP, SI-021).
        for timing in fixed_income::fee_schedule(&self.conventions(), self.ied, terms)? {
            slots.push(Slot::timed(Kind::FeePayment, timing));
        }
        self.interest_calculation_base_slots(terms, &mut slots)?;
        slots.sort_by_key(|slot| (slot.calc, slot.kind.priority()));
        Ok(slots)
    }

    /// The (unshifted schedule date, emission time) pairs of one array
    /// schedule ending at the maturity: the array schedule is generated
    /// under `NOS` for the unshifted dates and under `bdc` for the emission
    /// times, paired positionally (the shift never changes the element
    /// count) — the same construction as `stub_series_unshifted`.
    fn array_pairs(
        &self,
        anchors: &[NaiveDateTime],
        cycles: &[Cycle],
    ) -> Result<Vec<(NaiveDateTime, NaiveDateTime)>, EngineError> {
        let unshifted = array_series(
            anchors,
            cycles,
            self.maturity,
            self.eomc,
            BusinessDayConvention::Nos,
            self.cal,
        )?;
        let shifted = array_series(
            anchors,
            cycles,
            self.maturity,
            self.eomc,
            self.bdc,
            self.cal,
        )?;
        Ok(unshifted
            .into_iter()
            .zip(shifted)
            .map(|((unshifted, _), (_, emitted))| (unshifted, emitted))
            .collect())
    }

    /// The schedule segment a date belongs to: the last anchor at or before
    /// the date (`0` before the first anchor).
    fn segment_of(anchors: &[NaiveDateTime], t: NaiveDateTime) -> usize {
        anchors
            .iter()
            .enumerate()
            .filter(|(_, anchor)| **anchor <= t)
            .map(|(index, _)| index)
            .max()
            .unwrap_or(0)
    }

    /// The `PR` principal redemption series.
    ///
    /// With the array attributes `ARPRANX`/`ARPRCL` present the series is
    /// the array schedule (paper §3.2) to maturity; the maturity element
    /// belongs to `MD` and is not emitted, mirroring the LAM rule. The
    /// returned (schedule date, emission time) pairs are shared with the
    /// interest series for the fallback alignment (paper §7.4). Without the
    /// array attributes the series is the LAM scalar series
    /// `S(PRANX, PRCL, MD)` without the maturity element.
    fn principal_redemption_slots(
        &self,
        terms: &ContractTerms,
        slots: &mut Vec<Slot>,
    ) -> Result<Vec<(NaiveDateTime, NaiveDateTime)>, EngineError> {
        if let Some((anchors, cycles)) = &self.principal_array {
            let pairs = self.array_pairs(anchors, cycles)?;
            for (unshifted, emit) in &pairs {
                let calc = calculation_time(self.bdc, *unshifted, *emit);
                if calc >= self.maturity {
                    continue;
                }
                let segment = Self::segment_of(anchors, *unshifted);
                let kind = if self.segment_increases(segment) {
                    Kind::PrincipalIncrease
                } else {
                    Kind::PrincipalRedemption
                };
                slots.push(Slot::in_segment(kind, calc, *emit, segment));
            }
            return Ok(pairs);
        }
        let anchor = match terms.cycle_anchor_date_of_principal_redemption {
            Some(anchor) => normalize_timestamp(anchor),
            None => return Ok(Vec::new()),
        };
        let cycle = match terms.cycle_of_principal_redemption.as_ref() {
            Some(cycle) => cycle,
            None => return Ok(Vec::new()),
        };
        let pairs = stub_series(anchor, cycle, self.maturity, self.eomc, self.bdc, self.cal)?;
        for (calc, emit) in &pairs {
            if *calc == self.maturity {
                continue;
            }
            slots.push(Slot::at(Kind::PrincipalRedemption, *calc, *emit));
        }
        Ok(pairs)
    }

    /// The `IPCI` and `IP` series.
    ///
    /// With the array attributes `ARIPANX`/`ARIPCL` present the `IP` series
    /// is the array interest schedule to maturity (the maturity element is
    /// kept: like in LAM, the final accrual is paid at or before `MD`).
    /// Otherwise with scalar `IPANX`/`IPCL` the LAM machinery applies: the
    /// `IPCI` series runs to the capitalization end date `IPCED` and the
    /// `IP` series runs to maturity with the capitalization dates removed,
    /// deduplicated on the unshifted schedule dates. Without any interest
    /// attributes the interest accrual is paid on the principal redemption
    /// schedule dates plus maturity (the paper §7.4 alignment), so the
    /// period accrual never folds silently into the `MD` payoff.
    fn interest_slots(
        &self,
        terms: &ContractTerms,
        principal_pairs: &[(NaiveDateTime, NaiveDateTime)],
        slots: &mut Vec<Slot>,
    ) -> Result<(), EngineError> {
        if let Some((anchors, cycles)) = &self.interest_array {
            for (unshifted, emit) in self.array_pairs(anchors, cycles)? {
                let calc = calculation_time(self.bdc, unshifted, emit);
                if calc > self.maturity {
                    continue;
                }
                slots.push(Slot::at(Kind::InterestPayment, calc, emit));
            }
            return Ok(());
        }
        let anchor = terms
            .cycle_anchor_date_of_interest_payment
            .map(normalize_timestamp);
        let cycle = terms.cycle_of_interest_payment;
        if anchor.is_none() || cycle.is_none() {
            for (unshifted, emit) in principal_pairs {
                let calc = calculation_time(self.bdc, *unshifted, *emit);
                if calc > self.maturity {
                    continue;
                }
                slots.push(Slot::at(Kind::InterestPayment, calc, *emit));
            }
            // The maturity element pays the final accrual before `MD`; when
            // the redemption pairs already end at maturity this is the same
            // schedule point, so no extra slot is added.
            let maturity_in_pairs = principal_pairs
                .iter()
                .any(|(unshifted, _)| *unshifted == self.maturity);
            if !maturity_in_pairs && self.maturity > self.ied {
                slots.push(Slot::at(
                    Kind::InterestPayment,
                    self.maturity,
                    self.maturity,
                ));
            }
            return Ok(());
        }
        let schedule = interest_schedule(&self.conventions(), terms)?;
        for timing in schedule.capitalization {
            slots.push(Slot::timed(Kind::InterestCapitalization, timing));
        }
        for timing in schedule.payment {
            slots.push(Slot::timed(Kind::InterestPayment, timing));
        }
        Ok(())
    }

    /// The `RR` rate reset series.
    ///
    /// With the array attributes `ARRRANX`/`ARRRCL` present the series is
    /// the array rate schedule to maturity without the maturity element;
    /// each slot resolves `ARRATE[segment]` per `ARFIXVAR` at application
    /// time. Otherwise the LAM machinery applies: the scalar series unrolls
    /// from `RRANX`, and with `RRNXT` set the first schedule point after the
    /// status date becomes a fixed reset `RRF` (lam14).
    fn rate_reset_slots(
        &self,
        terms: &ContractTerms,
        slots: &mut Vec<Slot>,
    ) -> Result<(), EngineError> {
        if let Some((anchors, cycles)) = &self.rate_array {
            let mut pairs = self.array_pairs(anchors, cycles)?;
            if pairs.last().map(|(_, emit)| *emit) == Some(self.maturity) {
                pairs.pop();
            }
            for (unshifted, emit) in pairs {
                let calc = calculation_time(self.bdc, unshifted, emit);
                if calc > self.maturity {
                    continue;
                }
                let segment = Self::segment_of(anchors, unshifted);
                let kind = match self.segment_fixed_variable(terms, segment) {
                    Some(ArrayFixVar::Variable) => Kind::ArrayRateReset,
                    // `F` and the attribute default: a fixed reset `RRF`
                    // (techspec LAX schedule, `RRF` row; lax17).
                    _ => Kind::ArrayRateResetFixed,
                };
                slots.push(Slot::in_segment(kind, calc, emit, segment));
            }
            return Ok(());
        }
        for (reset, timing) in rate_reset_schedule(&self.conventions(), terms)? {
            slots.push(Slot::timed(rate_reset_kind(reset), timing));
        }
        Ok(())
    }

    /// The `SC` scaling index series (as in LAM): `S(SCANX, SCCL, MD)`
    /// without the maturity element.
    fn scaling_index_slots(
        &self,
        terms: &ContractTerms,
        slots: &mut Vec<Slot>,
    ) -> Result<(), EngineError> {
        for timing in scaling_index_schedule(&self.conventions(), terms)? {
            slots.push(Slot::timed(Kind::ScalingIndexFixing, timing));
        }
        Ok(())
    }

    /// The `IPCB` interest calculation base fixing series (as in LAM):
    /// defined only for `IPCB = NTL`, unrolled from `IPCBANX` to maturity
    /// without the maturity element.
    fn interest_calculation_base_slots(
        &self,
        terms: &ContractTerms,
        slots: &mut Vec<Slot>,
    ) -> Result<(), EngineError> {
        for timing in interest_calculation_base_schedule(&self.conventions(), terms)? {
            slots.push(Slot::timed(Kind::InterestCalculationBaseFixing, timing));
        }
        Ok(())
    }

    /// The scheduled principal redemption payment of one segment
    /// (`ARPRNXT[segment]`, falling back to the carried `PRNXT` state and,
    /// through its initialisation, to the notional-over-elements default).
    fn scheduled_redemption(&self, segment: usize, state: &ContractState) -> Decimal {
        match &self.payments {
            Some(payments) if !payments.is_empty() => {
                // Non-empty by the match guard.
                let index = segment.min(payments.len().saturating_sub(1));
                payments[index]
            }
            _ => state.next_principal_redemption_payment,
        }
    }

    /// The redemption a `DEC` segment pays: the scheduled amount, scaled by
    /// the prepayment ratios under `prepaymentEffect = A` (SI-014). The
    /// carried `PRNXT` fallback is scaled in the state at the prepayment.
    fn prepaid_redemption(
        &self,
        segment: usize,
        state: &ContractState,
    ) -> Result<Decimal, EngineError> {
        let scheduled = self.scheduled_redemption(segment, state);
        match &self.payments {
            Some(payments) if !payments.is_empty() => (ck(scheduled) * self.prepaid.get()).get(),
            _ => Ok(scheduled),
        }
    }

    /// Whether a segment increases the notional (`ARINCDEC[segment] = INC`);
    /// segments default to `DEC` when the attribute is absent.
    fn segment_increases(&self, segment: usize) -> bool {
        match &self.increase_decrease {
            Some(segments) if !segments.is_empty() => {
                // Non-empty by the match guard.
                let index = segment.min(segments.len().saturating_sub(1));
                segments[index] == ArrayIncDec::Inc
            }
            _ => false,
        }
    }

    /// The `ARFIXVAR` value of one segment, clamped to the last element
    /// (`None` when the attribute is absent or empty).
    fn segment_fixed_variable(&self, terms: &ContractTerms, segment: usize) -> Option<ArrayFixVar> {
        let values = terms.array_fixed_variable.as_ref()?;
        values
            .get(segment.min(values.len().saturating_sub(1)))
            .copied()
    }

    /// The `ARRATE` value of one segment, clamped to the last element.
    fn array_rate(&self, terms: &ContractTerms, segment: usize) -> Option<Decimal> {
        let rates = terms.array_rate.as_ref()?;
        if rates.is_empty() {
            return None;
        }
        Some(rates[segment.min(rates.len().saturating_sub(1))])
    }

    /// The unsigned level payment of an ANX/NAX `PR` (SI-053): the
    /// segment's `ARPRNXT` (scaled by the prepayment ratios), else the
    /// carried `PRNXT`. Without either, ANX re-dimensions the annuity over
    /// the remaining `PR` times and the maturity
    /// ([`crate::ann::level_payment`]) at the first `PR` of each segment
    /// and after every rate reset.
    fn level_payment(&self, slot: &Slot, state: &ContractState) -> Result<Decimal, EngineError> {
        let has_payments = self.payments.as_ref().is_some_and(|p| !p.is_empty());
        if has_payments || self.fixed_payment || self.redemption == Redemption::Negative {
            return Ok(self.prepaid_redemption(slot.segment, state)?.abs());
        }
        if self.fixed_segment.get() == Some(slot.segment) {
            return Ok(state.next_principal_redemption_payment.abs());
        }
        let times: Vec<NaiveDateTime> = self
            .redemption_times
            .borrow()
            .iter()
            .copied()
            .filter(|time| *time >= slot.calc)
            .collect();
        let scale = (ck(state.notional_principal) + state.accrued_interest)
            .get()?
            .abs();
        let payment =
            crate::ann::level_payment(scale, state.nominal_interest_rate, &times, self.dcc)?;
        self.fixed_segment.set(Some(slot.segment));
        Ok(payment)
    }

    /// Applies the state transition and payoff function of one slot
    /// (techspec LAM functions table, with the LAX segment semantics of
    /// paper §7.3 for `PR` and `RR`) and returns the payoff. Every
    /// transition first accrues `Y x IPNR x IPCB` into `IPAC`.
    fn apply(
        &self,
        state: &mut ContractState,
        slot: Slot,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Decimal, EngineError> {
        let yf = day_count_fraction(state.status_date, slot.calc, self.dcc)?;
        let accrual =
            (ck(yf) * state.nominal_interest_rate * state.interest_calculation_base_amount)
                .get()?;
        let payoff = match slot.kind {
            Kind::InitialExchange => {
                let notional = terms
                    .notional_principal
                    .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?;
                let premium = terms.premium_discount_at_ied.unwrap_or(Decimal::ZERO);
                state.notional_principal = (ck(self.sgn) * notional).get()?;
                state.nominal_interest_rate = terms.nominal_interest_rate.unwrap_or(Decimal::ZERO);
                state.accrued_interest =
                    fixed_income::initial_accrued(terms, state, slot.calc, self.dcc, self.sgn)?;
                state.next_principal_redemption_payment = self.scheduled_redemption(0, state);
                let (interest_scaling, notional_scaling) = term_scaling_multipliers(terms);
                state.interest_scaling_multiplier = interest_scaling;
                state.notional_scaling_multiplier = notional_scaling;
                state.interest_calculation_base_amount =
                    initial_base_amount(terms, notional, self.sgn)?;
                (ck(self.sgn) * -(ck(notional) + premium)).get()?
            }
            Kind::PrincipalRedemption if self.redemption != Redemption::Linear => {
                // ANX/NAX: the NAM row on the segment's level payment.
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                let payment = self.level_payment(&slot, state)?;
                state.next_principal_redemption_payment = (ck(self.sgn) * payment).get()?;
                apply_principal_redemption(state, self.base_tracks_notional)?
            }
            Kind::PrincipalRedemption => {
                // `DEC` segments (and scalar schedules): ordinary linear
                // redemption, capped at the remaining notional (lam25).
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                let scheduled = self.prepaid_redemption(slot.segment, state)?;
                let redemption = scheduled.min(state.notional_principal.abs());
                state.notional_principal =
                    (ck(state.notional_principal) - ck(self.sgn) * redemption).get()?;
                if self.base_tracks_notional {
                    state.interest_calculation_base_amount = state.notional_principal;
                }
                state.next_principal_redemption_payment =
                    scheduled.min(state.notional_principal.abs());
                (ck(self.sgn) * state.notional_scaling_multiplier * redemption).get()?
            }
            Kind::PrincipalIncrease => {
                // `INC` segments (techspec LAX functions table, `PI` row):
                // `pof = sgn x (-1) x Nsc x Prnxt`, `Nt+ = Nt- + sgn x
                // Prnxt`, the accrual and the `IPCB = NT` base follow the
                // grown notional. Reported as `PI` (SI-006).
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                let drawn = self.scheduled_redemption(slot.segment, state);
                state.notional_principal =
                    (ck(state.notional_principal) + ck(self.sgn) * drawn).get()?;
                if self.base_tracks_notional {
                    state.interest_calculation_base_amount = state.notional_principal;
                }
                state.next_principal_redemption_payment = drawn;
                (-ck(self.sgn) * state.notional_scaling_multiplier * drawn).get()?
            }
            Kind::InterestPayment => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                let payoff =
                    (ck(state.interest_scaling_multiplier) * state.accrued_interest).get()?;
                state.accrued_interest = Decimal::ZERO;
                state.last_interest_payment_date = Some(slot.calc);
                payoff
            }
            Kind::InterestCapitalization => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                state.notional_principal =
                    (ck(state.notional_principal) + state.accrued_interest).get()?;
                state.accrued_interest = Decimal::ZERO;
                if base_is_nt(terms) {
                    state.interest_calculation_base_amount = state.notional_principal;
                }
                Decimal::ZERO
            }
            Kind::InterestCalculationBaseFixing => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                state.interest_calculation_base_amount = state.notional_principal;
                Decimal::ZERO
            }
            Kind::ArrayRateReset | Kind::ArrayRateResetFixed => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                self.fixed_segment.set(None);
                // `ARFIXVAR[segment]`, clamped to the last element (#44).
                match self.segment_fixed_variable(terms, slot.segment) {
                    Some(ArrayFixVar::Variable) => {
                        // The segment rate is the spread on top of the
                        // reference rate (the applicable `RRSP`).
                        let code = terms
                            .market_object_code_of_rate_reset
                            .as_deref()
                            .ok_or(EngineError::MissingAttribute("marketObjectCodeOfRateReset"))?;
                        let observed =
                            risk.rate(code, slot.calc)
                                .ok_or(EngineError::RiskFactorMissing {
                                    code: code.to_string(),
                                    at: slot.calc.to_string(),
                                })?;
                        let spread = self
                            .array_rate(terms, slot.segment)
                            .unwrap_or(terms.rate_spread.unwrap_or(Decimal::ZERO));
                        state.nominal_interest_rate =
                            reset_rate(terms, state.nominal_interest_rate, observed, spread)?;
                    }
                    // `F` and the attribute default: the segment rate is the
                    // new fixed nominal interest rate.
                    _ => {
                        let rate = self
                            .array_rate(terms, slot.segment)
                            .or(terms.next_reset_rate)
                            .ok_or(EngineError::MissingAttribute("arrayRate"))?;
                        state.nominal_interest_rate = rate;
                    }
                }
                Decimal::ZERO
            }
            Kind::RateReset => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                self.fixed_segment.set(None);
                let code = terms
                    .market_object_code_of_rate_reset
                    .as_deref()
                    .ok_or(EngineError::MissingAttribute("marketObjectCodeOfRateReset"))?;
                let observed =
                    risk.rate(code, slot.calc)
                        .ok_or(EngineError::RiskFactorMissing {
                            code: code.to_string(),
                            at: slot.calc.to_string(),
                        })?;
                state.nominal_interest_rate = reset_rate(
                    terms,
                    state.nominal_interest_rate,
                    observed,
                    terms.rate_spread.unwrap_or(Decimal::ZERO),
                )?;
                Decimal::ZERO
            }
            Kind::RateResetFixed => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                self.fixed_segment.set(None);
                state.nominal_interest_rate = terms
                    .next_reset_rate
                    .ok_or(EngineError::MissingAttribute("nextResetRate"))?;
                Decimal::ZERO
            }
            Kind::FeePayment => fixed_income::apply_fee_payment(state, accrual, self.sgn, terms)?,
            Kind::ScalingIndexFixing => {
                fixed_income::apply_scaling_index_fixing(state, accrual, slot.calc, terms, risk)?
            }
            Kind::Purchase => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                let price = terms
                    .price_at_purchase_date
                    .ok_or(EngineError::MissingAttribute("priceAtPurchaseDate"))?;
                (ck(self.sgn) * -(ck(price) + state.accrued_interest)).get()?
            }
            Kind::Termination => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                let price = terms
                    .price_at_termination_date
                    .ok_or(EngineError::MissingAttribute("priceAtTerminationDate"))?;
                let payoff = (ck(self.sgn) * (ck(price) + state.accrued_interest)).get()?;
                state.notional_principal = Decimal::ZERO;
                state.accrued_interest = Decimal::ZERO;
                state.fee_accrued = Decimal::ZERO;
                state.interest_calculation_base_amount = Decimal::ZERO;
                state.contract_status = ContractStatus::Terminated;
                payoff
            }
            Kind::Monitoring | Kind::CreditEvent => fixed_income::apply_analysis(state, accrual)?,
            Kind::PenaltyPayment => {
                fixed_income::apply_penalty(state, accrual, yf, self.sgn, terms, risk, slot.calc)?
            }
            Kind::PrincipalPrepayment(amount) => {
                let before = state.notional_principal;
                let payoff = fixed_income::apply_prepayment(
                    state,
                    accrual,
                    amount,
                    self.sgn,
                    self.base_tracks_notional,
                )?;
                let ratio = fixed_income::rescale_redemption(state, before, terms)?;
                self.prepaid.set((ck(self.prepaid.get()) * ratio).get()?);
                payoff
            }
            Kind::Maturity => {
                let payoff = (ck(state.notional_scaling_multiplier) * state.notional_principal
                    + ck(state.interest_scaling_multiplier) * state.accrued_interest
                    + state.fee_accrued)
                    .get()?;
                state.notional_principal = Decimal::ZERO;
                state.accrued_interest = Decimal::ZERO;
                state.fee_accrued = Decimal::ZERO;
                state.interest_calculation_base_amount = Decimal::ZERO;
                state.contract_status = ContractStatus::Matured;
                payoff
            }
        };
        state.status_date = slot.calc;
        Ok(payoff)
    }
}

/// The normalized anchors and the cycles of one array schedule, or `None`
/// without anchors. An absent cycle array is an empty cycle list: every
/// anchor is then a single schedule element (techspec LAX schedule).
fn array_attributes(
    anchors: Option<&[NaiveDateTime]>,
    cycles: Option<&[Cycle]>,
) -> Option<(Vec<NaiveDateTime>, Vec<Cycle>)> {
    let anchors: Vec<NaiveDateTime> = anchors?.iter().copied().map(normalize_timestamp).collect();
    if anchors.is_empty() {
        return None;
    }
    Some((anchors, cycles.map(<[Cycle]>::to_vec).unwrap_or_default()))
}

/// Infers the maturity from the array principal schedule (techspec LAX
/// states table, `Md` row): the first schedule date at which the notional,
/// increased by `ARPRNXT[i]` on `INC` elements and decreased on `DEC`
/// elements, reaches zero. The elements of every segment but the last are
/// walked one by one; the last segment rolls its cycle as often as the
/// remaining notional needs (`ceil(remaining / ARPRNXT[m])` elements, the
/// LAM inference), or is its single anchor without a cycle.
fn infer_array_maturity(
    terms: &ContractTerms,
    notional: Decimal,
    anchors: &[NaiveDateTime],
    cycles: &[Cycle],
    eomc: EndOfMonthConvention,
    cal: Calendar,
) -> Result<NaiveDateTime, EngineError> {
    let missing = || EngineError::MissingAttribute("nextPrincipalRedemptionPayment");
    let payment = |segment: usize| -> Option<Decimal> {
        match terms.array_next_principal_redemption_payment.as_deref() {
            Some(payments) if !payments.is_empty() => payments
                .get(segment.min(payments.len().saturating_sub(1)))
                .copied(),
            _ => terms.next_principal_redemption_payment,
        }
    };
    let increases = |segment: usize| match terms.array_increase_decrease.as_deref() {
        Some(segments) if !segments.is_empty() => {
            segments.get(segment.min(segments.len().saturating_sub(1))) == Some(&ArrayIncDec::Inc)
        }
        _ => false,
    };
    let last_segment = anchors.len().saturating_sub(1);
    let last_anchor = *anchors.last().ok_or_else(missing)?;
    let mut remaining = notional.abs();
    // Every element up to the last anchor: the earlier segments in full,
    // then the last anchor itself (the schedule end).
    for (t, _) in array_series(
        anchors,
        cycles,
        last_anchor,
        eomc,
        BusinessDayConvention::Nos,
        cal,
    )? {
        let segment = Context::segment_of(anchors, t);
        let amount = payment(segment).ok_or_else(missing)?;
        remaining = if increases(segment) {
            (ck(remaining) + amount).get()?
        } else {
            (ck(remaining) - amount).get()?
        };
        if remaining <= Decimal::ZERO {
            return Ok(normalize_timestamp(t));
        }
    }
    let unredeemable = || {
        EngineError::InvalidTransition(
            "notional principal is not redeemed by the array principal schedule".to_string(),
        )
    };
    if increases(last_segment) {
        return Err(unredeemable());
    }
    // The cycle of the last segment, or the first cycle for every segment
    // when the array lengths differ (SI-046).
    let cycle = if cycles.len() == anchors.len() {
        cycles.get(last_segment)
    } else {
        cycles.first()
    }
    .ok_or_else(unredeemable)?;
    let amount = payment(last_segment).ok_or_else(missing)?;
    let steps = redemption_count(remaining, amount).ok_or_else(unredeemable)?;
    Ok(normalize_timestamp(cycle_step(
        last_anchor,
        steps,
        cycle,
        eomc,
    )?))
}

/// Builds the pre-initial-exchange-date state (techspec LAM states table,
/// `Ipcb` row: `t0 < IED` yields a zeroed calculation base): the redemption
/// amount and scaling multipliers are already resolved from the terms, the
/// monetary and rate states stay zero until `IED`.
fn initial_state(ctx: &Context, terms: &ContractTerms) -> Result<ContractState, EngineError> {
    let mut state = ContractState::initial(terms);
    // The scalar default first, then the array payment of the first segment
    // when `ARPRNXT` is present.
    state.next_principal_redemption_payment = ctx.next_principal_redemption;
    state.next_principal_redemption_payment = ctx.scheduled_redemption(0, &state);
    let (interest_scaling, notional_scaling) = term_scaling_multipliers(terms);
    state.interest_scaling_multiplier = interest_scaling;
    state.notional_scaling_multiplier = notional_scaling;
    Ok(state)
}

/// Builds the states-at-t0 of a progressed contract whose `IED` precedes the
/// status date (techspec LAM states table): the notional, rate, redemption
/// amount and calculation base are live, the scaling multipliers come from
/// the terms, and the accrued interest accrues from the last interest
/// schedule point before the status date or is taken from the terms when
/// carried.
fn progressed_initial(ctx: &Context, terms: &ContractTerms) -> Result<ContractState, EngineError> {
    let mut state = ContractState::initial(terms);
    let notional = terms
        .notional_principal
        .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?;
    state.notional_principal = (ck(ctx.sgn) * notional).get()?;
    state.nominal_interest_rate = terms.nominal_interest_rate.unwrap_or(Decimal::ZERO);
    // The scalar default first, then the array payment of the first segment
    // when `ARPRNXT` is present.
    state.next_principal_redemption_payment = ctx.next_principal_redemption;
    state.next_principal_redemption_payment = ctx.scheduled_redemption(0, &state);
    let (interest_scaling, notional_scaling) = term_scaling_multipliers(terms);
    state.interest_scaling_multiplier = interest_scaling;
    state.notional_scaling_multiplier = notional_scaling;
    state.interest_calculation_base_amount = initial_base_amount(terms, notional, ctx.sgn)?;
    state.accrued_interest = match terms.nominal_interest_rate {
        None => Decimal::ZERO,
        Some(_) => match terms.accrued_interest {
            Some(accrued) => (ck(ctx.sgn) * accrued).get()?,
            None => fixed_income::progressed_accrued(
                &ctx.conventions(),
                terms,
                state.interest_calculation_base_amount,
            )?
            .unwrap_or(Decimal::ZERO),
        },
    };
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::StateProvider;
    use chrono::NaiveDateTime;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    fn assert_close(actual: Decimal, expected: Decimal) {
        let tolerance = dec!(0.0000000001);
        assert!(
            (actual - expected).abs() < tolerance,
            "actual {actual} vs expected {expected}"
        );
    }

    /// The terms of the lam01 fixture; used as the LAM reference contract
    /// for the equivalence checks.
    fn lam_reference_json(contract_type: &str) -> serde_json::Value {
        json!({
            "contractType": contract_type,
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-11-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-02-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "nextPrincipalRedemptionPayment": "500",
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT"
        })
    }

    #[test]
    fn scalar_dec_lax_reproduces_the_lam_event_vector() {
        let lam_terms = terms(lam_reference_json("LAM"));
        let lax_terms = terms(lam_reference_json("LAX"));
        let lam_events = crate::lam::LamEngine
            .evaluate(&lam_terms, &StateProvider::new())
            .expect("lam events");
        let lax_events = LaxEngine
            .evaluate(&lax_terms, &StateProvider::new())
            .expect("lax events");
        assert_eq!(lax_events, lam_events);
        assert_eq!(lam_events.len(), 21);
    }

    #[test]
    fn single_segment_array_dec_lax_reproduces_the_lam_event_vector() {
        let mut raw = lam_reference_json("LAX");
        raw["arrayCycleAnchorDateOfPrincipalRedemption"] = json!(["2013-02-01T00:00:00"]);
        raw["arrayCycleOfPrincipalRedemption"] = json!(["P1ML0"]);
        raw["arrayNextPrincipalRedemptionPayment"] = json!(["500"]);
        raw["arrayIncreaseDecrease"] = json!(["DEC"]);
        let lam_terms = terms(lam_reference_json("LAM"));
        let lax_terms = terms(raw);
        let lam_events = crate::lam::LamEngine
            .evaluate(&lam_terms, &StateProvider::new())
            .expect("lam events");
        let lax_events = LaxEngine
            .evaluate(&lax_terms, &StateProvider::new())
            .expect("lax events");
        assert_eq!(lax_events, lam_events);
    }

    /// Two-segment hand-computed contract (paper §3.2 array schedule,
    /// segment economics per §7.3): NT = 1440 at IED 2026-01-01, MD
    /// 2028-01-01, zero rate. Segment 0 anchors 2026-01-01 with `P1ML0` and
    /// `ARPRNXT = 100`, terminating one cycle before the 2027-01-01 anchor,
    /// so twelve monthly PR of 100 run 2026-01-01..2026-12-01. Segment 1
    /// anchors 2027-01-01 with `P3ML1` and `ARPRNXT = 60`, keeping the
    /// overshooting roll, so quarterly PR of 60 run 2027-01-01, 04-01,
    /// 07-01, 10-01 and MD supersedes the 2028-01-01 schedule end.
    #[test]
    fn two_segment_contract_pays_the_per_segment_redemptions() {
        let terms = terms(json!({
            "contractType": "LAX",
            "contractRole": "RPA",
            "statusDate": "2025-12-30T00:00:00",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2028-01-01T00:00:00",
            "notionalPrincipal": "1440",
            "nominalInterestRate": "0",
            "arrayCycleAnchorDateOfPrincipalRedemption":
                ["2026-01-01T00:00:00", "2027-01-01T00:00:00"],
            "arrayCycleOfPrincipalRedemption": ["P1ML0", "P3ML1"],
            "arrayNextPrincipalRedemptionPayment": ["100", "60"],
            "arrayIncreaseDecrease": ["DEC", "DEC"],
            "dayCountConvention": "A365",
            "endOfMonthConvention": "SD",
            "businessDayConvention": "NOS",
            "calendar": "NC"
        }));
        let events = LaxEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let prs: Vec<&ContractEvent> = events
            .iter()
            .filter(|e| e.event_type == EventType::PrincipalRedemption)
            .collect();
        assert_eq!(prs.len(), 16);
        let times: Vec<NaiveDateTime> = prs.iter().map(|e| e.time).collect();
        assert_eq!(times[0], t("2026-01-01T00:00:00"));
        assert_eq!(times[11], t("2026-12-01T00:00:00"));
        assert_eq!(times[12], t("2027-01-01T00:00:00"));
        assert_eq!(times[13], t("2027-04-01T00:00:00"));
        assert_eq!(times[14], t("2027-07-01T00:00:00"));
        assert_eq!(times[15], t("2027-10-01T00:00:00"));
        // Segment 0 pays 12 x 100 = 1200, segment 1 pays 4 x 60 = 240; the
        // notional is redeemed exactly at the last PR.
        assert_eq!(prs[0].payoff, Decimal::from(100));
        assert_eq!(prs[0].state.notional_principal, Decimal::from(1340));
        assert_eq!(prs[11].payoff, Decimal::from(100));
        assert_eq!(prs[11].state.notional_principal, Decimal::from(240));
        assert_eq!(prs[12].payoff, Decimal::from(60));
        assert_eq!(prs[12].state.notional_principal, Decimal::from(180));
        assert_eq!(prs[15].payoff, Decimal::from(60));
        assert_eq!(prs[15].state.notional_principal, Decimal::ZERO);
        let redemption_total: Decimal = prs.iter().map(|e| e.payoff).sum();
        assert_eq!(redemption_total, Decimal::from(1440));
        // Zero rate: the IED carries the principal, the maturity redeems the
        // remainder (zero) and the IP events carry zero payoffs.
        assert_eq!(events.first().expect("IED").payoff, Decimal::from(-1440));
        assert_eq!(events.last().expect("MD").payoff, Decimal::ZERO);
        assert_eq!(events.last().expect("MD").time, t("2028-01-01T00:00:00"));
        // Without any interest attributes the IP series aligns with the PR
        // schedule dates plus maturity (paper §7.4).
        let ips: Vec<NaiveDateTime> = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestPayment)
            .map(|e| e.time)
            .collect();
        assert_eq!(ips.len(), 17);
        assert_eq!(ips[0], t("2026-01-01T00:00:00"));
        assert_eq!(ips[16], t("2028-01-01T00:00:00"));
    }

    fn inc_terms(role: &str) -> ContractTerms {
        terms(json!({
            "contractType": "LAX",
            "contractRole": role,
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-11-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "arrayCycleAnchorDateOfPrincipalRedemption": ["2013-02-01T00:00:00"],
            "arrayCycleOfPrincipalRedemption": ["P1ML0"],
            "arrayNextPrincipalRedemptionPayment": ["30"],
            "arrayIncreaseDecrease": ["INC"],
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT"
        }))
    }

    /// An `INC` segment increases the principal (techspec LAX functions
    /// table, `PI` row: `pof = sgn x (-1) x Nsc x Prnxt`, `Nt+ = Nt- + sgn x
    /// Prnxt`; actus-core `ExoticLinearAmortizer` schedules `PI` for `INC`
    /// and `PR` for `DEC`). The increase is reported as the testbed event
    /// `PI` (SI-005, SI-006 in docs/spec-interpretations.md, lax16 to
    /// lax18). With NT = 5000 at 8% `A365`,
    /// each of the nine monthly drawings pays out `ARPRNXT = 30`, the
    /// notional grows by 30, and interest accrues on the grown base
    /// (`IPCB = NT`); the maturity repays 5000 + 9 x 30 = 5270.
    #[test]
    fn inc_segment_draws_principal() {
        let events = LaxEngine
            .evaluate(&inc_terms("RPA"), &StateProvider::new())
            .expect("events");
        assert!(events
            .iter()
            .all(|e| e.event_type != EventType::PrincipalRedemption));
        let drawings: Vec<&ContractEvent> = events
            .iter()
            .filter(|e| e.event_type == EventType::PrincipalIncrease)
            .collect();
        assert_eq!(drawings.len(), 9);
        let first = drawings[0];
        assert_eq!(first.time, t("2013-02-01T00:00:00"));
        assert_eq!(first.payoff, dec!(-30));
        assert_eq!(first.state.notional_principal, dec!(5030));
        assert_eq!(first.state.interest_calculation_base_amount, dec!(5030));
        assert_close(first.state.accrued_interest, dec!(33.9726027397260));
        // The same-date IP pays the period accrual on the pre-drawing base.
        let ip = events
            .iter()
            .find(|e| e.event_type == EventType::InterestPayment)
            .expect("first IP");
        assert_eq!(ip.time, t("2013-02-01T00:00:00"));
        assert_close(ip.payoff, dec!(33.9726027397260));
        // The second period accrues on the grown notional: 5030 x 0.08 x 28/365.
        let second_ip = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestPayment)
            .nth(1)
            .expect("second IP");
        assert_close(second_ip.payoff, dec!(30.8690410958904));
        assert_eq!(drawings[8].state.notional_principal, dec!(5270));
        let md = events.last().expect("MD");
        assert_eq!(md.event_type, EventType::Maturity);
        assert_eq!(md.payoff, dec!(5270));
    }

    /// The `RPL` mirror of an `INC` LAX negates every payoff and signed
    /// state of the `RPA` contract (contract role sign convention).
    #[test]
    fn inc_segment_mirrors_under_rpl() {
        let lender = LaxEngine
            .evaluate(&inc_terms("RPA"), &StateProvider::new())
            .expect("RPA");
        let borrower = LaxEngine
            .evaluate(&inc_terms("RPL"), &StateProvider::new())
            .expect("RPL");
        assert_eq!(lender.len(), borrower.len());
        for (a, b) in lender.iter().zip(&borrower) {
            assert_eq!(a.event_type, b.event_type);
            assert_eq!(b.payoff, -a.payoff, "{:?} {}", a.event_type, a.time);
            assert_eq!(b.state.notional_principal, -a.state.notional_principal);
            assert_eq!(b.state.accrued_interest, -a.state.accrued_interest);
        }
    }

    /// A pure-`DEC` LAX redeems the initial notional exactly: the sum of the
    /// `PR` payoffs telescopes to the post-IED notional because every `PR`
    /// decreases `NT` by its capped payoff.
    #[test]
    fn dec_redemptions_conserve_the_initial_notional() {
        let terms = terms(json!({
            "contractType": "LAX",
            "contractRole": "RPA",
            "statusDate": "2025-12-30T00:00:00",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2028-01-01T00:00:00",
            "notionalPrincipal": "1440",
            "nominalInterestRate": "0",
            "arrayCycleAnchorDateOfPrincipalRedemption":
                ["2026-01-01T00:00:00", "2027-01-01T00:00:00"],
            "arrayCycleOfPrincipalRedemption": ["P1ML0", "P3ML1"],
            "arrayNextPrincipalRedemptionPayment": ["100", "60"],
            "arrayIncreaseDecrease": ["DEC", "DEC"],
            "dayCountConvention": "A365"
        }));
        let events = LaxEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let redemption_total: Decimal = events
            .iter()
            .filter(|e| e.event_type == EventType::PrincipalRedemption)
            .map(|e| e.payoff)
            .sum();
        assert_eq!(redemption_total, Decimal::from(1440));
        let maturity = events.last().expect("MD");
        assert_eq!(maturity.state.notional_principal, Decimal::ZERO);
        assert_eq!(maturity.payoff, Decimal::ZERO);
    }

    /// An array rate schedule with `ARFIXVAR = F` resets the nominal rate to
    /// the per-segment `ARRATE` element: segment 0 (`P2ML0` to one cycle
    /// before the 2026-07-01 anchor) resets at 0.05 on 2026-01-01, 03-01,
    /// 05-01, segment 1 resets at 0.09 on 2026-07-01 (the maturity element
    /// of the schedule belongs to `MD`).
    #[test]
    fn array_rate_reset_applies_the_segment_rate() {
        let terms = terms(json!({
            "contractType": "LAX",
            "contractRole": "RPA",
            "statusDate": "2025-12-30T00:00:00",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2027-01-01T00:00:00",
            "notionalPrincipal": "1200",
            "nominalInterestRate": "0.08",
            "arrayCycleAnchorDateOfPrincipalRedemption": ["2026-01-01T00:00:00"],
            "arrayCycleOfPrincipalRedemption": ["P3ML1"],
            "arrayNextPrincipalRedemptionPayment": ["100"],
            "arrayCycleAnchorDateOfRateReset":
                ["2026-01-01T00:00:00", "2026-07-01T00:00:00"],
            "arrayCycleOfRateReset": ["P2ML0", "P6ML0"],
            "arrayRate": ["0.05", "0.09"],
            "arrayFixedVariable": "F",
            "cycleAnchorDateOfInterestPayment": "2026-01-01T00:00:00",
            "cycleOfInterestPayment": "P3ML1",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT"
        }));
        let events = LaxEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let resets: Vec<&ContractEvent> = events
            .iter()
            .filter(|e| e.event_type == EventType::RateResetFixed)
            .collect();
        assert_eq!(resets.len(), 4);
        assert_eq!(resets[0].time, t("2026-01-01T00:00:00"));
        assert_eq!(resets[0].state.nominal_interest_rate, dec!(0.05));
        assert_eq!(resets[1].time, t("2026-03-01T00:00:00"));
        assert_eq!(resets[1].state.nominal_interest_rate, dec!(0.05));
        assert_eq!(resets[2].time, t("2026-05-01T00:00:00"));
        assert_eq!(resets[2].state.nominal_interest_rate, dec!(0.05));
        assert_eq!(resets[3].time, t("2026-07-01T00:00:00"));
        assert_eq!(resets[3].state.nominal_interest_rate, dec!(0.09));
        assert!(resets.iter().all(|e| e.payoff == Decimal::ZERO));
    }

    /// A one-year LAX with quarterly array redemptions and a two-segment
    /// rate array; `extra` overrides or adds attributes.
    fn array_rate_contract(extra: serde_json::Value) -> ContractTerms {
        let mut raw = json!({
            "contractType": "LAX",
            "contractRole": "RPA",
            "statusDate": "2025-12-30T00:00:00",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2027-01-01T00:00:00",
            "notionalPrincipal": "1200",
            "nominalInterestRate": "0.08",
            "arrayCycleAnchorDateOfPrincipalRedemption": ["2026-01-01T00:00:00"],
            "arrayCycleOfPrincipalRedemption": ["P3ML1"],
            "arrayNextPrincipalRedemptionPayment": ["100"],
            "arrayCycleAnchorDateOfRateReset":
                ["2026-01-01T00:00:00", "2026-07-01T00:00:00"],
            "arrayCycleOfRateReset": ["P2ML0", "P6ML0"],
            "arrayRate": ["0.05", "0.09"],
            "cycleAnchorDateOfInterestPayment": "2026-01-01T00:00:00",
            "cycleOfInterestPayment": "P3ML1",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT"
        });
        for (key, value) in extra.as_object().expect("object") {
            raw[key] = value.clone();
        }
        terms(raw)
    }

    #[test]
    fn variable_array_rate_adds_the_segment_spread_to_the_observed_rate() {
        let terms = array_rate_contract(json!({
            "arrayFixedVariable": "V",
            "marketObjectCodeOfRateReset": "IDX",
            "rateMultiplier": "2"
        }));
        let risk = StateProvider::new()
            .with_rate("IDX", t("2026-01-01T00:00:00"), dec!(0.01))
            .with_rate("IDX", t("2026-07-01T00:00:00"), dec!(0.02));
        let events = LaxEngine.evaluate(&terms, &risk).expect("events");
        let rates: Vec<(NaiveDateTime, Decimal)> = events
            .iter()
            .filter(|e| e.event_type == EventType::RateResetVariable)
            .map(|e| (e.time, e.state.nominal_interest_rate))
            .collect();
        assert_eq!(
            rates,
            vec![
                // Segment 0: 2 x 0.01 + 0.05.
                (t("2026-01-01T00:00:00"), dec!(0.07)),
                (t("2026-03-01T00:00:00"), dec!(0.07)),
                (t("2026-05-01T00:00:00"), dec!(0.07)),
                // Segment 1: 2 x 0.02 + 0.09.
                (t("2026-07-01T00:00:00"), dec!(0.13)),
            ]
        );
    }

    /// #44: `ARFIXVAR` is selected per rate segment. A fixed first segment
    /// emits `RRF` setting `ARRATE[0]`; a variable second segment emits `RR`
    /// adding `ARRATE[1]` to the observation. No official testbed case mixes
    /// the two (lax17 is all `FIX`, lax18 all `VAR`).
    #[test]
    fn fixed_variable_is_selected_per_rate_segment() {
        let terms = array_rate_contract(json!({
            "arrayFixedVariable": ["F", "V"],
            "marketObjectCodeOfRateReset": "IDX"
        }));
        // Only the variable segment is observed.
        let risk = StateProvider::new().with_rate("IDX", t("2026-07-01T00:00:00"), dec!(0.02));
        let events = LaxEngine.evaluate(&terms, &risk).expect("events");
        let resets: Vec<(EventType, NaiveDateTime, Decimal)> = events
            .iter()
            .filter(|e| {
                matches!(
                    e.event_type,
                    EventType::RateResetFixed | EventType::RateResetVariable
                )
            })
            .map(|e| (e.event_type, e.time, e.state.nominal_interest_rate))
            .collect();
        assert_eq!(
            resets,
            vec![
                (
                    EventType::RateResetFixed,
                    t("2026-01-01T00:00:00"),
                    dec!(0.05)
                ),
                (
                    EventType::RateResetFixed,
                    t("2026-03-01T00:00:00"),
                    dec!(0.05)
                ),
                (
                    EventType::RateResetFixed,
                    t("2026-05-01T00:00:00"),
                    dec!(0.05)
                ),
                (
                    EventType::RateResetVariable,
                    t("2026-07-01T00:00:00"),
                    dec!(0.11)
                ),
            ]
        );
    }

    /// A cycle array shorter than the anchors applies its first cycle to
    /// every segment (SI-046), in the schedule and in the maturity
    /// inference: monthly elements of 10 redeem NT = 100 at the tenth,
    /// 2026-10-01 (the last cycle, yearly, would infer 2032-05-01).
    #[test]
    fn a_shorter_cycle_array_repeats_its_first_cycle() {
        let terms = terms(json!({
            "contractType": "LAX",
            "contractRole": "RPA",
            "statusDate": "2025-12-30T00:00:00",
            "initialExchangeDate": "2025-12-31T00:00:00",
            "notionalPrincipal": "100",
            "nominalInterestRate": "0.05",
            "arrayCycleAnchorDateOfPrincipalRedemption":
                ["2026-01-01T00:00:00", "2026-03-01T00:00:00", "2026-05-01T00:00:00"],
            "arrayCycleOfPrincipalRedemption": ["P1ML1", "P1YL1"],
            "arrayNextPrincipalRedemptionPayment": [10, 10, 10],
            "dayCountConvention": "30E360"
        }));
        let events = LaxEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let md = events.last().expect("MD");
        assert_eq!(md.event_type, EventType::Maturity);
        assert_eq!(md.time, t("2026-10-01T00:00:00"));
        let redemptions = events
            .iter()
            .filter(|e| e.event_type == EventType::PrincipalRedemption)
            .count();
        assert_eq!(redemptions, 9);
    }

    /// Without a maturity date the maturity is inferred from the array
    /// principal schedule (techspec LAX states, `Md`): two `INC` years add
    /// 2 x 20 to NT = 100, then quarterly `DEC` redemptions of 35 need
    /// ceil(140 / 35) = 4 elements from 2028-01-01, the last one the
    /// maturity. Anchor-only rate resets (no cycle array) are single events.
    #[test]
    fn maturity_is_inferred_from_the_array_principal_schedule() {
        let terms = terms(json!({
            "contractType": "LAX",
            "contractRole": "RPA",
            "statusDate": "2025-12-30T00:00:00",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "notionalPrincipal": "100",
            "nominalInterestRate": "0.05",
            "arrayCycleAnchorDateOfPrincipalRedemption":
                ["2026-01-01T00:00:00", "2028-01-01T00:00:00"],
            "arrayCycleOfPrincipalRedemption": ["P1YL1", "P3ML1"],
            "arrayNextPrincipalRedemptionPayment": [20, 35],
            "arrayIncreaseDecrease": ["INC", "DEC"],
            "arrayCycleAnchorDateOfRateReset": ["2027-01-01T00:00:00"],
            "arrayRate": [0.06],
            "arrayFixedVariable": ["F"],
            "dayCountConvention": "30E360"
        }));
        let events = LaxEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let md = events.last().expect("MD");
        assert_eq!(md.event_type, EventType::Maturity);
        assert_eq!(md.time, t("2028-10-01T00:00:00"));
        let kinds: Vec<(EventType, NaiveDateTime)> = events
            .iter()
            .filter(|e| {
                matches!(
                    e.event_type,
                    EventType::PrincipalIncrease
                        | EventType::PrincipalRedemption
                        | EventType::RateResetFixed
                )
            })
            .map(|e| (e.event_type, e.time))
            .collect();
        assert_eq!(
            kinds,
            vec![
                (EventType::PrincipalIncrease, t("2026-01-01T00:00:00")),
                (EventType::PrincipalIncrease, t("2027-01-01T00:00:00")),
                (EventType::RateResetFixed, t("2027-01-01T00:00:00")),
                (EventType::PrincipalRedemption, t("2028-01-01T00:00:00")),
                (EventType::PrincipalRedemption, t("2028-04-01T00:00:00")),
                (EventType::PrincipalRedemption, t("2028-07-01T00:00:00")),
            ]
        );
        assert_eq!(md.payoff, dec!(35));
    }

    /// An array schedule that never redeems the notional has no maturity.
    #[test]
    fn an_unredeemable_array_schedule_is_reported() {
        let terms = terms(json!({
            "contractType": "LAX",
            "contractRole": "RPA",
            "statusDate": "2025-12-30T00:00:00",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "notionalPrincipal": "100",
            "arrayCycleAnchorDateOfPrincipalRedemption": ["2026-01-01T00:00:00"],
            "arrayCycleOfPrincipalRedemption": ["P1YL1"],
            "arrayNextPrincipalRedemptionPayment": [20],
            "arrayIncreaseDecrease": ["INC"],
            "dayCountConvention": "30E360"
        }));
        assert!(matches!(
            LaxEngine.evaluate(&terms, &StateProvider::new()),
            Err(EngineError::InvalidTransition(_))
        ));
    }

    #[test]
    fn variable_array_rate_needs_a_market_object_and_an_observation() {
        let missing_code = array_rate_contract(json!({ "arrayFixedVariable": "V" }));
        assert!(matches!(
            LaxEngine.evaluate(&missing_code, &StateProvider::new()),
            Err(EngineError::MissingAttribute("marketObjectCodeOfRateReset"))
        ));
        let unobserved = array_rate_contract(json!({
            "arrayFixedVariable": "V",
            "marketObjectCodeOfRateReset": "IDX"
        }));
        match LaxEngine.evaluate(&unobserved, &StateProvider::new()) {
            Err(EngineError::RiskFactorMissing { code, .. }) => assert_eq!(code, "IDX"),
            other => panic!("expected RiskFactorMissing, got {other:?}"),
        }
    }

    #[test]
    fn interest_array_schedules_interest_on_the_array_dates() {
        let mut terms = array_rate_contract(json!({
            "arrayCycleAnchorDateOfInterestPayment":
                ["2026-01-01T00:00:00", "2026-07-01T00:00:00"],
            "arrayCycleOfInterestPayment": ["P6ML1", "P1ML1"]
        }));
        terms.array_cycle_anchor_date_of_rate_reset = None;
        terms.array_cycle_of_rate_reset = None;
        terms.array_rate = None;
        let events = LaxEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let ip: Vec<NaiveDateTime> = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestPayment)
            .map(|e| e.time)
            .collect();
        // Segment 0 is semiannual (one IP at 2026-01-01, the anchor, then
        // segment 1 takes over monthly from 2026-07-01 to maturity).
        assert_eq!(ip.first(), Some(&t("2026-01-01T00:00:00")));
        assert!(ip.contains(&t("2026-07-01T00:00:00")));
        assert!(ip.contains(&t("2026-08-01T00:00:00")));
        assert!(ip.contains(&t("2026-12-01T00:00:00")));
        assert!(!ip.contains(&t("2026-04-01T00:00:00")));
        assert!(ip.iter().all(|time| *time <= t("2027-01-01T00:00:00")));
        // Interest is paid on every IP event; total accrual is positive.
        let paid: Decimal = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestPayment)
            .map(|e| e.payoff)
            .sum();
        assert!(paid > Decimal::ZERO);
    }

    #[test]
    fn without_an_interest_cycle_interest_follows_the_redemption_dates() {
        let mut terms = array_rate_contract(json!({}));
        terms.cycle_anchor_date_of_interest_payment = None;
        terms.cycle_of_interest_payment = None;
        terms.array_cycle_anchor_date_of_rate_reset = None;
        terms.array_cycle_of_rate_reset = None;
        terms.array_rate = None;
        let events = LaxEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let pr: Vec<NaiveDateTime> = events
            .iter()
            .filter(|e| e.event_type == EventType::PrincipalRedemption)
            .map(|e| e.time)
            .collect();
        let ip: Vec<NaiveDateTime> = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestPayment)
            .map(|e| e.time)
            .collect();
        assert!(!pr.is_empty());
        for time in &pr {
            assert!(ip.contains(time), "IP expected at redemption date {time}");
        }
        // The final accrual is paid at maturity.
        assert_eq!(ip.last(), Some(&t("2027-01-01T00:00:00")));
    }

    #[test]
    fn missing_redemption_terms_are_reported_not_panicked() {
        let mut no_payment = array_rate_contract(json!({}));
        no_payment.array_next_principal_redemption_payment = None;
        no_payment.array_cycle_anchor_date_of_principal_redemption = None;
        no_payment.array_cycle_of_principal_redemption = None;
        no_payment.maturity_date = None;
        assert!(matches!(
            LaxEngine.evaluate(&no_payment, &StateProvider::new()),
            Err(EngineError::MissingAttribute(_))
        ));
        let mut no_ied = array_rate_contract(json!({}));
        no_ied.initial_exchange_date = None;
        assert!(matches!(
            LaxEngine.evaluate(&no_ied, &StateProvider::new()),
            Err(EngineError::MissingAttribute("initialExchangeDate"))
        ));
    }
}
