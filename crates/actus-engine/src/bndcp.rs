//! BNDCP: bond with a call or put option — **preview reading (tier C)**.
//!
//! Dictionary v1.4 lists `convertibleNote` (`BNDCP`) in the taxonomy only:
//! "Bonds with a call or put option. If option is exercised, underlying bond
//! ceases to exist", with no status, terms, matrix, techspec section or
//! testbed. This engine reads it as follows:
//!
//! - **Bond.** The `UDL` entry of `contractStructure` (else the first entry),
//!   a PAM, LAM, LAX, NAM or ANN evaluated by its own engine under its own
//!   role; the parent role sign ([`contract_role_sign`]) scales its stream.
//! - **Option.** `optionType` `C` (issuer call) or `P` (holder put);
//!   `optionStrike1` is the redemption price per unit of outstanding notional
//!   (`1` = par). Who exercises does not change the cash flows.
//! - **Exercise.** Not modelled: a past `exerciseDate`, else the earliest
//!   observed `XD` ([`RiskFactorProvider::observed_events`], as for CLM). The
//!   window opens after the bond's `IED` and closes before its `MD` and at
//!   `optionExerciseEndDate`: `E` exercises exactly at `optionExerciseEndDate`,
//!   `A` at any time in the window, `B` on the bond's `IP` dates in it.
//! - **Effect.** Bond events after `XD` are dropped. `XD` pays nothing and
//!   carries the bond state with the interest accrued to `XD`; `STD` at `XD`
//!   plus `settlementPeriod` (business-day shifted) pays
//!   `sgn x (OPS1 x Nt + Ipac)`. Without an exercise the stream is the bond's.
//! - **Window.** `PRD` pays `-sgn x PPRD` and hides earlier events, `TD` pays
//!   `sgn x PTD` and hides later ones. An exercise at or before the status
//!   date is past: the bond's later events are dropped and nothing is reported
//!   for it.
//!
//! Same-timestamp order keeps the dictionary rank of `XD`, so a call on an
//! `IP` date pays the coupon first: `IP, XD, STD`.
//!
//! Spec readings (docs/spec-interpretations.md): SI-051.

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::enums::{ContractReferenceRole, OptionExerciseType, OptionType};
use actus_model::{ContractReference, ContractTerms, ContractType, EventType};

use crate::bcs::evaluate_leg;
use crate::common::contract_role_sign;
use crate::credit_enhancement::{projected_accrued, settlement_date, terminal_state};
use crate::daycount::normalize_timestamp;
use crate::engine::ContractEngine;
use crate::event::{sort_events_of, ContractEvent};
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::state::{ContractState, ContractStatus};
use crate::EngineError;

/// Implementation of the BNDCP contract type (preview reading, SI-051).
#[derive(Debug, Clone, Copy, Default)]
pub struct BndcpEngine;

impl ContractEngine for BndcpEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Bndcp
    }

    /// Evaluates the bond, cuts it at the exercise (if any) with an `XD`
    /// and the `STD` redemption at the strike, and applies the parent
    /// purchase and termination window.
    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let reference = bond(terms)?;
        let bond_terms = reference
            .embedded_contract()
            .ok_or(EngineError::InvalidTransition(
                "bond reference without an embedded contract object".to_string(),
            ))?;
        if !matches!(
            bond_terms.contract_type,
            ContractType::Pam
                | ContractType::Lam
                | ContractType::Lax
                | ContractType::Nam
                | ContractType::Ann
        ) {
            return Err(EngineError::InvalidTransition(
                "the BNDCP bond must be a PAM, LAM, LAX, NAM or ANN contract".to_string(),
            ));
        }
        match terms.option_type {
            None => return Err(EngineError::MissingAttribute("optionType")),
            Some(OptionType::CallPut) => {
                return Err(EngineError::InvalidTransition(
                    "BNDCP needs optionType C or P: an observed exercise does not say \
                     which of a call and a put was exercised"
                        .to_string(),
                ))
            }
            Some(OptionType::Call | OptionType::Put) => {}
        }
        let style = terms
            .option_exercise_type
            .ok_or(EngineError::MissingAttribute("optionExerciseType"))?;
        let strike = terms
            .option_strike1
            .ok_or(EngineError::MissingAttribute("optionStrike1"))?;
        let sign = contract_role_sign(terms.contract_role);
        let status_date = terms.status_date.map(normalize_timestamp);

        let mut bond_events = evaluate_leg(reference, risk)?;
        let exercise = exercise_time(terms, risk);
        let mut events = Vec::new();
        if let Some(xd) = exercise {
            let maturity = bond_events
                .iter()
                .find(|event| event.event_type == EventType::Maturity)
                .map(|event| event.time);
            bond_events.retain(|event| event.time <= xd);
            // A past exercise is a recorded fact: the bond has been redeemed
            // and no longer reports the states the redemption is valued on.
            if status_date.is_none_or(|t0| xd > t0) {
                check_window(xd, style, maturity, terms, bond_terms, &bond_events)?;
                events.extend(exercise_events(
                    xd,
                    strike,
                    sign,
                    terms,
                    bond_terms,
                    &bond_events,
                )?);
            }
        }
        for mut event in bond_events {
            event.payoff = (ck(sign) * event.payoff).get()?;
            event.state.notional_principal = (ck(sign) * event.state.notional_principal).get()?;
            event.state.accrued_interest = (ck(sign) * event.state.accrued_interest).get()?;
            events.push(event);
        }
        apply_window(terms, sign, &mut events)?;
        sort_events_of(ContractType::Bndcp, &mut events);
        Ok(events)
    }
}

/// The bond reference: the `UDL` entry of `contractStructure`, else the
/// first entry.
fn bond(terms: &ContractTerms) -> Result<&ContractReference, EngineError> {
    let structure = terms
        .contract_structure
        .as_deref()
        .ok_or(EngineError::MissingAttribute("contractStructure"))?;
    structure
        .iter()
        .find(|r| r.reference_role == Some(ContractReferenceRole::Underlying))
        .or_else(|| structure.first())
        .ok_or_else(|| {
            EngineError::InvalidTransition("contract structure needs a bond".to_string())
        })
}

/// The exercise time: the `exerciseDate` term, else the earliest observed
/// `XD`.
fn exercise_time(terms: &ContractTerms, risk: &dyn RiskFactorProvider) -> Option<NaiveDateTime> {
    terms.exercise_date.map(normalize_timestamp).or_else(|| {
        risk.observed_events()
            .into_iter()
            .filter(|event| event.event_type == EventType::Exercise)
            .map(|event| normalize_timestamp(event.time))
            .min()
    })
}

/// Rejects an exercise outside the window: after the bond's `IED`, before
/// its `MD`, not after `optionExerciseEndDate`, and at the date the exercise
/// style allows.
fn check_window(
    xd: NaiveDateTime,
    style: OptionExerciseType,
    maturity: Option<NaiveDateTime>,
    terms: &ContractTerms,
    bond_terms: &ContractTerms,
    bond_events: &[ContractEvent],
) -> Result<(), EngineError> {
    let outside = |why: &str| {
        Err(EngineError::InvalidTransition(format!(
            "BNDCP exercise at {xd} {why}"
        )))
    };
    let issue = bond_terms.initial_exchange_date.map(normalize_timestamp);
    if issue.is_some_and(|ied| xd <= ied) {
        return outside("is not after the bond's initial exchange");
    }
    if maturity.is_some_and(|md| xd >= md) {
        return outside("is not before the bond's maturity");
    }
    let end = terms.option_exercise_end_date.map(normalize_timestamp);
    if end.is_some_and(|end| xd > end) {
        return outside("is after the optionExerciseEndDate");
    }
    match style {
        OptionExerciseType::European => {
            let end = end.ok_or(EngineError::MissingAttribute("optionExerciseEndDate"))?;
            if xd != end {
                return outside("is not the European exercise date optionExerciseEndDate");
            }
        }
        OptionExerciseType::Bermudan => {
            let on_coupon = bond_events
                .iter()
                .any(|event| event.event_type == EventType::InterestPayment && event.time == xd);
            if !on_coupon {
                return outside("is not on an interest payment date of the bond");
            }
        }
        OptionExerciseType::American => {}
    }
    Ok(())
}

/// The `XD` carrying the bond state accrued to the exercise, and the `STD`
/// redemption `sgn x (OPS1 x Nt + Ipac)` after the settlement period.
fn exercise_events(
    xd: NaiveDateTime,
    strike: Decimal,
    sign: Decimal,
    terms: &ContractTerms,
    bond_terms: &ContractTerms,
    bond_events: &[ContractEvent],
) -> Result<[ContractEvent; 2], EngineError> {
    let before = bond_events
        .last()
        .map(|event| event.state.clone())
        .unwrap_or_else(|| ContractState::initial(bond_terms));
    let accrued = projected_accrued(&before, xd, bond_terms)?;
    let redemption = (ck(strike) * before.notional_principal + accrued).get()?;
    let std = settlement_date(terms, xd)?;
    let currency = terms.currency.clone().or(bond_terms.currency.clone());
    Ok([
        ContractEvent {
            event_type: EventType::Exercise,
            time: xd,
            payoff: Decimal::ZERO,
            currency: currency.clone(),
            state: ContractState {
                notional_principal: (ck(sign) * before.notional_principal).get()?,
                accrued_interest: (ck(sign) * accrued).get()?,
                status_date: xd,
                ..before
            },
        },
        ContractEvent {
            event_type: EventType::Settlement,
            time: std,
            payoff: (ck(sign) * redemption).get()?,
            currency,
            state: terminal_state(Decimal::ZERO, std, ContractStatus::Terminated),
        },
    ])
}

/// The parent purchase (`PRD`) and termination (`TD`) window.
fn apply_window(
    terms: &ContractTerms,
    sign: Decimal,
    events: &mut Vec<ContractEvent>,
) -> Result<(), EngineError> {
    if let Some(prd) = terms.purchase_date.map(normalize_timestamp) {
        let price = terms
            .price_at_purchase_date
            .ok_or(EngineError::MissingAttribute("priceAtPurchaseDate"))?;
        events.retain(|event| event.time >= prd);
        events.push(ContractEvent {
            event_type: EventType::Purchase,
            time: prd,
            payoff: (-ck(sign) * price).get()?,
            currency: terms.currency.clone(),
            state: terminal_state(Decimal::ZERO, prd, ContractStatus::Active),
        });
    }
    if let Some(td) = terms.termination_date.map(normalize_timestamp) {
        let price = terms.price_at_termination_date.unwrap_or(Decimal::ZERO);
        events.retain(|event| event.time <= td);
        events.push(ContractEvent {
            event_type: EventType::Termination,
            time: td,
            payoff: (ck(sign) * price).get()?,
            currency: terms.currency.clone(),
            state: terminal_state(Decimal::ZERO, td, ContractStatus::Terminated),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::{ObservedEvent, StateProvider};
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    /// A five-year 1M bullet bond, semiannual 5% 30E360 coupons of 25,000
    /// from 2026-07-01, maturing 2031-01-01.
    fn bullet() -> serde_json::Value {
        json!({
            "contractType": "PAM",
            "contractID": "bond01",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "contractDealDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "1000000",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2031-01-01T00:00:00",
            "nominalInterestRate": "0.05",
            "cycleAnchorDateOfInterestPayment": "2026-07-01T00:00:00",
            "cycleOfInterestPayment": "P6ML0",
            "dayCountConvention": "30E360"
        })
    }

    /// The bond held (`RPA`) with an issuer call at par on any coupon date
    /// up to 2030-01-01.
    fn raw(bond: serde_json::Value) -> serde_json::Value {
        json!({
            "contractType": "BNDCP",
            "contractID": "callable01",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "optionType": "C",
            "optionExerciseType": "B",
            "optionStrike1": "1",
            "optionExerciseEndDate": "2030-01-01T00:00:00",
            "contractStructure": [{
                "object": bond,
                "referenceType": "CNT",
                "referenceRole": "UDL"
            }]
        })
    }

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    fn golden() -> ContractTerms {
        terms(raw(bullet()))
    }

    fn exercised(at: &str) -> StateProvider {
        StateProvider::new().with_observed_event(ObservedEvent::new(t(at), EventType::Exercise))
    }

    fn kinds(events: &[ContractEvent]) -> Vec<(EventType, NaiveDateTime)> {
        events.iter().map(|e| (e.event_type, e.time)).collect()
    }

    fn of(events: &[ContractEvent], kind: EventType) -> &ContractEvent {
        events
            .iter()
            .find(|e| e.event_type == kind)
            .expect("event of kind")
    }

    /// Without an exercise the stream is exactly the bond's.
    #[test]
    fn unexercised_stream_is_the_bond() {
        let risk = StateProvider::new();
        let events = BndcpEngine.evaluate(&golden(), &risk).expect("evaluates");
        let bond = crate::evaluate(&terms(bullet()), &risk).expect("bond evaluates");
        assert_eq!(events, bond);
        assert_eq!(of(&events, EventType::Maturity).payoff, dec!(1_000_000));
    }

    /// A call on the 2028-01-01 coupon date: the coupon is paid, then `XD`
    /// with nothing accrued and `STD` redeeming 1 x 1M; nothing after.
    #[test]
    fn call_at_par_on_a_coupon_date() {
        let events = BndcpEngine
            .evaluate(&golden(), &exercised("2028-01-01T00:00:00"))
            .expect("evaluates");
        let tail: Vec<_> = kinds(&events).into_iter().skip(4).collect();
        assert_eq!(
            tail,
            vec![
                (EventType::InterestPayment, t("2028-01-01T00:00:00")),
                (EventType::Exercise, t("2028-01-01T00:00:00")),
                (EventType::Settlement, t("2028-01-01T00:00:00")),
            ]
        );
        let xd = of(&events, EventType::Exercise);
        assert_eq!(xd.payoff, Decimal::ZERO);
        assert_eq!(xd.state.notional_principal, dec!(1_000_000));
        assert_eq!(xd.state.accrued_interest, Decimal::ZERO);
        let std = of(&events, EventType::Settlement);
        assert_eq!(std.payoff, dec!(1_000_000));
        assert_eq!(std.state.contract_status, ContractStatus::Terminated);
        let coupons = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestPayment)
            .count();
        assert_eq!(coupons, 4);
    }

    /// An American put at 102 mid-period (2027-03-01), settled 5 days later:
    /// accrued 1M x 5% x 60/360 = 8,333.33, redemption 1,020,000 + 8,333.33.
    #[test]
    fn american_put_above_par_pays_accrued_interest() {
        let mut put = golden();
        put.option_type = Some(OptionType::Put);
        put.option_exercise_type = Some(OptionExerciseType::American);
        put.option_strike1 = Some(dec!(1.02));
        put.settlement_period = Some("P5D".to_string());
        let events = BndcpEngine
            .evaluate(&put, &exercised("2027-03-01T00:00:00"))
            .expect("evaluates");
        let xd = of(&events, EventType::Exercise);
        assert_eq!(xd.time, t("2027-03-01T00:00:00"));
        assert_eq!(xd.state.accrued_interest.round_dp(2), dec!(8333.33));
        let std = of(&events, EventType::Settlement);
        assert_eq!(std.time, t("2027-03-06T00:00:00"));
        assert_eq!(std.payoff.round_dp(2), dec!(1_028_333.33));
        assert!(events.iter().all(|e| e.time <= std.time));
        assert!(!events.iter().any(|e| e.event_type == EventType::Maturity));
    }

    /// The `exerciseDate` term exercises without an observation.
    #[test]
    fn exercise_date_term_exercises() {
        let mut call = golden();
        call.exercise_date = Some(t("2027-07-01T00:00:00"));
        let events = BndcpEngine
            .evaluate(&call, &StateProvider::new())
            .expect("evaluates");
        assert_eq!(
            of(&events, EventType::Settlement).time,
            call.exercise_date.unwrap()
        );
    }

    /// The seller (`RPL`) side mirrors every payoff and state.
    #[test]
    fn issuer_side_mirrors_the_holder() {
        let risk = exercised("2028-01-01T00:00:00");
        let holder = BndcpEngine.evaluate(&golden(), &risk).expect("evaluates");
        let mut raw_issuer = raw(bullet());
        raw_issuer["contractRole"] = json!("RPL");
        let issuer = BndcpEngine
            .evaluate(&terms(raw_issuer), &risk)
            .expect("evaluates");
        assert_eq!(holder.len(), issuer.len());
        for (h, i) in holder.iter().zip(&issuer) {
            assert_eq!(h.payoff, -i.payoff, "{:?}", h.event_type);
            assert_eq!(
                h.state.notional_principal, -i.state.notional_principal,
                "{:?}",
                h.event_type
            );
        }
    }

    /// Exercises outside the window are rejected.
    #[test]
    fn exercise_outside_the_window_is_rejected() {
        let bermudan_off_coupon = exercised("2027-03-01T00:00:00");
        let late = exercised("2030-07-01T00:00:00");
        let before_issue = exercised("2026-01-01T00:00:00");
        for risk in [bermudan_off_coupon, late, before_issue] {
            let err = BndcpEngine.evaluate(&golden(), &risk).unwrap_err();
            assert!(matches!(err, EngineError::InvalidTransition(_)), "{err}");
        }

        let mut european = golden();
        european.option_exercise_type = Some(OptionExerciseType::European);
        assert!(BndcpEngine
            .evaluate(&european, &exercised("2030-01-01T00:00:00"))
            .is_ok());
        let err = BndcpEngine
            .evaluate(&european, &exercised("2028-01-01T00:00:00"))
            .unwrap_err();
        assert!(matches!(err, EngineError::InvalidTransition(_)), "{err}");
        european.option_exercise_end_date = None;
        let err = BndcpEngine
            .evaluate(&european, &exercised("2028-01-01T00:00:00"))
            .unwrap_err();
        assert!(
            matches!(err, EngineError::MissingAttribute("optionExerciseEndDate")),
            "{err}"
        );

        let mut american = golden();
        american.option_exercise_type = Some(OptionExerciseType::American);
        american.option_exercise_end_date = None;
        let err = BndcpEngine
            .evaluate(&american, &exercised("2031-01-01T00:00:00"))
            .unwrap_err();
        assert!(matches!(err, EngineError::InvalidTransition(_)), "{err}");
    }

    /// Option terms are validated, and the bond must be fixed income.
    #[test]
    fn invalid_terms_are_rejected() {
        let risk = StateProvider::new();
        let mut both = golden();
        both.option_type = Some(OptionType::CallPut);
        assert!(matches!(
            BndcpEngine.evaluate(&both, &risk),
            Err(EngineError::InvalidTransition(_))
        ));
        for (attribute, mut missing) in [
            ("optionType", golden()),
            ("optionExerciseType", golden()),
            ("optionStrike1", golden()),
            ("contractStructure", golden()),
        ] {
            match attribute {
                "optionType" => missing.option_type = None,
                "optionExerciseType" => missing.option_exercise_type = None,
                "optionStrike1" => missing.option_strike1 = None,
                _ => missing.contract_structure = None,
            }
            let err = BndcpEngine.evaluate(&missing, &risk).unwrap_err();
            assert!(
                matches!(err, EngineError::MissingAttribute(a) if a == attribute),
                "{err}"
            );
        }
        let mut empty = golden();
        empty.contract_structure = Some(Vec::new());
        assert!(matches!(
            BndcpEngine.evaluate(&empty, &risk),
            Err(EngineError::InvalidTransition(_))
        ));
        let mut stock = bullet();
        stock["contractType"] = json!("STK");
        assert!(matches!(
            BndcpEngine.evaluate(&terms(raw(stock)), &risk),
            Err(EngineError::InvalidTransition(_))
        ));
        let mut market = raw(bullet());
        market["contractStructure"] = json!([{
            "object": {"marketObjectCode": "IDX"},
            "referenceType": "MOC",
            "referenceRole": "UDL"
        }]);
        assert!(matches!(
            BndcpEngine.evaluate(&terms(market), &risk),
            Err(EngineError::InvalidTransition(_))
        ));
    }

    /// `PRD` hides earlier events and pays the price; `TD` before the
    /// exercise hides it and pays the termination price.
    #[test]
    fn purchase_and_termination_window() {
        let risk = exercised("2028-07-01T00:00:00");
        let mut window = golden();
        window.purchase_date = Some(t("2027-02-01T00:00:00"));
        window.price_at_purchase_date = Some(dec!(1_010_000));
        window.termination_date = Some(t("2028-03-01T00:00:00"));
        window.price_at_termination_date = Some(dec!(1_005_000));
        let events = BndcpEngine.evaluate(&window, &risk).expect("evaluates");
        assert_eq!(
            kinds(&events),
            vec![
                (EventType::Purchase, t("2027-02-01T00:00:00")),
                (EventType::InterestPayment, t("2027-07-01T00:00:00")),
                (EventType::InterestPayment, t("2028-01-01T00:00:00")),
                (EventType::Termination, t("2028-03-01T00:00:00")),
            ]
        );
        assert_eq!(events[0].payoff, dec!(-1_010_000));
        assert_eq!(events[3].payoff, dec!(1_005_000));

        window.price_at_purchase_date = None;
        assert!(matches!(
            BndcpEngine.evaluate(&window, &risk),
            Err(EngineError::MissingAttribute("priceAtPurchaseDate"))
        ));
    }

    /// An exercise at or before the status date is past: the bond is gone,
    /// nothing is reported.
    #[test]
    fn past_exercise_reports_nothing() {
        let mut late_status = raw(bullet());
        late_status["statusDate"] = json!("2028-02-01T00:00:00");
        late_status["contractStructure"][0]["object"]["statusDate"] = json!("2028-02-01T00:00:00");
        let events = BndcpEngine
            .evaluate(&terms(late_status), &exercised("2028-01-01T00:00:00"))
            .expect("evaluates");
        assert!(events.is_empty(), "{:?}", kinds(&events));
    }
}
