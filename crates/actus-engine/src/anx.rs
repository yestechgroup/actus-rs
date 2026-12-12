//! ANX: Exotic Annuity — **preview reading (tier C)**.
//!
//! Dictionary v1.4 lists `exoticAnnuity` (`ANX`) in the taxonomy only:
//! "Exotic version of ANN. However step ups with respect to (i) Principal,
//! (ii) Interest rates are possible", with no status, terms, matrix,
//! techspec section or testbed. This engine reads it as the LAX array
//! schedules ([`crate::lax`]) with the annuity redemption row:
//!
//! - **Schedules.** `ARPRANX/ARPRCL` (principal), `ARIPANX/ARIPCL`
//!   (interest) and `ARRRANX/ARRRCL/ARRATE/ARFIXVAR` (rate steps) as in LAX,
//!   or the scalar cycles.
//! - **Level payment.** Each `PR` pays `PRNXT` and redeems the residual
//!   `PRNXT - IPAC` (the NAM row). `PRNXT` is the segment's `ARPRNXT`, else
//!   the `PRNXT` term, else the annuity over the remaining `PR` times and
//!   the maturity, re-dimensioned at the first `PR` of each principal segment
//!   and after every rate reset (`ann::level_payment`). On a single
//!   segment this is ANN's payment; no separate `PRF` event is emitted.
//! - `INC` segments increase the principal as in LAX (`PI`).
//! - `maturityDate` is required: the preview does not infer a maturity.
//!
//! Spec readings (docs/spec-interpretations.md): SI-053; the LAX readings
//! it inherits are listed in [`crate::lax`].

use actus_model::{ContractTerms, ContractType};

use crate::engine::ContractEngine;
use crate::event::ContractEvent;
use crate::lax::{evaluate_array, Redemption};
use crate::risk::RiskFactorProvider;
use crate::EngineError;

/// Implementation of the ANX contract type (preview reading, SI-053).
#[derive(Debug, Clone, Copy, Default)]
pub struct AnxEngine;

impl ContractEngine for AnxEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Anx
    }

    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        evaluate_array(terms, risk, Redemption::Annuity)
    }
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
    use std::collections::BTreeMap;

    /// A 100,000 five-year annuity, 6% 30E360, annual `PR`/`IP` from
    /// 2027-01-01.
    fn raw(contract_type: &str) -> serde_json::Value {
        json!({
            "contractType": contract_type,
            "contractID": "anx01",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "contractDealDate": "2025-12-31T00:00:00",
            "currency": "EUR",
            "notionalPrincipal": "100000",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2031-01-01T00:00:00",
            "nominalInterestRate": "0.06",
            "cycleAnchorDateOfPrincipalRedemption": "2027-01-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1YL0",
            "cycleAnchorDateOfInterestPayment": "2027-01-01T00:00:00",
            "cycleOfInterestPayment": "P1YL0",
            "dayCountConvention": "30E360"
        })
    }

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    /// Principal plus interest paid per date (`PR`, `IP`, `MD`).
    fn paid_by_date(events: &[ContractEvent]) -> BTreeMap<NaiveDateTime, Decimal> {
        let mut out = BTreeMap::new();
        for e in events.iter().filter(|e| {
            matches!(
                e.event_type,
                EventType::PrincipalRedemption | EventType::InterestPayment | EventType::Maturity
            )
        }) {
            *out.entry(e.time).or_insert(Decimal::ZERO) += e.payoff;
        }
        out
    }

    fn close(a: Decimal, b: Decimal) -> bool {
        (a - b).abs() < dec!(0.000001)
    }

    /// With one segment the ANX payment is ANN's: 100,000 x 6% / (1 -
    /// 1.06^-5) = 23,739.64 every year.
    #[test]
    fn a_single_segment_is_the_annuity() {
        let risk = StateProvider::new();
        let anx = paid_by_date(&AnxEngine.evaluate(&terms(raw("ANX")), &risk).expect("ANX"));
        let ann = paid_by_date(&crate::evaluate(&terms(raw("ANN")), &risk).expect("ANN"));
        assert_eq!(anx.len(), 5);
        assert_eq!(
            anx.keys().collect::<Vec<_>>(),
            ann.keys().collect::<Vec<_>>()
        );
        for (date, paid) in &anx {
            assert!(
                close(*paid, ann[date]),
                "{date}: ANX {paid} vs ANN {}",
                ann[date]
            );
            assert_eq!(paid.round_dp(2), dec!(23739.64), "{date}");
        }
    }

    /// A fixed step to 8% on 2029-01-01 re-dimensions the payment over the
    /// remaining two years: level before, level and higher after, and the
    /// notional is fully repaid at maturity.
    #[test]
    fn a_rate_step_re_dimensions_the_payment() {
        let mut raw = raw("ANX");
        raw["arrayCycleAnchorDateOfRateReset"] = json!(["2029-01-01T00:00:00"]);
        raw["arrayRate"] = json!(["0.08"]);
        raw["arrayFixedVariable"] = json!(["F"]);
        let events = AnxEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("evaluates");
        let paid: Vec<Decimal> = paid_by_date(&events).into_values().collect();
        assert_eq!(paid.len(), 5);
        assert!(
            close(paid[0], paid[1]) && close(paid[1], paid[2]),
            "{paid:?}"
        );
        assert!(close(paid[3], paid[4]), "{paid:?}");
        assert!(paid[3] > paid[2], "{paid:?}");
        let last = events.last().expect("MD");
        assert_eq!(last.event_type, EventType::Maturity);
        assert_eq!(last.state.notional_principal, Decimal::ZERO);
        let principal: Decimal = events
            .iter()
            .filter(|e| {
                matches!(
                    e.event_type,
                    EventType::PrincipalRedemption | EventType::Maturity
                )
            })
            .map(|e| e.payoff)
            .sum();
        assert!(close(principal, dec!(100000)), "{principal}");
    }

    /// `ARPRNXT` sets each segment's level payment: 30,000 for two years,
    /// then 20,000; the residual is repaid at maturity.
    #[test]
    fn array_payments_override_the_annuity() {
        let mut raw = raw("ANX");
        raw["arrayCycleAnchorDateOfPrincipalRedemption"] =
            json!(["2027-01-01T00:00:00", "2029-01-01T00:00:00"]);
        raw["arrayCycleOfPrincipalRedemption"] = json!(["P1YL0", "P1YL0"]);
        raw["arrayNextPrincipalRedemptionPayment"] = json!(["30000", "20000"]);
        let events = AnxEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("evaluates");
        let paid: Vec<Decimal> = paid_by_date(&events).into_values().collect();
        assert_eq!(
            paid[..4],
            [dec!(30000), dec!(30000), dec!(20000), dec!(20000)]
        );
    }

    /// The preview needs a maturity.
    #[test]
    fn maturity_is_required() {
        let mut raw = raw("ANX");
        raw.as_object_mut().unwrap().remove("maturityDate");
        assert!(matches!(
            AnxEngine.evaluate(&terms(raw), &StateProvider::new()),
            Err(EngineError::MissingAttribute("maturityDate"))
        ));
    }
}
