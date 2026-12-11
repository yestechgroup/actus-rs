//! Sibling oracles: independent re-implementations of the stable contract
//! types outside the fixed-income family, for differential testing (v0.4,
//! #11). [`crate::oracle`] covers PAM, LAM, NAM and ANN; this module covers
//! CSH ([`csh`]), STK ([`stk`]), COM ([`com`]), SWPPV ([`swppv`]), SWAPS
//! ([`swaps`]), OPTNS and FUTUR ([`optns`]), FXOUT ([`fxout`]) and CAPFL
//! ([`capfl`]).
//!
//! ## Independence rules
//!
//! The rules of [`crate::oracle`] apply unchanged: every state transition,
//! payoff and schedule rule is implemented from the techspec text
//! (`vendor/actus/techspecs/actus-techspecs.tex`, sections "CSH: Cash",
//! "STK: Stock", "COM: Commodity", "FXOUT: Foreign Exchange Outright",
//! "SWPPV: Plain Vanilla Interest Rate Swap", "SWAPS: Swap", "CAPFL:
//! Cap-Floor", "OPTNS: Option" and "FUTUR: Future") and the documented
//! readings of `docs/spec-interpretations.md`. No
//! code is shared with `crates/actus-engine` and nothing imports
//! `actus_engine`. The siblings do share the fixed-point arithmetic and the
//! section 3 schedule, business day and year fraction utilities of
//! [`crate::oracle`], and SWAPS and CAPFL evaluate their legs and
//! underlying with the fixed-income oracle itself: both are oracle code, independent of the engine, and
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
//! - COM is the STK stream without dividends: one product per payoff.
//! - OPTNS and FUTUR subtract a strike or futures price from one
//!   observation (exact at money scale, the corpus prices carry at most
//!   two decimals) and multiply by the role sign: exact.
//! - FXOUT multiplies the observed rate by `NT2` (one truncating product,
//!   within `1e-9`) and subtracts it from `NT`.
//! - CAPFL takes the difference of two fixed-income oracle runs of its
//!   underlying, so its error is at most the sum of the two runs' errors,
//!   each within the fixed-income bound's absolute floor by the
//!   [`crate::oracle`] derivation.
//!
//! Every sibling error therefore stays far below the absolute floor of the
//! fixed-income bound, and the gates (`tests/differential_siblings.rs`)
//! keep that bound: `|engine - oracle| <= 1e-5 + 1e-8 x max(|engine|,
//! |oracle|)` per numeric quantity, with event types and times compared
//! exactly. The relative term covers the engine's 96-bit decimal rounding
//! as in [`crate::oracle`]; a single miscounted day in an accrual (2.7e-3
//! relative) or a wrong sign stays far outside it.

pub mod capfl;
pub mod com;
pub mod csh;
pub mod fxout;
pub mod optns;
pub mod stk;
pub mod swaps;
pub mod swppv;

use std::collections::BTreeMap;

use chrono::{Duration, NaiveDateTime, Timelike};
use rust_decimal::Decimal;

use actus_model::{ContractRole, ContractTerms, ContractType, EventType};

/// The contract types the sibling oracles evaluate, for the verification
/// tier table (`verification.toml`).
pub const COVERED_TYPES: [ContractType; 9] = [
    ContractType::Csh,
    ContractType::Stk,
    ContractType::Com,
    ContractType::Fxout,
    ContractType::Swppv,
    ContractType::Swaps,
    ContractType::Capfl,
    ContractType::Optns,
    ContractType::Futur,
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

/// Evaluates a contract of a [`COVERED_TYPES`] type independently of the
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
        ContractType::Com => com::evaluate(terms, observations),
        ContractType::Optns | ContractType::Futur => optns::evaluate(terms, observations),
        ContractType::Fxout => fxout::evaluate(terms, observations),
        ContractType::Capfl => capfl::evaluate(terms, observations),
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

/// `t + P` for an ISO 8601 settlement period `P` (`P<n>D`, `W`, `M` or `Y`,
/// with an optional ACTUS stub suffix, which a single period ignores),
/// then business-day shifted: the settlement time `XD + STD` of the OPTNS,
/// FUTUR and FXOUT schedules (SI-008, SI-009). Months and years roll with
/// the end-of-month convention; a zero period is `t` itself. Without a
/// period the settlement is at `t`, shifted.
pub(crate) fn settlement_time(
    terms: &ContractTerms,
    t: NaiveDateTime,
) -> Result<NaiveDateTime, String> {
    use actus_model::{
        BusinessDayConvention, Calendar, Cycle, CyclePeriod, CycleStub, EndOfMonthConvention,
    };
    let unshifted = match terms.settlement_period.as_deref() {
        None => t,
        Some(raw) => {
            let upper = raw.trim().to_ascii_uppercase();
            let body = upper
                .strip_prefix('P')
                .ok_or_else(|| format!("invalid settlementPeriod {raw}"))?;
            let digits: String = body.chars().take_while(char::is_ascii_digit).collect();
            let unit = &body[digits.len()..];
            let unit = ["L0", "L1", "S0", "S1"]
                .iter()
                .find_map(|stub| unit.strip_suffix(stub))
                .unwrap_or(unit);
            let n: u32 = digits
                .parse()
                .map_err(|_| format!("invalid settlementPeriod {raw}"))?;
            let months = |count: u32| -> Result<NaiveDateTime, String> {
                if count == 0 {
                    return Ok(t);
                }
                let cycle = Cycle::new(count, CyclePeriod::Month, CycleStub::Short, 0)
                    .map_err(|e| e.to_string())?;
                let eomc = terms
                    .end_of_month_convention
                    .unwrap_or(EndOfMonthConvention::Sd);
                Ok(crate::oracle::roll(t, 1, &cycle, eomc))
            };
            match unit {
                "D" => t + Duration::days(i64::from(n)),
                "W" => t + Duration::weeks(i64::from(n)),
                "M" => months(n)?,
                "Y" => months(n * 12)?,
                _ => return Err(format!("invalid settlementPeriod {raw}")),
            }
        }
    };
    Ok(crate::oracle::shift(
        unshifted,
        terms
            .business_day_convention
            .unwrap_or(BusinessDayConvention::Nos),
        terms.calendar.unwrap_or(Calendar::Nc),
    ))
}
