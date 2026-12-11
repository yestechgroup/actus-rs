//! The event skeleton shared by the amortizing contract types LAM and NAM.
//!
//! The techspec gives LAM and NAM the same schedule (`IED`, the `PR`
//! redemption series, the `IP`/`IPCI` interest series, the `IPCB` base
//! fixing series, the `RR`/`RRF` rate reset series, the `SC` scaling index
//! series, `PRD`/`TD` and `MD`). The two types differ only in their state
//! transitions: LAM redeems a fixed `PRNXT` and NAM redeems the residual
//! `PRNXT - IPAC`. Each engine keeps its own `apply` and maturity
//! inference and matches on the [`Kind`]s built here. The schedule
//! building blocks come from [`crate::fixed_income`].

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{ContractTerms, EventType};

use crate::fixed_income::{
    fee_schedule, interest_calculation_base_schedule, interest_schedule,
    principal_redemption_schedule, rate_reset_schedule, scaling_index_schedule, Conventions,
    Observation, ObservedKind, RateReset, ScheduledEvent, Timing,
};
use crate::EngineError;

/// Schedule entry of the amortizer skeleton: one event slot with its
/// calculation time (accrual anchor input) and its emission time (event
/// time).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Slot {
    pub kind: Kind,
    pub calc: NaiveDateTime,
    pub emit: NaiveDateTime,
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
        Slot::at(kind, time)
    }
}

impl Slot {
    /// A slot of `kind` calculated and emitted at `time`.
    fn at(kind: Kind, time: NaiveDateTime) -> Slot {
        Slot {
            kind,
            calc: time,
            emit: time,
        }
    }

    /// A slot of `kind` at the calculation and emission times of `timing`.
    fn timed(kind: Kind, timing: Timing) -> Slot {
        Slot {
            kind,
            calc: timing.calc,
            emit: timing.emit,
        }
    }
}

/// Amortizer event kinds, mapped onto the dictionary event types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    InitialExchange,
    FeePayment,
    PrincipalRedemption,
    InterestPayment,
    InterestCapitalization,
    InterestCalculationBaseFixing,
    RateReset,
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
            Kind::InterestPayment => EventType::InterestPayment,
            Kind::InterestCapitalization => EventType::InterestCapitalization,
            Kind::InterestCalculationBaseFixing => EventType::InterestCalculationBaseFixing,
            Kind::RateReset => EventType::RateResetVariable,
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

/// Maps a shared rate reset element onto the amortizer event kind.
fn rate_reset_kind(reset: RateReset) -> Kind {
    match reset {
        RateReset::Fixed => Kind::RateResetFixed,
        RateReset::Variable => Kind::RateReset,
    }
}

/// Builds the LAM/NAM event skeleton in deterministic (calculation time,
/// dictionary sequence) order (techspec LAM and NAM schedule tables):
///
/// - `IED` and `MD`, plus `PRD`/`TD` when the terms set them.
/// - The `PR` series `S(PRANX, PRCL, MD)` without the maturity element,
///   which the maturity event supersedes.
/// - With a nominal rate: the `IPCI` series to `IPCED` and the `IP` series
///   to maturity, minus the capitalization dates (see
///   [`interest_schedule`]: LAM lam24, NAM nam19 capitalizes at `IPCED`
///   alone). Also the `RR`/`RRF` series, where with `RRNXT` set the first
///   point after the status date is a fixed reset (lam14, nam13).
/// - The `SC` series `S(SCANX, SCCL, MD)` without the maturity element,
///   defined only when the scaling effect scales the notional or the
///   interest.
/// - The `IPCB` series, defined only for `IPCB = NTL`, unrolled from
///   `IPCBANX` to maturity without the maturity element.
/// - The `FP` fee series `S(FEANX, FECL, MD)` with the maturity element,
///   defined only for a non-zero `FER` (see [`fee_schedule`], SI-021).
pub(crate) fn schedule(
    c: &Conventions,
    ied: NaiveDateTime,
    terms: &ContractTerms,
) -> Result<Vec<Slot>, EngineError> {
    let mut slots = vec![
        Slot::at(Kind::InitialExchange, ied),
        Slot::at(Kind::Maturity, c.maturity),
    ];
    if let Some(prd) = terms.purchase_date {
        slots.push(Slot::at(Kind::Purchase, prd));
    }
    if let Some(td) = terms.termination_date {
        slots.push(Slot::at(Kind::Termination, td));
    }
    for timing in principal_redemption_schedule(c, terms)? {
        slots.push(Slot::timed(Kind::PrincipalRedemption, timing));
    }
    if terms.nominal_interest_rate.is_some() {
        let interest = interest_schedule(c, terms)?;
        for timing in interest.capitalization {
            slots.push(Slot::timed(Kind::InterestCapitalization, timing));
        }
        for timing in interest.payment {
            slots.push(Slot::timed(Kind::InterestPayment, timing));
        }
        for (reset, timing) in rate_reset_schedule(c, terms)? {
            slots.push(Slot::timed(rate_reset_kind(reset), timing));
        }
    }
    for timing in scaling_index_schedule(c, terms)? {
        slots.push(Slot::timed(Kind::ScalingIndexFixing, timing));
    }
    for timing in fee_schedule(c, ied, terms)? {
        slots.push(Slot::timed(Kind::FeePayment, timing));
    }
    for timing in interest_calculation_base_schedule(c, terms)? {
        slots.push(Slot::timed(Kind::InterestCalculationBaseFixing, timing));
    }
    slots.sort_by_key(|slot| (slot.calc, slot.kind.priority()));
    Ok(slots)
}
