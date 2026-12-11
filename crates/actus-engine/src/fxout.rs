//! FXOUT: Foreign Exchange Outright (techspec FXOUT schedule and functions,
//! paper section 7.11; dictionary applicability `FXOUT_*`).
//!
//! An agreement to exchange `NT` in `CUR` against `NT2` in `CUR2` at the
//! maturity `MD`. How it settles depends on `deliverySettlement` (`DS`,
//! dictionary: `D` delivery, the default, or `S` cash settlement), as the
//! official testbed shows (SI-009):
//!
//! - `D` or unset: two `MD` events at the maturity exchange the gross
//!   legs, `sgn x NT` in `CUR` and `-sgn x NT2` in `CUR2`, without an fx
//!   observation (fxout01, fxout02).
//! - `S`: one `STD` at the maturity plus `settlementPeriod`, business-day
//!   shifted, pays the net `sgn x (NT - O(CUR2/CUR, MD) x NT2)` in `CUR`.
//!   The rate is observed at the maturity, not at the settlement date
//!   (fxout11: observed on 01-10, paid on 01-15). Without an observation
//!   the `exerciseAmount` (`XA`) is the agreed second-leg amount in `CUR`
//!   terms; with neither the evaluation reports
//!   [`EngineError::RiskFactorMissing`] under the code `CUR2/CUR`.
//!
//! - `PRD` pays `-sgn x PPRD` at `purchaseDate` (fxout07, fxout10).
//! - `TD` pays the unsigned `PTD` at a `terminationDate` before the
//!   maturity and replaces the settlement (fxout06, fxout10: `+100` under
//!   both `RPA` and `RPL`; SI-009).
//! - `IED` is the agreement: zero, or `-sgn x premiumDiscountAtIED`.
//! - FXOUT has no notional state (techspec states: `Md`, `Prf`, `Sd`), so
//!   every event reports `notionalPrincipal = 0`.
//! - Events at or before the status date `t0` are not observed.

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{ContractTerms, ContractType, DeliverySettlement, EventType};

use crate::common::role_sign;
use crate::credit_enhancement::settlement_date;
use crate::daycount::normalize_timestamp;
use crate::engine::ContractEngine;
use crate::event::{sequence_rank, ContractEvent};
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::state::{ContractState, ContractStatus};
use crate::EngineError;

/// Implementation of the FXOUT contract type.
#[derive(Debug, Clone, Copy, Default)]
pub struct FxoutEngine;

/// FXOUT event kinds, mapped onto the dictionary event types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    InitialExchange,
    Purchase,
    Termination,
    /// The `CUR` leg of a delivered exchange.
    FirstLeg,
    /// The `CUR2` leg of a delivered exchange.
    SecondLeg,
    /// The net cash settlement.
    Settlement,
}

impl Kind {
    /// The dictionary event type of the slot.
    fn event_type(self) -> EventType {
        match self {
            Kind::InitialExchange => EventType::InitialExchange,
            Kind::Purchase => EventType::Purchase,
            Kind::Termination => EventType::Termination,
            Kind::FirstLeg | Kind::SecondLeg => EventType::Maturity,
            Kind::Settlement => EventType::Settlement,
        }
    }

    /// The effective same-timestamp sequence rank of the slot.
    fn priority(self) -> u8 {
        sequence_rank(self.event_type())
    }
}

/// One event slot of the FXOUT stream with its emission time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slot {
    kind: Kind,
    time: NaiveDateTime,
}

impl ContractEngine for FxoutEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Fxout
    }

    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let notional = terms
            .notional_principal
            .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?;
        let notional2 = terms
            .notional_principal2
            .ok_or(EngineError::MissingAttribute("notionalPrincipal2"))?;
        let maturity = terms
            .maturity_date
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute("maturityDate"))?;
        let sgn = role_sign(terms);
        let t0 = ContractState::initial(terms).status_date;
        let cash_settled = terms.delivery_settlement == Some(DeliverySettlement::S);

        let mut slots: Vec<Slot> = Vec::new();
        let mut push = |kind: Kind, time: NaiveDateTime| {
            if time > t0 {
                slots.push(Slot { kind, time });
            }
        };
        if let Some(ied) = terms.initial_exchange_date.map(normalize_timestamp) {
            push(Kind::InitialExchange, ied);
        }
        if let Some(prd) = terms.purchase_date.map(normalize_timestamp) {
            push(Kind::Purchase, prd);
        }
        let termination = terms
            .termination_date
            .map(normalize_timestamp)
            .filter(|td| *td < maturity);
        match termination {
            Some(td) => push(Kind::Termination, td),
            None if cash_settled => push(Kind::Settlement, settlement_date(terms, maturity)?),
            None => {
                push(Kind::FirstLeg, maturity);
                push(Kind::SecondLeg, maturity);
            }
        }
        slots.sort_by_key(|slot| (slot.time, slot.kind.priority()));

        let mut state = ContractState::initial(terms);
        let mut events = Vec::new();
        for slot in slots {
            let mut currency = terms.currency.clone();
            let payoff = match slot.kind {
                Kind::InitialExchange => {
                    (-ck(sgn) * terms.premium_discount_at_ied.unwrap_or(Decimal::ZERO)).get()?
                }
                Kind::Purchase => {
                    let price = terms
                        .price_at_purchase_date
                        .ok_or(EngineError::MissingAttribute("priceAtPurchaseDate"))?;
                    (-ck(sgn) * price).get()?
                }
                Kind::Termination => {
                    state.contract_status = ContractStatus::Terminated;
                    terms
                        .price_at_termination_date
                        .ok_or(EngineError::MissingAttribute("priceAtTerminationDate"))?
                }
                Kind::FirstLeg => (ck(sgn) * notional).get()?,
                Kind::SecondLeg => {
                    currency = Some(
                        terms
                            .currency2
                            .clone()
                            .ok_or(EngineError::MissingAttribute("currency2"))?,
                    );
                    state.contract_status = ContractStatus::Matured;
                    (-ck(sgn) * notional2).get()?
                }
                Kind::Settlement => {
                    let rate = settlement_rate(terms, risk, maturity)?;
                    state.contract_status = ContractStatus::Matured;
                    (ck(sgn) * (ck(notional) - ck(rate) * notional2)).get()?
                }
            };
            state.status_date = slot.time;
            events.push(ContractEvent {
                delivery: None,
                event_type: slot.kind.event_type(),
                time: slot.time,
                payoff,
                currency,
                state: state.clone(),
            });
        }
        Ok(events)
    }
}

/// The settlement rate applied to the second leg: the fx observation under
/// `concat(CUR2, "/", CUR)` at the maturity date, else the agreed
/// `exerciseAmount` (`XA`) as the second-leg settlement amount in `CUR`
/// terms (which is equivalent to observing `XA / NT2`).
fn settlement_rate(
    terms: &ContractTerms,
    risk: &dyn RiskFactorProvider,
    maturity: NaiveDateTime,
) -> Result<Decimal, EngineError> {
    let currency = terms.currency.clone().unwrap_or_default();
    let currency2 = terms
        .currency2
        .clone()
        .ok_or(EngineError::MissingAttribute("currency2"))?;
    let code = format!("{currency2}/{currency}");
    if let Some(observed) = risk.rate(&code, maturity) {
        return Ok(observed);
    }
    let notional2 = terms
        .notional_principal2
        .ok_or(EngineError::MissingAttribute("notionalPrincipal2"))?;
    let agreed = terms
        .exercise_amount
        .ok_or(EngineError::RiskFactorMissing {
            code,
            at: maturity.to_string(),
        })?;
    (ck(agreed) / notional2).get()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::StateProvider;
    use chrono::NaiveDateTime;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    fn assert_close(actual: Decimal, expected: Decimal) {
        assert!(
            (actual - expected).abs() <= dec!(0.000000001),
            "expected {expected}, actual {actual}"
        );
    }

    fn base_terms() -> serde_json::Value {
        json!({
            "contractType": "FXOUT",
            "contractRole": "RPA",
            "statusDate": "2016-01-01T00:00:00",
            "initialExchangeDate": "2016-01-15T00:00:00",
            "maturityDate": "2016-07-15T00:00:00",
            "notionalPrincipal": "1000000",
            "notionalPrincipal2": "920000",
            "currency": "EUR",
            "currency2": "USD"
        })
    }

    /// Cash settlement (`DS = S`) of the base contract.
    fn cash_settled() -> serde_json::Value {
        let mut raw = base_terms();
        raw["deliverySettlement"] = json!("S");
        raw
    }

    /// Delivery (`DS = D`, the dictionary default, here unset) exchanges the
    /// gross legs at the maturity without an fx observation (fxout01).
    #[test]
    fn delivery_exchanges_the_gross_legs_at_maturity() {
        let events = FxoutEngine
            .evaluate(&terms(base_terms()), &StateProvider::new())
            .expect("events");
        let legs: Vec<(EventType, Decimal, Option<String>)> = events
            .iter()
            .map(|e| (e.event_type, e.payoff, e.currency.clone()))
            .collect();
        assert_eq!(
            legs,
            vec![
                (
                    EventType::InitialExchange,
                    Decimal::ZERO,
                    Some("EUR".into())
                ),
                (EventType::Maturity, dec!(1000000), Some("EUR".into())),
                (EventType::Maturity, dec!(-920000), Some("USD".into())),
            ]
        );
        assert!(events
            .iter()
            .all(|e| e.state.notional_principal == Decimal::ZERO));
        assert_eq!(
            events.last().expect("MD").state.contract_status,
            ContractStatus::Matured
        );
    }

    /// The cash settlement: fx `USD/EUR` = 1.08 at `MD` converts the USD
    /// leg into 1.08 x 920000 = 993600 EUR, so the `RPA` holder receives
    /// 1000000 - 993600 = 6400 EUR in an `STD` five days after `MD`
    /// (`settlementPeriod` with the testbed's `L0` stub suffix); the rate is
    /// observed at `MD`, not at the settlement (fxout11).
    #[test]
    fn cash_settlement_pays_the_net_leg_after_the_settlement_period() {
        let mut raw = cash_settled();
        raw["settlementPeriod"] = json!("P5DL0");
        let risk = StateProvider::new().with_rate("USD/EUR", t("2016-07-15T00:00:00"), dec!(1.08));
        let events = FxoutEngine.evaluate(&terms(raw), &risk).expect("events");
        let types: Vec<(EventType, NaiveDateTime)> =
            events.iter().map(|e| (e.event_type, e.time)).collect();
        assert_eq!(
            types,
            vec![
                (EventType::InitialExchange, t("2016-01-15T00:00:00")),
                (EventType::Settlement, t("2016-07-20T00:00:00")),
            ]
        );
        assert_close(events[1].payoff, dec!(6400));
        assert_eq!(events[1].state.contract_status, ContractStatus::Matured);
    }

    /// `RPL` mirrors the settlement payoff; the observation is a step
    /// function, so a rate quoted before `MD` still applies at `MD`.
    #[test]
    fn rpl_mirrors_the_settlement_payoff() {
        let mut raw = cash_settled();
        raw["contractRole"] = json!("RPL");
        let risk = StateProvider::new().with_rate("USD/EUR", t("2016-01-10T00:00:00"), dec!(1.08));
        let events = FxoutEngine.evaluate(&terms(raw), &risk).expect("events");
        assert_close(events[1].payoff, dec!(-6400));
    }

    /// Without a market observation the agreed `exerciseAmount` (the second
    /// leg settlement in `CUR` terms) settles the contract; a set
    /// `premiumDiscountAtIED` is paid at the agreement.
    #[test]
    fn exercise_amount_fallback_settles_the_agreed_leg() {
        let mut raw = cash_settled();
        raw["exerciseAmount"] = json!("950000");
        raw["premiumDiscountAtIED"] = json!("100");
        let events = FxoutEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("events");
        assert_eq!(events[0].payoff, dec!(-100));
        assert_close(events[1].payoff, dec!(50000));
        assert_eq!(events[1].state.contract_status, ContractStatus::Matured);
    }

    /// Neither an observation nor `XA` is a missing risk factor, reported
    /// under the concatenated market object code.
    #[test]
    fn missing_observation_and_exercise_amount_is_an_error() {
        let err = FxoutEngine
            .evaluate(&terms(cash_settled()), &StateProvider::new())
            .unwrap_err();
        match err {
            EngineError::RiskFactorMissing { code, at } => {
                assert_eq!(code, "USD/EUR");
                assert_eq!(at, t("2016-07-15T00:00:00").to_string());
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    /// A secondary-market purchase pays the signed price, and a termination
    /// before the maturity supplants the settlement with the unsigned
    /// termination price (fxout10: `+100` under `RPL`; SI-009).
    #[test]
    fn purchase_and_termination_follow_the_pam_idiom() {
        let mut raw = base_terms();
        raw["purchaseDate"] = json!("2016-02-01T00:00:00");
        raw["priceAtPurchaseDate"] = json!("5000");
        raw["terminationDate"] = json!("2016-06-15T00:00:00");
        raw["priceAtTerminationDate"] = json!("20000");
        let events = FxoutEngine
            .evaluate(&terms(raw.clone()), &StateProvider::new())
            .expect("events");
        let types: Vec<EventType> = events.iter().map(|e| e.event_type).collect();
        assert_eq!(
            types,
            vec![
                EventType::InitialExchange,
                EventType::Purchase,
                EventType::Termination
            ]
        );
        assert_eq!(events[1].payoff, dec!(-5000));
        assert_eq!(events[2].payoff, dec!(20000));
        assert_eq!(events[2].state.contract_status, ContractStatus::Terminated);
        let mut short = terms(raw);
        short.contract_role = Some(actus_model::ContractRole::Rpl);
        let events = FxoutEngine
            .evaluate(&short, &StateProvider::new())
            .expect("events");
        assert_eq!(events[1].payoff, dec!(5000));
        assert_eq!(events[2].payoff, dec!(20000));
    }

    /// Missing required attributes are reported.
    #[test]
    fn missing_required_attributes_are_reported() {
        let empty = ContractTerms::new(ContractType::Fxout);
        assert!(matches!(
            FxoutEngine.evaluate(&empty, &StateProvider::new()),
            Err(EngineError::MissingAttribute("notionalPrincipal"))
        ));
        let mut raw = base_terms();
        raw.as_object_mut().unwrap().remove("notionalPrincipal2");
        assert!(matches!(
            FxoutEngine.evaluate(&terms(raw), &StateProvider::new()),
            Err(EngineError::MissingAttribute("notionalPrincipal2"))
        ));
        let mut raw = base_terms();
        raw.as_object_mut().unwrap().remove("maturityDate");
        assert!(matches!(
            FxoutEngine.evaluate(&terms(raw), &StateProvider::new()),
            Err(EngineError::MissingAttribute("maturityDate"))
        ));
    }
}
