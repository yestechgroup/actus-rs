//! BCS: Boundary Controlled Switch — **preview reading (tier C)**.
//!
//! The techspec has no BCS section and no testbed exists; the dictionary
//! v1.4 defines the type's terms (group "Boundary") and describes it as "a
//! derivative contract with subcontract legs which can be activated
//! (knocked in) or extinguished (knocked out) when the underlying asset
//! price reaches a specified value", covering single-boundary knock-in and
//! knock-out barrier options and bonus contracts. This engine reads it as
//! follows (docs/spec-interpretations.md SI-030):
//!
//! - **Legs.** `contractStructure` holds the first leg (`FIL`) and,
//!   optionally, the second leg (`SEL`), matched by reference role, else by
//!   array order, as SWAPS does. Each leg is evaluated through its own
//!   engine under its own contract role (any non-composed type).
//! - **Monitoring.** Boundary monitoring events `BDM` (dictionary
//!   `boundaryMonitor`) run from `boundaryMonitoringAnchorDate` by
//!   `boundaryMonitoringCycle` up to and including
//!   `boundaryMonitoringEndDate`, capped by the maturity and termination.
//!   At each, the underlying `marketObjectCode` is observed
//!   (`obs(rf, MOC, t)`): direction `INCR` crosses when the observation is
//!   `>= boundaryValue`, `DECR` when it is `<= boundaryValue` (the
//!   dictionary's allowed-value descriptions). A monitoring time without an
//!   observation does not cross. The first crossing emits a `BDC`
//!   (dictionary `boundary`) at that time and monitoring stops.
//! - **Switch.** Before and at the crossing the leg of
//!   `boundaryLegInitiallyActive` (`FIL`, `SEL`, or the default `Null`: no
//!   leg) is active; after it, the leg of `boundaryEffect` (`INFIL`,
//!   `INSEL`, or `OUT`: no leg). The stream carries each leg's events while
//!   that leg is active, multiplied by the parent role sign (payoff,
//!   notional and accrued interest). A leg's events at the crossing time
//!   belong to the pre-crossing side, matching the event sequence (every
//!   leg event sorts before `BDC`, sequence 23).
//! - **Window.** A `purchaseDate` emits `PRD` paying `-sgn x PPRD` and
//!   hides earlier events (monitoring before the purchase still decides the
//!   state acquired); a `terminationDate` emits `TD` paying `sgn x PTD` and
//!   hides later events; a `maturityDate` hides later events and closes the
//!   stream with a zero-payoff `MD` (unless terminated first).
//!
//! Contract role sign per [`contract_role_sign`]: `BUY` `+1`, `SEL` `-1`.

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{
    BoundaryDirection, BoundaryEffect, BoundaryLeg, BusinessDayConvention, Calendar,
    ContractReference, ContractReferenceRole, ContractTerms, ContractType, EndOfMonthConvention,
    EventType,
};

use crate::common::{anchored_series, contract_role_sign};
use crate::credit_enhancement::{event_state, terminal_state};
use crate::daycount::normalize_timestamp;
use crate::engine::{ContractEngine, EngineRegistry};
use crate::event::{sort_events_of, ContractEvent};
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::state::ContractStatus;
use crate::EngineError;

/// Implementation of the BCS contract type (preview reading, SI-030).
#[derive(Debug, Clone, Copy, Default)]
pub struct BcsEngine;

impl ContractEngine for BcsEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Bcs
    }

    /// Monitors the boundary, switches the active leg at the first
    /// crossing and returns the parent window over the active leg events.
    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let (first, second) = legs(terms)?;
        let boundary = terms
            .boundary_value
            .ok_or(EngineError::MissingAttribute("boundaryValue"))?;
        let direction = terms
            .boundary_direction
            .ok_or(EngineError::MissingAttribute("boundaryDirection"))?;
        let effect = terms
            .boundary_effect
            .ok_or(EngineError::MissingAttribute("boundaryEffect"))?;
        let underlying = terms
            .market_object_code
            .as_deref()
            .ok_or(EngineError::MissingAttribute("marketObjectCode"))?;
        let sign = contract_role_sign(terms.contract_role);
        let purchase = terms.purchase_date.map(normalize_timestamp);
        let termination = terms.termination_date.map(normalize_timestamp);
        let maturity = terms.maturity_date.map(normalize_timestamp);
        let window_end = match (termination, maturity) {
            (Some(td), Some(md)) => Some(td.min(md)),
            (td, md) => td.or(md),
        };

        let mut events = Vec::new();
        let mut crossing = None;
        for time in monitoring_times(terms)? {
            if window_end.is_some_and(|end| time > end) {
                break;
            }
            events.push(parent_event(EventType::BoundaryMonitor, time, terms));
            let crossed = risk
                .index(underlying, time)
                .is_some_and(|observed| match direction {
                    BoundaryDirection::FromBelow => observed >= boundary,
                    BoundaryDirection::FromAbove => observed <= boundary,
                });
            if crossed {
                events.push(parent_event(EventType::Boundary, time, terms));
                crossing = Some(time);
                break;
            }
        }

        let initial = terms
            .boundary_leg_initially_active
            .unwrap_or(BoundaryLeg::Null);
        let after = match effect {
            BoundaryEffect::KnockInFirstLeg => BoundaryLeg::FirstLeg,
            BoundaryEffect::KnockInSecondLeg => BoundaryLeg::SecondLeg,
            BoundaryEffect::KnockOut => BoundaryLeg::Null,
        };
        let active = |t: NaiveDateTime| match crossing {
            Some(at) if t > at => after,
            _ => initial,
        };
        for (leg, reference) in [
            (BoundaryLeg::FirstLeg, Some(first)),
            (BoundaryLeg::SecondLeg, second),
        ] {
            let ever_active = initial == leg || (crossing.is_some() && after == leg);
            if !ever_active {
                continue;
            }
            let reference = reference.ok_or_else(|| {
                EngineError::InvalidTransition(
                    "the boundary terms activate a second leg the contract structure lacks"
                        .to_string(),
                )
            })?;
            for mut event in evaluate_leg(reference, risk)? {
                if active(event.time) != leg {
                    continue;
                }
                event.payoff = (ck(sign) * event.payoff).get()?;
                event.state.notional_principal =
                    (ck(sign) * event.state.notional_principal).get()?;
                event.state.accrued_interest = (ck(sign) * event.state.accrued_interest).get()?;
                events.push(event);
            }
        }

        if let Some(prd) = purchase {
            let price = terms
                .price_at_purchase_date
                .ok_or(EngineError::MissingAttribute("priceAtPurchaseDate"))?;
            events.retain(|event| event.time >= prd);
            events.push(ContractEvent {
                payoff: (-ck(sign) * price).get()?,
                ..parent_event(EventType::Purchase, prd, terms)
            });
        }
        if let Some(end) = window_end {
            events.retain(|event| event.time <= end);
        }
        match (termination, maturity) {
            (Some(td), md) if md.is_none_or(|md| td < md) => {
                let price = terms.price_at_termination_date.unwrap_or(Decimal::ZERO);
                events.push(ContractEvent {
                    event_type: EventType::Termination,
                    time: td,
                    payoff: (ck(sign) * price).get()?,
                    currency: terms.currency.clone(),
                    state: terminal_state(Decimal::ZERO, td, ContractStatus::Terminated),
                });
            }
            (_, Some(md)) => events.push(ContractEvent {
                event_type: EventType::Maturity,
                time: md,
                payoff: Decimal::ZERO,
                currency: terms.currency.clone(),
                state: terminal_state(Decimal::ZERO, md, ContractStatus::Matured),
            }),
            _ => {}
        }
        sort_events_of(ContractType::Bcs, &mut events);
        Ok(events)
    }
}

/// The first and (optional) second leg references: matched by the `FIL` /
/// `SEL` reference roles, else by array order.
fn legs(
    terms: &ContractTerms,
) -> Result<(&ContractReference, Option<&ContractReference>), EngineError> {
    let structure = terms
        .contract_structure
        .as_deref()
        .ok_or(EngineError::MissingAttribute("contractStructure"))?;
    let first = structure
        .iter()
        .find(|r| r.reference_role == Some(ContractReferenceRole::FirstLeg))
        .or_else(|| structure.first())
        .ok_or_else(|| {
            EngineError::InvalidTransition("contract structure needs a first leg".to_string())
        })?;
    let second = structure
        .iter()
        .find(|r| r.reference_role == Some(ContractReferenceRole::SecondLeg))
        .or_else(|| structure.get(1).filter(|r| !std::ptr::eq(*r, first)));
    Ok((first, second))
}

/// The boundary monitoring times: from `BMANX` by `BMCL` up to and
/// including `BMED`, shifted per the business day convention.
fn monitoring_times(terms: &ContractTerms) -> Result<Vec<NaiveDateTime>, EngineError> {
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
    let end = terms
        .boundary_monitoring_end_date
        .map(normalize_timestamp)
        .ok_or(EngineError::MissingAttribute("boundaryMonitoringEndDate"))?;
    let series = anchored_series(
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
    let mut times: Vec<NaiveDateTime> = series.into_iter().map(|(_, emit)| emit).collect();
    times.sort();
    times.dedup();
    Ok(times)
}

/// The engines a leg may route through: every non-composed type.
fn leg_registry() -> EngineRegistry {
    let mut registry = EngineRegistry::new();
    registry.register(Box::new(crate::pam::PamEngine));
    registry.register(Box::new(crate::lam::LamEngine));
    registry.register(Box::new(crate::lax::LaxEngine));
    registry.register(Box::new(crate::nam::NamEngine));
    registry.register(Box::new(crate::ann::AnnEngine));
    registry.register(Box::new(crate::clm::ClmEngine));
    registry.register(Box::new(crate::ump::UmpEngine));
    registry.register(Box::new(crate::csh::CshEngine));
    registry.register(Box::new(crate::stk::StkEngine));
    registry.register(Box::new(crate::com::ComEngine));
    registry.register(Box::new(crate::fxout::FxoutEngine));
    registry.register(Box::new(crate::swppv::SwppvEngine));
    registry.register(Box::new(crate::optns::OptnsEngine));
    registry.register(Box::new(crate::futur::FuturEngine));
    registry
}

/// Evaluates one leg under its own terms.
fn evaluate_leg(
    reference: &ContractReference,
    risk: &dyn RiskFactorProvider,
) -> Result<Vec<ContractEvent>, EngineError> {
    let leg = reference
        .embedded_contract()
        .ok_or(EngineError::InvalidTransition(
            "leg reference without an embedded contract object".to_string(),
        ))?;
    leg_registry().evaluate(leg, risk)
}

/// A zero-payoff parent event with a zeroed state at `time`.
fn parent_event(
    event_type: EventType,
    time: NaiveDateTime,
    terms: &ContractTerms,
) -> ContractEvent {
    ContractEvent {
        event_type,
        time,
        payoff: Decimal::ZERO,
        currency: terms.currency.clone(),
        state: event_state(Decimal::ZERO, time),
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

    /// A one-year 1M bullet leg, semiannual 30E360 interest at `rate`:
    /// coupons of 1M x rate x 0.5 on 07-01 and 2027-01-01.
    fn bullet(id: &str, rate: &str, role: &str) -> serde_json::Value {
        json!({
            "object": {
                "contractType": "PAM",
                "contractID": id,
                "contractRole": "RPA",
                "statusDate": "2025-12-31T00:00:00",
                "contractDealDate": "2025-12-31T00:00:00",
                "currency": "USD",
                "notionalPrincipal": "1000000",
                "initialExchangeDate": "2026-01-01T00:00:00",
                "maturityDate": "2027-01-01T00:00:00",
                "nominalInterestRate": rate,
                "cycleAnchorDateOfInterestPayment": "2026-07-01T00:00:00",
                "cycleOfInterestPayment": "P6ML0",
                "dayCountConvention": "30E360"
            },
            "referenceType": "CNT",
            "referenceRole": role
        })
    }

    /// The golden switch: quarterly monitoring of `IDX` against 120 from
    /// below, starting with the 2% first leg active and switching to the
    /// 6% second leg on a crossing (a step-up note).
    fn golden() -> ContractTerms {
        terms(json!({
            "contractType": "BCS",
            "contractID": "bcs01",
            "contractRole": "BUY",
            "currency": "USD",
            "statusDate": "2025-12-31T00:00:00",
            "contractDealDate": "2025-12-31T00:00:00",
            "maturityDate": "2027-01-01T00:00:00",
            "marketObjectCode": "IDX",
            "boundaryValue": "120",
            "boundaryDirection": "INCR",
            "boundaryEffect": "INSEL",
            "boundaryLegInitiallyActive": "FIL",
            "boundaryMonitoringAnchorDate": "2026-01-01T00:00:00",
            "boundaryMonitoringCycle": "P3ML0",
            "boundaryMonitoringEndDate": "2026-10-01T00:00:00",
            "contractStructure": [bullet("leg1", "0.02", "FIL"), bullet("leg2", "0.06", "SEL")]
        }))
    }

    fn index(points: &[(&str, Decimal)]) -> StateProvider {
        let mut risk = StateProvider::new();
        for (time, value) in points {
            risk = risk.with_index("IDX", t(time), *value);
        }
        risk
    }

    fn stream(events: &[ContractEvent]) -> Vec<(EventType, NaiveDateTime, Decimal)> {
        events
            .iter()
            .map(|e| (e.event_type, e.time, e.payoff))
            .collect()
    }

    /// No crossing (the index stays at 100): four `BDM`s on the quarterly
    /// monitoring dates and the whole first leg: IED -1M, coupons
    /// 1M x 0.02 x 0.5 = 10,000, redemption 1M; a zero `MD` closes.
    #[test]
    fn without_a_crossing_the_initial_leg_runs_to_maturity() {
        let events = BcsEngine
            .evaluate(&golden(), &index(&[("2026-01-01T00:00:00", dec!(100))]))
            .expect("events");
        assert_eq!(
            stream(&events),
            vec![
                (
                    EventType::InitialExchange,
                    t("2026-01-01T00:00:00"),
                    dec!(-1000000)
                ),
                (
                    EventType::BoundaryMonitor,
                    t("2026-01-01T00:00:00"),
                    dec!(0)
                ),
                (
                    EventType::BoundaryMonitor,
                    t("2026-04-01T00:00:00"),
                    dec!(0)
                ),
                (
                    EventType::InterestPayment,
                    t("2026-07-01T00:00:00"),
                    dec!(10000)
                ),
                (
                    EventType::BoundaryMonitor,
                    t("2026-07-01T00:00:00"),
                    dec!(0)
                ),
                (
                    EventType::BoundaryMonitor,
                    t("2026-10-01T00:00:00"),
                    dec!(0)
                ),
                (
                    EventType::InterestPayment,
                    t("2027-01-01T00:00:00"),
                    dec!(10000)
                ),
                (EventType::Maturity, t("2027-01-01T00:00:00"), dec!(1000000)),
                (EventType::Maturity, t("2027-01-01T00:00:00"), dec!(0)),
            ]
        );
        let last = events.last().expect("MD");
        assert_eq!(last.state.contract_status, ContractStatus::Matured);
    }

    /// The index reaches 125 on 2026-04-01 (>= 120 from below): `BDC`
    /// there, monitoring stops, the first leg keeps its events up to the
    /// crossing (IED) and the second leg's later events follow: its July
    /// coupon 1M x 0.06 x 0.5 = 30,000, the January coupon and redemption.
    #[test]
    fn a_crossing_switches_to_the_knocked_in_leg() {
        let risk = index(&[
            ("2026-01-01T00:00:00", dec!(100)),
            ("2026-04-01T00:00:00", dec!(125)),
        ]);
        let events = BcsEngine.evaluate(&golden(), &risk).expect("events");
        assert_eq!(
            stream(&events),
            vec![
                (
                    EventType::InitialExchange,
                    t("2026-01-01T00:00:00"),
                    dec!(-1000000)
                ),
                (
                    EventType::BoundaryMonitor,
                    t("2026-01-01T00:00:00"),
                    dec!(0)
                ),
                (
                    EventType::BoundaryMonitor,
                    t("2026-04-01T00:00:00"),
                    dec!(0)
                ),
                (EventType::Boundary, t("2026-04-01T00:00:00"), dec!(0)),
                (
                    EventType::InterestPayment,
                    t("2026-07-01T00:00:00"),
                    dec!(30000)
                ),
                (
                    EventType::InterestPayment,
                    t("2027-01-01T00:00:00"),
                    dec!(30000)
                ),
                (EventType::Maturity, t("2027-01-01T00:00:00"), dec!(1000000)),
                (EventType::Maturity, t("2027-01-01T00:00:00"), dec!(0)),
            ]
        );
    }

    /// A knock-out barrier: `DECR` at 80 extinguishes the active first leg
    /// at the 2026-07-01 crossing; the July coupon on the crossing date is
    /// still paid (it sorts before `BDC`), nothing of the leg follows.
    #[test]
    fn knock_out_extinguishes_the_active_leg() {
        let mut switch = golden();
        switch.boundary_direction = Some(BoundaryDirection::FromAbove);
        switch.boundary_value = Some(dec!(80));
        switch.boundary_effect = Some(BoundaryEffect::KnockOut);
        let risk = index(&[
            ("2026-01-01T00:00:00", dec!(100)),
            ("2026-07-01T00:00:00", dec!(80)),
        ]);
        let events = BcsEngine.evaluate(&switch, &risk).expect("events");
        let types: Vec<EventType> = events.iter().map(|e| e.event_type).collect();
        assert_eq!(
            types,
            vec![
                EventType::InitialExchange,
                EventType::BoundaryMonitor,
                EventType::BoundaryMonitor,
                EventType::InterestPayment,
                EventType::BoundaryMonitor,
                EventType::Boundary,
                EventType::Maturity,
            ]
        );
        assert_eq!(events[3].payoff, dec!(10000));
        assert_eq!(events[6].payoff, dec!(0));
    }

    /// A knock-in barrier: no leg initially (`Null`, the dictionary
    /// default), the first leg knocked in at the 2026-04-01 crossing: only
    /// its events after the crossing appear.
    #[test]
    fn knock_in_from_no_active_leg() {
        let mut switch = golden();
        switch.boundary_leg_initially_active = None;
        switch.boundary_effect = Some(BoundaryEffect::KnockInFirstLeg);
        let risk = index(&[("2026-04-01T00:00:00", dec!(130))]);
        let events = BcsEngine.evaluate(&switch, &risk).expect("events");
        assert_eq!(
            stream(&events),
            vec![
                (
                    EventType::BoundaryMonitor,
                    t("2026-01-01T00:00:00"),
                    dec!(0)
                ),
                (
                    EventType::BoundaryMonitor,
                    t("2026-04-01T00:00:00"),
                    dec!(0)
                ),
                (EventType::Boundary, t("2026-04-01T00:00:00"), dec!(0)),
                (
                    EventType::InterestPayment,
                    t("2026-07-01T00:00:00"),
                    dec!(10000)
                ),
                (
                    EventType::InterestPayment,
                    t("2027-01-01T00:00:00"),
                    dec!(10000)
                ),
                (EventType::Maturity, t("2027-01-01T00:00:00"), dec!(1000000)),
                (EventType::Maturity, t("2027-01-01T00:00:00"), dec!(0)),
            ]
        );
    }

    /// The seller sees the negated leg flows and notional; a purchase on
    /// 2026-03-01 at 5,000 hides the earlier IED and monitoring and pays
    /// `-sgn x PPRD` = +5,000 to the seller.
    #[test]
    fn seller_role_and_purchase_window() {
        let mut switch = golden();
        switch.contract_role = Some(ContractRole::Sel);
        switch.purchase_date = Some(t("2026-03-01T00:00:00"));
        switch.price_at_purchase_date = Some(dec!(5000));
        let events = BcsEngine
            .evaluate(&switch, &index(&[("2026-01-01T00:00:00", dec!(100))]))
            .expect("events");
        assert_eq!(events[0].event_type, EventType::Purchase);
        assert_eq!(events[0].payoff, dec!(5000));
        let ip = events
            .iter()
            .find(|e| e.event_type == EventType::InterestPayment)
            .expect("IP");
        assert_eq!(ip.payoff, dec!(-10000));
        assert_eq!(ip.state.notional_principal, dec!(-1000000));
        assert!(events.iter().all(|e| e.time >= t("2026-03-01T00:00:00")));
    }

    /// A termination on 2026-08-01 at 1,002,000 hides later events and the
    /// `MD`; the buyer receives the termination price.
    #[test]
    fn termination_closes_the_window() {
        let mut switch = golden();
        switch.termination_date = Some(t("2026-08-01T00:00:00"));
        switch.price_at_termination_date = Some(dec!(1002000));
        let events = BcsEngine
            .evaluate(&switch, &StateProvider::new())
            .expect("events");
        let last = events.last().expect("TD");
        assert_eq!(last.event_type, EventType::Termination);
        assert_eq!(last.payoff, dec!(1002000));
        assert_eq!(last.state.contract_status, ContractStatus::Terminated);
        assert!(!events.iter().any(|e| e.event_type == EventType::Maturity));
        // Monitoring dates after the termination are not emitted.
        let monitors = events
            .iter()
            .filter(|e| e.event_type == EventType::BoundaryMonitor)
            .count();
        assert_eq!(monitors, 3);
    }

    /// A missing observation never crosses; an observation valid from an
    /// earlier time does (step function).
    #[test]
    fn observations_are_step_functions_and_absence_does_not_cross() {
        let events = BcsEngine
            .evaluate(&golden(), &StateProvider::new())
            .expect("events");
        assert!(!events.iter().any(|e| e.event_type == EventType::Boundary));
        let events = BcsEngine
            .evaluate(&golden(), &index(&[("2025-06-01T00:00:00", dec!(120))]))
            .expect("events");
        let bdc = events
            .iter()
            .find(|e| e.event_type == EventType::Boundary)
            .expect("BDC");
        assert_eq!(bdc.time, t("2026-01-01T00:00:00"));
    }

    #[test]
    fn missing_terms_are_reported() {
        type Strip = fn(&mut ContractTerms);
        let cases: [(&str, Strip); 6] = [
            ("contractStructure", |c| c.contract_structure = None),
            ("boundaryValue", |c| c.boundary_value = None),
            ("boundaryDirection", |c| c.boundary_direction = None),
            ("boundaryEffect", |c| c.boundary_effect = None),
            ("marketObjectCode", |c| c.market_object_code = None),
            ("boundaryMonitoringCycle", |c| {
                c.boundary_monitoring_cycle = None
            }),
        ];
        for (name, strip) in cases {
            let mut switch = golden();
            strip(&mut switch);
            let error = BcsEngine
                .evaluate(&switch, &StateProvider::new())
                .unwrap_err();
            assert!(
                matches!(error, EngineError::MissingAttribute(attr) if attr == name),
                "{name}: {error}"
            );
        }
        let mut switch = golden();
        switch.boundary_monitoring_anchor_date = None;
        assert!(matches!(
            BcsEngine.evaluate(&switch, &StateProvider::new()),
            Err(EngineError::MissingAttribute(
                "boundaryMonitoringAnchorDate"
            ))
        ));
        let mut switch = golden();
        switch.boundary_monitoring_end_date = None;
        assert!(matches!(
            BcsEngine.evaluate(&switch, &StateProvider::new()),
            Err(EngineError::MissingAttribute("boundaryMonitoringEndDate"))
        ));
        let mut switch = golden();
        switch.purchase_date = Some(t("2026-03-01T00:00:00"));
        assert!(matches!(
            BcsEngine.evaluate(&switch, &StateProvider::new()),
            Err(EngineError::MissingAttribute("priceAtPurchaseDate"))
        ));
    }

    /// An empty structure, a second leg the boundary terms need but the
    /// structure lacks, and a leg without an embedded contract are errors.
    #[test]
    fn invalid_structures_are_reported() {
        let mut switch = golden();
        switch.contract_structure = Some(Vec::new());
        assert!(matches!(
            BcsEngine.evaluate(&switch, &StateProvider::new()),
            Err(EngineError::InvalidTransition(_))
        ));

        let mut switch = golden();
        if let Some(structure) = switch.contract_structure.as_mut() {
            structure.truncate(1);
        }
        let risk = index(&[("2026-01-01T00:00:00", dec!(150))]);
        assert!(matches!(
            BcsEngine.evaluate(&switch, &risk),
            Err(EngineError::InvalidTransition(_))
        ));
        // Without a crossing the missing second leg is never needed.
        assert!(BcsEngine.evaluate(&switch, &StateProvider::new()).is_ok());

        let switch = terms(json!({
            "contractType": "BCS",
            "marketObjectCode": "IDX",
            "boundaryValue": "1",
            "boundaryDirection": "INCR",
            "boundaryEffect": "OUT",
            "boundaryLegInitiallyActive": "FIL",
            "boundaryMonitoringAnchorDate": "2026-01-01T00:00:00",
            "boundaryMonitoringCycle": "P1ML0",
            "boundaryMonitoringEndDate": "2026-02-01T00:00:00",
            "contractStructure": [{
                "object": {"contractIdentifier": "x"},
                "referenceType": "CID",
                "referenceRole": "FIL"
            }]
        }));
        assert!(matches!(
            BcsEngine.evaluate(&switch, &StateProvider::new()),
            Err(EngineError::InvalidTransition(_))
        ));
    }
}
