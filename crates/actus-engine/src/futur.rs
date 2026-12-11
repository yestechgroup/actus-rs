//! FUTUR: Future (techspec FUTUR schedule and functions, paper §7.16).
//!
//! A cash-settled future on an underlying market object, evaluated by the
//! shared OPTNS machinery ([`crate::optns::evaluate_exercised`]): `PRD`
//! pays `-sgn x PPRD`, `MD` and `XD` at the maturity pay nothing, and `STD`
//! at `XD + settlementPeriod` pays `sgn x Xa`. The exercise amount is
//! `Xa = S - PFUT`, with `S` the underlying (the `UDL`/`MOC`
//! `contractStructure` entry) observed at maturity and `PFUT` the
//! `futuresPrice`; unlike an option it can be negative (future01: `-16.3`).
//! A `TD` at `terminationDate` pays `sgn x PTD` and ends the stream
//! (SI-044).
//! Payoffs are per unit and every event reports `notionalPrincipal = 0`
//! (SI-008).
//!
//! Delivery settlement (`DS`, dictionary: `S` cash, `D` physical): cash
//! settlement is implemented, physical delivery reports an invalid
//! transition. Every testbed case sets `S`; an unset value settles in
//! cash.

use actus_model::{ContractTerms, ContractType};

use crate::daycount::normalize_timestamp;
use crate::engine::ContractEngine;
use crate::event::ContractEvent;
use crate::num::ck;
use crate::optns::evaluate_exercised;
use crate::risk::RiskFactorProvider;
use crate::EngineError;

/// Implementation of the FUTUR contract type.
#[derive(Debug, Clone, Copy, Default)]
pub struct FuturEngine;

impl ContractEngine for FuturEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Futur
    }

    /// Evaluates the purchase, maturity, exercise and settlement events.
    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let maturity = terms
            .maturity_date
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute("maturityDate"))?;
        let futures_price = terms
            .futures_price
            .ok_or(EngineError::MissingAttribute("futuresPrice"))?;
        evaluate_exercised(terms, risk, maturity, |underlying| {
            (ck(underlying) - futures_price).get()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::StateProvider;
    use actus_model::{ContractRole, DeliverySettlement, EventType};
    use chrono::NaiveDateTime;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;
    use serde_json::json;

    /// A cash-settled wheat future (the testbed shape): bought for 2 on
    /// 2025-01-02, futures price 100, maturing 2025-06-30.
    fn terms() -> ContractTerms {
        serde_json::from_value(json!({
            "contractType": "FUTUR",
            "contractID": "futur01",
            "contractRole": "BUY",
            "currency": "USD",
            "statusDate": "2025-01-01T00:00:00",
            "purchaseDate": "2025-01-02T00:00:00",
            "priceAtPurchaseDate": "2",
            "maturityDate": "2025-06-30T00:00:00",
            "futuresPrice": "100",
            "settlementPeriod": "P0D",
            "deliverySettlement": "S",
            "contractStructure": [{
                "object": {"marketObjectCode": "CM-WHEAT"},
                "referenceType": "MOC",
                "referenceRole": "UDL"
            }]
        }))
        .expect("terms")
    }

    fn risk(price: Decimal) -> StateProvider {
        StateProvider::new().with_index("CM-WHEAT", t("2025-06-30T00:00:00"), price)
    }

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    #[test]
    fn settles_underlying_minus_futures_price() {
        let events = FuturEngine
            .evaluate(&terms(), &risk(dec!(110)))
            .expect("events");
        let stream: Vec<(EventType, Decimal)> =
            events.iter().map(|e| (e.event_type, e.payoff)).collect();
        assert_eq!(
            stream,
            vec![
                (EventType::Purchase, dec!(-2)),
                (EventType::Maturity, Decimal::ZERO),
                (EventType::Exercise, Decimal::ZERO),
                (EventType::Settlement, dec!(10)),
            ]
        );
        assert_eq!(events[3].time, t("2025-06-30T00:00:00"));
    }

    #[test]
    fn short_position_carries_the_negative_payoff() {
        let mut future = terms();
        future.contract_role = Some(ContractRole::Sel);
        let events = FuturEngine
            .evaluate(&future, &risk(dec!(110)))
            .expect("events");
        assert_eq!(events.last().expect("STD").payoff, dec!(-10));
    }

    /// Unlike an option, a losing future settles negative (future01).
    #[test]
    fn losing_position_settles_negative() {
        let events = FuturEngine
            .evaluate(&terms(), &risk(dec!(95)))
            .expect("events");
        assert_eq!(events.last().expect("STD").payoff, dec!(-5));
    }

    /// Dictionary: `S` is cash settlement, `D` physical delivery.
    #[test]
    fn physical_delivery_is_out_of_scope() {
        let mut future = terms();
        future.delivery_settlement = Some(DeliverySettlement::D);
        let error = FuturEngine.evaluate(&future, &risk(dec!(110))).unwrap_err();
        assert!(matches!(error, EngineError::InvalidTransition(_)));
        future.delivery_settlement = None;
        assert!(FuturEngine.evaluate(&future, &risk(dec!(110))).is_ok());
    }

    #[test]
    fn unobserved_underlying_is_reported() {
        let error = FuturEngine
            .evaluate(&terms(), &StateProvider::new())
            .unwrap_err();
        assert!(matches!(error, EngineError::RiskFactorMissing { .. }));
    }

    #[test]
    fn missing_attributes_are_reported() {
        let error = FuturEngine
            .evaluate(
                &serde_json::from_value(json!({"contractType": "FUTUR"})).expect("terms"),
                &risk(dec!(110)),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            EngineError::MissingAttribute("maturityDate")
        ));
        let mut future = terms();
        future.futures_price = None;
        let error = FuturEngine.evaluate(&future, &risk(dec!(110))).unwrap_err();
        assert!(matches!(
            error,
            EngineError::MissingAttribute("futuresPrice")
        ));
    }
}
