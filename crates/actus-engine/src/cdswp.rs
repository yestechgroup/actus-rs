//! CDSWP: Credit Default Swap — **preview reading (tier C)**.
//!
//! Neither the techspec nor the dictionary v1.4 define the type beyond its
//! taxonomy entry: the techspec has no CDSWP section and the applicability
//! matrix has no CDSWP column. This engine implements the smallest reading
//! that reuses the credit enhancement machinery of CEG
//! (docs/spec-interpretations.md SI-031; applicability SI-033):
//!
//! - **Reference entity.** The covered contracts of `contractStructure`
//!   (`COVE`-tagged references, else every embedded `CNT` reference; `CID`
//!   references name a contract by identifier only), exactly as CEG reads
//!   them ([`crate::ceg::covered_contracts`]).
//! - **Protection leg** (CEG-style). The protected notional is
//!   `CECV x exposure`: the swap's own `notionalPrincipal` when set, else the
//!   covered contracts' aggregate per `guaranteedExposure`
//!   ([`crate::ceg::exposure`]). The first qualifying observed credit event
//!   (covered identifier, contract performance equal to
//!   `creditEventTypeCovered`, default `DF`, at or before maturity)
//!   triggers an `XD` at the credit event time (zero payoff, the signed
//!   protected notional as state) and a `STD` at the credit event time plus
//!   `settlementPeriod`, paying `sgn x (protection - accrued premium)`.
//!   The swap then terminates.
//! - **Premium leg.** The CEG fee schedule (`FEANX`/`FECL`/`FER`/`FEB`,
//!   [`crate::ceg::fee_schedule`]) is the premium the protection buyer
//!   pays: each `FP` pays `-sgn x premium`. Unlike CEG, whose testbed pays
//!   the fee to the `BUY` side, the protection buyer is the premium payer.
//!   Premiums at or before the credit event remain; the premium accrued
//!   since the last premium date is netted into the settlement.
//! - **Without a credit event** the premiums run to maturity (`MD` term,
//!   else the latest covered maturity) and a zero-payoff `MD` closes the
//!   stream. A purchase after the status date pays `-sgn x PPRD`.
//!
//! Contract role sign: `BUY` (protection buyer) `+1`, `SEL` (protection
//! seller) `-1`, per [`contract_role_sign`].

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{ContractTerms, ContractType, CreditEventType, EventType};

use crate::ceg::{accrued_fee, covered_contracts, exposure, fee_schedule};
use crate::common::contract_role_sign;
use crate::credit_enhancement::{
    credit_event_trigger, event_state, maturity_date, settlement_date, terminal_state,
};
use crate::daycount::normalize_timestamp;
use crate::engine::ContractEngine;
use crate::event::{sort_events, ContractEvent};
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::state::{ContractState, ContractStatus};
use crate::EngineError;

/// Implementation of the CDSWP contract type (preview reading, SI-031).
#[derive(Debug, Clone, Copy, Default)]
pub struct CdswpEngine;

impl ContractEngine for CdswpEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Cdswp
    }

    /// Evaluates the premium leg and the credit-event protection leg.
    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let structure = terms
            .contract_structure
            .as_deref()
            .ok_or(EngineError::MissingAttribute("contractStructure"))?;
        let covered = covered_contracts(structure);
        if covered.is_empty() {
            return Err(EngineError::InvalidTransition(
                "contract structure needs a covered (reference entity) contract".to_string(),
            ));
        }
        let sign = contract_role_sign(terms.contract_role);
        let maturity = maturity_date(terms, &covered)?;
        let t0 = ContractState::initial(terms).status_date;
        let coverage = terms.coverage_of_credit_enhancement.unwrap_or(Decimal::ONE);
        let trigger = credit_event_trigger(
            risk,
            &covered,
            terms
                .credit_event_type_covered
                .unwrap_or(CreditEventType::Default),
            maturity,
        );
        let protection = |t: NaiveDateTime| -> Result<Decimal, EngineError> {
            (ck(coverage) * exposure(terms, &covered, t, risk)?).get()
        };

        let mut events = Vec::new();
        if let Some(purchase) = terms.purchase_date.map(normalize_timestamp) {
            if purchase > t0 {
                let price = terms
                    .price_at_purchase_date
                    .ok_or(EngineError::MissingAttribute("priceAtPurchaseDate"))?;
                events.push(ContractEvent {
                    event_type: EventType::Purchase,
                    time: purchase,
                    payoff: (-ck(sign) * price).get()?,
                    currency: terms.currency.clone(),
                    state: event_state((ck(sign) * protection(purchase)?).get()?, purchase),
                });
            }
        }

        let cutoff = trigger.as_ref().map_or(maturity, |t| t.time);
        let premiums = fee_schedule(terms, &covered, maturity, coverage, risk)?;
        for premium in &premiums {
            if premium.time > cutoff || premium.time <= t0 {
                continue;
            }
            events.push(ContractEvent {
                event_type: EventType::FeePayment,
                time: premium.time,
                payoff: (-ck(sign) * premium.amount).get()?,
                currency: terms.currency.clone(),
                state: event_state((ck(sign) * premium.notional).get()?, premium.time),
            });
        }

        match trigger {
            Some(credit_event) => {
                let protected = protection(credit_event.time)?;
                let premium_accrued = accrued_fee(terms, &premiums, credit_event.time)?;
                let settlement_time = settlement_date(terms, credit_event.time)?;
                events.push(ContractEvent {
                    event_type: EventType::Exercise,
                    time: credit_event.time,
                    payoff: Decimal::ZERO,
                    currency: terms.currency.clone(),
                    state: event_state((ck(sign) * protected).get()?, credit_event.time),
                });
                events.push(ContractEvent {
                    event_type: EventType::Settlement,
                    time: settlement_time,
                    payoff: (ck(sign) * (ck(protected) - premium_accrued)).get()?,
                    currency: terms.currency.clone(),
                    state: terminal_state(
                        Decimal::ZERO,
                        settlement_time,
                        ContractStatus::Terminated,
                    ),
                });
            }
            None => events.push(ContractEvent {
                event_type: EventType::Maturity,
                time: maturity,
                payoff: Decimal::ZERO,
                currency: terms.currency.clone(),
                state: terminal_state(Decimal::ZERO, maturity, ContractStatus::Matured),
            }),
        }
        sort_events(&mut events);
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::{ObservedCreditEvent, StateProvider};
    use actus_model::{ContractPerformance, ContractRole, GuaranteedExposure};
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    fn reference_bond() -> serde_json::Value {
        json!({
            "object": {
                "contractType": "PAM",
                "contractID": "bond01",
                "statusDate": "2025-01-01T00:00:00",
                "contractDealDate": "2025-01-01T00:00:00",
                "currency": "USD",
                "notionalPrincipal": "1000000",
                "initialExchangeDate": "2025-01-01T00:00:00",
                "maturityDate": "2026-01-01T00:00:00",
                "nominalInterestRate": "0.04",
                "cycleAnchorDateOfInterestPayment": "2025-01-01T00:00:00",
                "cycleOfInterestPayment": "P6ML0",
                "dayCountConvention": "30E360",
                "contractRole": "RPA"
            },
            "referenceType": "CNT",
            "referenceRole": "COVE"
        })
    }

    /// Protection on 10M of the reference entity: a 1% (100bp) quarterly
    /// premium on a 30E360 basis, coverage 1 (the full notional is paid on
    /// default; recovery is left to the consumer).
    fn golden() -> ContractTerms {
        terms(json!({
            "contractType": "CDSWP",
            "contractID": "cds01",
            "contractRole": "BUY",
            "currency": "USD",
            "statusDate": "2024-12-31T00:00:00",
            "maturityDate": "2026-01-01T00:00:00",
            "notionalPrincipal": "10000000",
            "creditEventTypeCovered": "DF",
            "feeRate": "0.01",
            "feeBasis": "N",
            "cycleAnchorDateOfFee": "2025-01-01T00:00:00",
            "cycleOfFee": "P3ML0",
            "dayCountConvention": "30E360",
            "contractStructure": [reference_bond()]
        }))
    }

    fn default_on(time: &str, id: &str) -> StateProvider {
        StateProvider::new().with_observed_credit_event(ObservedCreditEvent {
            time: t(time),
            contract_id: Some(id.to_string()),
            performance: Some(ContractPerformance::Default),
        })
    }

    fn stream(events: &[ContractEvent]) -> Vec<(EventType, NaiveDateTime, Decimal)> {
        events
            .iter()
            .map(|e| (e.event_type, e.time, e.payoff))
            .collect()
    }

    /// Without a credit event the buyer pays 1% x 10M x 90/360 = 25,000 per
    /// quarter (the anchor accrues zero) and a zero-payoff `MD` closes.
    #[test]
    fn premiums_run_to_maturity_without_a_credit_event() {
        let events = CdswpEngine
            .evaluate(&golden(), &StateProvider::new())
            .expect("events");
        assert_eq!(
            stream(&events),
            vec![
                (EventType::FeePayment, t("2025-01-01T00:00:00"), dec!(0)),
                (
                    EventType::FeePayment,
                    t("2025-04-01T00:00:00"),
                    dec!(-25000)
                ),
                (
                    EventType::FeePayment,
                    t("2025-07-01T00:00:00"),
                    dec!(-25000)
                ),
                (
                    EventType::FeePayment,
                    t("2025-10-01T00:00:00"),
                    dec!(-25000)
                ),
                (
                    EventType::FeePayment,
                    t("2026-01-01T00:00:00"),
                    dec!(-25000)
                ),
                (EventType::Maturity, t("2026-01-01T00:00:00"), dec!(0)),
            ]
        );
        // The anchor premium is an unsigned zero on the wire.
        assert_eq!(events[0].payoff.to_string(), "0");
        // The premium states carry the signed protected notional.
        assert_eq!(events[1].state.notional_principal, dec!(10000000));
        let md = events.last().expect("MD");
        assert_eq!(md.state.contract_status, ContractStatus::Matured);
    }

    /// A default on 2025-08-16: premiums up to July remain, `XD` reports the
    /// 10M protection, and `STD` pays 10M less the premium accrued since
    /// 07-01: 30E360 07-01 -> 08-16 is 45 days, 0.01 x 10M x 45/360 =
    /// 12,500, so the buyer receives 9,987,500.
    #[test]
    fn default_triggers_protection_net_of_accrued_premium() {
        let events = CdswpEngine
            .evaluate(&golden(), &default_on("2025-08-16T00:00:00", "bond01"))
            .expect("events");
        assert_eq!(
            stream(&events),
            vec![
                (EventType::FeePayment, t("2025-01-01T00:00:00"), dec!(0)),
                (
                    EventType::FeePayment,
                    t("2025-04-01T00:00:00"),
                    dec!(-25000)
                ),
                (
                    EventType::FeePayment,
                    t("2025-07-01T00:00:00"),
                    dec!(-25000)
                ),
                (EventType::Exercise, t("2025-08-16T00:00:00"), dec!(0)),
                (
                    EventType::Settlement,
                    t("2025-08-16T00:00:00"),
                    dec!(9987500)
                ),
            ]
        );
        assert_eq!(events[3].state.notional_principal, dec!(10000000));
        assert_eq!(events[4].state.notional_principal, dec!(0));
        assert_eq!(events[4].state.contract_status, ContractStatus::Terminated);
    }

    /// The protection seller mirrors the buyer: premiums received (+25,000)
    /// and protection paid (-9,987,500).
    #[test]
    fn seller_role_flips_both_legs() {
        let mut swap = golden();
        swap.contract_role = Some(ContractRole::Sel);
        let events = CdswpEngine
            .evaluate(&swap, &default_on("2025-08-16T00:00:00", "bond01"))
            .expect("events");
        let payoffs: Vec<Decimal> = events.iter().map(|e| e.payoff).collect();
        assert_eq!(
            payoffs,
            vec![dec!(0), dec!(25000), dec!(25000), dec!(0), dec!(-9987500)]
        );
        assert_eq!(events[3].state.notional_principal, dec!(-10000000));
    }

    /// Coverage 0.6 (a 40% recovery convention) scales the protection and
    /// the premium notional: 0.01 x 6M x 0.25 = 15,000 per quarter, and the
    /// settlement pays 6M - 0.01 x 6M x 45/360 = 6M - 7,500.
    #[test]
    fn coverage_scales_protection_and_premiums() {
        let mut swap = golden();
        swap.coverage_of_credit_enhancement = Some(dec!(0.6));
        let events = CdswpEngine
            .evaluate(&swap, &default_on("2025-08-16T00:00:00", "bond01"))
            .expect("events");
        assert_eq!(events[1].payoff, dec!(-15000));
        let std = events.last().expect("STD");
        assert_eq!(std.payoff, dec!(5992500));
    }

    /// Without its own notional the protection follows the reference
    /// entity's exposure: the 1M bond notional, 0.01 x 1M x 0.25 = 2,500
    /// per quarter; on default 1M - 0.01 x 1M x 45/360 = 998,750.
    #[test]
    fn reference_exposure_drives_the_notional_without_own_notional() {
        let mut swap = golden();
        swap.notional_principal = None;
        swap.guaranteed_exposure = Some(GuaranteedExposure::NominalValue);
        let events = CdswpEngine
            .evaluate(&swap, &default_on("2025-08-16T00:00:00", "bond01"))
            .expect("events");
        assert_eq!(events[1].payoff, dec!(-2500));
        assert_eq!(events.last().expect("STD").payoff, dec!(998750));
    }

    /// A settlement period delays the `STD`; the `XD` stays at the event.
    #[test]
    fn settlement_period_delays_the_settlement() {
        let mut swap = golden();
        swap.settlement_period = Some("P3D".to_string());
        let events = CdswpEngine
            .evaluate(&swap, &default_on("2025-08-16T00:00:00", "bond01"))
            .expect("events");
        let std = events.last().expect("STD");
        assert_eq!(std.event_type, EventType::Settlement);
        assert_eq!(std.time, t("2025-08-19T00:00:00"));
    }

    /// Credit events on other entities, of another performance, or after
    /// maturity leave the premium leg running to maturity.
    #[test]
    fn non_qualifying_credit_events_do_not_trigger() {
        for risk in [
            default_on("2025-08-16T00:00:00", "other"),
            default_on("2026-06-01T00:00:00", "bond01"),
            StateProvider::new().with_observed_credit_event(ObservedCreditEvent {
                time: t("2025-08-16T00:00:00"),
                contract_id: Some("bond01".to_string()),
                performance: Some(ContractPerformance::Delayed),
            }),
        ] {
            let events = CdswpEngine.evaluate(&golden(), &risk).expect("events");
            assert_eq!(events.len(), 6);
            assert_eq!(events.last().expect("MD").event_type, EventType::Maturity);
        }
    }

    /// An upfront payment at purchase: the buyer pays 50,000.
    #[test]
    fn purchase_pays_the_upfront_price() {
        let mut swap = golden();
        swap.purchase_date = Some(t("2025-02-01T00:00:00"));
        swap.price_at_purchase_date = Some(dec!(50000));
        let events = CdswpEngine
            .evaluate(&swap, &StateProvider::new())
            .expect("events");
        let prd = events
            .iter()
            .find(|e| e.event_type == EventType::Purchase)
            .expect("PRD");
        assert_eq!(prd.payoff, dec!(-50000));
        assert_eq!(prd.state.notional_principal, dec!(10000000));

        swap.price_at_purchase_date = None;
        let error = CdswpEngine
            .evaluate(&swap, &StateProvider::new())
            .unwrap_err();
        assert!(matches!(
            error,
            EngineError::MissingAttribute("priceAtPurchaseDate")
        ));
    }

    #[test]
    fn missing_structure_reference_or_maturity_is_an_error() {
        let error = CdswpEngine
            .evaluate(
                &terms(json!({"contractType": "CDSWP", "contractRole": "BUY"})),
                &StateProvider::new(),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            EngineError::MissingAttribute("contractStructure")
        ));

        let mut swap = golden();
        swap.contract_structure = Some(Vec::new());
        let error = CdswpEngine
            .evaluate(&swap, &StateProvider::new())
            .unwrap_err();
        assert!(matches!(error, EngineError::InvalidTransition(_)));

        // An identifier reference carries no maturity of its own.
        let swap = terms(json!({
            "contractType": "CDSWP",
            "contractRole": "BUY",
            "notionalPrincipal": "1000",
            "contractStructure": [{
                "object": {"contractIdentifier": "bond01"},
                "referenceType": "CID",
                "referenceRole": "COVE"
            }]
        }));
        let error = CdswpEngine
            .evaluate(&swap, &StateProvider::new())
            .unwrap_err();
        assert!(matches!(
            error,
            EngineError::MissingAttribute("maturityDate")
        ));
    }
}
