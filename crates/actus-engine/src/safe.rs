//! SAFE: simple agreement for future equity — **non-standard (SI-059)**.
//!
//! ACTUS does not define this instrument: `SAFE` comes from
//! `extensions/contract-types.json`, with the non-standard terms
//! `valuationCap`, `discountRate`, `capitalization` and `postMoney`
//! (SI-058). The engine reads it as the post-money SAFE:
//!
//! - **Investment.** `IED` pays `-sgn x NT`: the investor (`RPA`) pays the
//!   purchase amount at signing. No interest accrues and nothing matures.
//! - **Trigger.** The earliest observed `CNV`, `LIQ` or `DIS` after `IED`
//!   (`conversion.rs`) settles the SAFE and ends it; later
//!   observations are ignored. Without one the SAFE stays outstanding.
//! - **Conversion.** `CNV` pays nothing and delivers `NT / price` shares of
//!   `marketObjectCode`, the price being the lower of the cap price and the
//!   discounted round price. `LIQ` pays the larger of `NT` and the shares at
//!   the cap price times the observed price per share; `DIS` returns `NT`.
//! - **Status date.** As for the PAM, an `IED` before `statusDate` is past
//!   and not reported; a trigger at or before it leaves nothing to report.
//!
//! Not modelled: most-favoured-nation terms, pro-rata rights, and the
//! seniority of a dissolution payout (the full amount is returned).

use actus_model::{ContractTerms, ContractType, EventType};

use crate::common::contract_role_sign;
use crate::conversion::{check_terms, first_trigger, settle};
use crate::credit_enhancement::event_state;
use crate::daycount::normalize_timestamp;
use crate::engine::ContractEngine;
use crate::event::ContractEvent;
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::EngineError;
use rust_decimal::Decimal;

/// Implementation of the non-standard SAFE contract type (SI-059).
#[derive(Debug, Clone, Copy, Default)]
pub struct SafeEngine;

impl ContractEngine for SafeEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Safe
    }

    /// Emits the investment at `IED` and the settlement at the first
    /// observed conversion, liquidity or dissolution event.
    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let issue = terms
            .initial_exchange_date
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute("initialExchangeDate"))?;
        let amount = terms
            .notional_principal
            .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?;
        if amount <= Decimal::ZERO {
            return Err(EngineError::InvalidTransition(format!(
                "SAFE notionalPrincipal {amount} is not a positive investment"
            )));
        }
        check_terms(terms, "SAFE")?;
        let sign = contract_role_sign(terms.contract_role);
        let status_date = terms.status_date.map(normalize_timestamp);
        let mut events = Vec::new();
        if status_date.is_none_or(|t0| issue >= t0) {
            events.push(ContractEvent {
                event_type: EventType::InitialExchange,
                time: issue,
                payoff: (-(ck(sign) * amount)).get()?,
                currency: terms.currency.clone(),
                state: event_state((ck(sign) * amount).get()?, issue),
                delivery: None,
            });
        }
        if let Some(trigger) = first_trigger(risk, issue, None) {
            if status_date.is_none_or(|t0| trigger.time > t0) {
                events.push(settle(&trigger, amount, sign, terms)?);
            }
        }
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::Delivery;
    use crate::risk::{ObservedEvent, StateProvider};
    use crate::state::ContractStatus;
    use chrono::NaiveDateTime;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    /// A 1M post-money SAFE: 10M cap over 9M shares (a cap price of 1 for
    /// the 1M investment) and a 20% discount.
    fn raw() -> serde_json::Value {
        json!({
            "contractType": "SAFE",
            "contractID": "safe01",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "1000000",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "valuationCap": "10000000",
            "capitalization": "9000000",
            "discountRate": "0.2",
            "marketObjectCode": "ACME-PREF-A"
        })
    }

    fn with(mut raw: serde_json::Value, key: &str, value: serde_json::Value) -> serde_json::Value {
        raw[key] = value;
        raw
    }

    fn observed(event_type: EventType, at: &str, price: Decimal) -> StateProvider {
        StateProvider::new()
            .with_observed_event(ObservedEvent::new(t(at), event_type).with_payoff(price))
    }

    fn evaluate(
        raw: serde_json::Value,
        risk: &StateProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let terms: ContractTerms = serde_json::from_value(raw).expect("terms");
        SafeEngine.evaluate(&terms, risk)
    }

    fn events(raw: serde_json::Value, risk: &StateProvider) -> Vec<ContractEvent> {
        evaluate(raw, risk).expect("evaluates")
    }

    #[test]
    fn without_a_trigger_only_the_investment_is_paid() {
        let events = events(raw(), &StateProvider::new());
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, EventType::InitialExchange);
        assert_eq!(events[0].payoff, dec!(-1000000));
        assert_eq!(events[0].state.notional_principal, dec!(1000000));
        assert_eq!(events[0].delivery, None);
    }

    /// The discounted round price 0.8 beats the cap price 1: 1.25M shares.
    #[test]
    fn a_priced_round_converts_at_the_discount() {
        let risk = observed(EventType::Conversion, "2027-03-01T00:00:00", dec!(1));
        let events = events(raw(), &risk);
        let cnv = &events[1];
        assert_eq!(cnv.event_type, EventType::Conversion);
        assert_eq!(cnv.time, t("2027-03-01T00:00:00"));
        assert_eq!(cnv.payoff, Decimal::ZERO);
        assert_eq!(
            cnv.delivery,
            Some(Delivery {
                asset: "ACME-PREF-A".to_string(),
                quantity: dec!(1250000),
            })
        );
        assert_eq!(cnv.state.notional_principal, Decimal::ZERO);
        assert_eq!(cnv.state.contract_status, ContractStatus::Terminated);
    }

    /// At a round price of 2 the cap price 1 is lower than the discounted
    /// 1.6; only the first trigger counts.
    #[test]
    fn a_high_round_converts_at_the_cap_and_ends_the_safe() {
        let risk = observed(EventType::Conversion, "2027-03-01T00:00:00", dec!(2))
            .with_observed_event(
                ObservedEvent::new(t("2028-01-01T00:00:00"), EventType::LiquidityEvent)
                    .with_payoff(dec!(5)),
            );
        let events = events(raw(), &risk);
        assert_eq!(events.len(), 2);
        let delivery = events[1].delivery.as_ref().expect("shares");
        assert_eq!(delivery.quantity, dec!(1000000));
    }

    /// Pre-money, the cap is divided by the capitalization as it stands:
    /// 10M over 10M shares.
    #[test]
    fn a_pre_money_cap_ignores_the_investment() {
        let raw = with(raw(), "postMoney", json!("false"));
        let raw = with(raw, "capitalization", json!("10000000"));
        let raw = with(raw, "discountRate", json!(null));
        let risk = observed(EventType::Conversion, "2027-03-01T00:00:00", dec!(4));
        let delivery = events(raw, &risk)[1].delivery.clone().expect("shares");
        assert_eq!(delivery.quantity, dec!(1000000));
        assert_eq!(delivery.asset, "ACME-PREF-A");
    }

    #[test]
    fn without_cap_or_discount_the_round_price_applies() {
        let raw = with(raw(), "valuationCap", json!(null));
        let raw = with(raw, "discountRate", json!(null));
        let raw = with(raw, "marketObjectCode", json!(null));
        let risk = observed(EventType::Conversion, "2027-03-01T00:00:00", dec!(4));
        let delivery = events(raw, &risk)[1].delivery.clone().expect("shares");
        assert_eq!(delivery.quantity, dec!(250000));
        assert_eq!(delivery.asset, crate::conversion::DEFAULT_ASSET);
    }

    /// A liquidity event pays the larger of the investment and the shares at
    /// the cap price (1M) times the price per share.
    #[test]
    fn a_liquidity_event_pays_the_better_of_cash_and_conversion() {
        for (price, paid) in [(dec!(3), dec!(3000000)), (dec!(0.5), dec!(1000000))] {
            let risk = observed(EventType::LiquidityEvent, "2027-03-01T00:00:00", price);
            let events = events(raw(), &risk);
            assert_eq!(events[1].event_type, EventType::LiquidityEvent);
            assert_eq!(events[1].payoff, paid, "price {price}");
            assert_eq!(events[1].delivery, None);
        }
        let raw = with(raw(), "valuationCap", json!(null));
        let risk = observed(EventType::LiquidityEvent, "2027-03-01T00:00:00", dec!(3));
        assert_eq!(events(raw, &risk)[1].payoff, dec!(1000000));
    }

    #[test]
    fn a_dissolution_returns_the_investment() {
        let risk = observed(
            EventType::DissolutionEvent,
            "2027-03-01T00:00:00",
            Decimal::ZERO,
        );
        let events = events(raw(), &risk);
        assert_eq!(events[1].event_type, EventType::DissolutionEvent);
        assert_eq!(events[1].payoff, dec!(1000000));
    }

    /// The company side (`RPL`) receives the investment and issues the
    /// shares.
    #[test]
    fn the_company_side_receives_cash_and_delivers_shares() {
        let raw = with(raw(), "contractRole", json!("RPL"));
        let risk = observed(EventType::Conversion, "2027-03-01T00:00:00", dec!(1));
        let events = events(raw, &risk);
        assert_eq!(events[0].payoff, dec!(1000000));
        assert_eq!(events[0].state.notional_principal, dec!(-1000000));
        let delivery = events[1].delivery.as_ref().expect("shares");
        assert_eq!(delivery.quantity, dec!(-1250000));
    }

    /// Triggers before signing are ignored; past events are not reported.
    #[test]
    fn early_and_past_triggers_are_handled() {
        let risk = observed(EventType::Conversion, "2025-06-01T00:00:00", dec!(1));
        assert_eq!(events(raw(), &risk).len(), 1);

        let past = with(raw(), "statusDate", json!("2027-06-01T00:00:00"));
        let risk = observed(EventType::Conversion, "2027-03-01T00:00:00", dec!(1));
        assert!(events(past.clone(), &risk).is_empty());
        let risk = observed(EventType::Conversion, "2027-09-01T00:00:00", dec!(1));
        let events = events(past, &risk);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, EventType::Conversion);
    }

    #[test]
    fn inconsistent_terms_are_rejected() {
        let none = StateProvider::new();
        for (key, value) in [
            ("notionalPrincipal", json!("0")),
            ("discountRate", json!("1")),
            ("valuationCap", json!("-1")),
            ("capitalization", json!("0")),
        ] {
            let err = evaluate(with(raw(), key, value), &none).unwrap_err();
            assert!(
                matches!(err, EngineError::InvalidTransition(_)),
                "{key}: {err}"
            );
        }
        let err = evaluate(with(raw(), "capitalization", json!(null)), &none).unwrap_err();
        assert!(matches!(
            err,
            EngineError::MissingAttribute("capitalization")
        ));
        let err = evaluate(with(raw(), "initialExchangeDate", json!(null)), &none).unwrap_err();
        assert!(matches!(
            err,
            EngineError::MissingAttribute("initialExchangeDate")
        ));
        let err = evaluate(with(raw(), "notionalPrincipal", json!(null)), &none).unwrap_err();
        assert!(matches!(
            err,
            EngineError::MissingAttribute("notionalPrincipal")
        ));

        let small_cap = with(raw(), "valuationCap", json!("1000000"));
        let risk = observed(EventType::Conversion, "2027-03-01T00:00:00", dec!(1));
        assert!(evaluate(small_cap, &risk).is_err());
        let risk = observed(EventType::Conversion, "2027-03-01T00:00:00", Decimal::ZERO);
        assert!(evaluate(raw(), &risk).is_err());
    }
}
