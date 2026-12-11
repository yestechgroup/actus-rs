//! BNDWR: bond with warrant — **preview reading (tier C)**.
//!
//! Dictionary v1.4 lists `warrant` (`BNDWR`) in the taxonomy only: "Bonds
//! with a warrant. If option is exercised, underlying bond continues to
//! exist", with no status, terms, matrix, techspec section or testbed. This
//! engine reads it as a package:
//!
//! - **Bond.** The `FIL` entry of `contractStructure` (else the first entry):
//!   a PAM, LAM, LAX, NAM, ANN, PBN, ANX or NAX
//!   (`composition::BOND_TYPES`) evaluated by its own engine.
//! - **Warrants.** Every `SEL` entry (else every entry after the bond): an
//!   OPTNS evaluated by its own engine, so its exercise, strike and cash
//!   settlement are OPTNS's ([`crate::optns`]). OPTNS pays per unit, so a
//!   warrant leg is scaled by its `quantity` (the number of warrants,
//!   default 1). Physical delivery of the shares stays unsupported (OPTNS
//!   rejects `deliverySettlement = D`).
//! - **Independence.** The warrant's exercise does not touch the bond: the
//!   stream is the bond's events plus every warrant's, each times the parent
//!   role sign (SI-030 reading 4).
//! - **Window.** `PRD` pays `-sgn x PPRD` and hides earlier events, `TD` pays
//!   `sgn x PTD` and hides later ones (`composition::apply_window`).
//!
//! Same-timestamp order keeps the dictionary rank of `XD`, so a warrant's
//! `MD, XD, STD` order survives the parent sort (as for BCS).
//!
//! Spec readings (docs/spec-interpretations.md): SI-054.

use actus_model::enums::ContractReferenceRole;
use actus_model::{ContractReference, ContractTerms, ContractType};

use crate::bcs::evaluate_leg;
use crate::common::contract_role_sign;
use crate::composition::{apply_window, check_bond, signed};
use crate::engine::ContractEngine;
use crate::event::{sort_events_of, ContractEvent};
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::EngineError;

/// Implementation of the BNDWR contract type (preview reading, SI-054).
#[derive(Debug, Clone, Copy, Default)]
pub struct BndwrEngine;

impl ContractEngine for BndwrEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Bndwr
    }

    /// Evaluates the bond and every warrant under their own terms and
    /// merges them under the parent role sign and window.
    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let (bond, warrants) = legs(terms)?;
        check_bond(embedded(bond, "bond")?, "BNDWR")?;
        for warrant in &warrants {
            if embedded(warrant, "warrant")?.contract_type != ContractType::Optns {
                return Err(EngineError::InvalidTransition(
                    "a BNDWR warrant must be an OPTNS contract".to_string(),
                ));
            }
        }
        let sign = contract_role_sign(terms.contract_role);
        let mut events = Vec::new();
        for event in evaluate_leg(bond, risk)? {
            events.push(signed(event, sign)?);
        }
        for warrant in warrants {
            // OPTNS pays per unit (SI-008): the warrant leg scales by the
            // number of warrants attached, its `quantity` (default 1).
            let count = embedded(warrant, "warrant")?
                .quantity
                .unwrap_or(rust_decimal::Decimal::ONE);
            let scale = (ck(sign) * count).get()?;
            for event in evaluate_leg(warrant, risk)? {
                events.push(signed(event, scale)?);
            }
        }
        apply_window(terms, sign, &mut events)?;
        sort_events_of(ContractType::Bndwr, &mut events);
        Ok(events)
    }
}

/// The bond (`FIL`, else the first entry) and the warrants (`SEL`, else the
/// other entries); at least one warrant is required.
fn legs(
    terms: &ContractTerms,
) -> Result<(&ContractReference, Vec<&ContractReference>), EngineError> {
    let structure = terms
        .contract_structure
        .as_deref()
        .ok_or(EngineError::MissingAttribute("contractStructure"))?;
    let bond = structure
        .iter()
        .find(|r| r.reference_role == Some(ContractReferenceRole::FirstLeg))
        .or_else(|| structure.first())
        .ok_or_else(|| {
            EngineError::InvalidTransition("contract structure needs a bond".to_string())
        })?;
    let marked: Vec<&ContractReference> = structure
        .iter()
        .filter(|r| r.reference_role == Some(ContractReferenceRole::SecondLeg))
        .collect();
    let warrants = if marked.is_empty() {
        structure
            .iter()
            .filter(|r| !std::ptr::eq(*r, bond))
            .collect()
    } else {
        marked
    };
    if warrants.is_empty() {
        return Err(EngineError::InvalidTransition(
            "a BNDWR needs at least one warrant in its contract structure".to_string(),
        ));
    }
    Ok((bond, warrants))
}

/// The embedded contract of a leg reference; `what` names the leg in the
/// error.
fn embedded<'a>(
    reference: &'a ContractReference,
    what: &str,
) -> Result<&'a ContractTerms, EngineError> {
    reference.embedded_contract().ok_or_else(|| {
        EngineError::InvalidTransition(format!(
            "{what} reference without an embedded contract object"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::StateProvider;
    use actus_model::EventType;
    use chrono::NaiveDateTime;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    /// A two-year 1M bond, annual 3% 30E360 coupons of 30,000.
    fn bond() -> serde_json::Value {
        json!({
            "contractType": "PAM",
            "contractID": "bond01",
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

    /// 1,000 European calls on `EQ` at 50, expiring 2027-06-30, cash
    /// settled.
    fn warrant() -> serde_json::Value {
        json!({
            "contractType": "OPTNS",
            "contractID": "warrant01",
            "contractRole": "BUY",
            "currency": "USD",
            "statusDate": "2025-12-31T00:00:00",
            "maturityDate": "2027-06-30T00:00:00",
            "quantity": "1000",
            "optionExerciseType": "E",
            "optionType": "C",
            "optionStrike1": "50",
            "deliverySettlement": "S",
            "contractStructure": [{
                "object": {"marketObjectCode": "EQ"},
                "referenceType": "MOC",
                "referenceRole": "UDL"
            }]
        })
    }

    fn reference(object: serde_json::Value, role: &str) -> serde_json::Value {
        json!({"object": object, "referenceType": "CNT", "referenceRole": role})
    }

    fn raw() -> serde_json::Value {
        json!({
            "contractType": "BNDWR",
            "contractID": "bndwr01",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "contractStructure": [reference(bond(), "FIL"), reference(warrant(), "SEL")]
        })
    }

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    fn spot(price: Decimal) -> StateProvider {
        StateProvider::new().with_index("EQ", t("2027-06-30T00:00:00"), price)
    }

    fn total(events: &[ContractEvent], kind: EventType) -> Decimal {
        events
            .iter()
            .filter(|e| e.event_type == kind)
            .map(|e| e.payoff)
            .sum()
    }

    /// Spot 62 at expiry: the warrant settles 1,000 x (62 - 50) = 12,000 and
    /// the bond still pays both coupons and its principal.
    #[test]
    fn exercised_warrant_leaves_the_bond_running() {
        let events = BndwrEngine
            .evaluate(&terms(raw()), &spot(dec!(62)))
            .expect("evaluates");
        assert_eq!(total(&events, EventType::Settlement), dec!(12_000));
        assert_eq!(total(&events, EventType::InterestPayment), dec!(60_000));
        let maturities: Vec<_> = events
            .iter()
            .filter(|e| e.event_type == EventType::Maturity)
            .map(|e| (e.time, e.payoff))
            .collect();
        assert_eq!(
            maturities,
            vec![
                (t("2027-06-30T00:00:00"), Decimal::ZERO),
                (t("2028-01-01T00:00:00"), dec!(1_000_000)),
            ]
        );
        assert!(events.windows(2).all(|w| w[0].time <= w[1].time));
    }

    /// Out of the money the warrant settles nothing; the stream is the bond
    /// plus the warrant's zero events.
    #[test]
    fn worthless_warrant_is_the_bond() {
        let risk = spot(dec!(40));
        let events = BndwrEngine
            .evaluate(&terms(raw()), &risk)
            .expect("evaluates");
        assert_eq!(total(&events, EventType::Settlement), Decimal::ZERO);
        let bond_only = crate::evaluate(&terms(bond()), &risk).expect("bond");
        let paid: Decimal = events.iter().map(|e| e.payoff).sum();
        let bond_paid: Decimal = bond_only.iter().map(|e| e.payoff).sum();
        assert_eq!(paid, bond_paid);
    }

    /// The issuer side mirrors every payoff.
    #[test]
    fn issuer_mirrors_holder() {
        let risk = spot(dec!(62));
        let holder = BndwrEngine
            .evaluate(&terms(raw()), &risk)
            .expect("evaluates");
        let mut raw = raw();
        raw["contractRole"] = json!("RPL");
        let issuer = BndwrEngine.evaluate(&terms(raw), &risk).expect("evaluates");
        assert_eq!(holder.len(), issuer.len());
        for (h, i) in holder.iter().zip(&issuer) {
            assert_eq!(h.payoff, -i.payoff, "{:?}", h.event_type);
        }
    }

    /// Without roles the first entry is the bond and the rest are warrants;
    /// two warrants both settle.
    #[test]
    fn unmarked_legs_and_several_warrants() {
        let mut second = warrant();
        second["contractID"] = json!("warrant02");
        second["optionStrike1"] = json!("60");
        let mut raw = raw();
        raw["contractStructure"] = json!([
            {"object": bond(), "referenceType": "CNT"},
            {"object": warrant(), "referenceType": "CNT"},
            {"object": second, "referenceType": "CNT"}
        ]);
        let events = BndwrEngine
            .evaluate(&terms(raw), &spot(dec!(62)))
            .expect("evaluates");
        assert_eq!(total(&events, EventType::Settlement), dec!(14_000));
    }

    /// The purchase window hides earlier events and pays the price.
    #[test]
    fn purchase_window() {
        let mut raw = raw();
        raw["purchaseDate"] = json!("2026-06-01T00:00:00");
        raw["priceAtPurchaseDate"] = json!("1020000");
        let events = BndwrEngine
            .evaluate(&terms(raw), &spot(dec!(62)))
            .expect("evaluates");
        assert_eq!(events[0].event_type, EventType::Purchase);
        assert_eq!(events[0].payoff, dec!(-1_020_000));
        assert!(!events
            .iter()
            .any(|e| e.event_type == EventType::InitialExchange));
    }

    /// Structure errors: none, no warrant, a non-OPTNS warrant, a non-bond,
    /// a market object reference as the bond.
    #[test]
    fn invalid_structures_are_rejected() {
        let risk = spot(dec!(62));
        let invalid = |raw: serde_json::Value| {
            matches!(
                BndwrEngine.evaluate(&terms(raw), &risk),
                Err(EngineError::InvalidTransition(_))
            )
        };
        let mut none = raw();
        none.as_object_mut().unwrap().remove("contractStructure");
        assert!(matches!(
            BndwrEngine.evaluate(&terms(none), &risk),
            Err(EngineError::MissingAttribute("contractStructure"))
        ));
        let mut empty = raw();
        empty["contractStructure"] = json!([]);
        assert!(invalid(empty));
        let mut lone = raw();
        lone["contractStructure"] = json!([reference(bond(), "FIL")]);
        assert!(invalid(lone));
        let mut not_option = raw();
        not_option["contractStructure"] =
            json!([reference(bond(), "FIL"), reference(bond(), "SEL")]);
        assert!(invalid(not_option));
        let mut stock = bond();
        stock["contractType"] = json!("STK");
        let mut not_bond = raw();
        not_bond["contractStructure"] =
            json!([reference(stock, "FIL"), reference(warrant(), "SEL")]);
        assert!(invalid(not_bond));
        let mut market = raw();
        market["contractStructure"] = json!([
            {"object": {"marketObjectCode": "EQ"}, "referenceType": "MOC", "referenceRole": "FIL"},
            reference(warrant(), "SEL")
        ]);
        assert!(invalid(market));
    }
}
