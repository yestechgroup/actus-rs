//! OPTNS: Option (techspec OPTNS schedule and functions, paper §7.15).
//! FUTUR shares this implementation (`evaluate_exercised`) and differs
//! only in its exercise amount.
//!
//! A cash-settled European option on an underlying market object: the
//! `contractStructure` entry with role `UDL` and type `MOC`, else the
//! `marketObjectCode` attribute. Payoffs are per unit and every event reports
//! `notionalPrincipal = 0`. The stream:
//!
//! - `IED` (only with `premiumDiscountAtIED`): `-sgn x PDIED`;
//! - `PRD` at `purchaseDate`: `-sgn x PPRD`;
//! - `MD` at the maturity: zero payoff;
//! - `XD` at the exercise date (the maturity, or a past `exerciseDate`):
//!   zero payoff, fixing the exercise amount `Xa`;
//! - `STD` at the exercise date plus `settlementPeriod`, business-day shifted:
//!   `sgn x Xa`;
//! - `TD` at `terminationDate`: `sgn x PTD`, ending the stream (SI-044).
//!
//! `Xa` is the intrinsic value of the call (`OPS1`), the put or both (`CP`,
//! the put at `OPS2`, else `OPS1`) at the
//! underlying observed at `XD`, else the `exerciseAmount` attribute.
//! Same-timestamp events run in the dictionary order `MD, XD, STD`
//! ([`crate::event::sequence_rank_for`]); events at or before the status date
//! are not observed. Other exercise types report an invalid transition.
//!
//! Physical delivery (`deliverySettlement = D`, SI-058): `STD` exchanges the
//! underlying instead of its value. Each exercised leg delivers one unit
//! ([`ContractEvent::delivery`], `+sgn` for a call, `-sgn` for a put) and
//! the cash leg is `sgn x (Xa - units x S)`, the strike; an unexercised
//! option delivers nothing. It needs the observed underlying `S`.
//!
//! Spec readings (docs/spec-interpretations.md): SI-008, SI-044, SI-058;
//! role sign SI-003.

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
use crate::event::{ContractEvent, Delivery};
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
        // Techspec OPTNS `XD` row: the put leg of a collar is struck at
        // `OPS2` (`OPS1` when unset).
        let put_strike = match option_type {
            OptionType::CallPut => terms.option_strike2.unwrap_or(strike),
            _ => strike,
        };
        evaluate_exercised(terms, risk, maturity, |underlying| {
            let amount = option_exercise_amount(option_type, underlying, strike, put_strike)?;
            let call = i64::from(option_type != OptionType::Put && underlying > strike);
            let put = i64::from(option_type != OptionType::Call && underlying < put_strike);
            Ok((
                amount,
                (ck(Decimal::from(call)) - Decimal::from(put)).get()?,
            ))
        })
    }
}

/// The option exercise amount (techspec OPTNS `XD` row): the intrinsic
/// value of the call, the put, or both for `CP`, per unit. The call is
/// struck at `strike` (`OPS1`), the put at `put_strike` (`OPS2` for a
/// collar, else `OPS1`).
fn option_exercise_amount(
    option_type: OptionType,
    underlying: Decimal,
    strike: Decimal,
    put_strike: Decimal,
) -> Result<Decimal, EngineError> {
    let call = || {
        (ck(underlying) - strike)
            .get()
            .map(|v| v.max(Decimal::ZERO))
    };
    let put = || {
        (ck(put_strike) - underlying)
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
/// underlying observed at the exercise date to `Xa` and the units of the
/// underlying a physical settlement delivers.
pub(crate) fn evaluate_exercised(
    terms: &ContractTerms,
    risk: &dyn RiskFactorProvider,
    maturity: NaiveDateTime,
    exercise_amount: impl Fn(Decimal) -> Result<(Decimal, Decimal), EngineError>,
) -> Result<Vec<ContractEvent>, EngineError> {
    let sign = contract_role_sign(terms.contract_role);
    let t0 = ContractState::initial(terms).status_date;
    let exercise = terms
        .exercise_date
        .map(normalize_timestamp)
        .unwrap_or(maturity);
    let settlement = settlement_date(terms, exercise)?;
    let mut events = Vec::new();
    // Techspec OPTNS/FUTUR `TD` (SI-044): the sale ends the contract, so
    // nothing after it in time and sequence is reported.
    let termination = terms.termination_date.map(normalize_timestamp);
    let after_termination = |event_type: EventType, time: NaiveDateTime| {
        termination.is_some_and(|td| {
            time > td || (time == td && event_type.priority() > EventType::Termination.priority())
        })
    };
    let mut push = |event_type: EventType, time: NaiveDateTime, payoff: Decimal| {
        if time > t0 && !after_termination(event_type, time) {
            let status = match event_type {
                EventType::Settlement => ContractStatus::Matured,
                EventType::Termination => ContractStatus::Terminated,
                _ => ContractStatus::Active,
            };
            events.push(ContractEvent {
                delivery: None,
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
    if let Some(td) = termination.filter(|td| *td > t0) {
        let price = terms
            .price_at_termination_date
            .ok_or(EngineError::MissingAttribute("priceAtTerminationDate"))?;
        push(EventType::Termination, td, (ck(sign) * price).get()?);
    }
    push(EventType::Maturity, maturity, Decimal::ZERO);
    push(EventType::Exercise, exercise, Decimal::ZERO);
    if settlement > t0 && !after_termination(EventType::Settlement, settlement) {
        let (amount, observed) = settled_amount(terms, risk, exercise, &exercise_amount)?;
        let (cash, delivery) = if terms.delivery_settlement == Some(DeliverySettlement::D) {
            physical_settlement(terms, sign, amount, observed)?
        } else {
            (amount, None)
        };
        push(EventType::Settlement, settlement, (ck(sign) * cash).get()?);
        if let Some(event) = events
            .last_mut()
            .filter(|event| event.event_type == EventType::Settlement)
        {
            event.delivery = delivery;
        }
    }
    Ok(events)
}

/// The cash leg and the delivery of a physical settlement: `units` of the
/// underlying change hands against `Xa - units x S`. Needs the underlying
/// observed at the exercise date.
fn physical_settlement(
    terms: &ContractTerms,
    sign: Decimal,
    amount: Decimal,
    observed: Option<(Decimal, Decimal)>,
) -> Result<(Decimal, Option<Delivery>), EngineError> {
    let (underlying, units) = observed.ok_or_else(|| {
        EngineError::InvalidTransition(
            "physical delivery (deliverySettlement D) needs the underlying observed at the \
             exercise date"
                .to_string(),
        )
    })?;
    let cash = (ck(amount) - ck(units) * underlying).get()?;
    let delivery = if units.is_zero() {
        None
    } else {
        Some(Delivery {
            asset: underlying_code(terms).unwrap_or_default().to_string(),
            quantity: (ck(sign) * units).get()?,
        })
    };
    Ok((cash, delivery))
}

/// The exercise amount `Xa` the settlement pays: the `exerciseAmount`
/// attribute for an exercise that already happened (`exerciseDate` set),
/// else the amount of the underlying observed at the exercise date, else
/// the `exerciseAmount` attribute; without any `RiskFactorMissing`. With
/// an observation, also the underlying and the units delivered.
fn settled_amount(
    terms: &ContractTerms,
    risk: &dyn RiskFactorProvider,
    exercise: NaiveDateTime,
    exercise_amount: &impl Fn(Decimal) -> Result<(Decimal, Decimal), EngineError>,
) -> Result<(Decimal, Option<(Decimal, Decimal)>), EngineError> {
    if terms.exercise_date.is_some() {
        if let Some(amount) = terms.exercise_amount {
            return Ok((amount, None));
        }
    }
    let code = underlying_code(terms);
    let observed = code.and_then(|code| {
        risk.index(code, exercise)
            .or_else(|| risk.rate(code, exercise))
    });
    match (observed, terms.exercise_amount) {
        (Some(underlying), _) => {
            let (amount, units) = exercise_amount(underlying)?;
            Ok((amount, Some((underlying, units))))
        }
        (None, Some(amount)) => Ok((amount, None)),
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

    /// Techspec OPTNS `XD` row: the put leg of a collar (`CP`) is struck at
    /// `OPS2`, the call leg at `OPS1`.
    #[test]
    fn a_collar_puts_at_the_second_strike() {
        let mut collar = call();
        collar.option_type = Some(OptionType::CallPut);
        collar.option_strike2 = Some(dec!(90));
        let events = OptnsEngine
            .evaluate(&collar, &risk(dec!(85)))
            .expect("events");
        assert_eq!(events.last().expect("STD").payoff, dec!(5));
        let events = OptnsEngine
            .evaluate(&collar, &risk(dec!(104)))
            .expect("events");
        assert_eq!(events.last().expect("STD").payoff, dec!(4));
        let events = OptnsEngine
            .evaluate(&collar, &risk(dec!(95)))
            .expect("events");
        assert_eq!(events.last().expect("STD").payoff, Decimal::ZERO);
    }

    /// A zero settlement period in months settles at the exercise date.
    #[test]
    fn a_zero_month_settlement_period_settles_at_the_exercise() {
        let mut option = call();
        option.settlement_period = Some("P0M".to_string());
        let events = OptnsEngine
            .evaluate(&option, &risk(dec!(110)))
            .expect("events");
        assert_eq!(events.last().expect("STD").time, t("2025-06-30T00:00:00"));
    }

    /// The techspec OPTNS schedule has `TD` (SI-044): it pays `sgn x PTD`
    /// and ends the contract, so the maturity, exercise and settlement
    /// after it are not reported.
    #[test]
    fn a_termination_sells_the_option_and_ends_the_stream() {
        let mut option = call();
        option.contract_role = Some(ContractRole::Sel);
        option.termination_date = Some(t("2025-03-14T00:00:00"));
        option.price_at_termination_date = Some(dec!(7));
        let events = OptnsEngine
            .evaluate(&option, &risk(dec!(110)))
            .expect("events");
        assert_eq!(
            payoffs(&events),
            vec![
                (EventType::Purchase, t("2025-01-02T00:00:00"), dec!(10)),
                (EventType::Termination, t("2025-03-14T00:00:00"), dec!(-7)),
            ]
        );
        assert_eq!(
            events.last().expect("TD").state.contract_status,
            ContractStatus::Terminated
        );
        option.price_at_termination_date = None;
        assert!(matches!(
            OptnsEngine.evaluate(&option, &risk(dec!(110))),
            Err(EngineError::MissingAttribute("priceAtTerminationDate"))
        ));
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
    fn non_european_exercise_is_out_of_scope() {
        let mut option = call();
        option.option_exercise_type = Some(OptionExerciseType::American);
        let error = OptnsEngine.evaluate(&option, &risk(dec!(110))).unwrap_err();
        assert!(matches!(error, EngineError::InvalidTransition(_)));
    }

    fn settlement(events: &[ContractEvent]) -> &ContractEvent {
        events
            .iter()
            .find(|event| event.event_type == EventType::Settlement)
            .expect("STD")
    }

    /// SI-058: a physically settled call pays the strike for one unit of
    /// the underlying; a put delivers it for the strike; an unexercised
    /// option settles nothing. The writer's legs are mirrored.
    #[test]
    fn physical_delivery_exchanges_the_underlying_for_the_strike() {
        let mut physical = call();
        physical.delivery_settlement = Some(DeliverySettlement::D);
        let events = OptnsEngine
            .evaluate(&physical, &risk(dec!(110)))
            .expect("call");
        let std = settlement(&events);
        assert_eq!(std.payoff, dec!(-100));
        let delivery = std.delivery.as_ref().expect("delivery");
        assert_eq!(
            (delivery.asset.as_str(), delivery.quantity),
            ("EQ-ABC", dec!(1))
        );

        let events = OptnsEngine
            .evaluate(&physical, &risk(dec!(90)))
            .expect("otm");
        assert_eq!(settlement(&events).payoff, Decimal::ZERO);
        assert_eq!(settlement(&events).delivery, None);

        physical.option_type = Some(OptionType::Put);
        physical.contract_role = Some(ContractRole::Sel);
        let events = OptnsEngine
            .evaluate(&physical, &risk(dec!(90)))
            .expect("put");
        let std = settlement(&events);
        assert_eq!(std.payoff, dec!(-100));
        assert_eq!(std.delivery.as_ref().map(|d| d.quantity), Some(dec!(1)));
    }

    #[test]
    fn physical_delivery_needs_the_observed_underlying() {
        let mut physical = call();
        physical.delivery_settlement = Some(DeliverySettlement::D);
        physical.exercise_amount = Some(dec!(10));
        let error = OptnsEngine
            .evaluate(&physical, &StateProvider::new())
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
