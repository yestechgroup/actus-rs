//! MAR: Margining — **preview reading (tier C)**.
//!
//! Neither the techspec nor the dictionary v1.4 define the type beyond its
//! taxonomy entry ("Credit Enhancement" family; the applicability matrix has
//! no MAR column). This engine implements a CEC-style reading of a margin
//! agreement over covered contracts (docs/spec-interpretations.md SI-032;
//! applicability SI-033):
//!
//! - **Covered value.** The covered references of `contractStructure`
//!   (`COVE`-tagged, else all) are valued from market observations, as CEC
//!   values `MV` exposures and covering collateral: an embedded contract by
//!   its own `marketObjectCode`, a `MOC` reference by its code.
//!   `V(t) = sum obs(rf, MOC_i, t)`.
//! - **Margining schedule.** The boundary monitoring terms, the only
//!   dictionary terms describing periodic checks of an observed market
//!   value: `boundaryMonitoringAnchorDate` by `boundaryMonitoringCycle` up
//!   to `boundaryMonitoringEndDate` (default: the maturity), dates after
//!   the status date and at or before the maturity.
//! - **Initial margin.** `notionalPrincipal`, when set, is an independent
//!   amount exchanged at `initialExchangeDate` (default: the monitoring
//!   anchor): `MR` paying `sgn x IM`. At or before the status date it is
//!   history: the collateral balance starts at `IM`.
//! - **Variation margin.** The reference value starts at
//!   `marketValueObserved`, else at the first valuation. At each margining
//!   date with a valuation the call is `VM = CECV x (V(t) - V_ref)`
//!   (coverage ratio, default 1). When `|VM|` reaches the minimum transfer
//!   amount `boundaryValue` (default 0) and is non-zero, `MR` pays
//!   `sgn x VM` and the reference resets to `V(t)`; below it nothing moves
//!   and the reference stays, so small moves accumulate. A margining date
//!   without an observation is skipped. Calls are two-way: a falling value
//!   returns collateral.
//! - **Maturity.** `maturityDate` (else the latest covered maturity): `MD`
//!   returns the collateral balance, paying `-sgn x balance`.
//!
//! Every event's notional state is the signed collateral balance. Contract
//! role sign per [`contract_role_sign`]: the secured party, which receives
//! margin as its exposure grows, holds `RPA` (`+1`); the poster `RPL`
//! (`-1`).

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{
    BusinessDayConvention, Calendar, ContractReference, ContractReferenceRole, ContractTerms,
    ContractType, EndOfMonthConvention, EventType,
};

use crate::common::{anchored_series, contract_role_sign};
use crate::credit_enhancement::{event_state, maturity_date, terminal_state};
use crate::daycount::normalize_timestamp;
use crate::engine::ContractEngine;
use crate::event::{sort_events, ContractEvent};
use crate::num::{self, ck};
use crate::risk::RiskFactorProvider;
use crate::state::{ContractState, ContractStatus};
use crate::EngineError;

/// Implementation of the MAR contract type (preview reading, SI-032).
#[derive(Debug, Clone, Copy, Default)]
pub struct MarEngine;

impl ContractEngine for MarEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Mar
    }

    /// Values the covered contracts on the margining schedule and returns
    /// the margin calls and the final collateral return.
    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let structure = terms
            .contract_structure
            .as_deref()
            .ok_or(EngineError::MissingAttribute("contractStructure"))?;
        let covered = covered_references(structure);
        if covered.is_empty() {
            return Err(EngineError::InvalidTransition(
                "contract structure needs a covered contract reference".to_string(),
            ));
        }
        let codes = covered
            .iter()
            .map(|reference| value_code(reference))
            .collect::<Result<Vec<&str>, EngineError>>()?;
        let anchor = terms
            .boundary_monitoring_anchor_date
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute(
                "boundaryMonitoringAnchorDate",
            ))?;
        let cycle = terms
            .boundary_monitoring_cycle
            .as_ref()
            .ok_or(EngineError::MissingAttribute("boundaryMonitoringCycle"))?;
        let sign = contract_role_sign(terms.contract_role);
        let maturity = maturity_date(terms, &covered)?;
        let end = terms
            .boundary_monitoring_end_date
            .map(normalize_timestamp)
            .map_or(maturity, |end| end.min(maturity));
        let t0 = ContractState::initial(terms).status_date;
        let coverage = terms.coverage_of_credit_enhancement.unwrap_or(Decimal::ONE);
        let threshold = terms.boundary_value.unwrap_or(Decimal::ZERO).abs();

        let mut events = Vec::new();
        let mut balance = Decimal::ZERO;
        if let Some(initial_margin) = terms.notional_principal {
            let time = terms
                .initial_exchange_date
                .map(normalize_timestamp)
                .unwrap_or(anchor);
            balance = initial_margin;
            if time > t0 && time <= maturity {
                events.push(margin_call(terms, time, sign, initial_margin, balance)?);
            }
        }

        let mut reference = terms.market_value_observed;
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
        for (_, time) in dates {
            if time <= t0 || time > maturity {
                continue;
            }
            let Some(value) = valuation(&codes, time, risk)? else {
                continue;
            };
            let Some(previous) = reference else {
                reference = Some(value);
                continue;
            };
            let call = (ck(coverage) * (ck(value) - previous)).get()?;
            if call.is_zero() || call.abs() < threshold {
                continue;
            }
            balance = (ck(balance) + call).get()?;
            reference = Some(value);
            events.push(margin_call(terms, time, sign, call, balance)?);
        }

        events.push(ContractEvent {
            event_type: EventType::Maturity,
            time: maturity,
            payoff: (-ck(sign) * balance).get()?,
            currency: terms.currency.clone(),
            state: terminal_state(Decimal::ZERO, maturity, ContractStatus::Matured),
        });
        sort_events(&mut events);
        Ok(events)
    }
}

/// One `MR` event paying `sgn x amount`, with the signed balance as state.
fn margin_call(
    terms: &ContractTerms,
    time: NaiveDateTime,
    sign: Decimal,
    amount: Decimal,
    balance: Decimal,
) -> Result<ContractEvent, EngineError> {
    Ok(ContractEvent {
        event_type: EventType::MarginCall,
        time,
        payoff: (ck(sign) * amount).get()?,
        currency: terms.currency.clone(),
        state: event_state((ck(sign) * balance).get()?, time),
    })
}

/// The covered references: `COVE`-tagged entries, else every entry.
fn covered_references(structure: &[ContractReference]) -> Vec<&ContractReference> {
    let tagged: Vec<&ContractReference> = structure
        .iter()
        .filter(|r| r.reference_role == Some(ContractReferenceRole::CoveredContract))
        .collect();
    if tagged.is_empty() {
        structure.iter().collect()
    } else {
        tagged
    }
}

/// The market object code a covered reference is valued by: the embedded
/// contract's `marketObjectCode`, or the code of a `MOC` reference.
fn value_code(reference: &ContractReference) -> Result<&str, EngineError> {
    if let Some(code) = reference.market_object_code() {
        return Ok(code);
    }
    let object = reference
        .embedded_contract()
        .ok_or(EngineError::InvalidTransition(
            "covered reference carries neither a contract nor a market object code".to_string(),
        ))?;
    object
        .market_object_code
        .as_deref()
        .ok_or(EngineError::MissingAttribute("marketObjectCode"))
}

/// `V(t) = sum obs(rf, MOC_i, t)`, or `None` when any covered value is
/// unobserved at `t`.
fn valuation(
    codes: &[&str],
    at: NaiveDateTime,
    risk: &dyn RiskFactorProvider,
) -> Result<Option<Decimal>, EngineError> {
    let mut values = Vec::with_capacity(codes.len());
    for code in codes {
        match risk.index(code, at) {
            Some(value) => values.push(value),
            None => return Ok(None),
        }
    }
    num::sum(values).map(Some)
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

    /// The golden agreement over one covered position valued by `PORT`:
    /// monthly margining from 2026-01-31 to the 2026-06-30 maturity, an
    /// initial margin of 50,000 on 2026-01-02, reference value 1M, full
    /// coverage, minimum transfer amount 10,000.
    fn golden() -> ContractTerms {
        terms(json!({
            "contractType": "MAR",
            "contractID": "mar01",
            "contractRole": "RPA",
            "currency": "USD",
            "statusDate": "2026-01-01T00:00:00",
            "maturityDate": "2026-06-30T00:00:00",
            "notionalPrincipal": "50000",
            "initialExchangeDate": "2026-01-02T00:00:00",
            "marketValueObserved": "1000000",
            "boundaryValue": "10000",
            "boundaryMonitoringAnchorDate": "2026-01-31T00:00:00",
            "boundaryMonitoringCycle": "P1ML1",
            "boundaryMonitoringEndDate": "2026-06-30T00:00:00",
            "endOfMonthConvention": "EOM",
            "contractStructure": [{
                "object": {
                    "contractType": "STK",
                    "contractID": "port01",
                    "contractRole": "RPA",
                    "marketObjectCode": "PORT"
                },
                "referenceType": "CNT",
                "referenceRole": "COVE"
            }]
        }))
    }

    fn values(points: &[(&str, Decimal)]) -> StateProvider {
        let mut risk = StateProvider::new();
        for (time, value) in points {
            risk = risk.with_index("PORT", t(time), *value);
        }
        risk
    }

    fn stream(events: &[ContractEvent]) -> Vec<(EventType, NaiveDateTime, Decimal, Decimal)> {
        events
            .iter()
            .map(|e| (e.event_type, e.time, e.payoff, e.state.notional_principal))
            .collect()
    }

    /// Month ends Jan..Jun value the position at 1,004,000 (below the
    /// 10,000 minimum: no call), 1,025,000 (+25,000 against the 1M
    /// reference), 1,020,000 (-5,000: below the minimum, the reference
    /// stays at 1,025,000), 1,008,000 (-17,000: a return), unobserved
    /// in May (the step function carries April), and 1,030,000 in June
    /// (+22,000). The balance runs 50,000 -> 75,000 -> 58,000 -> 80,000
    /// and `MD` returns it.
    #[test]
    fn variation_margin_follows_the_value_past_the_minimum_transfer() {
        let risk = values(&[
            ("2026-01-31T00:00:00", dec!(1004000)),
            ("2026-02-28T00:00:00", dec!(1025000)),
            ("2026-03-31T00:00:00", dec!(1020000)),
            ("2026-04-30T00:00:00", dec!(1008000)),
            ("2026-06-30T00:00:00", dec!(1030000)),
        ]);
        let events = MarEngine.evaluate(&golden(), &risk).expect("events");
        assert_eq!(
            stream(&events),
            vec![
                (
                    EventType::MarginCall,
                    t("2026-01-02T00:00:00"),
                    dec!(50000),
                    dec!(50000)
                ),
                (
                    EventType::MarginCall,
                    t("2026-02-28T00:00:00"),
                    dec!(25000),
                    dec!(75000)
                ),
                (
                    EventType::MarginCall,
                    t("2026-04-30T00:00:00"),
                    dec!(-17000),
                    dec!(58000)
                ),
                (
                    EventType::MarginCall,
                    t("2026-06-30T00:00:00"),
                    dec!(22000),
                    dec!(80000)
                ),
                (
                    EventType::Maturity,
                    t("2026-06-30T00:00:00"),
                    dec!(-80000),
                    dec!(0)
                ),
            ]
        );
        assert_eq!(
            events.last().expect("MD").state.contract_status,
            ContractStatus::Matured
        );
    }

    /// The poster (`RPL`) sees every flow negated.
    #[test]
    fn poster_role_negates_the_flows() {
        let mut agreement = golden();
        agreement.contract_role = Some(ContractRole::Rpl);
        let risk = values(&[("2026-02-28T00:00:00", dec!(1025000))]);
        let events = MarEngine.evaluate(&agreement, &risk).expect("events");
        let flows: Vec<(Decimal, Decimal)> = events
            .iter()
            .map(|e| (e.payoff, e.state.notional_principal))
            .collect();
        assert_eq!(
            flows,
            vec![
                (dec!(-50000), dec!(-50000)),
                (dec!(-25000), dec!(-75000)),
                (dec!(75000), dec!(0)),
            ]
        );
    }

    /// Without `marketValueObserved` the first valuation fixes the
    /// reference (no call); coverage 0.5 halves the calls: the move from
    /// 1,000,000 to 1,040,000 calls 20,000.
    #[test]
    fn first_valuation_is_the_reference_and_coverage_scales_calls() {
        let mut agreement = golden();
        agreement.market_value_observed = None;
        agreement.coverage_of_credit_enhancement = Some(dec!(0.5));
        let risk = values(&[
            ("2026-01-31T00:00:00", dec!(1000000)),
            ("2026-03-31T00:00:00", dec!(1040000)),
        ]);
        let events = MarEngine.evaluate(&agreement, &risk).expect("events");
        let calls: Vec<(NaiveDateTime, Decimal)> = events
            .iter()
            .filter(|e| e.event_type == EventType::MarginCall)
            .map(|e| (e.time, e.payoff))
            .collect();
        assert_eq!(
            calls,
            vec![
                (t("2026-01-02T00:00:00"), dec!(50000)),
                (t("2026-03-31T00:00:00"), dec!(20000)),
            ]
        );
        assert_eq!(events.last().expect("MD").payoff, dec!(-70000));
    }

    /// An initial margin at or before the status date is history: no `MR`,
    /// but the balance starts there and `MD` returns it.
    #[test]
    fn initial_margin_before_the_status_date_is_history() {
        let mut agreement = golden();
        agreement.initial_exchange_date = Some(t("2025-12-01T00:00:00"));
        let events = MarEngine
            .evaluate(&agreement, &StateProvider::new())
            .expect("events");
        assert_eq!(
            stream(&events),
            vec![(
                EventType::Maturity,
                t("2026-06-30T00:00:00"),
                dec!(-50000),
                dec!(0)
            )]
        );
    }

    /// Two covered positions (an embedded one and a `MOC` reference) are
    /// valued as the sum; the agreement maturity defaults to the latest
    /// covered maturity, here a PAM's.
    #[test]
    fn several_covered_values_sum_and_maturity_defaults_to_the_covered() {
        let agreement = terms(json!({
            "contractType": "MAR",
            "contractRole": "RPA",
            "statusDate": "2026-01-01T00:00:00",
            "boundaryMonitoringAnchorDate": "2026-03-01T00:00:00",
            "boundaryMonitoringCycle": "P3ML1",
            "contractStructure": [
                {"object": {"marketObjectCode": "A"}, "referenceType": "MOC", "referenceRole": "COVE"},
                {
                    "object": {
                        "contractType": "PAM",
                        "contractID": "loan",
                        "marketObjectCode": "B",
                        "maturityDate": "2026-09-01T00:00:00"
                    },
                    "referenceType": "CNT",
                    "referenceRole": "COVE"
                }
            ]
        }));
        let risk = StateProvider::new()
            .with_index("A", t("2026-03-01T00:00:00"), dec!(100))
            .with_index("B", t("2026-03-01T00:00:00"), dec!(200))
            .with_index("A", t("2026-06-01T00:00:00"), dec!(150));
        let events = MarEngine.evaluate(&agreement, &risk).expect("events");
        // Reference 300 on 03-01, then 350 on 06-01: +50; 09-01 carries 350.
        assert_eq!(
            stream(&events),
            vec![
                (
                    EventType::MarginCall,
                    t("2026-06-01T00:00:00"),
                    dec!(50),
                    dec!(50)
                ),
                (
                    EventType::Maturity,
                    t("2026-09-01T00:00:00"),
                    dec!(-50),
                    dec!(0)
                ),
            ]
        );
    }

    /// The margining end date caps the schedule: with `BMED` on 04-30 the
    /// June rise to 1,030,000 is never called, so only the February call
    /// (+25,000) and the April return (-17,000) remain; a negative minimum
    /// transfer amount reads as its absolute value.
    #[test]
    fn the_margining_end_date_caps_the_schedule() {
        let mut agreement = golden();
        agreement.boundary_monitoring_end_date = Some(t("2026-04-30T00:00:00"));
        agreement.boundary_value = Some(dec!(-10000));
        let risk = values(&[
            ("2026-02-28T00:00:00", dec!(1025000)),
            ("2026-04-30T00:00:00", dec!(1008000)),
            ("2026-06-30T00:00:00", dec!(1030000)),
        ]);
        let events = MarEngine.evaluate(&agreement, &risk).expect("events");
        let calls: Vec<Decimal> = events
            .iter()
            .filter(|e| e.event_type == EventType::MarginCall)
            .map(|e| e.payoff)
            .collect();
        assert_eq!(calls, vec![dec!(50000), dec!(25000), dec!(-17000)]);
        assert_eq!(events.last().expect("MD").payoff, dec!(-58000));
    }

    #[test]
    fn missing_terms_are_reported() {
        let error = MarEngine
            .evaluate(
                &terms(json!({"contractType": "MAR", "contractRole": "RPA"})),
                &StateProvider::new(),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            EngineError::MissingAttribute("contractStructure")
        ));

        let mut agreement = golden();
        agreement.boundary_monitoring_anchor_date = None;
        assert!(matches!(
            MarEngine.evaluate(&agreement, &StateProvider::new()),
            Err(EngineError::MissingAttribute(
                "boundaryMonitoringAnchorDate"
            ))
        ));
        let mut agreement = golden();
        agreement.boundary_monitoring_cycle = None;
        assert!(matches!(
            MarEngine.evaluate(&agreement, &StateProvider::new()),
            Err(EngineError::MissingAttribute("boundaryMonitoringCycle"))
        ));
        let mut agreement = golden();
        agreement.maturity_date = None;
        assert!(matches!(
            MarEngine.evaluate(&agreement, &StateProvider::new()),
            Err(EngineError::MissingAttribute("maturityDate"))
        ));
    }

    #[test]
    fn invalid_covered_references_are_reported() {
        let mut agreement = golden();
        agreement.contract_structure = Some(Vec::new());
        assert!(matches!(
            MarEngine.evaluate(&agreement, &StateProvider::new()),
            Err(EngineError::InvalidTransition(_))
        ));

        let mut agreement = golden();
        if let Some(reference) = agreement
            .contract_structure
            .as_mut()
            .and_then(|s| s.first_mut())
        {
            if let Some(actus_model::ReferenceObject::Contract(object)) = reference.object.as_mut()
            {
                object.market_object_code = None;
            }
        }
        assert!(matches!(
            MarEngine.evaluate(&agreement, &StateProvider::new()),
            Err(EngineError::MissingAttribute("marketObjectCode"))
        ));

        let agreement = terms(json!({
            "contractType": "MAR",
            "boundaryMonitoringAnchorDate": "2026-03-01T00:00:00",
            "boundaryMonitoringCycle": "P3ML1",
            "maturityDate": "2026-09-01T00:00:00",
            "contractStructure": [{"object": {"contractIdentifier": "x"}, "referenceType": "CID"}]
        }));
        assert!(matches!(
            MarEngine.evaluate(&agreement, &StateProvider::new()),
            Err(EngineError::InvalidTransition(_))
        ));
    }
}
