//! REP: repurchase agreement — **preview reading (tier C)**.
//!
//! Dictionary v1.4 lists `repurchaseAgreement` (`REP`, status `Planned`) in
//! the taxonomy only: "A Repo contract controls and manages the sale and
//! repurchase of assets on the books", with no terms, matrix, techspec
//! section or testbed. This engine reads it as a cash loan secured by
//! collateral, with optional two-way margining:
//!
//! - **Cash leg.** The purchase price `notionalPrincipal` changes hands at
//!   `initialExchangeDate`; at `maturityDate` the repurchase price returns
//!   it with the repo interest `Nt x IPNR x Y(IED, MD)`. It is evaluated as a
//!   PAM whose only interest payment is anchored at maturity, under the
//!   parent role ([`crate::pam`]): `IED`, then `IP` and `MD` at maturity.
//! - **Collateral.** The `COVI` entries of `contractStructure` (else every
//!   entry), valued as MAR values covered positions: the observed series of
//!   each entry's market object code, summed.
//! - **Margining.** On `S(BMANX, BMCL, min(BMED, MD))` after the status date
//!   and the purchase, before maturity, the required margin is
//!   `CECV x (|Nt| + |Ipac|) - V(t)` (`CECV` the collateral ratio, `1.02` =
//!   a 2% haircut, default 1). When it differs from the margin held by at
//!   least `boundaryValue`, an `MR` pays the difference: positive when the
//!   cash borrower posts cash, negative when it is returned. A time without
//!   an observation is skipped. At maturity a final `MR` returns the margin
//!   held. Without monitoring terms no margin is called.
//!
//! Contract role sign per [`contract_role_sign`]: the cash lender (buyer of
//! the collateral, reverse repo, `RPA`) `+1`, the cash borrower (`RPL`) `-1`.
//! Coupons on the collateral (manufactured payments) and a counterparty
//! default are not modelled.
//!
//! Spec readings (docs/spec-interpretations.md): SI-056.

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{
    BusinessDayConvention, Calendar, ContractReference, ContractReferenceRole, ContractTerms,
    ContractType, Cycle, CyclePeriod, CycleStub, EndOfMonthConvention,
};

use crate::common::{anchored_series, contract_role_sign};
use crate::composition::structure;
use crate::credit_enhancement::projected_accrued;
use crate::daycount::normalize_timestamp;
use crate::engine::ContractEngine;
use crate::event::{sort_events, ContractEvent};
use crate::mar::{margin_call, valuation, value_code};
use crate::num::ck;
use crate::pam::PamEngine;
use crate::risk::RiskFactorProvider;
use crate::state::ContractState;
use crate::EngineError;

/// Implementation of the REP contract type (preview reading, SI-056).
#[derive(Debug, Clone, Copy, Default)]
pub struct RepEngine;

impl ContractEngine for RepEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Rep
    }

    /// Evaluates the cash leg and the margin calls on the collateral.
    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let collateral = collateral(structure(terms)?);
        if collateral.is_empty() {
            return Err(EngineError::InvalidTransition(
                "a REP needs collateral (COVI) in its contract structure".to_string(),
            ));
        }
        let codes = collateral
            .iter()
            .map(|reference| value_code(reference))
            .collect::<Result<Vec<&str>, EngineError>>()?;
        let cash = cash_leg(terms)?;
        let mut events = PamEngine.evaluate(&cash, risk)?;
        events.extend(margin_calls(terms, &cash, &events, &codes, risk)?);
        sort_events(&mut events);
        Ok(events)
    }
}

/// The collateral: `COVI`-tagged entries, else every entry.
fn collateral(structure: &[ContractReference]) -> Vec<&ContractReference> {
    let tagged: Vec<&ContractReference> = structure
        .iter()
        .filter(|r| r.reference_role == Some(ContractReferenceRole::CoveringContract))
        .collect();
    if tagged.is_empty() {
        structure.iter().collect()
    } else {
        tagged
    }
}

/// The cash leg: a PAM from `IED` to `MD` at the repo rate, interest paid at
/// maturity, under the parent role.
fn cash_leg(terms: &ContractTerms) -> Result<ContractTerms, EngineError> {
    let mut cash = ContractTerms::new(ContractType::Pam);
    cash.contract_id = terms.contract_id.clone();
    cash.contract_role = terms.contract_role;
    cash.status_date = terms.status_date;
    cash.contract_deal_date = terms.contract_deal_date;
    cash.currency = terms.currency.clone();
    cash.initial_exchange_date = Some(
        terms
            .initial_exchange_date
            .ok_or(EngineError::MissingAttribute("initialExchangeDate"))?,
    );
    cash.maturity_date = Some(
        terms
            .maturity_date
            .ok_or(EngineError::MissingAttribute("maturityDate"))?,
    );
    cash.notional_principal = Some(
        terms
            .notional_principal
            .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?,
    );
    cash.nominal_interest_rate = Some(terms.nominal_interest_rate.unwrap_or(Decimal::ZERO));
    // One interest payment, at the repurchase: a series anchored at the
    // maturity holds the maturity alone, whatever its cycle.
    cash.cycle_anchor_date_of_interest_payment = cash.maturity_date;
    cash.cycle_of_interest_payment = Cycle::new(1, CyclePeriod::Year, CycleStub::Long, 0).ok();
    cash.day_count_convention = terms.day_count_convention;
    cash.business_day_convention = terms.business_day_convention;
    cash.calendar = terms.calendar;
    cash.end_of_month_convention = terms.end_of_month_convention;
    Ok(cash)
}

/// The margin calls on the monitoring schedule and the final return of the
/// margin held.
fn margin_calls(
    terms: &ContractTerms,
    cash: &ContractTerms,
    cash_events: &[ContractEvent],
    codes: &[&str],
    risk: &dyn RiskFactorProvider,
) -> Result<Vec<ContractEvent>, EngineError> {
    let Some(anchor) = terms
        .boundary_monitoring_anchor_date
        .map(normalize_timestamp)
    else {
        return Ok(Vec::new());
    };
    let cycle = terms
        .boundary_monitoring_cycle
        .as_ref()
        .ok_or(EngineError::MissingAttribute("boundaryMonitoringCycle"))?;
    let maturity = cash
        .maturity_date
        .map(normalize_timestamp)
        .ok_or(EngineError::MissingAttribute("maturityDate"))?;
    let issue = cash
        .initial_exchange_date
        .map(normalize_timestamp)
        .ok_or(EngineError::MissingAttribute("initialExchangeDate"))?;
    let end = terms
        .boundary_monitoring_end_date
        .map(normalize_timestamp)
        .map_or(maturity, |end| end.min(maturity));
    let t0 = ContractState::initial(terms).status_date;
    let sign = contract_role_sign(terms.contract_role);
    let ratio = terms.coverage_of_credit_enhancement.unwrap_or(Decimal::ONE);
    let threshold = terms.boundary_value.unwrap_or(Decimal::ZERO).abs();
    let dates = anchored_series(
        anchor,
        cycle,
        end,
        terms
            .end_of_month_convention
            .unwrap_or(EndOfMonthConvention::Sd),
        terms
            .business_day_convention
            .unwrap_or(BusinessDayConvention::Nos),
        terms.calendar.unwrap_or(Calendar::Nc),
    )?;

    let mut calls = Vec::new();
    let mut held = Decimal::ZERO;
    for (_, time) in dates {
        if time <= t0 || time <= issue || time >= maturity {
            continue;
        }
        let Some(value) = valuation(codes, time, risk)? else {
            continue;
        };
        let required = (ck(ratio) * exposure(cash, cash_events, time)? - value).get()?;
        let call = (ck(required) - held).get()?;
        if call.is_zero() || call.abs() < threshold {
            continue;
        }
        held = required;
        calls.push(margin_call(terms, time, sign, call, held)?);
    }
    if !held.is_zero() {
        calls.push(margin_call(
            terms,
            maturity,
            sign,
            (-ck(held)).get()?,
            Decimal::ZERO,
        )?);
    }
    Ok(calls)
}

/// The cash owed at `time`: `|Nt| + |Ipac|` of the cash leg's last event at
/// or before it, with the interest accrued since.
fn exposure(
    cash: &ContractTerms,
    cash_events: &[ContractEvent],
    time: NaiveDateTime,
) -> Result<Decimal, EngineError> {
    let state = cash_events
        .iter()
        .rev()
        .find(|event| event.time <= time)
        .map(|event| event.state.clone())
        .unwrap_or_else(|| ContractState::initial(cash));
    let accrued = projected_accrued(&state, time, cash)?;
    (ck(state.notional_principal.abs()) + accrued.abs()).get()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::StateProvider;
    use actus_model::EventType;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    /// A three-month 1M reverse repo at 3.6% 30E360 against the `BOND-X`
    /// collateral, 2026-01-01 to 2026-04-01.
    fn raw() -> serde_json::Value {
        json!({
            "contractType": "REP",
            "contractID": "rep01",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "contractDealDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "1000000",
            "nominalInterestRate": "0.036",
            "dayCountConvention": "30E360",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2026-04-01T00:00:00",
            "contractStructure": [{
                "object": {"marketObjectCode": "BOND-X"},
                "referenceType": "MOC",
                "referenceRole": "COVI"
            }]
        })
    }

    /// Monthly margining at a 102% collateral ratio, minimum transfer 5,000.
    fn margined() -> serde_json::Value {
        let mut raw = raw();
        raw["coverageOfCreditEnhancement"] = json!("1.02");
        raw["boundaryValue"] = json!("5000");
        raw["boundaryMonitoringAnchorDate"] = json!("2026-01-31T00:00:00");
        raw["boundaryMonitoringCycle"] = json!("P1ML0");
        raw
    }

    fn prices() -> StateProvider {
        StateProvider::new()
            .with_index("BOND-X", t("2026-01-31T00:00:00"), dec!(1020000))
            .with_index("BOND-X", t("2026-02-28T00:00:00"), dec!(1000000))
            .with_index("BOND-X", t("2026-03-31T00:00:00"), dec!(1030000))
    }

    fn kinds(events: &[ContractEvent]) -> Vec<(EventType, Decimal)> {
        events.iter().map(|e| (e.event_type, e.payoff)).collect()
    }

    /// Without margining: the lender pays 1M, then receives 1M x 3.6% x
    /// 90/360 = 9,000 interest and the 1M back at maturity.
    #[test]
    fn the_cash_leg_is_a_loan_repaid_at_the_repurchase() {
        let events = RepEngine
            .evaluate(&terms(raw()), &prices())
            .expect("evaluates");
        assert_eq!(
            kinds(&events),
            [
                (EventType::InitialExchange, dec!(-1000000)),
                (EventType::InterestPayment, dec!(9000)),
                (EventType::Maturity, dec!(1000000)),
            ]
        );
    }

    /// 2026-01-31: required 1.02 x 1,002,900 - 1,020,000 = 2,958, below
    /// 5,000. 2026-02-28: 1.02 x 1,005,700 - 1,000,000 = 25,814 is called.
    /// 2026-03-31: 1.02 x 1,008,900 - 1,030,000 = -922, so -26,736 is
    /// returned. At maturity the lender returns the -922 held: +922.
    #[test]
    fn margin_follows_the_collateral_value() {
        let events = RepEngine
            .evaluate(&terms(margined()), &prices())
            .expect("evaluates");
        let calls: Vec<(NaiveDateTime, Decimal, Decimal)> = events
            .iter()
            .filter(|e| e.event_type == EventType::MarginCall)
            .map(|e| (e.time, e.payoff, e.state.notional_principal))
            .collect();
        assert_eq!(
            calls,
            [
                (t("2026-02-28T00:00:00"), dec!(25814), dec!(25814)),
                (t("2026-03-31T00:00:00"), dec!(-26736), dec!(-922)),
                (t("2026-04-01T00:00:00"), dec!(922), dec!(0)),
            ]
        );
    }

    /// The cash borrower (`RPL`) sees the lender's stream mirrored.
    #[test]
    fn the_borrower_mirrors_the_lender() {
        let lender = RepEngine
            .evaluate(&terms(margined()), &prices())
            .expect("lender");
        let mut raw = margined();
        raw["contractRole"] = json!("RPL");
        let borrower = RepEngine
            .evaluate(&terms(raw), &prices())
            .expect("borrower");
        assert_eq!(lender.len(), borrower.len());
        for (l, b) in lender.iter().zip(&borrower) {
            assert_eq!(l.payoff, -b.payoff);
        }
    }

    /// An unobserved monitoring date is skipped; without any observation no
    /// margin is called.
    #[test]
    fn unobserved_dates_are_skipped() {
        let events = RepEngine
            .evaluate(&terms(margined()), &StateProvider::new())
            .expect("evaluates");
        assert!(events.iter().all(|e| e.event_type != EventType::MarginCall));
    }

    /// Embedded collateral is valued by its `marketObjectCode`; without
    /// `COVI` tags every entry is collateral.
    #[test]
    fn untagged_embedded_collateral_is_valued_by_its_code() {
        let mut raw = margined();
        raw["contractStructure"] = json!([{
            "object": {
                "contractType": "COM",
                "contractID": "c",
                "contractRole": "RPA",
                "statusDate": "2025-12-31T00:00:00",
                "marketObjectCode": "BOND-X"
            },
            "referenceType": "CNT"
        }]);
        let events = RepEngine
            .evaluate(&terms(raw), &prices())
            .expect("evaluates");
        assert_eq!(
            events
                .iter()
                .filter(|e| e.event_type == EventType::MarginCall)
                .count(),
            3
        );
    }

    /// A missing structure, an empty one, collateral without a code, a
    /// missing cycle and missing cash terms are errors.
    #[test]
    fn invalid_terms_are_rejected() {
        let mut no_structure = raw();
        no_structure
            .as_object_mut()
            .unwrap()
            .remove("contractStructure");
        let mut empty = raw();
        empty["contractStructure"] = json!([]);
        let mut no_code = raw();
        no_code["contractStructure"] = json!([{
            "object": {"contractType": "COM", "contractID": "c", "contractRole": "RPA"},
            "referenceType": "CNT",
            "referenceRole": "COVI"
        }]);
        let mut no_cycle = margined();
        no_cycle
            .as_object_mut()
            .unwrap()
            .remove("boundaryMonitoringCycle");
        let mut bad = vec![no_structure, empty, no_code, no_cycle];
        for key in ["initialExchangeDate", "maturityDate", "notionalPrincipal"] {
            let mut missing = raw();
            missing.as_object_mut().unwrap().remove(key);
            bad.push(missing);
        }
        for raw in bad {
            assert!(RepEngine.evaluate(&terms(raw), &prices()).is_err());
        }
    }
}
