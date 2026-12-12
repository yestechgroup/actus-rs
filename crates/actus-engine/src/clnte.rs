//! CLNTE: credit-linked note — **preview reading (tier C)**.
//!
//! Dictionary v1.4 lists `creditLinkedNote` (`CLNTE`) in the taxonomy only:
//! "A credit linked note is a security with an embedded CDSWP", with no
//! status, terms, matrix, techspec section or testbed. This engine reads it
//! as a note whose holder sells protection on reference entities:
//!
//! - **Note.** The `UDL` entry of `contractStructure` (else the first entry
//!   that is not a reference entity): a PAM, LAM, LAX, NAM, ANN, PBN, ANX or
//!   NAX evaluated by its own engine; the parent role sign
//!   ([`contract_role_sign`]) scales its stream.
//! - **Reference entities.** The `COVE` entries (at least one), matched as
//!   CEG, CEC and CDSWP match covered contracts.
//! - **Credit event.** The earliest observed credit event on a reference
//!   entity with the `creditEventTypeCovered` performance (default `DF`),
//!   after the note's `IED` and before its maturity. The note's later events
//!   are dropped; `XD` pays nothing and carries the note state with the
//!   interest accrued to the event; `STD` at the event plus
//!   `settlementPeriod` pays `sgn x (1 - CECV) x Nt`, with
//!   `coverageOfCreditEnhancement` the protected share (default 1, a total
//!   loss). The accrued coupon is forfeited. Without a credit event the stream
//!   is the note's.
//! - **Window.** `PRD` pays `-sgn x PPRD` and hides earlier events, `TD` pays
//!   `sgn x PTD` and hides later ones. A credit event at or before the status
//!   date is past: the note's later events are dropped and nothing is
//!   reported for it.
//!
//! Spec readings (docs/spec-interpretations.md): SI-055.

use rust_decimal::Decimal;

use actus_model::enums::ContractReferenceRole;
use actus_model::{ContractReference, ContractTerms, ContractType, CreditEventType, EventType};

use crate::common::contract_role_sign;
use crate::composition::{
    apply_window, check_bond, cut_events, embedded, evaluate_child, signed, structure, LEG_TYPES,
};
use crate::credit_enhancement::credit_event_trigger;
use crate::daycount::normalize_timestamp;
use crate::engine::ContractEngine;
use crate::event::{sort_events_of, ContractEvent};
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::EngineError;

/// Implementation of the CLNTE contract type (preview reading, SI-055).
#[derive(Debug, Clone, Copy, Default)]
pub struct ClnteEngine;

impl ContractEngine for ClnteEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Clnte
    }

    /// Evaluates the note, cuts it at the first qualifying credit event on
    /// a reference entity with an `XD` and the `STD` recovery, and applies
    /// the parent purchase and termination window.
    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let (note, entities) = parts(terms)?;
        let note_terms = embedded(note, "note")?;
        check_bond(note_terms, "CLNTE")?;
        let coverage = terms.coverage_of_credit_enhancement.unwrap_or(Decimal::ONE);
        if coverage < Decimal::ZERO || coverage > Decimal::ONE {
            return Err(EngineError::InvalidTransition(format!(
                "CLNTE coverageOfCreditEnhancement {coverage} is not a share between 0 and 1"
            )));
        }
        let sign = contract_role_sign(terms.contract_role);
        let status_date = terms.status_date.map(normalize_timestamp);

        let mut note_events = evaluate_child(note_terms, None, &LEG_TYPES, risk)?;
        let mut events = Vec::new();
        if let Some(end) = note_events.last().map(|event| event.time) {
            let issue = note_terms.initial_exchange_date.map(normalize_timestamp);
            let trigger = credit_event_trigger(
                risk,
                &entities,
                terms
                    .credit_event_type_covered
                    .unwrap_or(CreditEventType::Default),
                issue,
                end,
            )
            .map(|event| normalize_timestamp(event.time))
            .filter(|at| !ends_the_note(&note_events, *at));
            if let Some(at) = trigger {
                note_events.retain(|event| event.time <= at);
                if status_date.is_none_or(|t0| at > t0) {
                    events.extend(cut_events(
                        at,
                        sign,
                        terms,
                        note_terms,
                        &note_events,
                        |notional, _| ((ck(Decimal::ONE) - coverage) * notional).get(),
                    )?);
                }
            }
        }
        for event in note_events {
            events.push(signed(event, sign)?);
        }
        apply_window(terms, sign, &mut events)?;
        sort_events_of(ContractType::Clnte, &mut events);
        Ok(events)
    }
}

/// Whether the note has already ended at `at`: its maturity or termination
/// is at or before it, so there is nothing left to default on.
fn ends_the_note(note_events: &[ContractEvent], at: chrono::NaiveDateTime) -> bool {
    note_events.iter().any(|event| {
        matches!(
            event.event_type,
            EventType::Maturity | EventType::Termination
        ) && event.time <= at
    })
}

/// The note (`UDL`, else the first entry that is not `COVE`) and the
/// reference entities (`COVE`, at least one).
fn parts(
    terms: &ContractTerms,
) -> Result<(&ContractReference, Vec<&ContractReference>), EngineError> {
    let structure = structure(terms)?;
    let is_entity =
        |r: &ContractReference| r.reference_role == Some(ContractReferenceRole::CoveredContract);
    let note = structure
        .iter()
        .find(|r| r.reference_role == Some(ContractReferenceRole::Underlying))
        .or_else(|| structure.iter().find(|r| !is_entity(r)))
        .ok_or_else(|| {
            EngineError::InvalidTransition("contract structure needs a note".to_string())
        })?;
    let entities: Vec<&ContractReference> = structure.iter().filter(|r| is_entity(r)).collect();
    if entities.is_empty() {
        return Err(EngineError::InvalidTransition(
            "a CLNTE needs a reference entity (COVE) in its contract structure".to_string(),
        ));
    }
    Ok((note, entities))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::{ObservedCreditEvent, StateProvider};
    use crate::state::ContractStatus;
    use actus_model::ContractPerformance;
    use chrono::NaiveDateTime;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    /// A three-year 1M note, semiannual 6% 30E360 coupons of 30,000 from
    /// 2026-07-01, maturing 2029-01-01.
    fn note() -> serde_json::Value {
        json!({
            "contractType": "PAM",
            "contractID": "note01",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "contractDealDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "1000000",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2029-01-01T00:00:00",
            "nominalInterestRate": "0.06",
            "cycleAnchorDateOfInterestPayment": "2026-07-01T00:00:00",
            "cycleOfInterestPayment": "P6ML0",
            "dayCountConvention": "30E360"
        })
    }

    /// The reference entity: a loan identified as `ref01`.
    fn entity() -> serde_json::Value {
        json!({
            "contractType": "PAM",
            "contractID": "ref01",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "contractDealDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "5000000",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2030-01-01T00:00:00",
            "nominalInterestRate": "0.04",
            "dayCountConvention": "30E360"
        })
    }

    fn raw() -> serde_json::Value {
        json!({
            "contractType": "CLNTE",
            "contractID": "cln01",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "coverageOfCreditEnhancement": "0.6",
            "settlementPeriod": "P10DL0",
            "contractStructure": [
                {"object": note(), "referenceType": "CNT", "referenceRole": "UDL"},
                {"object": entity(), "referenceType": "CNT", "referenceRole": "COVE"}
            ]
        })
    }

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    fn default_on(id: &str, at: &str) -> StateProvider {
        StateProvider::new().with_observed_credit_event(ObservedCreditEvent {
            time: t(at),
            contract_id: Some(id.to_string()),
            performance: Some(ContractPerformance::Default),
        })
    }

    fn evaluate(raw: serde_json::Value, risk: &StateProvider) -> Vec<ContractEvent> {
        ClnteEngine.evaluate(&terms(raw), risk).expect("evaluates")
    }

    fn evaluate_note() -> Vec<ContractEvent> {
        crate::pam::PamEngine
            .evaluate(&terms(note()), &StateProvider::new())
            .expect("note evaluates")
    }

    /// Without a credit event the stream is exactly the note's.
    #[test]
    fn without_a_credit_event_the_stream_is_the_note() {
        let events = evaluate(raw(), &StateProvider::new());
        assert_eq!(events, evaluate_note());
    }

    /// A default of `ref01` on 2027-03-01: the note pays its coupons up to
    /// 2027-01-01, then `XD` carries 1M x 6% x 60/360 = 10,000 accrued
    /// and `STD` ten days later recovers (1 - 0.6) x 1M = 400,000.
    #[test]
    fn a_default_cuts_the_note_and_recovers_the_unprotected_share() {
        let events = evaluate(raw(), &default_on("ref01", "2027-03-01T00:00:00"));
        let kinds: Vec<EventType> = events.iter().map(|e| e.event_type).collect();
        assert_eq!(
            kinds,
            [
                EventType::InitialExchange,
                EventType::InterestPayment,
                EventType::InterestPayment,
                EventType::Exercise,
                EventType::Settlement,
            ]
        );
        let xd = &events[3];
        assert_eq!(xd.time, t("2027-03-01T00:00:00"));
        assert_eq!(xd.payoff, Decimal::ZERO);
        assert_eq!(xd.state.notional_principal, dec!(1000000));
        assert_eq!(xd.state.accrued_interest, dec!(10000));
        let std = &events[4];
        assert_eq!(std.time, t("2027-03-11T00:00:00"));
        assert_eq!(std.payoff, dec!(400000));
        assert_eq!(std.state.contract_status, ContractStatus::Terminated);
    }

    /// The issuer (`RPL`) sees the holder's stream mirrored.
    #[test]
    fn the_issuer_mirrors_the_holder() {
        let risk = default_on("ref01", "2027-03-01T00:00:00");
        let holder = evaluate(raw(), &risk);
        let mut issuer_raw = raw();
        issuer_raw["contractRole"] = json!("RPL");
        let issuer = evaluate(issuer_raw, &risk);
        assert_eq!(holder.len(), issuer.len());
        for (h, i) in holder.iter().zip(&issuer) {
            assert_eq!(h.payoff, -i.payoff);
        }
    }

    /// Credit events that do not qualify leave the note untouched: another
    /// contract, another performance, before the note's issue, or after its
    /// maturity.
    #[test]
    fn non_qualifying_credit_events_do_not_trigger() {
        let note = evaluate_note();
        for risk in [
            default_on("other", "2027-03-01T00:00:00"),
            default_on("ref01", "2025-06-01T00:00:00"),
            default_on("ref01", "2029-06-01T00:00:00"),
            default_on("ref01", "2029-01-01T00:00:00"),
            StateProvider::new().with_observed_credit_event(ObservedCreditEvent {
                time: t("2027-03-01T00:00:00"),
                contract_id: Some("ref01".to_string()),
                performance: Some(ContractPerformance::Delayed),
            }),
        ] {
            assert_eq!(evaluate(raw(), &risk), note);
        }
    }

    /// The later of two defaults is ignored, and an event before the issue
    /// does not hide a qualifying one after it.
    #[test]
    fn the_first_qualifying_event_after_issue_triggers() {
        let risk = default_on("ref01", "2025-06-01T00:00:00")
            .with_observed_credit_event(ObservedCreditEvent {
                time: t("2028-01-15T00:00:00"),
                contract_id: Some("ref01".to_string()),
                performance: Some(ContractPerformance::Default),
            })
            .with_observed_credit_event(ObservedCreditEvent {
                time: t("2028-03-01T00:00:00"),
                contract_id: Some("ref01".to_string()),
                performance: Some(ContractPerformance::Default),
            });
        let events = evaluate(raw(), &risk);
        let xd = events
            .iter()
            .find(|e| e.event_type == EventType::Exercise)
            .expect("XD");
        assert_eq!(xd.time, t("2028-01-15T00:00:00"));
    }

    /// A credit event at or before the status date is history: the note's
    /// later events are gone and nothing is reported for it.
    #[test]
    fn a_past_credit_event_reports_nothing() {
        let mut past = raw();
        past["statusDate"] = json!("2027-06-01T00:00:00");
        let events = evaluate(past, &default_on("ref01", "2027-03-01T00:00:00"));
        assert!(events.iter().all(|e| e.time <= t("2027-03-01T00:00:00")));
        assert!(events
            .iter()
            .all(|e| !matches!(e.event_type, EventType::Exercise | EventType::Settlement)));
    }

    /// A purchase hides the note's earlier events and pays the price.
    #[test]
    fn purchase_window_applies() {
        let mut bought = raw();
        bought["purchaseDate"] = json!("2026-09-01T00:00:00");
        bought["priceAtPurchaseDate"] = json!("990000");
        let events = evaluate(bought, &StateProvider::new());
        assert_eq!(events[0].event_type, EventType::Purchase);
        assert_eq!(events[0].payoff, dec!(-990000));
        assert!(events.iter().all(|e| e.time >= t("2026-09-01T00:00:00")));
    }

    /// Missing reference entities, a non-bond note, a missing note object
    /// and a coverage outside [0, 1] are errors.
    #[test]
    fn invalid_structures_are_rejected() {
        let mut no_entity = raw();
        no_entity["contractStructure"] =
            json!([{"object": note(), "referenceType": "CNT", "referenceRole": "UDL"}]);
        let mut stock_note = raw();
        stock_note["contractStructure"][0]["object"] = json!({
            "contractType": "STK",
            "contractID": "s",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "currency": "USD"
        });
        let mut no_object = raw();
        no_object["contractStructure"][0] = json!({"object": {"contractIdentifier": "x"}, "referenceType": "CID", "referenceRole": "UDL"});
        let mut too_much = raw();
        too_much["coverageOfCreditEnhancement"] = json!("1.5");
        let mut no_structure = raw();
        no_structure
            .as_object_mut()
            .unwrap()
            .remove("contractStructure");
        for bad in [no_entity, stock_note, no_object, too_much, no_structure] {
            assert!(ClnteEngine
                .evaluate(&terms(bad), &StateProvider::new())
                .is_err());
        }
    }

    /// Unmarked notes: without `UDL` the first non-`COVE` entry is the note.
    #[test]
    fn an_unmarked_note_is_the_first_non_entity() {
        let mut unmarked = raw();
        unmarked["contractStructure"] = json!([
            {"object": entity(), "referenceType": "CNT", "referenceRole": "COVE"},
            {"object": note(), "referenceType": "CNT"}
        ]);
        assert_eq!(evaluate(unmarked, &StateProvider::new()), evaluate_note());
    }
}
