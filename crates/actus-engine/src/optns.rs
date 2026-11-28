//! OPTNS: Option (techspec OPTNS schedule and functions, paper §7.15).
//! FUTUR shares this implementation ([`evaluate_exercised`]) and differs
//! only in its exercise amount.
//!
//! A cash-settled European option on an underlying market object. The
//! underlying is the `contractStructure` entry with role `UDL` and type
//! `MOC` (falling back to the `marketObjectCode` attribute); its price
//! series is observed through the risk factor observer, index view first.
//! The payoffs are per unit: the dictionary does not apply
//! `notionalPrincipal` to OPTNS or FUTUR, and every event reports
//! `notionalPrincipal = 0`.
//!
//! The event stream (SI-008, matching all 23 OPTNS and 14 FUTUR testbed
//! cases):
//!
//! - `IED` (only when `premiumDiscountAtIED` is set): the premium paid at
//!   the initial exchange date, `-sgn x PDIED`.
//! - `PRD` at `purchaseDate`: `-sgn x PPRD`.
//! - `MD` at the maturity: zero payoff.
//! - `XD` at the exercise date: zero payoff, fixing the exercise amount
//!   `Xa`. A European option exercises at its maturity; an `exerciseDate`
//!   attribute names an exercise that already happened, with its
//!   `exerciseAmount` (option13/14, future13/14).
//! - `STD` at the exercise date plus `settlementPeriod`, business-day
//!   shifted: `sgn x Xa`.
//!
//! Same-timestamp events run in the dictionary order `MD, XD, STD`
//! ([`crate::event::sequence_rank_for`]). Events at or before the status
//! date are not observed, so a contract evaluated after its exercise emits
//! only the pending `STD`.
//!
//! The option exercise amount is `max(S - OPS1, 0)` for a call,
//! `max(OPS1 - S, 0)` for a put, and their sum for `CP`, with `S` the
//! underlying observed at the exercise date. Without an observation the
//! `exerciseAmount` attribute is used. Only European exercise is supported:
//! another `optionExerciseType` reports an invalid transition. Only cash
//! settlement is implemented: `deliverySettlement = D` (physical delivery)
//! reports an invalid transition, and an unset value settles in cash.

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::enums::{
    ContractReferenceRole, ContractReferenceType, OptionExerciseType, OptionType,
};
use actus_model::{ContractTerms, ContractType, DeliverySettlement, EventType};

use crate::common::contract_role_sign;
use crate::credit_enhancement::settlement_date;
use crate::daycount::normalize_timestamp;
use crate::engine::ContractEngine;
use crate::event::ContractEvent;
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::state::{ContractState, ContractStatus};
use crate::EngineError;

/// Implementation of the OPTNS contract type.
#[derive(Debug, Clone, Copy, Default)]
pub struct OptnsEngine;

impl ContractEngine for OptnsEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Optns
    }

    /// Evaluates the purchase, maturity, exercise and settlement events.
    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let strike = terms
            .option_strike1
            .ok_or(EngineError::MissingAttribute("optionStrike1"))?;
        let option_type = terms
            .option_type
            .ok_or(EngineError::MissingAttribute("optionType"))?;
        if let Some(exercise_type) = terms.option_exercise_type {
            if exercise_type != OptionExerciseType::European {
                return Err(EngineError::InvalidTransition(format!(
                    "unsupported optionExerciseType {exercise_type}: only European (E) exercise \
                     is implemented"
                )));
            }
        }
        let maturity = terms
            .maturity_date
            .or(terms.option_exercise_end_date)
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute("maturityDate"))?;
        evaluate_exercised(terms, risk, maturity, |underlying| {
            option_exercise_amount(option_type, underlying, strike)
        })
    }
}

/// The option exercise amount (techspec OPTNS `XD` row): the intrinsic
/// value of the call, the put, or both for `CP`, per unit.
fn option_exercise_amount(
    option_type: OptionType,
    underlying: Decimal,
    strike: Decimal,
) -> Result<Decimal, EngineError> {
    let call = || {
        (ck(underlying) - strike)
            .get()
            .map(|v| v.max(Decimal::ZERO))
    };
    let put = || {
        (ck(strike) - underlying)
            .get()
            .map(|v| v.max(Decimal::ZERO))
    };
    match option_type {
        OptionType::Call => call(),
        OptionType::Put => put(),
        OptionType::CallPut => (ck(call()?) + put()?).get(),
    }
}

/// The underlying market object: the `contractStructure` reference with
/// role `UDL` and type `MOC`, else the `marketObjectCode` attribute.
pub(crate) fn underlying_code(terms: &ContractTerms) -> Option<&str> {
    terms
        .contract_structure
        .iter()
        .flatten()
        .filter(|reference| {
            reference.reference_role == Some(ContractReferenceRole::Underlying)
                && reference.reference_type == Some(ContractReferenceType::MarketObjectIdentifier)
        })
        .find_map(|reference| reference.market_object_code())
        .or(terms.market_object_code.as_deref())
}

/// The shared OPTNS/FUTUR evaluation (module docs): `PRD`, `MD`, `XD` and
/// the settlement `STD` paying `sgn x Xa`, where `exercise_amount` maps the
/// underlying observed at the exercise date to `Xa`.
pub(crate) fn evaluate_exercised(
    terms: &ContractTerms,
    risk: &dyn RiskFactorProvider,
    maturity: NaiveDateTime,
    exercise_amount: impl Fn(Decimal) -> Result<Decimal, EngineError>,
) -> Result<Vec<ContractEvent>, EngineError> {
    if terms.delivery_settlement == Some(DeliverySettlement::D) {
        return Err(EngineError::InvalidTransition(
            "physical delivery (deliverySettlement D) is not implemented: only cash settlement \
             (S) is"
                .to_string(),
        ));
    }
    let sign = contract_role_sign(terms.contract_role);
    let t0 = ContractState::initial(terms).status_date;
    let exercise = terms
        .exercise_date
        .map(normalize_timestamp)
        .unwrap_or(maturity);
    let settlement = settlement_date(terms, exercise)?;
    let mut events = Vec::new();
    let mut push = |event_type: EventType, time: NaiveDateTime, payoff: Decimal| {
        if time > t0 {
            let status = if event_type == EventType::Settlement {
                ContractStatus::Matured
            } else {
                ContractStatus::Active
            };
            events.push(ContractEvent {
                event_type,
                time,
                payoff,
                currency: terms.currency.clone(),
                state: ContractState {
                    status_date: time,
                    contract_status: status,
                    ..ContractState::default()
                },
            });
        }
    };
    if let Some(premium) = terms.premium_discount_at_ied {
        let ied = terms
            .initial_exchange_date
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute("initialExchangeDate"))?;
        push(
            EventType::InitialExchange,
            ied,
            (-ck(sign) * premium).get()?,
        );
    }
    if let Some(purchase) = terms.purchase_date.map(normalize_timestamp) {
        if purchase > t0 {
            let price = terms
                .price_at_purchase_date
                .ok_or(EngineError::MissingAttribute("priceAtPurchaseDate"))?;
            push(EventType::Purchase, purchase, (-ck(sign) * price).get()?);
        }
    }
    push(EventType::Maturity, maturity, Decimal::ZERO);
    push(EventType::Exercise, exercise, Decimal::ZERO);
    if settlement > t0 {
        let amount = settled_amount(terms, risk, exercise, &exercise_amount)?;
        push(
            EventType::Settlement,
            settlement,
            (ck(sign) * amount).get()?,
        );
    }
    Ok(events)
}

/// The exercise amount `Xa` the settlement pays: the `exerciseAmount`
/// attribute for an exercise that already happened (`exerciseDate` set),
/// else the amount of the underlying observed at the exercise date, else
/// the `exerciseAmount` attribute; without any `RiskFactorMissing`.
fn settled_amount(
    terms: &ContractTerms,
    risk: &dyn RiskFactorProvider,
    exercise: NaiveDateTime,
    exercise_amount: &impl Fn(Decimal) -> Result<Decimal, EngineError>,
) -> Result<Decimal, EngineError> {
    if terms.exercise_date.is_some() {
        if let Some(amount) = terms.exercise_amount {
            return Ok(amount);
        }
    }
    let code = underlying_code(terms);
    let observed = code.and_then(|code| {
        risk.index(code, exercise)
            .or_else(|| risk.rate(code, exercise))
    });
    match (observed, terms.exercise_amount) {
        (Some(underlying), _) => exercise_amount(underlying),
        (None, Some(amount)) => Ok(amount),
        (None, None) => Err(EngineError::RiskFactorMissing {
            code: code.unwrap_or_default().to_string(),
            at: exercise.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::StateProvider;
    use actus_model::ContractRole;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    /// A European call on `EQ-ABC` (the testbed `contractStructure` shape),
    /// strike 100, bought on 2025-01-02 for 10, maturing 2025-06-30 with a
    /// three-day settlement period.
    fn call() -> ContractTerms {
        terms(json!({
            "contractType": "OPTNS",
            "contractID": "optns01",
            "contractRole": "BUY",
            "currency": "USD",
            "statusDate": "2025-01-01T00:00:00",
            "purchaseDate": "2025-01-02T00:00:00",
            "priceAtPurchaseDate": "10",
            "maturityDate": "2025-06-30T00:00:00",
            "optionExerciseType": "E",
            "optionType": "C",
            "optionStrike1": "100",
            "settlementPeriod": "P3D",
            "deliverySettlement": "S",
            "contractStructure": [{
                "object": {"marketObjectCode": "EQ-ABC"},
                "referenceType": "MOC",
                "referenceRole": "UDL"
            }]
        }))
    }

    fn risk(price: Decimal) -> StateProvider {
        StateProvider::new().with_index("EQ-ABC", t("2025-06-30T00:00:00"), price)
    }

    fn payoffs(events: &[ContractEvent]) -> Vec<(EventType, NaiveDateTime, Decimal)> {
        events
            .iter()
            .map(|e| (e.event_type, e.time, e.payoff))
            .collect()
    }

    /// The testbed event stream (option05 shape): `PRD`, then `MD`, `XD` at
    /// maturity, and `STD` three days later paying the intrinsic value.
    #[test]
    fn itm_call_settles_the_intrinsic_value_after_the_settlement_period() {
        let events = OptnsEngine
            .evaluate(&call(), &risk(dec!(110)))
            .expect("events");
        assert_eq!(
            payoffs(&events),
            vec![
                (EventType::Purchase, t("2025-01-02T00:00:00"), dec!(-10)),
                (EventType::Maturity, t("2025-06-30T00:00:00"), Decimal::ZERO),
                (EventType::Exercise, t("2025-06-30T00:00:00"), Decimal::ZERO),
                (EventType::Settlement, t("2025-07-03T00:00:00"), dec!(10)),
            ]
        );
        assert!(events
            .iter()
            .all(|e| e.state.notional_principal == Decimal::ZERO));
        assert_eq!(
            events.last().expect("STD").state.contract_status,
            ContractStatus::Matured
        );
    }

    #[test]
    fn put_and_call_put_pay_their_intrinsic_values() {
        let mut put = call();
        put.option_type = Some(OptionType::Put);
        let events = OptnsEngine.evaluate(&put, &risk(dec!(90))).expect("events");
        assert_eq!(events.last().expect("STD").payoff, dec!(10));
        let mut straddle = call();
        straddle.option_type = Some(OptionType::CallPut);
        let events = OptnsEngine
            .evaluate(&straddle, &risk(dec!(93)))
            .expect("events");
        assert_eq!(events.last().expect("STD").payoff, dec!(7));
    }

    #[test]
    fn seller_orientation_flips_the_payoffs() {
        let mut option = call();
        option.contract_role = Some(ContractRole::Sel);
        let events = OptnsEngine
            .evaluate(&option, &risk(dec!(110)))
            .expect("events");
        assert_eq!(events[0].payoff, dec!(10));
        assert_eq!(events.last().expect("STD").payoff, dec!(-10));
    }

    #[test]
    fn otm_option_settles_zero() {
        let events = OptnsEngine
            .evaluate(&call(), &risk(dec!(90)))
            .expect("events");
        assert_eq!(events.last().expect("STD").payoff, Decimal::ZERO);
    }

    /// Evaluated after the exercise (option13 shape): only the pending
    /// settlement of the recorded `exerciseAmount` remains, and no
    /// observation is needed.
    #[test]
    fn a_recorded_exercise_settles_its_amount_without_an_observation() {
        let mut option = call();
        option.status_date = Some(t("2025-06-30T00:00:00"));
        option.exercise_date = Some(t("2025-06-30T00:00:00"));
        option.exercise_amount = Some(dec!(12.5));
        let events = OptnsEngine
            .evaluate(&option, &StateProvider::new())
            .expect("events");
        assert_eq!(
            payoffs(&events),
            vec![(EventType::Settlement, t("2025-07-03T00:00:00"), dec!(12.5))]
        );
    }

    #[test]
    fn premium_is_paid_at_the_initial_exchange() {
        let mut option = call();
        option.premium_discount_at_ied = Some(dec!(50));
        option.initial_exchange_date = Some(t("2025-01-02T00:00:00"));
        let events = OptnsEngine
            .evaluate(&option, &risk(dec!(110)))
            .expect("events");
        assert_eq!(events[0].event_type, EventType::InitialExchange);
        assert_eq!(events[0].payoff, dec!(-50));
    }

    #[test]
    fn the_market_object_code_attribute_is_the_underlying_fallback() {
        let mut option = call();
        option.contract_structure = None;
        option.market_object_code = Some("EQ-ABC".to_string());
        let events = OptnsEngine
            .evaluate(&option, &risk(dec!(110)))
            .expect("events");
        assert_eq!(events.last().expect("STD").payoff, dec!(10));
    }

    #[test]
    fn exercise_amount_is_the_fallback_without_an_observation() {
        let mut option = call();
        option.exercise_amount = Some(dec!(250));
        let events = OptnsEngine
            .evaluate(&option, &StateProvider::new())
            .expect("events");
        assert_eq!(events.last().expect("STD").payoff, dec!(250));
    }

    #[test]
    fn unobserved_underlying_without_fallback_is_reported() {
        let error = OptnsEngine
            .evaluate(&call(), &StateProvider::new())
            .unwrap_err();
        assert!(matches!(error, EngineError::RiskFactorMissing { code, .. } if code == "EQ-ABC"));
    }

    #[test]
    fn non_european_exercise_and_physical_delivery_are_out_of_scope() {
        let mut option = call();
        option.option_exercise_type = Some(OptionExerciseType::American);
        let error = OptnsEngine.evaluate(&option, &risk(dec!(110))).unwrap_err();
        assert!(matches!(error, EngineError::InvalidTransition(_)));
        let mut physical = call();
        physical.delivery_settlement = Some(DeliverySettlement::D);
        let error = OptnsEngine
            .evaluate(&physical, &risk(dec!(110)))
            .unwrap_err();
        assert!(matches!(error, EngineError::InvalidTransition(_)));
    }

    #[test]
    fn missing_required_attributes_are_reported() {
        let error = OptnsEngine
            .evaluate(
                &terms(json!({"contractType": "OPTNS", "statusDate": "2025-01-01T00:00:00"})),
                &risk(dec!(110)),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            EngineError::MissingAttribute("optionStrike1")
        ));
        let mut unpriced = call();
        unpriced.price_at_purchase_date = None;
        let error = OptnsEngine
            .evaluate(&unpriced, &risk(dec!(110)))
            .unwrap_err();
        assert!(matches!(
            error,
            EngineError::MissingAttribute("priceAtPurchaseDate")
        ));
        let mut no_maturity = call();
        no_maturity.maturity_date = None;
        let error = OptnsEngine
            .evaluate(&no_maturity, &risk(dec!(110)))
            .unwrap_err();
        assert!(matches!(
            error,
            EngineError::MissingAttribute("maturityDate")
        ));
    }
}
