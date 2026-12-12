//! NAX: Exotic Negative Amortizer — **preview reading (tier C)**.
//!
//! Dictionary v1.4 lists `exoticNegativeAmortizer` (`NAX`) in the taxonomy
//! as `Planned`: "Exotic version of NAM. However step ups with respect to
//! (i) Principal, (ii) Interest rates are possible", with no terms, matrix,
//! techspec section or testbed. This engine reads it as the LAX array
//! schedules ([`crate::lax`]) with the NAM redemption row:
//!
//! - **Level payment.** Each `PR` pays the segment's `ARPRNXT` (else the
//!   `PRNXT` term, then required) and redeems the residual `PRNXT - IPAC`
//!   ([`crate::common::apply_principal_redemption`]). The payment is never
//!   recalculated: when the interest exceeds it the notional grows.
//! - **Steps.** Principal segments step the payment, rate segments step the
//!   rate (`ARRATE`/`ARFIXVAR`), as in LAX; `INC` segments draw principal.
//! - `maturityDate` is required: the preview does not infer the shifted
//!   maturity of NAM; any residual is repaid at `MD`.
//!
//! Spec readings (docs/spec-interpretations.md): SI-053; the LAX readings
//! it inherits are listed in [`crate::lax`].

use actus_model::{ContractTerms, ContractType};

use crate::engine::ContractEngine;
use crate::event::ContractEvent;
use crate::lax::{evaluate_array, Redemption};
use crate::risk::RiskFactorProvider;
use crate::EngineError;

/// Implementation of the NAX contract type (preview reading, SI-053).
#[derive(Debug, Clone, Copy, Default)]
pub struct NaxEngine;

impl ContractEngine for NaxEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Nax
    }

    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        evaluate_array(terms, risk, Redemption::Negative)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::StateProvider;
    use actus_model::EventType;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;
    use serde_json::json;

    /// A 100,000 loan at 10% 30E360, annual `PR`/`IP` from 2027-01-01 to
    /// 2032-01-01, paying `prnxt` a year.
    fn raw(prnxt: &str) -> serde_json::Value {
        json!({
            "contractType": "NAX",
            "contractID": "nax01",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "contractDealDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "100000",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2032-01-01T00:00:00",
            "nominalInterestRate": "0.1",
            "nextPrincipalRedemptionPayment": prnxt,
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

    fn redemptions(events: &[ContractEvent]) -> Vec<&ContractEvent> {
        events
            .iter()
            .filter(|e| e.event_type == EventType::PrincipalRedemption)
            .collect()
    }

    /// A 5,000 payment against 10,000 of interest: the first `PR` is
    /// 5,000 - 10,000 = -5,000 and the notional grows to 105,000.
    #[test]
    fn interest_above_the_payment_grows_the_notional() {
        let events = NaxEngine
            .evaluate(&terms(raw("5000")), &StateProvider::new())
            .expect("evaluates");
        let first = redemptions(&events)[0];
        assert_eq!(first.payoff, dec!(-5000));
        assert_eq!(first.state.notional_principal, dec!(105000));
        let ip = events
            .iter()
            .find(|e| e.event_type == EventType::InterestPayment)
            .expect("IP");
        assert_eq!(ip.payoff, dec!(10000));
        assert_eq!(
            events.last().map(|e| e.event_type),
            Some(EventType::Maturity)
        );
    }

    /// `ARPRNXT` steps the payment from 12,000 to 30,000 on 2029-01-01:
    /// `PR + IP` equals the segment payment on every `PR` date.
    #[test]
    fn a_principal_segment_steps_the_payment() {
        let mut raw = raw("5000");
        raw["arrayCycleAnchorDateOfPrincipalRedemption"] =
            json!(["2027-01-01T00:00:00", "2029-01-01T00:00:00"]);
        raw["arrayCycleOfPrincipalRedemption"] = json!(["P1YL0", "P1YL0"]);
        raw["arrayNextPrincipalRedemptionPayment"] = json!(["12000", "30000"]);
        let events = NaxEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("evaluates");
        for pr in redemptions(&events) {
            let ip: Decimal = events
                .iter()
                .filter(|e| e.event_type == EventType::InterestPayment && e.time == pr.time)
                .map(|e| e.payoff)
                .sum();
            let step = chrono::NaiveDate::from_ymd_opt(2029, 1, 1).expect("date");
            let expected = if pr.time.date() < step {
                dec!(12000)
            } else {
                dec!(30000)
            };
            assert_eq!(pr.payoff + ip, expected, "{}", pr.time);
        }
    }

    /// The payment and the maturity are required.
    #[test]
    fn payment_and_maturity_are_required() {
        let risk = StateProvider::new();
        let mut no_payment = raw("5000");
        no_payment
            .as_object_mut()
            .unwrap()
            .remove("nextPrincipalRedemptionPayment");
        assert!(matches!(
            NaxEngine.evaluate(&terms(no_payment), &risk),
            Err(EngineError::MissingAttribute(
                "nextPrincipalRedemptionPayment"
            ))
        ));
        let mut no_maturity = raw("5000");
        no_maturity.as_object_mut().unwrap().remove("maturityDate");
        assert!(matches!(
            NaxEngine.evaluate(&terms(no_maturity), &risk),
            Err(EngineError::MissingAttribute("maturityDate"))
        ));
    }
}
