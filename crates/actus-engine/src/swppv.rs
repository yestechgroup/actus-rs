//! SWPPV: Plain Vanilla Interest Rate Swap (paper §7.12, sections 4
//! "Contract Composition" and 6 "Child Contract Observer").
//!
//! A plain vanilla swap exchanges fixed against floating interest on a common
//! notional over a common schedule. Two construction modes:
//!
//! - **Composed mode** (`contractStructure` set): the fixed `FIL` and floating
//!   `SEL` legs run through their own engines under the roles the parent role
//!   assigns, as in SWAPS, and congruent leg events always merge into one net
//!   event (net settlement). The net `IP` is
//!   `R(CNTRL) x NT x (IPNR_fixed - IPNR_float) x Y`, and congruent `IED`/`MD`
//!   legs net to zero for equal notionals.
//! - **Degenerate mode** (no `contractStructure`): the swap's own state
//!   machine on the parent terms, emitting `IPFX`/`IPFL` under
//!   `deliverySettlement = D` and one net `IP` otherwise.
//!
//! Parent role (dictionary Table 1): `RFL`/`RF` (and an unset role) carry
//! `+1`, `PFL`/`PF` carry `-1`. The swap holds no accrued state of its own in
//! composed mode; merged events report the parent's interest states.
//!
//! Spec readings (docs/spec-interpretations.md): the degenerate mode, `TD` and
//! the `IPFX`/`IPFL` extensions SI-005, SI-009; the composed mode and leg
//! roles SI-036; role sign SI-003; default anchors SI-037; the purchase
//! window SI-041; schedule elements by unshifted date SI-043.

use rust_decimal::Decimal;

use chrono::NaiveDateTime;

use actus_model::{
    BusinessDayConvention, Calendar, ContractReference, ContractReferenceRole, ContractRole,
    ContractTerms, ContractType, DayCountConvention, DeliverySettlement, EndOfMonthConvention,
    EventType,
};

use crate::ann::AnnEngine;
use crate::clm::ClmEngine;
use crate::common::{anchor_or_default, calculation_time, stub_series_unshifted};
use crate::daycount::{day_count_fraction, normalize_timestamp};
use crate::engine::{ContractEngine, EngineRegistry};
use crate::event::{sort_events, ContractEvent};
use crate::lam::LamEngine;
use crate::nam::NamEngine;
use crate::num::ck;
use crate::pam::PamEngine;
use crate::risk::RiskFactorProvider;
use crate::state::{ContractState, ContractStatus};
use crate::swaps::merge_congruent;
use crate::EngineError;

/// Implementation of the SWPPV contract type.
#[derive(Debug, Clone, Copy, Default)]
pub struct SwppvEngine;

impl ContractEngine for SwppvEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Swppv
    }

    /// Evaluates both legs (composed or degenerate), applies the parent role
    /// orientation and returns the net-settled event stream.
    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let parent_sign = parent_role_sign(terms.contract_role)?;
        let (first, second) = match &terms.contract_structure {
            Some(structure) => (
                clone_reference_leg(first_leg(structure)?)?,
                clone_reference_leg(second_leg(structure)?)?,
            ),
            None => return evaluate_native(terms, risk, parent_sign),
        };
        let mut stream = evaluate_leg(&first, leg_role(parent_sign, true), risk)?;
        stream.extend(evaluate_leg(&second, leg_role(parent_sign, false), risk)?);
        sort_events(&mut stream);
        let merged = merge_congruent(terms, stream)?;
        Ok(merged)
    }
}

/// The engines a child leg may route through (the SWPPV testbeds are
/// schedule-driven fixed income legs; the same registry as SWAPS).
fn leg_registry() -> EngineRegistry {
    let mut registry = EngineRegistry::new();
    registry.register(Box::new(PamEngine));
    registry.register(Box::new(LamEngine));
    registry.register(Box::new(NamEngine));
    registry.register(Box::new(AnnEngine));
    registry.register(Box::new(ClmEngine));
    registry
}

/// The first (fixed) leg reference: matched by the `FIL` role, else array
/// order (first entry = first leg), mirroring the SWAPS resolution.
fn first_leg(structure: &[ContractReference]) -> Result<&ContractReference, EngineError> {
    structure
        .iter()
        .find(|r| r.reference_role == Some(ContractReferenceRole::FirstLeg))
        .or_else(|| structure.first())
        .ok_or(EngineError::InvalidTransition(
            "contract structure needs a first leg reference".to_string(),
        ))
}

/// The second (floating) leg reference: matched by the `SEL` role, else the
/// second array entry, mirroring the SWAPS resolution.
fn second_leg(structure: &[ContractReference]) -> Result<&ContractReference, EngineError> {
    structure
        .iter()
        .find(|r| r.reference_role == Some(ContractReferenceRole::SecondLeg))
        .or_else(|| structure.get(1))
        .ok_or(EngineError::InvalidTransition(
            "contract structure needs a second leg reference".to_string(),
        ))
}

fn clone_reference_leg(reference: &ContractReference) -> Result<ContractTerms, EngineError> {
    reference
        .embedded_contract()
        .cloned()
        .ok_or(EngineError::InvalidTransition(
            "contract reference without an embedded contract object".to_string(),
        ))
}

/// Evaluates one child leg under an effective contract role (techspec
/// Example 14): the leg engine signs its payoffs and notional states from
/// `CNTRL`, so `RPA` reproduces the parent's `+1` orientation and `RPL` its
/// `-1` orientation. Both legs observe the same risk factor observer.
fn evaluate_leg(
    leg_terms: &ContractTerms,
    role: ContractRole,
    risk: &dyn RiskFactorProvider,
) -> Result<Vec<ContractEvent>, EngineError> {
    let mut leg = leg_terms.clone();
    leg.contract_role = Some(role);
    leg_registry().evaluate(&leg, risk)
}

/// The role sign of the parent swap (dictionary Table 1): `RF`/`RFL`
/// receive the fixed leg (`+1`), `PF`/`PFL` pay it (`-1`); an unset role
/// defaults to the receiving orientation.
fn parent_role_sign(role: Option<ContractRole>) -> Result<Decimal, EngineError> {
    match role {
        // `RF`/`PF` (receive/pay fixed) are the v1.4 dictionary swap roles
        // the testbed uses; `RFL`/`PFL` their first-leg spellings.
        Some(ContractRole::Rfl | ContractRole::Rf) | None => Ok(Decimal::ONE),
        Some(ContractRole::Pfl | ContractRole::Pf) => Ok(-Decimal::ONE),
        Some(other) => Err(EngineError::InvalidTransition(format!(
            "unsupported SWPPV contract role {other}"
        ))),
    }
}

/// The effective leg role for the parent role sign: `+1` evaluates the first
/// leg as `RPA` and the second as `RPL`, `-1` flips the assignment.
fn leg_role(parent_sign: Decimal, first: bool) -> ContractRole {
    let receive = parent_sign.is_sign_positive() == first;
    if receive {
        ContractRole::Rpa
    } else {
        ContractRole::Rpl
    }
}

/// The kinds of the native (degenerate mode) SWPPV event stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    InitialExchange,
    /// Fixed leg interest (`IPFX`, delivery settlement `D`).
    FixedLeg,
    /// Floating leg interest (`IPFL`, delivery settlement `D`).
    FloatingLeg,
    /// Net interest (`IP`, cash settlement `S`).
    NetInterest,
    RateReset,
    Purchase,
    Termination,
    Maturity,
}

impl Kind {
    fn event_type(self) -> EventType {
        match self {
            Kind::InitialExchange => EventType::InitialExchange,
            Kind::FixedLeg => EventType::InterestPaymentFixedLeg,
            Kind::FloatingLeg => EventType::InterestPaymentFloatingLeg,
            Kind::NetInterest => EventType::InterestPayment,
            Kind::RateReset => EventType::RateResetVariable,
            Kind::Purchase => EventType::Purchase,
            Kind::Termination => EventType::Termination,
            Kind::Maturity => EventType::Maturity,
        }
    }
}

/// Degenerate mode (no `contractStructure`): the swap's own state machine
/// (techspec SWPPV, l. 2107-2240, with the testbed readings of SI-009).
///
/// States: the signed notional `Nt = sgn x NT` from `IED`, the floating
/// rate `Ipnr` (from `nominalInterestRate2`, reset by `RR`), and the two
/// leg accruals. Every event first accrues `Y x IPNR x NT` on the fixed
/// leg and `Y x Ipnr x NT` on the floating leg.
///
/// - Interest dates `S(IPANX, IPCL, MD)` (the maturity included; `IPANX`
///   defaults to `IED + IPCL`, SI-037): under
///   `deliverySettlement = D` they emit `IPFX` paying `sgn x` the fixed
///   accrual, then `IPFL` paying `-sgn x` the floating accrual; otherwise
///   one net `IP` paying `sgn x (fixed - floating)`.
/// - `RR` on `S(RRANX, RRCL, MD)` without the maturity (`RRANX` defaults
///   to `IED + RRCL`, SI-037; the anchor alone without a cycle):
///   `Ipnr = RRMLT x O(RRMO, t) + RRSP`. Without a reset anchor or cycle
///   and with `RRMO` set, the rate resets on every interest date from `IED`.
/// - `MD` pays nothing and zeroes the notional; the rate is kept.
/// - Events emit on the business-day-shifted date and accrue and observe
///   at the calculation time of section 3.4 (the unshifted date under
///   `CS*` conventions).
/// - `PRD` pays `-sgn x PPRD`; events before it, and those at its time
///   that precede it in the sequence, are not reported (SI-041).
/// - `TD` pays the unsigned `PTD`, ends the contract and zeroes the
///   notional and the accruals.
/// - The reported accrued interest is the signed fixed-leg accrual.
fn evaluate_native(
    terms: &ContractTerms,
    risk: &dyn RiskFactorProvider,
    sgn: Decimal,
) -> Result<Vec<ContractEvent>, EngineError> {
    let ied = terms
        .initial_exchange_date
        .map(normalize_timestamp)
        .ok_or(EngineError::MissingAttribute("initialExchangeDate"))?;
    let maturity = terms
        .maturity_date
        .map(normalize_timestamp)
        .ok_or(EngineError::MissingAttribute("maturityDate"))?;
    let notional = terms
        .notional_principal
        .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?;
    let fixed_rate = terms
        .nominal_interest_rate
        .ok_or(EngineError::MissingAttribute("nominalInterestRate"))?;
    let dcc = terms
        .day_count_convention
        .unwrap_or(DayCountConvention::A365);
    let eomc = terms
        .end_of_month_convention
        .unwrap_or(EndOfMonthConvention::Sd);
    let bdc = terms
        .business_day_convention
        .unwrap_or(BusinessDayConvention::Nos);
    let cal = terms.calendar.unwrap_or(Calendar::Nc);
    let code = terms.market_object_code_of_rate_reset.as_deref();
    let t0 = ContractState::initial(terms).status_date;
    let delivered = terms.delivery_settlement == Some(DeliverySettlement::D);

    // The initial floating rate: `IPNR2`, else `RRNXT`, else the rate
    // observed at `IED`, else the fixed rate.
    let initial_floating = terms
        .nominal_interest_rate2
        .or(terms.next_reset_rate)
        .or_else(|| code.and_then(|c| risk.rate(c, ied)))
        .unwrap_or(fixed_rate);

    // (emission time, calculation time, kind): section 3.4 emits on the
    // shifted date and calculates on the unshifted one under `CS*`.
    let mut slots: Vec<(NaiveDateTime, NaiveDateTime, Kind)> =
        vec![(ied, ied, Kind::InitialExchange)];
    // Schedule elements are identified by their unshifted dates: the
    // element at `IED` opens the first period and is no event, whatever a
    // shift does to it (SI-043). An unset anchor defaults to `IED + IPCL`
    // (SI-037).
    let ip_cycle = terms.cycle_of_interest_payment.as_ref();
    let interest_dates: Vec<(NaiveDateTime, NaiveDateTime)> = match (
        anchor_or_default(
            terms
                .cycle_anchor_date_of_interest_payment
                .map(normalize_timestamp),
            ip_cycle,
            ied,
            eomc,
        )?,
        ip_cycle,
    ) {
        (Some(anchor), Some(cycle)) => {
            stub_series_unshifted(anchor, cycle, maturity, eomc, bdc, cal)?
        }
        (Some(anchor), None) => vec![(anchor, anchor), (maturity, maturity)],
        (None, _) => vec![(maturity, maturity)],
    };
    let mut interest_dates: Vec<(NaiveDateTime, NaiveDateTime)> = interest_dates
        .into_iter()
        .filter(|(unshifted, _)| *unshifted > ied && *unshifted <= maturity)
        .map(|(unshifted, emit)| (calculation_time(bdc, unshifted, emit), emit))
        .collect();
    interest_dates.dedup_by_key(|(calc, _)| *calc);
    for (calc, emit) in &interest_dates {
        if delivered {
            slots.push((*emit, *calc, Kind::FixedLeg));
            slots.push((*emit, *calc, Kind::FloatingLeg));
        } else {
            slots.push((*emit, *calc, Kind::NetInterest));
        }
    }
    let rr_cycle = terms.cycle_of_rate_reset.as_ref();
    let reset_dates: Vec<(NaiveDateTime, NaiveDateTime)> = match (
        anchor_or_default(
            terms
                .cycle_anchor_date_of_rate_reset
                .map(normalize_timestamp),
            rr_cycle,
            ied,
            eomc,
        )?,
        rr_cycle,
    ) {
        (Some(anchor), Some(cycle)) => {
            stub_series_unshifted(anchor, cycle, maturity, eomc, bdc, cal)?
        }
        (Some(anchor), None) => vec![(anchor, anchor)],
        // No reset schedule: reset on every interest date from `IED` when
        // a rate market object is named.
        (None, _) if code.is_some() => std::iter::once((ied, ied))
            .chain(interest_dates.iter().copied())
            .collect(),
        (None, _) => Vec::new(),
    };
    for (unshifted, emit) in reset_dates {
        if unshifted >= ied && unshifted < maturity {
            let calc = calculation_time(bdc, unshifted, emit);
            slots.push((emit, calc, Kind::RateReset));
        }
    }
    let purchase = terms.purchase_date.map(normalize_timestamp);
    if let Some(prd) = purchase {
        slots.push((prd, prd, Kind::Purchase));
    }
    let termination = terms
        .termination_date
        .map(normalize_timestamp)
        .filter(|td| *td < maturity);
    match termination {
        Some(td) => {
            slots.retain(|(emit, _, _)| *emit <= td);
            slots.push((td, td, Kind::Termination));
        }
        None => slots.push((maturity, maturity, Kind::Maturity)),
    }
    // Stable: same-day IPFX before IPFL (SI-005).
    slots.sort_by_key(|(emit, _, kind)| (*emit, kind.event_type().priority()));

    let mut state = ContractState::initial(terms);
    let mut floating_rate = initial_floating;
    let mut fixed_accrued = Decimal::ZERO;
    let mut floating_accrued = Decimal::ZERO;
    let mut notional_state = Decimal::ZERO;
    let mut sd = ied;
    let mut events = Vec::new();
    for (emit, t, kind) in slots {
        // Accrue both legs up to the calculation time (nothing before `IED`).
        if kind != Kind::InitialExchange && t > sd {
            let yf = day_count_fraction(sd, t, dcc)?;
            fixed_accrued = (ck(fixed_accrued) + ck(yf) * fixed_rate * notional).get()?;
            floating_accrued = (ck(floating_accrued) + ck(yf) * floating_rate * notional).get()?;
            sd = t;
        }
        let payoff = match kind {
            Kind::InitialExchange => {
                notional_state = (ck(sgn) * notional).get()?;
                floating_rate = initial_floating;
                sd = t;
                Decimal::ZERO
            }
            Kind::FixedLeg => {
                let payoff = (ck(sgn) * fixed_accrued).get()?;
                fixed_accrued = Decimal::ZERO;
                payoff
            }
            Kind::FloatingLeg => {
                let payoff = (-ck(sgn) * floating_accrued).get()?;
                floating_accrued = Decimal::ZERO;
                payoff
            }
            Kind::NetInterest => {
                let payoff = (ck(sgn) * (ck(fixed_accrued) - floating_accrued)).get()?;
                fixed_accrued = Decimal::ZERO;
                floating_accrued = Decimal::ZERO;
                payoff
            }
            Kind::RateReset => {
                let code =
                    code.ok_or(EngineError::MissingAttribute("marketObjectCodeOfRateReset"))?;
                let observed = risk.rate(code, t).ok_or(EngineError::RiskFactorMissing {
                    code: code.to_string(),
                    at: t.to_string(),
                })?;
                let multiplier = terms.rate_multiplier.unwrap_or(Decimal::ONE);
                let spread = terms.rate_spread.unwrap_or(Decimal::ZERO);
                floating_rate = (ck(observed) * multiplier + spread).get()?;
                Decimal::ZERO
            }
            Kind::Purchase => {
                let price = terms
                    .price_at_purchase_date
                    .ok_or(EngineError::MissingAttribute("priceAtPurchaseDate"))?;
                (-ck(sgn) * price).get()?
            }
            Kind::Termination => {
                let price = terms
                    .price_at_termination_date
                    .ok_or(EngineError::MissingAttribute("priceAtTerminationDate"))?;
                notional_state = Decimal::ZERO;
                fixed_accrued = Decimal::ZERO;
                floating_accrued = Decimal::ZERO;
                state.contract_status = ContractStatus::Terminated;
                price
            }
            Kind::Maturity => {
                notional_state = Decimal::ZERO;
                fixed_accrued = Decimal::ZERO;
                floating_accrued = Decimal::ZERO;
                state.contract_status = ContractStatus::Matured;
                Decimal::ZERO
            }
        };
        state.status_date = t;
        state.notional_principal = notional_state;
        state.nominal_interest_rate = floating_rate;
        state.accrued_interest = (ck(sgn) * fixed_accrued).get()?;
        // The purchase window (SI-041): events before the purchase, and
        // those at its time that precede `PRD` in the sequence, settle with
        // the seller.
        let rank = kind.event_type().priority();
        let reported = emit > t0
            && purchase.is_none_or(|prd| {
                emit > prd || (emit == prd && rank >= EventType::Purchase.priority())
            });
        if reported {
            events.push(ContractEvent {
                event_type: kind.event_type(),
                time: emit,
                payoff,
                currency: terms.currency.clone(),
                state: state.clone(),
            });
        }
    }
    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::StateProvider;
    use crate::state::ContractStatus;
    use actus_model::EventType;
    use chrono::NaiveDateTime;
    use rust_decimal_macros::dec;
    use serde_json::json;
    use std::str::FromStr;

    use DayCountConvention as Dcc;

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    /// The degenerate golden: 1Y, four quarterly IP periods, NT 10M, fixed
    /// 3% vs flat float observations 2.5%, 30E360 (each quarter is exactly
    /// 0.25) — net +12,500 per period for the RFL parent.
    fn golden() -> ContractTerms {
        terms(json!({
            "contractType": "SWPPV",
            "contractID": "swppv01",
            "contractRole": "RFL",
            "currency": "USD",
            "statusDate": "2024-12-31T00:00:00",
            "contractDealDate": "2024-12-31T00:00:00",
            "initialExchangeDate": "2025-01-01T00:00:00",
            "maturityDate": "2026-01-01T00:00:00",
            "notionalPrincipal": "10000000",
            "nominalInterestRate": "0.03",
            "cycleAnchorDateOfInterestPayment": "2025-01-01T00:00:00",
            "cycleOfInterestPayment": "P3ML0",
            "dayCountConvention": "30E360",
            "marketObjectCodeOfRateReset": "USD-SOFR"
        }))
    }

    fn flat_float_risk() -> StateProvider {
        StateProvider::new().with_rate("USD-SOFR", t("2025-01-01T00:00:00"), dec!(0.025))
    }

    #[test]
    fn golden_nets_twelve_thousand_five_hundred_per_quarter() {
        let events = SwppvEngine
            .evaluate(&golden(), &flat_float_risk())
            .expect("events");
        let ips: Vec<(NaiveDateTime, Decimal)> = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestPayment)
            .map(|e| (e.time, e.payoff))
            .collect();
        assert_eq!(
            ips,
            vec![
                (t("2025-04-01T00:00:00"), dec!(12500)),
                (t("2025-07-01T00:00:00"), dec!(12500)),
                (t("2025-10-01T00:00:00"), dec!(12500)),
                (t("2026-01-01T00:00:00"), dec!(12500)),
            ]
        );
        // IED + the four net IPs + the four zero-payoff resets (at IED and
        // on the interest dates before the maturity) + MD. The interest
        // schedule anchored at IED has no zero-accrual IP at IED.
        assert_eq!(events.len(), 10);
        assert!(events
            .iter()
            .filter(|e| e.event_type == EventType::RateResetVariable)
            .all(|e| e.payoff.is_zero()));
    }

    #[test]
    fn no_principal_exchange_invariant_holds() {
        let events = SwppvEngine
            .evaluate(&golden(), &flat_float_risk())
            .expect("events");
        for event in &events {
            if event.event_type != EventType::InterestPayment {
                assert_eq!(
                    event.payoff,
                    Decimal::ZERO,
                    "non-IP event {} at {}",
                    event.event_type,
                    event.time
                );
            }
        }
        let ied = events
            .iter()
            .find(|e| e.event_type == EventType::InitialExchange)
            .expect("IED");
        assert_eq!(ied.time, t("2025-01-01T00:00:00"));
        let md = events.last().expect("MD");
        assert_eq!(md.event_type, EventType::Maturity);
        assert_eq!(md.state.contract_status, ContractStatus::Matured);
    }

    #[test]
    fn pay_fixed_orientation_flips_the_net_payoff() {
        let mut swap = golden();
        swap.contract_role = Some(ContractRole::Pfl);
        let events = SwppvEngine
            .evaluate(&swap, &flat_float_risk())
            .expect("events");
        let ips: Vec<Decimal> = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestPayment)
            .map(|e| e.payoff)
            .collect();
        assert_eq!(
            ips,
            vec![dec!(-12500), dec!(-12500), dec!(-12500), dec!(-12500)]
        );
    }

    #[test]
    fn unobserved_float_rate_reports_the_risk_factor() {
        let error = SwppvEngine
            .evaluate(&golden(), &StateProvider::new())
            .unwrap_err();
        assert!(matches!(error, EngineError::RiskFactorMissing { .. }));
    }

    #[test]
    fn composed_structure_nets_congruent_leg_events() {
        // Two PAM legs, equal notionals 1000, quarterly 30E360, fixed rates
        // 10% vs 4% -> net +15 per quarter for the RFL parent; the principal
        // exchanges cancel.
        let raw = json!({
            "contractType": "SWPPV",
            "contractRole": "RFL",
            "currency": "USD",
            "statusDate": "2012-12-30T00:00:00",
            "contractStructure": [
                {
                    "object": {
                        "contractType": "PAM",
                        "contractID": "leg1",
                        "contractRole": "RPA",
                        "initialExchangeDate": "2013-01-01T00:00:00",
                        "statusDate": "2012-12-30T00:00:00",
                        "notionalPrincipal": "1000",
                        "nominalInterestRate": "0.1",
                        "dayCountConvention": "30E360",
                        "maturityDate": "2014-01-01T00:00:00",
                        "cycleAnchorDateOfInterestPayment": "2013-01-01T00:00:00",
                        "cycleOfInterestPayment": "P3ML0"
                    },
                    "referenceType": "CNT",
                    "referenceRole": "FIL"
                },
                {
                    "object": {
                        "contractType": "PAM",
                        "contractID": "leg2",
                        "contractRole": "RPA",
                        "initialExchangeDate": "2013-01-01T00:00:00",
                        "statusDate": "2012-12-30T00:00:00",
                        "notionalPrincipal": "1000",
                        "nominalInterestRate": "0.04",
                        "dayCountConvention": "30E360",
                        "maturityDate": "2014-01-01T00:00:00",
                        "cycleAnchorDateOfInterestPayment": "2013-01-01T00:00:00",
                        "cycleOfInterestPayment": "P3ML0"
                    },
                    "referenceType": "CNT",
                    "referenceRole": "SEL"
                }
            ]
        });
        let events = SwppvEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("events");
        let ips: Vec<Decimal> = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestPayment)
            .map(|e| e.payoff)
            .collect();
        assert_eq!(
            ips,
            vec![Decimal::ZERO, dec!(15), dec!(15), dec!(15), dec!(15)]
        );
        for event in &events {
            if event.event_type != EventType::InterestPayment {
                assert_eq!(event.payoff, Decimal::ZERO);
            }
        }
        // IED (net 0), 5 net IPs, MD (net 0).
        assert_eq!(events.len(), 7);
    }

    #[test]
    fn missing_structure_and_attributes_are_reported() {
        let error = SwppvEngine
            .evaluate(
                &terms(json!({"contractType": "SWPPV", "contractRole": "RFL"})),
                &StateProvider::new(),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            EngineError::MissingAttribute("initialExchangeDate")
        ));

        let error = SwppvEngine
            .evaluate(
                &terms(json!({
                    "contractType": "SWPPV",
                    "contractRole": "RFL",
                    "initialExchangeDate": "2025-01-01T00:00:00"
                })),
                &StateProvider::new(),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            EngineError::MissingAttribute("maturityDate")
        ));
    }

    #[test]
    fn unsupported_parent_role_is_reported() {
        let mut swap = golden();
        swap.contract_role = Some(ContractRole::Rpa);
        let error = SwppvEngine.evaluate(&swap, &flat_float_risk()).unwrap_err();
        assert!(matches!(error, EngineError::InvalidTransition(_)));
    }

    #[test]
    fn degenerate_float_leg_defaults_to_the_fixed_rate_without_market_object() {
        let mut swap = golden();
        swap.market_object_code_of_rate_reset = None;
        swap.next_reset_rate = Some(dec!(0.02));
        let events = SwppvEngine
            .evaluate(&swap, &StateProvider::new())
            .expect("events");
        let ips: Vec<Decimal> = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestPayment)
            .map(|e| e.payoff)
            .collect();
        // fixed 3% vs float 2%: 10M x 0.01 x 0.25 = 25,000 per quarter.
        assert_eq!(
            ips,
            vec![dec!(25000), dec!(25000), dec!(25000), dec!(25000)]
        );
    }

    /// Section 3.4: interest dates emit on the shifted business day under
    /// every convention; `CS*` accrues to the unshifted date, `SC*` to the
    /// shifted one. 2025-03-01 is a Saturday (Monday 2025-03-03).
    #[test]
    fn interest_dates_emit_shifted_and_calculate_per_convention() {
        let first_ip = |bdc: &str| {
            let mut swap = golden();
            swap.cycle_anchor_date_of_interest_payment = Some(t("2025-03-01T00:00:00"));
            swap.calendar = Some(Calendar::Mf);
            swap.business_day_convention = Some(BusinessDayConvention::from_str(bdc).unwrap());
            let events = SwppvEngine
                .evaluate(&swap, &flat_float_risk())
                .expect("events");
            let ip = events
                .iter()
                .find(|e| e.event_type == EventType::InterestPayment)
                .expect("IP");
            (ip.time, ip.payoff.round_dp(6))
        };
        // 10M x (3% - 2.5%) x 60/360 respectively 62/360.
        assert_eq!(
            first_ip("CSF"),
            (t("2025-03-03T00:00:00"), dec!(8333.333333))
        );
        assert_eq!(
            first_ip("SCF"),
            (t("2025-03-03T00:00:00"), dec!(8611.111111))
        );
    }

    /// The interest element at `IED` opens the first period and is no
    /// event even when a shift moves it: 2025-01-04 is a Saturday, `SCF`
    /// would move it to Monday 2025-01-06.
    #[test]
    fn the_shifted_initial_exchange_element_is_no_interest_event() {
        let mut swap = golden();
        swap.initial_exchange_date = Some(t("2025-01-04T00:00:00"));
        swap.cycle_anchor_date_of_interest_payment = Some(t("2025-01-04T00:00:00"));
        swap.calendar = Some(Calendar::Mf);
        swap.business_day_convention = Some(BusinessDayConvention::Scf);
        let events = SwppvEngine
            .evaluate(&swap, &flat_float_risk())
            .expect("events");
        let ip = events
            .iter()
            .find(|e| e.event_type == EventType::InterestPayment)
            .expect("IP");
        // 2025-04-04 is a Friday: one full quarter, 10M x 0.5% x 0.25.
        assert_eq!(ip.time, t("2025-04-04T00:00:00"));
        assert_eq!(ip.payoff, dec!(12500));
    }

    /// The purchase window (SI-041): an interest payment at the purchase
    /// time precedes `PRD` in the sequence and settles with the seller.
    #[test]
    fn events_at_the_purchase_time_before_prd_are_not_reported() {
        let mut swap = golden();
        swap.purchase_date = Some(t("2025-04-01T00:00:00"));
        swap.price_at_purchase_date = Some(dec!(100));
        let events = SwppvEngine
            .evaluate(&swap, &flat_float_risk())
            .expect("events");
        assert_eq!(events[0].event_type, EventType::Purchase);
        assert_eq!(events[0].time, t("2025-04-01T00:00:00"));
        assert_eq!(events[0].payoff, dec!(-100));
        assert!(events
            .iter()
            .all(|e| e.time > t("2025-04-01T00:00:00") || e.event_type == EventType::Purchase));
    }

    /// Techspec SWPPV `IP` and `RR` rows: `s = IED + IPCL` and
    /// `s = IED + RRCL` when the anchors are unset (SI-037); the reset
    /// cycle is honoured, not replaced by the interest dates.
    #[test]
    fn degenerate_anchors_default_to_ied_plus_cycle() {
        let mut swap = golden();
        swap.cycle_anchor_date_of_interest_payment = None;
        swap.cycle_of_rate_reset = Some("P6ML1".parse().expect("cycle"));
        let risk = flat_float_risk().with_rate("USD-SOFR", t("2025-06-01T00:00:00"), dec!(0.035));
        let events = SwppvEngine.evaluate(&swap, &risk).expect("events");
        let of_type = |event_type: EventType| -> Vec<(NaiveDateTime, Decimal)> {
            events
                .iter()
                .filter(|e| e.event_type == event_type)
                .map(|e| (e.time, e.payoff))
                .collect()
        };
        assert_eq!(
            of_type(EventType::RateResetVariable),
            [(t("2025-07-01T00:00:00"), Decimal::ZERO)]
        );
        // Fixed 3 % against 2.5 %, then against 3.5 % from the July reset.
        assert_eq!(
            of_type(EventType::InterestPayment),
            [
                (t("2025-04-01T00:00:00"), dec!(12500)),
                (t("2025-07-01T00:00:00"), dec!(12500)),
                (t("2025-10-01T00:00:00"), dec!(-12500)),
                (t("2026-01-01T00:00:00"), dec!(-12500)),
            ]
        );
    }

    /// Documents the day count choice of the golden test: 30E360 makes each
    /// quarterly period exactly 0.25.
    #[test]
    fn golden_quarters_are_exact_quarters() {
        let y = crate::daycount::day_count_fraction(
            t("2025-01-01T00:00:00"),
            t("2025-04-01T00:00:00"),
            Dcc::from_str("30E360").unwrap(),
        )
        .unwrap();
        assert_eq!(y, dec!(0.25));
    }
}
