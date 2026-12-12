//! PBN: Perpetual Bond — **preview reading (tier C)**.
//!
//! Dictionary v1.4 lists `perpetualBonds` (`PBN`) in the taxonomy only:
//! "Bonds without any maturity date. Interest is paid into eternity if is not
//! terminated", with no status, terms, matrix, techspec section or testbed.
//! This engine reads it as a PAM without a maturity:
//!
//! - **Coupons.** The PAM `IP` series from `IPANX` (default `IED + IPCL`) by
//!   `IPCL` runs to the termination date `TD`, else to the open schedule end
//!   (`common::open_schedule_end`: the analysis horizon, else the
//!   status date plus ten years, as for UMP).
//! - **No redemption.** The engine evaluates the PAM engine with a synthetic
//!   maturity, the last coupon date at or before the end (no stub), and drops
//!   its `MD`: no scheduled principal is ever repaid. With `TD` the synthetic
//!   maturity is the first coupon date after `TD`, so PAM terminates at `TD`
//!   (`PTD` plus accrued interest, SI-001).
//! - **Everything else** (`IED`, rate resets, fees, scaling, `PRD`, observed
//!   events, progressed contracts) is PAM's ([`crate::pam`]).
//! - A set `maturityDate` contradicts the type and is rejected.
//!
//! A callable perpetual is a BNDCP over a PBN bond ([`crate::bndcp`]).
//!
//! Spec readings (docs/spec-interpretations.md): SI-052.

use actus_model::{ContractTerms, ContractType, EndOfMonthConvention, EventType};

use crate::common::{open_schedule_end, rolls_before};
use crate::daycount::normalize_timestamp;
use crate::engine::ContractEngine;
use crate::event::ContractEvent;
use crate::fixed_income::with_default_anchors;
use crate::pam::PamEngine;
use crate::risk::RiskFactorProvider;
use crate::schedule::cycle_step;
use crate::state::ContractState;
use crate::EngineError;

/// Implementation of the PBN contract type (preview reading, SI-052).
#[derive(Debug, Clone, Copy, Default)]
pub struct PbnEngine;

impl ContractEngine for PbnEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Pbn
    }

    /// Evaluates the bond as a PAM with a synthetic maturity on its last
    /// coupon date and drops that maturity.
    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        if terms.maturity_date.is_some() {
            return Err(EngineError::InvalidTransition(
                "a perpetual bond (PBN) has no maturityDate".to_string(),
            ));
        }
        let resolved = with_default_anchors(terms)?;
        let cycle = resolved
            .cycle_of_interest_payment
            .as_ref()
            .ok_or(EngineError::MissingAttribute("cycleOfInterestPayment"))?;
        let anchor = resolved
            .cycle_anchor_date_of_interest_payment
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute("initialExchangeDate"))?;
        let eomc = terms
            .end_of_month_convention
            .unwrap_or(EndOfMonthConvention::Sd);
        let termination = terms.termination_date.map(normalize_timestamp);
        let end = termination
            .unwrap_or_else(|| open_schedule_end(risk, ContractState::initial(terms).status_date));
        let before = rolls_before(anchor, cycle, eomc, end)?;
        let rolled = u64::try_from(before.len()).unwrap_or(u64::MAX);
        let at_or_after = match rolled {
            0 => anchor,
            n => cycle_step(anchor, n, cycle, eomc)?,
        };
        let maturity = match termination {
            // The first coupon date strictly after TD.
            Some(td) if at_or_after <= td => {
                cycle_step(anchor, rolled.saturating_add(1), cycle, eomc)?
            }
            Some(_) => at_or_after,
            // The last coupon date at or before the end.
            None if at_or_after == end => end,
            None => before.last().copied().unwrap_or(anchor),
        };

        let mut pam = terms.clone();
        pam.contract_type = ContractType::Pam;
        pam.maturity_date = Some(maturity);
        let mut events = PamEngine.evaluate(&pam, risk)?;
        events.retain(|event| event.event_type != EventType::Maturity);
        if termination.is_none() {
            events.retain(|event| event.time <= end);
        }
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::StateProvider;
    use chrono::NaiveDateTime;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    /// A 1M perpetual, 5% 30E360 annual coupons of 50,000 from 2027-01-01.
    fn raw() -> serde_json::Value {
        json!({
            "contractType": "PBN",
            "contractID": "consol01",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "contractDealDate": "2025-12-31T00:00:00",
            "currency": "GBP",
            "notionalPrincipal": "1000000",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "nominalInterestRate": "0.05",
            "cycleOfInterestPayment": "P1YL0",
            "dayCountConvention": "30E360"
        })
    }

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    fn kinds(events: &[ContractEvent]) -> Vec<EventType> {
        events.iter().map(|e| e.event_type).collect()
    }

    /// To a 2030-06-30 horizon: `IED`, four 50,000 coupons (2027 to 2030),
    /// no stub, no principal back.
    #[test]
    fn coupons_run_to_the_horizon_without_redemption() {
        let risk = StateProvider::new().with_analysis_horizon(t("2030-06-30T00:00:00"));
        let events = PbnEngine.evaluate(&terms(raw()), &risk).expect("evaluates");
        assert_eq!(
            kinds(&events),
            vec![
                EventType::InitialExchange,
                EventType::InterestPayment,
                EventType::InterestPayment,
                EventType::InterestPayment,
                EventType::InterestPayment,
            ]
        );
        assert_eq!(events[0].payoff, dec!(-1_000_000));
        for coupon in &events[1..] {
            assert_eq!(coupon.payoff, dec!(50_000));
            assert_eq!(coupon.state.notional_principal, dec!(1_000_000));
        }
        assert_eq!(events[4].time, t("2030-01-01T00:00:00"));
    }

    /// A horizon on a coupon date keeps that coupon.
    #[test]
    fn a_horizon_on_a_coupon_date_keeps_it() {
        let risk = StateProvider::new().with_analysis_horizon(t("2029-01-01T00:00:00"));
        let events = PbnEngine.evaluate(&terms(raw()), &risk).expect("evaluates");
        assert_eq!(
            events.last().map(|e| e.time),
            Some(t("2029-01-01T00:00:00"))
        );
        assert_eq!(events.len(), 4);
    }

    /// Without a horizon the coupons roll ten years past the status date.
    #[test]
    fn the_default_end_is_ten_years() {
        let events = PbnEngine
            .evaluate(&terms(raw()), &StateProvider::new())
            .expect("evaluates");
        assert_eq!(events.len(), 1 + 9, "IED and the 2027 to 2035 coupons");
        assert_eq!(
            events.last().map(|e| e.time),
            Some(t("2035-01-01T00:00:00"))
        );
    }

    /// `TD` mid-period pays `PTD` plus the 30E360 accrual: 1M x 5% x
    /// 180/360 = 25,000 on top of 990,000; nothing after.
    #[test]
    fn termination_ends_the_perpetual() {
        let mut raw = raw();
        raw["terminationDate"] = json!("2028-07-01T00:00:00");
        raw["priceAtTerminationDate"] = json!("990000");
        let events = PbnEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("evaluates");
        let last = events.last().expect("events");
        assert_eq!(last.event_type, EventType::Termination);
        assert_eq!(last.time, t("2028-07-01T00:00:00"));
        assert_eq!(last.payoff, dec!(1_015_000));
        assert!(!kinds(&events).contains(&EventType::Maturity));
    }

    /// `TD` on a coupon date still terminates there.
    #[test]
    fn termination_on_a_coupon_date() {
        let mut raw = raw();
        raw["terminationDate"] = json!("2028-01-01T00:00:00");
        raw["priceAtTerminationDate"] = json!("1000000");
        let events = PbnEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("evaluates");
        assert_eq!(
            events.last().map(|e| e.event_type),
            Some(EventType::Termination)
        );
        assert!(events.iter().all(|e| e.time <= t("2028-01-01T00:00:00")));
    }

    /// The issuer side mirrors the holder.
    #[test]
    fn issuer_mirrors_holder() {
        let risk = StateProvider::new().with_analysis_horizon(t("2028-06-30T00:00:00"));
        let holder = PbnEngine.evaluate(&terms(raw()), &risk).expect("evaluates");
        let mut raw = raw();
        raw["contractRole"] = json!("RPL");
        let issuer = PbnEngine.evaluate(&terms(raw), &risk).expect("evaluates");
        assert_eq!(holder.len(), issuer.len());
        for (h, i) in holder.iter().zip(&issuer) {
            assert_eq!(h.payoff, -i.payoff);
        }
    }

    /// A maturity contradicts the type; the interest cycle is required.
    #[test]
    fn invalid_terms_are_rejected() {
        let risk = StateProvider::new();
        let mut matured = raw();
        matured["maturityDate"] = json!("2030-01-01T00:00:00");
        assert!(matches!(
            PbnEngine.evaluate(&terms(matured), &risk),
            Err(EngineError::InvalidTransition(_))
        ));
        let mut no_cycle = raw();
        no_cycle
            .as_object_mut()
            .unwrap()
            .remove("cycleOfInterestPayment");
        assert!(matches!(
            PbnEngine.evaluate(&terms(no_cycle), &risk),
            Err(EngineError::MissingAttribute("cycleOfInterestPayment"))
        ));
        let mut no_ied = raw();
        no_ied
            .as_object_mut()
            .unwrap()
            .remove("initialExchangeDate");
        assert!(PbnEngine.evaluate(&terms(no_ied), &risk).is_err());
    }
}
