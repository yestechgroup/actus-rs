//! ECN: equity-convertible note — **non-standard (SI-060)**.
//!
//! ACTUS does not define this instrument: `ECN` comes from
//! `extensions/contract-types.json` (dictionary v1.4's `convertibleNote`,
//! `BNDCP`, is a bond with call or put: SI-051). The engine reads it as the
//! venture convertible note, a loan that converts into equity:
//!
//! - **Note.** The terms evaluated as a PAM: `IED` lends `NT`, interest
//!   accrues at `IPNR` and is paid with the principal at `MD` (simple
//!   interest, no coupons unless an interest cycle is given).
//! - **Trigger.** The earliest observed `CNV`, `LIQ` or `DIS` after `IED`
//!   and before `MD` (`conversion.rs`) ends the note; its later events
//!   are dropped. The converting amount is the notional plus the interest
//!   accrued to the trigger.
//! - **Conversion.** `CNV` pays nothing and delivers `amount / price`
//!   shares of `marketObjectCode`, at the lower of the cap price and the
//!   discounted round price; `LIQ` pays the larger of the amount and its
//!   value as converted at the cap price; `DIS` repays the amount.
//! - **Status date.** As for the PAM; a trigger at or before `statusDate`
//!   is past: the note's later events are dropped and nothing is reported.
//!
//! Not modelled: interest capitalisation into the converting amount at
//! compounding dates, maturity conversion, and conversion multiples.

use rust_decimal::Decimal;

use actus_model::{ContractRole, ContractTerms, ContractType, Cycle, CyclePeriod, CycleStub};

use crate::common::contract_role_sign;
use crate::composition::{evaluate_child, signed};
use crate::conversion::{check_terms, first_trigger, settle};
use crate::credit_enhancement::projected_accrued;
use crate::daycount::normalize_timestamp;
use crate::engine::ContractEngine;
use crate::event::{sort_events_of, ContractEvent};
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::state::ContractState;
use crate::EngineError;

/// Implementation of the non-standard ECN contract type (SI-060).
#[derive(Debug, Clone, Copy, Default)]
pub struct EcnEngine;

impl ContractEngine for EcnEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Ecn
    }

    /// Evaluates the note as a PAM and cuts it at the first observed
    /// conversion, liquidity or dissolution event before maturity.
    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let issue = terms
            .initial_exchange_date
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute("initialExchangeDate"))?;
        let maturity = terms
            .maturity_date
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute("maturityDate"))?;
        if terms
            .notional_principal
            .is_some_and(|nt| nt <= Decimal::ZERO)
        {
            return Err(EngineError::InvalidTransition(
                "ECN notionalPrincipal is not a positive principal".to_string(),
            ));
        }
        check_terms(terms, "ECN")?;
        let sign = contract_role_sign(terms.contract_role);
        let status_date = terms.status_date.map(normalize_timestamp);

        let mut note = terms.clone();
        note.contract_type = ContractType::Pam;
        if note.cycle_of_interest_payment.is_none() {
            // PAM pays interest only on an IP schedule: one at maturity
            // pays the whole accrual with the principal.
            note.cycle_anchor_date_of_interest_payment = Some(maturity);
            note.cycle_of_interest_payment =
                Cycle::new(1, CyclePeriod::Year, CycleStub::Long, 0).ok();
        }
        let mut note_events =
            evaluate_child(&note, Some(ContractRole::Rpa), &[ContractType::Pam], risk)?;
        let mut events = Vec::new();
        if let Some(trigger) = first_trigger(risk, issue, Some(maturity)) {
            note_events.retain(|event| event.time <= trigger.time);
            if status_date.is_none_or(|t0| trigger.time > t0) {
                let before = note_events
                    .last()
                    .map(|event| event.state.clone())
                    .unwrap_or_else(|| ContractState::initial(&note));
                let accrued = projected_accrued(&before, trigger.time, &note)?;
                let amount = (ck(before.notional_principal) + accrued).get()?;
                events.push(settle(&trigger, amount, sign, terms)?);
            }
        }
        for event in note_events {
            events.push(signed(event, sign)?);
        }
        sort_events_of(ContractType::Ecn, &mut events);
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::{ObservedEvent, StateProvider};
    use actus_model::EventType;
    use chrono::NaiveDateTime;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    /// A two-year 1M note at 8% simple interest (30E360), with an 11.08M
    /// post-money cap over 10M shares: after one year 1.08M converts at a
    /// cap price of 1.
    fn raw() -> serde_json::Value {
        json!({
            "contractType": "ECN",
            "contractID": "ecn01",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "1000000",
            "nominalInterestRate": "0.08",
            "dayCountConvention": "30E360",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2028-01-01T00:00:00",
            "valuationCap": "11080000",
            "capitalization": "10000000",
            "discountRate": "0.2"
        })
    }

    fn observed(event_type: EventType, at: &str, price: Decimal) -> StateProvider {
        StateProvider::new()
            .with_observed_event(ObservedEvent::new(t(at), event_type).with_payoff(price))
    }

    fn evaluate(raw: serde_json::Value, risk: &StateProvider) -> Vec<ContractEvent> {
        let terms: ContractTerms = serde_json::from_value(raw).expect("terms");
        EcnEngine.evaluate(&terms, risk).expect("evaluates")
    }

    fn kinds(events: &[ContractEvent]) -> Vec<EventType> {
        events.iter().map(|event| event.event_type).collect()
    }

    #[test]
    fn without_a_trigger_the_note_repays_principal_and_interest() {
        let events = evaluate(raw(), &StateProvider::new());
        assert_eq!(
            kinds(&events),
            [
                EventType::InitialExchange,
                EventType::InterestPayment,
                EventType::Maturity
            ]
        );
        assert_eq!(events[0].payoff, dec!(-1000000));
        assert_eq!(events[1].payoff, dec!(160000));
        assert_eq!(events[2].payoff, dec!(1000000));
    }

    /// The round price 1.5 less 20% is 1.2; the cap price 1 wins, so the
    /// 1.08M of principal and interest becomes 1.08M shares.
    #[test]
    fn a_priced_round_converts_principal_and_accrued_interest() {
        let risk = observed(EventType::Conversion, "2027-01-01T00:00:00", dec!(1.5));
        let events = evaluate(raw(), &risk);
        assert_eq!(
            kinds(&events),
            [EventType::InitialExchange, EventType::Conversion]
        );
        let cnv = &events[1];
        assert_eq!(cnv.payoff, Decimal::ZERO);
        let delivery = cnv.delivery.as_ref().expect("shares");
        assert_eq!(delivery.quantity, dec!(1080000));
        assert_eq!(delivery.asset, crate::conversion::DEFAULT_ASSET);
    }

    #[test]
    fn a_liquidity_event_and_a_dissolution_pay_cash() {
        let risk = observed(EventType::LiquidityEvent, "2027-01-01T00:00:00", dec!(2));
        assert_eq!(evaluate(raw(), &risk)[1].payoff, dec!(2160000));
        let risk = observed(
            EventType::DissolutionEvent,
            "2027-01-01T00:00:00",
            Decimal::ZERO,
        );
        assert_eq!(evaluate(raw(), &risk)[1].payoff, dec!(1080000));
    }

    /// The issuer side (`RPL`) borrows and issues the shares.
    #[test]
    fn the_issuer_side_is_signed() {
        let mut raw = raw();
        raw["contractRole"] = json!("RPL");
        let risk = observed(EventType::Conversion, "2027-01-01T00:00:00", dec!(1.5));
        let events = evaluate(raw, &risk);
        assert_eq!(events[0].payoff, dec!(1000000));
        let delivery = events[1].delivery.as_ref().expect("shares");
        assert_eq!(delivery.quantity, dec!(-1080000));
    }

    /// A trigger at or after maturity is ignored; one before the status
    /// date drops the note's later events and reports nothing.
    #[test]
    fn late_and_past_triggers_are_handled() {
        let risk = observed(EventType::Conversion, "2028-01-01T00:00:00", dec!(1.5));
        assert_eq!(evaluate(raw(), &risk).len(), 3);

        let mut past = raw();
        past["statusDate"] = json!("2027-06-01T00:00:00");
        let risk = observed(EventType::Conversion, "2027-01-01T00:00:00", dec!(1.5));
        assert!(evaluate(past, &risk).is_empty());
    }

    #[test]
    fn missing_dates_and_no_principal_are_rejected() {
        for key in ["initialExchangeDate", "maturityDate"] {
            let mut raw = raw();
            raw[key] = json!(null);
            let terms: ContractTerms = serde_json::from_value(raw).expect("terms");
            let err = EcnEngine
                .evaluate(&terms, &StateProvider::new())
                .unwrap_err();
            assert!(
                matches!(err, EngineError::MissingAttribute(k) if k == key),
                "{err}"
            );
        }
        let mut raw = raw();
        raw["notionalPrincipal"] = json!("0");
        let terms: ContractTerms = serde_json::from_value(raw).expect("terms");
        let err = EcnEngine
            .evaluate(&terms, &StateProvider::new())
            .unwrap_err();
        assert!(matches!(err, EngineError::InvalidTransition(_)), "{err}");
    }
}
