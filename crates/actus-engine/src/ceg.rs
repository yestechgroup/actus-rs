//! CEG: Credit Enhancement Guarantee (paper §7.17, sections 5 "Risk Factor
//! Observer", 6 "Child Contract Observer"; shares the credit event and child
//! observer machinery with CEC).
//!
//! A guarantee covers one or more covered contracts (`CTST^CoveredContract`
//! references: `COVE`-tagged, else every embedded `CNT` reference) and is
//! triggered by credit events observed on them. Two event groups:
//!
//! - **Protection.** The guaranteed notional is `CECV x exposure`, the
//!   exposure being the guarantee's own `notionalPrincipal` when set, else the
//!   covered contracts' aggregate per `CEGE` (`ceg::exposure`). A qualifying
//!   credit event emits `XD` (zero payoff) and `STD` `settlementPeriod` later,
//!   paying the guaranteed notional plus the accrued fee; the guarantee then
//!   ends.
//! - **Fees.** `FP` on the `FEANX`/`FECL` schedule (`ceg::fee_schedule`), on
//!   the nominal (`FEB = N`, default) or absolute (`FEB = A`) basis, with the
//!   notional re-aggregated at every fee date; a nominal fee accrues on the
//!   previous fee date's notional, the first one on nothing (SI-050). Without a trigger the fees run
//!   to maturity and a zero-payoff `MD` closes the stream.
//!
//! `PRD` pays `-sgn x PPRD`. Contract role sign per [`contract_role_sign`]:
//! the protection seller (`SEL`) carries `-1`.
//!
//! Spec readings (docs/spec-interpretations.md): coverage, identifier
//! references, fees and settlement SI-010; role sign SI-003; the CEC
//! counterpart SI-035; CDSWP, which reuses this machinery, SI-031; the
//! default fee anchor SI-037; the fee accrual SI-050.

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::enums::FeeBasis;
use actus_model::{
    BusinessDayConvention, Calendar, ContractReference, ContractReferenceRole,
    ContractReferenceType, ContractTerms, ContractType, CreditEventType, DayCountConvention,
    EndOfMonthConvention, EventType,
};

use crate::common::stub_series;
use crate::common::{anchor_or_default, contract_role_sign};
use crate::credit_enhancement::{
    covered_exposure, credit_event_trigger, event_state, maturity_date, settlement_date,
    terminal_state,
};
use crate::daycount::{day_count_fraction, normalize_timestamp};
use crate::engine::ContractEngine;
use crate::event::{sort_events, ContractEvent};
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::schedule::cycle_step;
use crate::state::{ContractState, ContractStatus};
use crate::EngineError;

/// Implementation of the CEG contract type.
#[derive(Debug, Clone, Copy, Default)]
pub struct CegEngine;

impl ContractEngine for CegEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Ceg
    }

    /// Evaluates the fee schedule and the credit-event protection.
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
                "contract structure needs a covered contract reference".to_string(),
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
            None,
            maturity,
        );
        // The guaranteed notional `CECV x exposure` at `t` (SI-010).
        let guaranteed = |t: NaiveDateTime| -> Result<Decimal, EngineError> {
            (ck(coverage) * exposure(terms, &covered, t, risk)?).get()
        };

        let mut events = Vec::new();
        if let Some(purchase) = terms.purchase_date.map(normalize_timestamp) {
            if purchase > t0 {
                let price = terms
                    .price_at_purchase_date
                    .ok_or(EngineError::MissingAttribute("priceAtPurchaseDate"))?;
                events.push(ContractEvent {
                    delivery: None,
                    event_type: EventType::Purchase,
                    time: purchase,
                    payoff: (-ck(sign) * price).get()?,
                    currency: terms.currency.clone(),
                    state: event_state((ck(sign) * guaranteed(purchase)?).get()?, purchase),
                });
            }
        }
        let fee_cutoff = trigger.as_ref().map(|t| t.time).unwrap_or(maturity);
        let fees = fee_schedule(terms, &covered, maturity, coverage, risk)?;
        for fee in &fees {
            if fee.time > fee_cutoff || fee.time <= t0 {
                continue;
            }
            events.push(ContractEvent {
                delivery: None,
                event_type: EventType::FeePayment,
                time: fee.time,
                payoff: (ck(sign) * fee.amount).get()?,
                currency: terms.currency.clone(),
                state: event_state((ck(sign) * fee.notional).get()?, fee.time),
            });
        }

        match trigger {
            Some(credit_event) => {
                let exposure = guaranteed(credit_event.time)?;
                let fee_accrued = accrued_fee(terms, &fees, credit_event.time)?;
                let settlement_time = settlement_date(terms, credit_event.time)?;
                events.push(ContractEvent {
                    delivery: None,
                    event_type: EventType::Exercise,
                    time: credit_event.time,
                    payoff: Decimal::ZERO,
                    currency: terms.currency.clone(),
                    state: event_state((ck(sign) * exposure).get()?, credit_event.time),
                });
                events.push(ContractEvent {
                    delivery: None,
                    event_type: EventType::Settlement,
                    time: settlement_time,
                    payoff: (ck(sign) * (ck(exposure) + fee_accrued)).get()?,
                    currency: terms.currency.clone(),
                    state: terminal_state(
                        Decimal::ZERO,
                        settlement_time,
                        ContractStatus::Terminated,
                    ),
                });
            }
            None => {
                events.push(ContractEvent {
                    delivery: None,
                    event_type: EventType::Maturity,
                    time: maturity,
                    payoff: Decimal::ZERO,
                    currency: terms.currency.clone(),
                    state: terminal_state(Decimal::ZERO, maturity, ContractStatus::Matured),
                });
            }
        }
        sort_events(&mut events);
        Ok(events)
    }
}

/// The covered exposure before coverage at `t`: the guarantee's own
/// `notionalPrincipal` when set (techspec CEG states, `Nt` initialisation;
/// the testbed's contract-identifier references, guarantee01 to guarantee08,
/// carry no contract to evaluate), else the aggregate over the embedded
/// covered contracts per `guaranteedExposure`.
pub(crate) fn exposure(
    terms: &ContractTerms,
    covered: &[&ContractReference],
    t: NaiveDateTime,
    risk: &dyn RiskFactorProvider,
) -> Result<Decimal, EngineError> {
    match terms.notional_principal {
        Some(notional) => Ok(notional),
        None => covered_exposure(covered, t, terms.guaranteed_exposure, risk),
    }
}

/// One fee schedule element: the emission time, the guaranteed notional
/// (after coverage) and the fee amount.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fee {
    pub(crate) calc: NaiveDateTime,
    pub(crate) time: NaiveDateTime,
    pub(crate) notional: Decimal,
    pub(crate) amount: Decimal,
}

/// The fee accrued from the last fee date at or before `at` to `at`, paid
/// with the settlement (techspec CEG `STD`: `Xa + Feac`). `FEB = A` accrues
/// `FER` pro rata over the fee period, `Y(t_prev, at) / Y(t_prev, t_next)`
/// with `t_next` one fee cycle after `t_prev` (guarantee14: 80/92 x 10000);
/// `FEB = N` accrues `FER x NT x Y(t_prev, at)`. Nothing accrues without a
/// fee schedule.
pub(crate) fn accrued_fee(
    terms: &ContractTerms,
    fees: &[Fee],
    at: NaiveDateTime,
) -> Result<Decimal, EngineError> {
    let Some(fee_rate) = terms.fee_rate else {
        return Ok(Decimal::ZERO);
    };
    let Some(previous) = fees.iter().rev().find(|fee| fee.calc <= at) else {
        return Ok(Decimal::ZERO);
    };
    let dcc = terms
        .day_count_convention
        .unwrap_or(DayCountConvention::A365);
    let elapsed = day_count_fraction(previous.calc, at, dcc)?;
    match terms.fee_basis {
        Some(FeeBasis::AbsoluteValue) => {
            // The regular next fee date, one cycle after the previous one
            // (a long stub would otherwise stretch the period).
            let Some(cycle) = terms.cycle_of_fee.as_ref() else {
                return Ok(Decimal::ZERO);
            };
            let eomc = terms
                .end_of_month_convention
                .unwrap_or(EndOfMonthConvention::Sd);
            let next = cycle_step(previous.calc, 1, cycle, eomc)?;
            let period = day_count_fraction(previous.calc, next, dcc)?;
            if period.is_zero() {
                return Ok(Decimal::ZERO);
            }
            (ck(fee_rate) * elapsed / period).get()
        }
        _ => (ck(fee_rate) * previous.notional * elapsed).get(),
    }
}

/// The covered contract references: `COVE`-tagged entries, else every
/// embedded `CNT` reference.
pub(crate) fn covered_contracts(structure: &[ContractReference]) -> Vec<&ContractReference> {
    let tagged: Vec<&ContractReference> = structure
        .iter()
        .filter(|r| r.reference_role == Some(ContractReferenceRole::CoveredContract))
        .collect();
    if !tagged.is_empty() {
        return tagged;
    }
    structure
        .iter()
        .filter(|r| {
            r.reference_type == Some(ContractReferenceType::Contract)
                && r.embedded_contract().is_some()
        })
        .collect()
}

/// The fee schedule (techspec `FP`: `R(CNTRL) x FER x NT x Y` per `FEB`),
/// with `NT` the guaranteed notional after coverage (SI-010).
///
/// The schedule unrolls from `FEANX` (else `PRD + FECL`, techspec CEG `FP`
/// row, SI-037) per `FECL` to maturity; `Y` is the day
/// count fraction from the previous schedule point (the anchor accrues
/// zero), and the notional is re-aggregated from the covered children at
/// every fee date. `FEB = A` pays the absolute `FER`; `FEB = N` (default)
/// pays `FER x NT x Y` on the notional of the previous fee date (SI-050).
pub(crate) fn fee_schedule(
    terms: &ContractTerms,
    covered: &[&ContractReference],
    maturity: NaiveDateTime,
    coverage: Decimal,
    risk: &dyn RiskFactorProvider,
) -> Result<Vec<Fee>, EngineError> {
    let fee_rate = match terms.fee_rate {
        Some(rate) => rate,
        None => return Ok(Vec::new()),
    };
    let eomc = terms
        .end_of_month_convention
        .unwrap_or(EndOfMonthConvention::Sd);
    let cycle = terms.cycle_of_fee.as_ref();
    let anchor = match terms.purchase_date.map(normalize_timestamp) {
        Some(purchase) => anchor_or_default(
            terms.cycle_anchor_date_of_fee.map(normalize_timestamp),
            cycle,
            purchase,
            eomc,
        )?,
        None => terms.cycle_anchor_date_of_fee.map(normalize_timestamp),
    };
    let (Some(anchor), Some(cycle)) = (anchor, cycle) else {
        return Ok(Vec::new());
    };
    let bdc = terms
        .business_day_convention
        .unwrap_or(BusinessDayConvention::Nos);
    let cal = terms.calendar.unwrap_or(Calendar::Nc);
    let dcc = terms
        .day_count_convention
        .unwrap_or(DayCountConvention::A365);
    let basis = terms.fee_basis;

    let mut schedule: Vec<Fee> = Vec::new();
    // The first element accrues nothing, shifted or not, and an anchor past
    // maturity leaves the single element `MD` (SI-038). A nominal fee
    // accrues on the notional before the fee date, `Nt(t-)` (SI-050).
    for (calc, emit) in stub_series(anchor, cycle, maturity, eomc, bdc, cal)? {
        let notional = (ck(coverage) * exposure(terms, covered, emit, risk)?).get()?;
        let amount = match (basis, schedule.last()) {
            (Some(FeeBasis::AbsoluteValue), _) => fee_rate,
            (_, None) => Decimal::ZERO,
            (_, Some(previous)) => {
                let year_fraction = day_count_fraction(previous.calc, calc, dcc)?;
                (ck(fee_rate) * previous.notional * year_fraction).get()?
            }
        };
        schedule.push(Fee {
            calc,
            time: emit,
            notional,
            amount,
        });
    }
    Ok(schedule)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::ObservedCreditEvent;
    use crate::risk::StateProvider;
    use actus_model::ContractPerformance;
    use actus_model::ContractRole;
    use actus_model::GuaranteedExposure;
    use chrono::NaiveDateTime;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    fn close(actual: Decimal, expected: Decimal) {
        let diff = (actual - expected).abs();
        assert!(
            diff < Decimal::new(1, 6),
            "expected {expected}, actual {actual}"
        );
    }

    /// A covered bullet PAM of 1M, quarterly 30E360 interest.
    fn covered_bond(id: &str) -> serde_json::Value {
        json!({
            "object": {
                "contractType": "PAM",
                "contractID": id,
                "statusDate": "2025-01-01T00:00:00",
                "contractDealDate": "2025-01-01T00:00:00",
                "currency": "USD",
                "notionalPrincipal": "1000000",
                "initialExchangeDate": "2025-01-01T00:00:00",
                "maturityDate": "2026-01-01T00:00:00",
                "nominalInterestRate": "0.03",
                "cycleAnchorDateOfInterestPayment": "2025-01-01T00:00:00",
                "cycleOfInterestPayment": "P3ML0",
                "dayCountConvention": "30E360",
                "contractRole": "RPA"
            },
            "referenceType": "CNT",
            "referenceRole": "COVE"
        })
    }

    /// The golden guarantee over two 1M bullets: coverage 1.0, `NO` basis,
    /// 0.5% quarterly nominal fee.
    fn golden() -> ContractTerms {
        terms(json!({
            "contractType": "CEG",
            "contractID": "ceg01",
            "contractRole": "BUY",
            "currency": "USD",
            "statusDate": "2024-12-31T00:00:00",
            "maturityDate": "2026-01-01T00:00:00",
            "coverageOfCreditEnhancement": "1.0",
            "guaranteedExposure": "NO",
            "creditEventTypeCovered": "DF",
            "feeRate": "0.005",
            "feeBasis": "N",
            "cycleAnchorDateOfFee": "2025-01-01T00:00:00",
            "cycleOfFee": "P3ML0",
            "settlementPeriod": "P0D",
            "dayCountConvention": "30E360",
            "contractStructure": [covered_bond("loan01"), covered_bond("loan02")]
        }))
    }

    /// The `N`-basis fee accrued from the July fee date to the 09-20 credit
    /// event on a guaranteed notional, paid with the settlement (techspec
    /// CEG `STD`: `Xa + Feac`): `0.005 x notional x 79/360`.
    fn fee_accrued(notional: Decimal) -> Decimal {
        dec!(0.005) * notional * dec!(79) / dec!(360)
    }

    fn risk_with(events: &[ObservedCreditEvent]) -> StateProvider {
        let mut risk = StateProvider::new();
        for event in events {
            risk = risk.with_observed_credit_event(event.clone());
        }
        risk
    }

    fn credit_event(id: &str, performance: ContractPerformance) -> ObservedCreditEvent {
        ObservedCreditEvent {
            time: t("2025-09-20T00:00:00"),
            contract_id: Some(id.to_string()),
            performance: Some(performance),
        }
    }

    #[test]
    fn fee_schedule_pays_quarterly_nominal_fees_without_trigger() {
        let events = CegEngine
            .evaluate(&golden(), &risk_with(&[]))
            .expect("events");
        let fees: Vec<(NaiveDateTime, Decimal)> = events
            .iter()
            .filter(|e| e.event_type == EventType::FeePayment)
            .map(|e| (e.time, e.payoff))
            .collect();
        // 0.5% x 2M x 0.25 = 2,500 per quarter; the anchor accrues zero and
        // the maturity-date fee pays the last quarter on the notional before
        // the children mature (SI-050).
        assert_eq!(
            fees,
            vec![
                (t("2025-01-01T00:00:00"), Decimal::ZERO),
                (t("2025-04-01T00:00:00"), dec!(2500)),
                (t("2025-07-01T00:00:00"), dec!(2500)),
                (t("2025-10-01T00:00:00"), dec!(2500)),
                (t("2026-01-01T00:00:00"), dec!(2500)),
            ]
        );
        let md = events.last().expect("MD");
        assert_eq!(md.event_type, EventType::Maturity);
        assert_eq!(md.payoff, Decimal::ZERO);
        assert_eq!(md.state.contract_status, ContractStatus::Matured);
        assert_eq!(events.len(), 6);
    }

    #[test]
    fn fee_anchor_defaults_to_purchase_plus_cycle() {
        // Techspec CEG `FP` row: `s = PRD + FECL` when `FEANX` is unset
        // (SI-037); without `PRD` there is no default and no fee.
        let fee_times = |terms: &ContractTerms| -> Vec<NaiveDateTime> {
            CegEngine
                .evaluate(terms, &risk_with(&[]))
                .expect("events")
                .iter()
                .filter(|e| e.event_type == EventType::FeePayment)
                .map(|e| e.time)
                .collect()
        };
        let mut purchased = golden();
        purchased.cycle_anchor_date_of_fee = None;
        purchased.purchase_date = Some(t("2025-01-01T00:00:00"));
        purchased.price_at_purchase_date = Some(dec!(1000));
        assert_eq!(
            fee_times(&purchased),
            [
                t("2025-04-01T00:00:00"),
                t("2025-07-01T00:00:00"),
                t("2025-10-01T00:00:00"),
                t("2026-01-01T00:00:00"),
            ]
        );
        let mut explicit = purchased.clone();
        explicit.cycle_anchor_date_of_fee = Some(t("2025-04-01T00:00:00"));
        assert_eq!(
            CegEngine
                .evaluate(&purchased, &risk_with(&[]))
                .expect("events"),
            CegEngine
                .evaluate(&explicit, &risk_with(&[]))
                .expect("events")
        );
        purchased.purchase_date = None;
        assert!(fee_times(&purchased).is_empty());
    }

    #[test]
    fn fee_anchor_past_maturity_pays_nothing_after_it() {
        // `S(FEANX, FECL, MD)` with `FEANX > MD` is the single element `MD`
        // (SI-038), a zero-length fee period.
        let mut late = golden();
        late.cycle_anchor_date_of_fee = Some(t("2026-06-01T00:00:00"));
        let fees: Vec<(NaiveDateTime, Decimal)> = CegEngine
            .evaluate(&late, &risk_with(&[]))
            .expect("events")
            .iter()
            .filter(|e| e.event_type == EventType::FeePayment)
            .map(|e| (e.time, e.payoff))
            .collect();
        assert_eq!(fees, [(t("2026-01-01T00:00:00"), Decimal::ZERO)]);
    }

    #[test]
    fn credit_event_triggers_exercise_and_protection_settlement() {
        let events = CegEngine
            .evaluate(
                &golden(),
                &risk_with(&[credit_event("loan01", ContractPerformance::Default)]),
            )
            .expect("events");
        assert_eq!(events.len(), 5);
        let xd = events
            .iter()
            .find(|e| e.event_type == EventType::Exercise)
            .expect("XD");
        assert_eq!(xd.time, t("2025-09-20T00:00:00"));
        assert_eq!(xd.payoff, Decimal::ZERO);
        assert_eq!(xd.state.notional_principal, dec!(2000000));
        let std = events
            .iter()
            .find(|e| e.event_type == EventType::Settlement)
            .expect("STD");
        assert_eq!(std.time, t("2025-09-20T00:00:00"));
        close(std.payoff, dec!(2000000) + fee_accrued(dec!(2000000)));
        assert_eq!(std.state.contract_status, ContractStatus::Terminated);
        // Fees at or before the trigger only; no maturity event.
        let fee_times: Vec<NaiveDateTime> = events
            .iter()
            .filter(|e| e.event_type == EventType::FeePayment)
            .map(|e| e.time)
            .collect();
        assert_eq!(
            fee_times,
            vec![
                t("2025-01-01T00:00:00"),
                t("2025-04-01T00:00:00"),
                t("2025-07-01T00:00:00"),
            ]
        );
        assert!(!events.iter().any(|e| e.event_type == EventType::Maturity));
    }

    #[test]
    fn nominal_plus_interest_basis_projects_the_child_accruals() {
        let mut guarantee = golden();
        guarantee.guaranteed_exposure = Some(GuaranteedExposure::NominalValuePlusInterest);
        let events = CegEngine
            .evaluate(
                &guarantee,
                &risk_with(&[credit_event("loan01", ContractPerformance::Default)]),
            )
            .expect("events");
        let std = events
            .iter()
            .find(|e| e.event_type == EventType::Settlement)
            .expect("STD");
        // 2M plus 2 x 0.03 x (79/360) x 1M accrued since the July IP, plus
        // the fee accrued on the 2M guaranteed at the July fee date.
        close(
            std.payoff,
            dec!(2000000)
                + dec!(2) * dec!(0.03) * dec!(79) / dec!(360) * dec!(1000000)
                + fee_accrued(dec!(2000000)),
        );
    }

    #[test]
    fn seller_role_flips_fees_and_protection() {
        let mut guarantee = golden();
        guarantee.contract_role = Some(ContractRole::Sel);
        let events = CegEngine
            .evaluate(
                &guarantee,
                &risk_with(&[credit_event("loan01", ContractPerformance::Default)]),
            )
            .expect("events");
        let fee = events
            .iter()
            .find(|e| e.event_type == EventType::FeePayment && e.payoff != Decimal::ZERO)
            .expect("fee");
        assert_eq!(fee.payoff, dec!(-2500));
        let std = events
            .iter()
            .find(|e| e.event_type == EventType::Settlement)
            .expect("STD");
        close(std.payoff, -(dec!(2000000) + fee_accrued(dec!(2000000))));
    }

    #[test]
    fn coverage_ratio_scales_the_protection() {
        let mut guarantee = golden();
        guarantee.coverage_of_credit_enhancement = Some(dec!(0.5));
        let events = CegEngine
            .evaluate(
                &guarantee,
                &risk_with(&[credit_event("loan01", ContractPerformance::Default)]),
            )
            .expect("events");
        let std = events
            .iter()
            .find(|e| e.event_type == EventType::Settlement)
            .expect("STD");
        // Coverage scales both the protection and the guaranteed notional
        // the fee accrues on.
        close(std.payoff, dec!(1000000) + fee_accrued(dec!(1000000)));
    }

    #[test]
    fn settlement_period_delays_the_settlement() {
        let mut guarantee = golden();
        guarantee.settlement_period = Some("P5D".to_string());
        let events = CegEngine
            .evaluate(
                &guarantee,
                &risk_with(&[credit_event("loan01", ContractPerformance::Default)]),
            )
            .expect("events");
        let std = events
            .iter()
            .find(|e| e.event_type == EventType::Settlement)
            .expect("STD");
        assert_eq!(std.time, t("2025-09-25T00:00:00"));
    }

    #[test]
    fn non_qualifying_credit_events_do_not_trigger() {
        // Wrong performance state.
        let events = CegEngine
            .evaluate(
                &golden(),
                &risk_with(&[credit_event("loan01", ContractPerformance::Delinquent)]),
            )
            .expect("events");
        assert!(events.iter().any(|e| e.event_type == EventType::Maturity));

        // Uncovered contract identifier.
        let events = CegEngine
            .evaluate(
                &golden(),
                &risk_with(&[credit_event("OTHER", ContractPerformance::Default)]),
            )
            .expect("events");
        assert!(events.iter().any(|e| e.event_type == EventType::Maturity));
    }

    #[test]
    fn cnt_references_without_roles_are_covered() {
        let mut guarantee = golden();
        if let Some(structure) = guarantee.contract_structure.as_mut() {
            for reference in structure.iter_mut() {
                reference.reference_role = None;
            }
        }
        let events = CegEngine
            .evaluate(
                &guarantee,
                &risk_with(&[credit_event("loan01", ContractPerformance::Default)]),
            )
            .expect("events");
        let std = events
            .iter()
            .find(|e| e.event_type == EventType::Settlement)
            .expect("STD");
        close(std.payoff, dec!(2000000) + fee_accrued(dec!(2000000)));
    }

    /// The testbed shape (guarantee02, guarantee06): contract-identifier
    /// references carry no contract, so the guarantee's own notional is the
    /// exposure; `PRD` pays the signed price and reports the guaranteed
    /// notional; a covered credit event exercises and settles it.
    #[test]
    fn identifier_references_guarantee_the_own_notional() {
        let guarantee = terms(json!({
            "contractType": "CEG",
            "contractID": "guarantee06",
            "contractRole": "BUY",
            "currency": "USD",
            "statusDate": "2020-01-01T00:00:00",
            "purchaseDate": "2020-01-02T00:00:00",
            "priceAtPurchaseDate": "10",
            "maturityDate": "2020-12-31T00:00:00",
            "notionalPrincipal": "1000000",
            "coverageOfCreditEnhancement": "0.7",
            "creditEventTypeCovered": "DF",
            "contractStructure": [{
                "object": {"contractIdentifier": "US91282XYZ01"},
                "referenceType": "CID",
                "referenceRole": "COVE"
            }]
        }));
        let event = ObservedCreditEvent {
            time: t("2020-09-20T00:00:00"),
            contract_id: Some("US91282XYZ01".to_string()),
            performance: Some(ContractPerformance::Default),
        };
        let events = CegEngine
            .evaluate(&guarantee, &risk_with(&[event]))
            .expect("events");
        let stream: Vec<(EventType, Decimal, Decimal)> = events
            .iter()
            .map(|e| (e.event_type, e.payoff, e.state.notional_principal))
            .collect();
        assert_eq!(
            stream,
            vec![
                (EventType::Purchase, dec!(-10), dec!(700000)),
                (EventType::Exercise, Decimal::ZERO, dec!(700000)),
                (EventType::Settlement, dec!(700000), Decimal::ZERO),
            ]
        );
    }

    /// An absolute fee accrues pro rata over its regular period into the
    /// settlement (guarantee14: 80/92 of the quarterly 10000, the period
    /// taken as one fee cycle even where a long stub ends the schedule).
    #[test]
    fn absolute_fees_accrue_pro_rata_into_the_settlement() {
        let mut guarantee = golden();
        guarantee.fee_basis = Some(FeeBasis::AbsoluteValue);
        guarantee.fee_rate = Some(dec!(9000));
        guarantee.cycle_anchor_date_of_fee = Some(t("2025-01-02T00:00:00"));
        guarantee.cycle_of_fee = Some("P3ML1".parse().expect("cycle"));
        let events = CegEngine
            .evaluate(
                &guarantee,
                &risk_with(&[credit_event("loan01", ContractPerformance::Default)]),
            )
            .expect("events");
        let std = events
            .iter()
            .find(|e| e.event_type == EventType::Settlement)
            .expect("STD");
        // 30E360: 07-02 to 09-20 is 78 days of a 90-day quarter.
        close(std.payoff, dec!(2000000) + dec!(9000) * dec!(78) / dec!(90));
    }

    /// The fee amounts of a stream, in order.
    fn fee_payoffs(guarantee: &ContractTerms) -> Vec<Decimal> {
        CegEngine
            .evaluate(guarantee, &risk_with(&[]))
            .expect("events")
            .iter()
            .filter(|e| e.event_type == EventType::FeePayment)
            .map(|e| e.payoff)
            .collect()
    }

    /// The fee anchor accrues nothing, also when a business day convention
    /// moves it (SI-010, SI-050): the Saturday 2025-02-01 pays on Monday
    /// 02-03 without the weekend's accrual.
    #[test]
    fn a_shifted_fee_anchor_pays_nothing() {
        let mut guarantee = golden();
        guarantee.cycle_anchor_date_of_fee = Some(t("2025-02-01T00:00:00"));
        guarantee.cycle_of_fee = Some("P1ML1".parse().expect("cycle"));
        guarantee.business_day_convention = Some(BusinessDayConvention::Scf);
        guarantee.calendar = Some(Calendar::Mf);
        guarantee.day_count_convention = Some(DayCountConvention::A365);
        let fees = fee_payoffs(&guarantee);
        assert_eq!(fees[0], Decimal::ZERO);
        // 02-03 to 03-03 (03-01 is a Saturday): 28 days on 2M.
        close(fees[1], dec!(0.005) * dec!(2000000) * dec!(28) / dec!(365));
    }

    /// A nominal fee accrues on the notional before the fee date (techspec
    /// CEG `FP`: `Nt(t-) x Y x FER`, SI-050), as the settlement accrual does:
    /// the fee after a covered maturity still pays on the covered notional
    /// of its period.
    #[test]
    fn a_nominal_fee_accrues_on_the_notional_of_its_period() {
        let mut short_bond = covered_bond("loan02");
        short_bond["object"]["maturityDate"] = json!("2025-06-01T00:00:00");
        let mut guarantee = golden();
        guarantee.contract_structure = terms(json!({
            "contractType": "CEG",
            "contractStructure": [covered_bond("loan01"), short_bond]
        }))
        .contract_structure;
        let fees = fee_payoffs(&guarantee);
        // 04-01 to 07-01 on 2M, though loan02 matured on 06-01.
        close(fees[2], dec!(0.005) * dec!(2000000) * dec!(90) / dec!(360));
        close(fees[3], dec!(0.005) * dec!(1000000) * dec!(90) / dec!(360));
    }

    #[test]
    fn missing_structure_and_coverage_are_reported() {
        let error = CegEngine
            .evaluate(
                &terms(json!({"contractType": "CEG", "contractRole": "BUY"})),
                &StateProvider::new(),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            EngineError::MissingAttribute("contractStructure")
        ));

        let mut guarantee = golden();
        guarantee.guaranteed_exposure = Some(GuaranteedExposure::MarketValue);
        let error = CegEngine.evaluate(&guarantee, &risk_with(&[])).unwrap_err();
        assert!(matches!(
            error,
            EngineError::MissingAttribute("marketObjectCode")
        ));
    }
}
