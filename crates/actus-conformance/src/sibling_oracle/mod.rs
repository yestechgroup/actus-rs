//! Sibling oracles: independent re-implementations of the stable contract
//! types outside the fixed-income family, for differential testing (v0.4,
//! #11). [`crate::oracle`] covers PAM, LAM, NAM and ANN; this module covers
//! CSH ([`csh`]), STK ([`stk`]), SWPPV ([`swppv`]) and SWAPS ([`swaps`]).
//!
//! ## Independence rules
//!
//! The rules of [`crate::oracle`] apply unchanged: every state transition,
//! payoff and schedule rule is implemented from the techspec text
//! (`vendor/actus/techspecs/actus-techspecs.tex`, sections "CSH: Cash",
//! "STK: Stock", "SWPPV: Plain Vanilla Interest Rate Swap" and "SWAPS:
//! Swap") and the documented readings of `docs/spec-interpretations.md`. No
//! code is shared with `crates/actus-engine` and nothing imports
//! `actus_engine`. The siblings do share the fixed-point arithmetic and the
//! section 3 schedule, business day and year fraction utilities of
//! [`crate::oracle`], and SWAPS evaluates its legs with the fixed-income
//! oracle itself: both are oracle code, independent of the engine, and
//! already gated against it.
//!
//! ## Numerical regime and comparison bound
//!
//! The siblings use the fixed point scales of [`crate::oracle`]: money at
//! 1e-9, rates, quantities and year fractions at 1e-18, every operation
//! truncating toward zero.
//!
//! - CSH performs no arithmetic beyond the role sign: its results are exact
//!   conversions of the terms (at most 1e-9 below a terms value with more
//!   than nine decimals; the corpus carries two).
//! - STK multiplies one per-unit amount by the quantity `QT` (one
//!   truncating money-scale product per event), so each payoff is within
//!   one money ulp, `1e-9`, of the exact value.
//! - SWPPV accrues each leg as `Y x r x NT` per event (three truncating
//!   operations, as the fixed-income `interest`), and an interest payment
//!   pays the sum of at most the accruals since the last payment. The
//!   corpus bounds a contract at 48 months, monthly interest and resets and
//!   one purchase or termination, so at most about 150 slots, and the
//!   accrual between two payments sums at most three pieces: the payoff
//!   error stays below `3 x 3 x 1e-9 = 9e-9`, and the rates are exact
//!   affine maps of the observations (`RRMLT x O + RRSP`, one rate-scale
//!   truncation). No state compounds: a swap's notional is constant.
//! - SWAPS re-uses the leg oracle and its bound unchanged; the merge of
//!   congruent events in single settlement only adds two leg values
//!   (exact).
//!
//! Every sibling error therefore stays far below the absolute floor of the
//! fixed-income bound, and the gates (`tests/differential_siblings.rs`)
//! keep that bound: `|engine - oracle| <= 1e-5 + 1e-8 x max(|engine|,
//! |oracle|)` per numeric quantity, with event types and times compared
//! exactly. The relative term covers the engine's 96-bit decimal rounding
//! as in [`crate::oracle`]; a single miscounted day in an accrual (2.7e-3
//! relative) or a wrong sign stays far outside it.

pub mod csh;
pub mod stk;
pub mod swaps;
pub mod swppv;

use std::collections::BTreeMap;

use chrono::{Duration, NaiveDateTime, Timelike};
use rust_decimal::Decimal;

use actus_model::{ContractRole, ContractTerms, ContractType, EventType};

/// The contract types the sibling oracles evaluate, for the verification
/// tier table (`verification.toml`).
pub const COVERED_TYPES: [ContractType; 4] = [
    ContractType::Csh,
    ContractType::Stk,
    ContractType::Swppv,
    ContractType::Swaps,
];

/// One externally observed event `O^ev`: time, event type and the observed
/// unsigned value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedEvent {
    /// Observation time, as given (a `23:59:59` time is normalised by the
    /// oracles).
    pub time: NaiveDateTime,
    /// Observed event type.
    pub event_type: EventType,
    /// Observed value `f(e)`.
    pub value: Decimal,
}

/// The observed inputs of one sibling evaluation (techspec section "Risk
/// Factor Observer"): the risk factor series by market object code, read as
/// step functions, the observed events, and the analysis horizon `tmax`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Observations {
    /// Observation series by market object code, each ascending by time.
    pub series: BTreeMap<String, Vec<(NaiveDateTime, Decimal)>>,
    /// Observed events, in any order.
    pub events: Vec<ObservedEvent>,
    /// The analysis horizon `tmax` (a testbed case's `to`).
    pub horizon: Option<NaiveDateTime>,
}

impl Observations {
    /// The series of `code`, empty when none is observed.
    #[must_use]
    pub fn series_of(&self, code: &str) -> &[(NaiveDateTime, Decimal)] {
        self.series.get(code).map_or(&[], Vec::as_slice)
    }

    /// The step-function observation of `code` at `at`: the latest point at
    /// or before `at`, if any.
    #[must_use]
    pub fn observe(&self, code: &str, at: NaiveDateTime) -> Option<Decimal> {
        crate::oracle::observe(self.series_of(code), code, at).ok()
    }
}

/// One sibling oracle event: event type, emission time, payoff and the
/// post-event `NT`/`IPNR`/`IPAC` states, in the fixed point scales of
/// [`crate::oracle`] (money 1e-9, rate 1e-18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiblingEvent {
    /// Event type.
    pub event_type: EventType,
    /// Emission time.
    pub time: NaiveDateTime,
    /// Payoff, money fixed point, role-signed.
    pub payoff: i128,
    /// Post-event notional principal, money fixed point.
    pub notional: i128,
    /// Post-event nominal interest rate, rate fixed point.
    pub rate: i128,
    /// Post-event accrued interest, money fixed point.
    pub accrued: i128,
}

/// Evaluates a CSH, STK, SWPPV or SWAPS contract independently of the
/// engine.
///
/// # Errors
/// A description of the first term or observation outside the oracle scope.
pub fn evaluate(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    match terms.contract_type {
        ContractType::Csh => csh::evaluate(terms, observations),
        ContractType::Stk => stk::evaluate(terms, observations),
        ContractType::Swppv => swppv::evaluate(terms, observations),
        ContractType::Swaps => swaps::evaluate(terms, observations),
        other => Err(format!("sibling oracle scope excludes {other}")),
    }
}

/// The contract role sign `R(CNTRL)` (techspec table `tbl:cntrl`, with the
/// SI-003 readings for the dictionary roles the table lacks: `RF` signs
/// like `RFL`, `PF` like `PFL`, and an unset role is `+1`).
pub(crate) fn role_sign(role: Option<ContractRole>) -> i128 {
    match role {
        Some(
            ContractRole::Rpl
            | ContractRole::Pfl
            | ContractRole::Pf
            | ContractRole::Sel
            | ContractRole::Udlm,
        ) => -1,
        Some(
            ContractRole::Rpa
            | ContractRole::Rfl
            | ContractRole::Rf
            | ContractRole::Buy
            | ContractRole::Col
            | ContractRole::Cno
            | ContractRole::Udl
            | ContractRole::Udlp,
        )
        | None => 1,
    }
}

/// The techspec section "Date/Time" midnight rule: `23:59:59` denotes the
/// midnight that ends the day.
pub(crate) fn normalized(t: NaiveDateTime) -> NaiveDateTime {
    if (t.hour(), t.minute(), t.second()) == (23, 59, 59) {
        t.date().and_hms_opt(0, 0, 0).unwrap_or(t) + Duration::days(1)
    } else {
        t
    }
}

/// The status date `t0` of the terms, normalised.
pub(crate) fn status_date(terms: &ContractTerms) -> Result<NaiveDateTime, String> {
    terms
        .status_date
        .map(normalized)
        .ok_or_else(|| "statusDate required".to_string())
}

/// Orders events by time and dictionary sequence (techspec section "Event
/// Sequence"); events of equal keys keep their construction order.
pub(crate) fn sort_by_sequence(events: &mut [SiblingEvent]) {
    events.sort_by_key(|event| (event.time, event.event_type.priority()));
}
