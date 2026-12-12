//! TRSWP: total return swap — **preview reading (tier C)**.
//!
//! Dictionary v1.4 lists `totalReturnSwap` (`TRSWP`) in the taxonomy only: "a
//! swap agreement in which one party makes payments based on a set rate,
//! either fixed or variable, while the other party makes payments based on
//! the return of an underlying asset, which includes both the income it
//! generates and any capital gains", with no status, terms, matrix, techspec
//! section or testbed. This engine reads it as a swap of two legs:
//!
//! - **Funding leg.** The `FIL` entry of `contractStructure` (else the first
//!   embedded contract): a PAM, LAM, LAX, NAM, ANN, PBN, ANX or NAX evaluated
//!   by its own engine, paid by the total return receiver (the leg runs as
//!   `RPL` for a `+1` parent, as SWAPS orients its second leg). No principal
//!   changes hands: its `IED`, `PR`, `PI`, `MD`, `PRD` and `TD` events are
//!   dropped, its interest and fees are kept.
//! - **Return leg.** The `UDL` entry (else the other entry): a market object
//!   whose series is read as a total return index `I` (income reinvested, so
//!   it carries both income and capital gains). On each reset date, the
//!   funding leg's `IP` dates and its maturity, an `IP` pays
//!   `sgn x Nt x (I(t_i) / I(t_{i-1}) - 1)` from the funding leg's `IED`,
//!   with `Nt` the swap's `notionalPrincipal` and `I` the level the risk
//!   factor observer reports. A reset before the first observation pays
//!   nothing; the first observed level (at `IED` or a reset) is the base.
//! - **Settlement.** `deliverySettlement = S` nets same-day `IP` events into
//!   one (SWAPS's congruent merge); `D` (default) pays them gross. A
//!   zero-payoff `MD` closes the swap.
//! - A status date after the funding leg's `IED` is rejected: the return of
//!   the running period would need an index level the preview does not take.
//!
//! Contract role sign per [`contract_role_sign`]: the total return receiver
//! (`RPA`) `+1`, the payer (`RPL`) `-1`.
//!
//! Spec readings (docs/spec-interpretations.md): SI-057.

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::enums::{ContractReferenceRole, DeliverySettlement};
use actus_model::{ContractReference, ContractTerms, ContractType, EventType};

use crate::common::contract_role_sign;
use crate::composition::{
    check_bond, embedded, evaluate_child, structure, swap_leg_role, LEG_TYPES,
};
use crate::credit_enhancement::{event_state, terminal_state};
use crate::daycount::normalize_timestamp;
use crate::engine::ContractEngine;
use crate::event::{sort_events, ContractEvent};
use crate::mar::value_code;
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::state::{ContractState, ContractStatus};
use crate::swaps::merge_congruent;
use crate::EngineError;

/// Implementation of the TRSWP contract type (preview reading, SI-057).
#[derive(Debug, Clone, Copy, Default)]
pub struct TrswpEngine;

impl ContractEngine for TrswpEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Trswp
    }

    /// Evaluates the funding leg, the index return on its reset dates, and
    /// settles them gross or net.
    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let (funding, asset) = legs(terms)?;
        let funding_terms = embedded(funding, "funding leg")?;
        check_bond(funding_terms, "TRSWP")?;
        let code = value_code(asset)?;
        let notional = terms
            .notional_principal
            .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?;
        let issue = funding_terms
            .initial_exchange_date
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute("initialExchangeDate"))?;
        if ContractState::initial(terms).status_date > issue {
            return Err(EngineError::InvalidTransition(
                "a TRSWP is evaluated from its funding leg's initial exchange: the status \
                 date is after it"
                    .to_string(),
            ));
        }
        let sign = contract_role_sign(terms.contract_role);
        let funding_events = evaluate_child(
            funding_terms,
            Some(swap_leg_role(sign, false)),
            &LEG_TYPES,
            risk,
        )?;
        let maturity = funding_events
            .iter()
            .map(|event| event.time)
            .max()
            .unwrap_or(issue);
        let mut resets: Vec<NaiveDateTime> = funding_events
            .iter()
            .filter(|event| event.event_type == EventType::InterestPayment)
            .map(|event| event.time)
            .chain(std::iter::once(maturity))
            .filter(|time| *time > issue)
            .collect();
        resets.sort();
        resets.dedup();

        let mut events: Vec<ContractEvent> = funding_events
            .into_iter()
            .filter(|event| !exchanges_principal(event.event_type))
            .collect();
        let signed_notional = (ck(sign) * notional).get()?;
        let mut previous = risk.index(code, issue);
        for time in resets {
            let Some(current) = risk.index(code, time) else {
                continue;
            };
            let Some(base) = previous.replace(current) else {
                continue;
            };
            if base.is_zero() {
                return Err(EngineError::InvalidTransition(format!(
                    "TRSWP index {code} is zero at the start of the period ending {time}"
                )));
            }
            let growth = (ck(current) / base - Decimal::ONE).get()?;
            events.push(ContractEvent {
                delivery: None,
                event_type: EventType::InterestPayment,
                time,
                payoff: (ck(signed_notional) * growth).get()?,
                currency: terms.currency.clone(),
                state: event_state(signed_notional, time),
            });
        }
        events.push(ContractEvent {
            delivery: None,
            event_type: EventType::Maturity,
            time: maturity,
            payoff: Decimal::ZERO,
            currency: terms.currency.clone(),
            state: terminal_state(Decimal::ZERO, maturity, ContractStatus::Matured),
        });
        sort_events(&mut events);
        if terms.delivery_settlement == Some(DeliverySettlement::S) {
            events = merge_congruent(terms, events)?;
        }
        Ok(events)
    }
}

/// The funding leg events a total return swap does not exchange.
fn exchanges_principal(event_type: EventType) -> bool {
    matches!(
        event_type,
        EventType::InitialExchange
            | EventType::PrincipalRedemption
            | EventType::PrincipalIncrease
            | EventType::Maturity
            | EventType::Purchase
            | EventType::Termination
    )
}

/// The funding leg (`FIL`, else the first embedded contract) and the asset
/// (`UDL`, else the other entry).
fn legs(terms: &ContractTerms) -> Result<(&ContractReference, &ContractReference), EngineError> {
    let structure = structure(terms)?;
    let funding = structure
        .iter()
        .find(|r| r.reference_role == Some(ContractReferenceRole::FirstLeg))
        .or_else(|| structure.iter().find(|r| r.embedded_contract().is_some()))
        .ok_or_else(|| {
            EngineError::InvalidTransition(
                "contract structure needs a funding leg contract".to_string(),
            )
        })?;
    let asset = structure
        .iter()
        .find(|r| r.reference_role == Some(ContractReferenceRole::Underlying))
        .or_else(|| structure.iter().find(|r| !std::ptr::eq(*r, funding)))
        .ok_or_else(|| {
            EngineError::InvalidTransition(
                "contract structure needs an underlying asset".to_string(),
            )
        })?;
    Ok((funding, asset))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::StateProvider;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    /// A 1M two-year annual 3% 30E360 funding leg, 2026-01-01 to 2028-01-01.
    fn funding() -> serde_json::Value {
        json!({
            "contractType": "PAM",
            "contractID": "funding01",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "contractDealDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "1000000",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2028-01-01T00:00:00",
            "nominalInterestRate": "0.03",
            "cycleOfInterestPayment": "P1YL0",
            "dayCountConvention": "30E360"
        })
    }

    fn raw() -> serde_json::Value {
        json!({
            "contractType": "TRSWP",
            "contractID": "trs01",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "1000000",
            "contractStructure": [
                {"object": funding(), "referenceType": "CNT", "referenceRole": "FIL"},
                {"object": {"marketObjectCode": "EQ-TR"}, "referenceType": "MOC", "referenceRole": "UDL"}
            ]
        })
    }

    /// The index: 100, then 110 (+10%), then 99 (-10%).
    fn index() -> StateProvider {
        StateProvider::new()
            .with_index("EQ-TR", t("2026-01-01T00:00:00"), dec!(100))
            .with_index("EQ-TR", t("2027-01-01T00:00:00"), dec!(110))
            .with_index("EQ-TR", t("2028-01-01T00:00:00"), dec!(99))
    }

    fn flows(events: &[ContractEvent]) -> Vec<(NaiveDateTime, EventType, Decimal)> {
        events
            .iter()
            .map(|e| (e.time, e.event_type, e.payoff))
            .collect()
    }

    /// Gross: the receiver pays 30,000 funding a year and receives
    /// +100,000, then -100,000 of index return; a zero `MD` closes.
    #[test]
    fn gross_settlement_pays_both_legs() {
        let events = TrswpEngine
            .evaluate(&terms(raw()), &index())
            .expect("evaluates");
        let mut paid = flows(&events);
        paid.sort();
        assert_eq!(
            paid,
            [
                (
                    t("2027-01-01T00:00:00"),
                    EventType::InterestPayment,
                    dec!(-30000)
                ),
                (
                    t("2027-01-01T00:00:00"),
                    EventType::InterestPayment,
                    dec!(100000)
                ),
                (
                    t("2028-01-01T00:00:00"),
                    EventType::InterestPayment,
                    dec!(-100000)
                ),
                (
                    t("2028-01-01T00:00:00"),
                    EventType::InterestPayment,
                    dec!(-30000)
                ),
                (t("2028-01-01T00:00:00"), EventType::Maturity, dec!(0)),
            ]
        );
    }

    /// Net: one `IP` a date, 70,000 then -130,000.
    #[test]
    fn net_settlement_merges_same_day_payments() {
        let mut raw = raw();
        raw["deliverySettlement"] = json!("S");
        let events = TrswpEngine
            .evaluate(&terms(raw), &index())
            .expect("evaluates");
        assert_eq!(
            flows(&events),
            [
                (
                    t("2027-01-01T00:00:00"),
                    EventType::InterestPayment,
                    dec!(70000)
                ),
                (
                    t("2028-01-01T00:00:00"),
                    EventType::InterestPayment,
                    dec!(-130000)
                ),
                (t("2028-01-01T00:00:00"), EventType::Maturity, dec!(0)),
            ]
        );
    }

    /// The payer (`RPL`) mirrors the receiver.
    #[test]
    fn the_payer_mirrors_the_receiver() {
        let mut raw = raw();
        raw["deliverySettlement"] = json!("S");
        let receiver = TrswpEngine
            .evaluate(&terms(raw.clone()), &index())
            .expect("receiver");
        raw["contractRole"] = json!("RPL");
        let payer = TrswpEngine.evaluate(&terms(raw), &index()).expect("payer");
        assert_eq!(receiver.len(), payer.len());
        for (r, p) in receiver.iter().zip(&payer) {
            assert_eq!(r.payoff, -p.payoff);
        }
    }

    /// Without roles the first embedded contract funds and the other entry
    /// is the asset; a zero-coupon funding leg resets at maturity only.
    #[test]
    fn unmarked_legs_and_a_zero_coupon_funding_leg() {
        let mut zero = funding();
        zero.as_object_mut()
            .unwrap()
            .remove("cycleOfInterestPayment");
        zero["nominalInterestRate"] = json!("0");
        let mut raw = raw();
        raw["contractStructure"] = json!([
            {"object": {"marketObjectCode": "EQ-TR"}, "referenceType": "MOC"},
            {"object": zero, "referenceType": "CNT"}
        ]);
        let events = TrswpEngine
            .evaluate(&terms(raw), &index())
            .expect("evaluates");
        let returns: Vec<Decimal> = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestPayment && !e.payoff.is_zero())
            .map(|e| e.payoff)
            .collect();
        assert_eq!(returns, [dec!(-10000)]);
    }

    /// The observer carries the last level forward, so a gap pays no growth
    /// for it; a reset before the first observation pays nothing, and
    /// without any observation only the funding leg pays.
    #[test]
    fn unobserved_resets_carry_over() {
        let gap = StateProvider::new()
            .with_index("EQ-TR", t("2027-01-01T00:00:00"), dec!(100))
            .with_index("EQ-TR", t("2028-01-01T00:00:00"), dec!(99));
        let events = TrswpEngine
            .evaluate(&terms(raw()), &gap)
            .expect("evaluates");
        let returns: Vec<(NaiveDateTime, Decimal)> = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestPayment && e.payoff > dec!(-30000))
            .map(|e| (e.time, e.payoff))
            .collect();
        assert_eq!(returns, [(t("2028-01-01T00:00:00"), dec!(-10000))]);
        let none = TrswpEngine
            .evaluate(&terms(raw()), &StateProvider::new())
            .expect("evaluates");
        assert!(none
            .iter()
            .all(|e| e.payoff.is_zero() || e.payoff == dec!(-30000)));
    }

    /// A zero index, a progressed contract, a non-bond funding leg and
    /// broken structures are errors.
    #[test]
    fn invalid_terms_are_rejected() {
        let zero = StateProvider::new()
            .with_index("EQ-TR", t("2026-01-01T00:00:00"), dec!(0))
            .with_index("EQ-TR", t("2027-01-01T00:00:00"), dec!(110))
            .with_index("EQ-TR", t("2028-01-01T00:00:00"), dec!(99));
        let mut progressed = raw();
        progressed["statusDate"] = json!("2026-06-01T00:00:00");
        let mut stock = raw();
        stock["contractStructure"][0]["object"] = json!({
            "contractType": "STK",
            "contractID": "s",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00"
        });
        let mut only_funding = raw();
        only_funding["contractStructure"] =
            json!([{"object": funding(), "referenceType": "CNT", "referenceRole": "FIL"}]);
        let mut no_notional = raw();
        no_notional
            .as_object_mut()
            .unwrap()
            .remove("notionalPrincipal");
        let mut no_structure = raw();
        no_structure
            .as_object_mut()
            .unwrap()
            .remove("contractStructure");
        assert!(TrswpEngine.evaluate(&terms(raw()), &zero).is_err());
        for bad in [progressed, stock, only_funding, no_notional, no_structure] {
            assert!(TrswpEngine.evaluate(&terms(bad), &index()).is_err());
        }
    }
}
