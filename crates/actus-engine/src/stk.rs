//! STK: Stock (paper section 7.9 "STK: Stock"; techspec STK schedule and
//! functions; dictionary applicability `STK_*`). COM shares this
//! implementation without the dividend schedule.
//!
//! An equity position. The techspec STK states are only `Prf` and `Sd`: a
//! position carries no notional state, so every event reports
//! `notionalPrincipal = 0` (all ten STK and four COM testbed cases). The
//! payoffs are per unit times the quantity `QT`, which defaults to 1: STK
//! testbed cases carry no quantity and pay the per-unit price (stk01:
//! `PRD = -1100` for `PPRD = 1100`), COM cases carry one and multiply
//! (com03: `PRD = -3 x 700`). See SI-007.
//!
//! - Entry: the purchase cash flow `-sgn x QT x PPRD` settles at
//!   `purchaseDate` (`PRD`) or, when `initialExchangeDate` is set and
//!   coincides, at the exchange date. When `IED` and `PRD` differ, `IED`
//!   emits as a zero-payoff agreement event and the price settles at
//!   `PRD`. A position without either date was entered before the status
//!   date and emits no entry event (stk08 to stk10, com02).
//! - Dividends (`DV`, STK only): the `DVANX`/`DVCL` schedule, each date
//!   shifted by the business day convention (stk09: 2017-01-01 under `SCF`
//!   and `MF` pays on 2017-01-02). Each pays `sgn x QT x` the dividend
//!   observed for `marketObjectCodeOfDividends` at the (shifted) date,
//!   falling back to the techspec's `CID-DV` series, then to the fixed
//!   `nextDividendPaymentAmount`, then to zero (SI-007), observed at the
//!   calculation time of section 3.4 (the unshifted date under `CS*`
//!   conventions, the shifted one otherwise). The series runs
//!   strictly before `terminationDate`; an open position rolls up to and
//!   including the analysis horizon ([`crate::common::open_schedule_end`]).
//!   Without `DVCL` only the anchor pays.
//! - Sale: the terminal `TD` at `terminationDate` sells the position at
//!   `sgn x QT x PTD` and reports [`ContractStatus::Terminated`]. The
//!   per-unit sale price resolves as the market observation of
//!   `marketObjectCode` at `TD` (rate view, then index view), then
//!   `priceAtTerminationDate`, then `marketValueObserved`; with none present
//!   the evaluation reports [`EngineError::MissingAttribute`].
//! - The ex-dividend date `DVEX` is out of scope: dividends are attributed
//!   to their schedule dates.
//! - Events at or before the status date `t0` are not observed.

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{
    BusinessDayConvention, Calendar, ContractTerms, ContractType, EndOfMonthConvention, EventType,
};

use crate::common::{calculation_time, open_schedule_end, role_sign, rolls_before};
use crate::daycount::normalize_timestamp;
use crate::engine::ContractEngine;
use crate::event::{sequence_rank, ContractEvent};
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::schedule::{cycle_step, shift_business_day};
use crate::state::{ContractState, ContractStatus};
use crate::EngineError;

/// Implementation of the STK contract type.
#[derive(Debug, Clone, Copy, Default)]
pub struct StkEngine;

impl ContractEngine for StkEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Stk
    }

    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        evaluate_position(terms, risk, Dividends::Paid)
    }
}

/// Whether the position pays dividends (STK) or not (COM).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dividends {
    /// Pay the `DVANX`/`DVCL` dividend series (STK).
    Paid,
    /// No dividend events (COM).
    None,
}

/// The shared equity/commodity position evaluation (paper sections 7.9/7.10:
/// COM is STK without the dividend schedule).
///
/// Emits the entry exchange (and `PRD` when it differs from `IED`), the
/// dividend series for [`Dividends::Paid`], and the terminal sale `TD` when
/// `terminationDate` is set.
pub(crate) fn evaluate_position(
    terms: &ContractTerms,
    risk: &dyn RiskFactorProvider,
    dividends: Dividends,
) -> Result<Vec<ContractEvent>, EngineError> {
    let quantity = terms.quantity.unwrap_or(Decimal::ONE);
    let sgn = role_sign(terms);
    let t0 = ContractState::initial(terms).status_date;
    let ied = terms.initial_exchange_date.map(normalize_timestamp);
    let purchase = terms.purchase_date.map(normalize_timestamp);
    let termination = terms.termination_date.map(normalize_timestamp);
    let entry_time = ied.or(purchase);
    let entry_price = || {
        terms
            .price_at_purchase_date
            .ok_or(EngineError::MissingAttribute("priceAtPurchaseDate"))
    };

    let mut slots: Vec<Slot> = Vec::new();
    let price_moves_with_purchase = purchase.is_some() && purchase != ied;
    if let Some(ied) = ied {
        if ied > t0 {
            slots.push(Slot {
                kind: Kind::InitialExchange,
                time: ied,
                payoff: if price_moves_with_purchase {
                    Decimal::ZERO
                } else {
                    (-ck(sgn) * quantity * entry_price()?).get()?
                },
            });
        }
    }
    if let Some(prd) = purchase {
        if prd > t0 && price_moves_with_purchase {
            slots.push(Slot {
                kind: Kind::Purchase,
                time: prd,
                payoff: (-ck(sgn) * quantity * entry_price()?).get()?,
            });
        }
    }
    if dividends == Dividends::Paid {
        dividend_slots(
            terms,
            risk,
            DividendWindow {
                quantity,
                sgn,
                entry: entry_time,
                t0,
                termination,
            },
            &mut slots,
        )?;
    }
    if let Some(td) = termination {
        if td > t0 {
            let price = termination_unit_price(terms, risk, td)?;
            slots.push(Slot {
                kind: Kind::Termination,
                time: td,
                payoff: (ck(sgn) * quantity * price).get()?,
            });
        }
    }
    slots.sort_by_key(|slot| (slot.time, slot.kind.priority()));

    let mut state = ContractState::initial(terms);
    let mut events = Vec::new();
    for slot in slots {
        // No notional state (techspec STK states: `Prf`, `Sd` only).
        if slot.kind == Kind::Termination {
            state.contract_status = ContractStatus::Terminated;
        }
        state.status_date = slot.time;
        events.push(ContractEvent {
            event_type: slot.kind.event_type(),
            time: slot.time,
            payoff: slot.payoff,
            currency: terms.currency.clone(),
            state: state.clone(),
        });
    }
    Ok(events)
}

/// Event kinds of the equity/commodity position stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    InitialExchange,
    Purchase,
    Dividend,
    Termination,
}

impl Kind {
    /// The dictionary event type of the slot.
    fn event_type(self) -> EventType {
        match self {
            Kind::InitialExchange => EventType::InitialExchange,
            Kind::Purchase => EventType::Purchase,
            Kind::Dividend => EventType::DividendPayment,
            Kind::Termination => EventType::Termination,
        }
    }

    /// The effective same-timestamp sequence rank of the slot.
    fn priority(self) -> u8 {
        sequence_rank(self.event_type())
    }
}

/// One event slot of the position stream with its precomputed payoff.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Slot {
    kind: Kind,
    time: NaiveDateTime,
    payoff: Decimal,
}

/// The position attributes the dividend series depends on.
#[derive(Debug, Clone, Copy)]
struct DividendWindow {
    quantity: Decimal,
    sgn: Decimal,
    entry: Option<NaiveDateTime>,
    t0: NaiveDateTime,
    termination: Option<NaiveDateTime>,
}

/// Builds the `DV` dividend slots (paper section 7.9, "DV Schedule";
/// techspec STK schedule): unrolls from `DVANX` by `DVCL` strictly before
/// the termination date, or up to and including the open schedule end
/// without one; without a cycle the anchor pays once. Each date is shifted
/// by the business day convention. Dividends at or before the entry or at
/// or before the status date are not observed.
fn dividend_slots(
    terms: &ContractTerms,
    risk: &dyn RiskFactorProvider,
    window: DividendWindow,
    slots: &mut Vec<Slot>,
) -> Result<(), EngineError> {
    let Some(anchor) = terms.cycle_anchor_date_of_dividend.map(normalize_timestamp) else {
        return Ok(());
    };
    let bdc = terms
        .business_day_convention
        .unwrap_or(BusinessDayConvention::Nos);
    let cal = terms.calendar.unwrap_or(Calendar::Nc);
    let rolls = match terms.cycle_of_dividend.as_ref() {
        Some(cycle) => {
            let eomc = terms
                .end_of_month_convention
                .unwrap_or(EndOfMonthConvention::Sd);
            match window.termination {
                Some(termination) => rolls_before(anchor, cycle, eomc, termination)?,
                None => {
                    // Up to and including the open schedule end.
                    let end = open_schedule_end(risk, window.t0);
                    let mut rolls = rolls_before(anchor, cycle, eomc, end)?;
                    let count = u64::try_from(rolls.len()).unwrap_or(u64::MAX);
                    if cycle_step(anchor, count, cycle, eomc)? == end {
                        rolls.push(end);
                    }
                    rolls
                }
            }
        }
        None => vec![anchor],
    };
    for unshifted in rolls {
        let time = shift_business_day(unshifted, bdc, cal);
        if window.entry.is_some_and(|entry| time <= entry) || time <= window.t0 {
            continue;
        }
        if window.termination.is_some_and(|td| time >= td) {
            continue;
        }
        // Section 3.4: `CS*` calculates (observes) before the shift.
        let amount = dividend_per_unit(terms, risk, calculation_time(bdc, unshifted, time));
        slots.push(Slot {
            kind: Kind::Dividend,
            time,
            payoff: (ck(window.sgn) * window.quantity * amount).get()?,
        });
    }
    Ok(())
}

/// The per-unit dividend paid at `time` (SI-007): the observation of
/// `marketObjectCodeOfDividends` (the STK testbed, stk06 to stk10), else of
/// the techspec series `CID-DV`, else the fixed `nextDividendPaymentAmount`,
/// else zero. Observations read the rate view, then the index view.
fn dividend_per_unit(
    terms: &ContractTerms,
    risk: &dyn RiskFactorProvider,
    time: NaiveDateTime,
) -> Decimal {
    let observe = |code: &str| risk.rate(code, time).or_else(|| risk.index(code, time));
    let techspec_series = terms.contract_id.as_ref().map(|cid| format!("{cid}-DV"));
    terms
        .market_object_code_of_dividends
        .as_deref()
        .and_then(observe)
        .or_else(|| techspec_series.as_deref().and_then(observe))
        .or(terms.next_dividend_payment_amount)
        .unwrap_or(Decimal::ZERO)
}

/// The per-unit price at termination: the market observation of
/// `marketObjectCode` at `TD` (rate view, then index view), else the terms
/// price `PTD`, else the observed market value `MVO`.
fn termination_unit_price(
    terms: &ContractTerms,
    risk: &dyn RiskFactorProvider,
    td: NaiveDateTime,
) -> Result<Decimal, EngineError> {
    if let Some(code) = terms.market_object_code.as_deref() {
        if let Some(observed) = risk.rate(code, td).or_else(|| risk.index(code, td)) {
            return Ok(observed);
        }
    }
    terms
        .price_at_termination_date
        .or(terms.market_value_observed)
        .ok_or(EngineError::MissingAttribute("priceAtTerminationDate"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::StateProvider;
    use chrono::NaiveDateTime;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    fn assert_close(actual: Decimal, expected: Decimal) {
        assert!(
            (actual - expected).abs() <= dec!(0.000000001),
            "expected {expected}, actual {actual}"
        );
    }

    fn base_terms() -> serde_json::Value {
        json!({
            "contractType": "STK",
            "contractRole": "RPA",
            "statusDate": "2016-01-01T00:00:00",
            "initialExchangeDate": "2016-01-15T00:00:00",
            "purchaseDate": "2016-01-15T00:00:00",
            "quantity": "100",
            "priceAtPurchaseDate": "50",
            "priceAtTerminationDate": "55",
            "notionalPrincipal": "5000",
            "cycleAnchorDateOfDividend": "2016-02-15T00:00:00",
            "cycleOfDividend": "P1ML1",
            "nextDividendPaymentAmount": "2.5",
            "terminationDate": "2016-04-15T00:00:00",
            "currency": "USD"
        })
    }

    /// A daily dividend schedule over 64 years (more than 20,000 rolls)
    /// pays every dividend up to the termination: the roll limit is the
    /// engine-wide `MAX_SCHEDULE_ROLLS` with an error past it, not a silent
    /// cut at 20,000 rolls.
    #[test]
    fn long_dividend_schedules_are_not_truncated() {
        let mut raw = base_terms();
        raw["cycleAnchorDateOfDividend"] = json!("2016-02-15T00:00:00");
        raw["cycleOfDividend"] = json!("P1DL1");
        raw["terminationDate"] = json!("2080-01-01T00:00:00");
        let events = StkEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("events");
        let dividends: Vec<&ContractEvent> = events
            .iter()
            .filter(|e| e.event_type == EventType::DividendPayment)
            .collect();
        assert!(dividends.len() > 20_002, "{} dividends", dividends.len());
        assert_eq!(
            dividends.last().expect("dividends").time,
            t("2079-12-31T00:00:00")
        );
    }

    /// Buy 100 shares at 50 (payoff -5000), two dividends of quantity x 2.5
    /// = 250 on the DVANX/DVCL schedule, sale at TD at 55 (payoff +5500).
    /// The position carries no notional state (techspec STK states).
    #[test]
    fn buy_dividends_sell_matches_the_golden() {
        let events = StkEngine
            .evaluate(&terms(base_terms()), &StateProvider::new())
            .expect("events");
        let types: Vec<(EventType, NaiveDateTime)> =
            events.iter().map(|e| (e.event_type, e.time)).collect();
        assert_eq!(
            types,
            vec![
                (EventType::InitialExchange, t("2016-01-15T00:00:00")),
                (EventType::DividendPayment, t("2016-02-15T00:00:00")),
                (EventType::DividendPayment, t("2016-03-15T00:00:00")),
                (EventType::Termination, t("2016-04-15T00:00:00")),
            ]
        );
        assert_eq!(events[0].payoff, dec!(-5000));
        assert_eq!(events[1].payoff, dec!(250));
        assert_eq!(events[2].payoff, dec!(250));
        assert_eq!(events[3].payoff, dec!(5500));
        assert!(events
            .iter()
            .all(|e| e.state.notional_principal == Decimal::ZERO));
        assert_eq!(events[3].state.contract_status, ContractStatus::Terminated);
    }

    /// The dividend roll stops strictly before the termination date and the
    /// sale price is the live market observation when the market object
    /// carries one (per-share price convention).
    #[test]
    fn market_observation_overrides_the_terms_price_at_sale() {
        let mut raw = base_terms();
        raw["marketObjectCode"] = json!("ACME");
        let provider = StateProvider::new().with_rate("ACME", t("2016-04-15T00:00:00"), dec!(54.5));
        let events = StkEngine.evaluate(&terms(raw), &provider).expect("events");
        let td = events.last().expect("TD");
        assert_eq!(td.event_type, EventType::Termination);
        assert_eq!(td.time, t("2016-04-15T00:00:00"));
        assert_close(td.payoff, dec!(5450));
    }

    /// Without `DVCL` only the anchor pays; the third dividend roll never
    /// exists, but the position still terminates at `TD`.
    #[test]
    fn dividend_anchor_without_cycle_pays_once() {
        let mut raw = base_terms();
        raw.as_object_mut().unwrap().remove("cycleOfDividend");
        raw["cycleAnchorDateOfDividend"] = json!("2016-03-15T00:00:00");
        let events = StkEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("events");
        let dividends: Vec<NaiveDateTime> = events
            .iter()
            .filter(|e| e.event_type == EventType::DividendPayment)
            .map(|e| e.time)
            .collect();
        assert_eq!(dividends, vec![t("2016-03-15T00:00:00")]);
        assert_eq!(events.len(), 3);
    }

    /// `RPL` (short position) mirrors the payoffs.
    #[test]
    fn rpl_mirrors_the_payoff_orientation() {
        let mut raw = base_terms();
        raw["contractRole"] = json!("RPL");
        let events = StkEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("events");
        assert_eq!(events[0].payoff, dec!(5000));
        assert_eq!(events[1].payoff, dec!(-250));
        assert_eq!(events[3].payoff, dec!(-5500));
    }

    /// `IED` and `PRD` on different dates: the exchange emits as a
    /// zero-payoff agreement event and the price settles at the purchase
    /// date.
    #[test]
    fn differing_ied_and_prd_move_the_price_to_the_purchase_date() {
        let mut raw = base_terms();
        raw.as_object_mut()
            .unwrap()
            .remove("cycleAnchorDateOfDividend");
        raw.as_object_mut().unwrap().remove("cycleOfDividend");
        raw["initialExchangeDate"] = json!("2016-01-10T00:00:00");
        let events = StkEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("events");
        let types: Vec<(EventType, NaiveDateTime)> =
            events.iter().map(|e| (e.event_type, e.time)).collect();
        assert_eq!(
            types,
            vec![
                (EventType::InitialExchange, t("2016-01-10T00:00:00")),
                (EventType::Purchase, t("2016-01-15T00:00:00")),
                (EventType::Termination, t("2016-04-15T00:00:00")),
            ]
        );
        assert_eq!(events[0].payoff, Decimal::ZERO);
        assert_eq!(events[1].payoff, dec!(-5000));
    }

    /// An open position without a termination date has no terminal event.
    #[test]
    fn open_position_without_termination_stays_active() {
        let mut raw = base_terms();
        raw.as_object_mut().unwrap().remove("terminationDate");
        let events = StkEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("events");
        assert_eq!(
            events.last().expect("last").event_type,
            EventType::DividendPayment
        );
        assert_eq!(
            events.last().expect("last").state.contract_status,
            ContractStatus::Active
        );
    }

    /// A purchase without its price, or a sale without any price, is
    /// reported. A position entered before the status date (no `IED`, no
    /// `PRD`) and without dividends or a sale has no events.
    #[test]
    fn missing_required_attributes_are_reported() {
        let empty = ContractTerms::new(ContractType::Stk);
        assert!(StkEngine
            .evaluate(&empty, &StateProvider::new())
            .expect("no events")
            .is_empty());
        let mut unpriced_sale = base_terms();
        unpriced_sale
            .as_object_mut()
            .unwrap()
            .remove("priceAtTerminationDate");
        assert!(matches!(
            StkEngine.evaluate(&terms(unpriced_sale), &StateProvider::new()),
            Err(EngineError::MissingAttribute("priceAtTerminationDate"))
        ));
        let mut raw = base_terms();
        raw.as_object_mut().unwrap().remove("priceAtPurchaseDate");
        assert!(matches!(
            StkEngine.evaluate(&terms(raw), &StateProvider::new()),
            Err(EngineError::MissingAttribute("priceAtPurchaseDate"))
        ));
    }

    /// The STK testbed shape (stk10): no quantity (one unit), no entry
    /// event, yearly dividends observed on `marketObjectCodeOfDividends`
    /// (the testbed's `...DividendPayment` spellings), each date shifted
    /// under `SCF`/`MF`, up to and including the analysis horizon.
    #[test]
    fn observed_dividends_roll_to_the_horizon_on_business_days() {
        let terms = terms(json!({
            "contractType": "STK",
            "contractID": "stk10",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "calendar": "MF",
            "businessDayConvention": "SCF",
            "cycleAnchorDateOfDividendPayment": "2013-01-01T00:00:00",
            "cycleOfDividendPayment": "P1YL1",
            "marketObjectCodeOfDividends": "DIV"
        }));
        let risk = StateProvider::new()
            .with_index("DIV", t("2013-01-01T00:00:00"), dec!(10))
            .with_index("DIV", t("2014-01-01T00:00:00"), dec!(15))
            .with_index("DIV", t("2015-01-01T00:00:00"), dec!(5))
            .with_analysis_horizon(t("2015-01-01T00:00:00"));
        let events = StkEngine.evaluate(&terms, &risk).expect("events");
        let dividends: Vec<(NaiveDateTime, Decimal)> =
            events.iter().map(|e| (e.time, e.payoff)).collect();
        assert_eq!(
            dividends,
            vec![
                (t("2013-01-01T00:00:00"), dec!(10)),
                (t("2014-01-01T00:00:00"), dec!(15)),
                // 2015-01-01 is a Thursday; the horizon element is included.
                (t("2015-01-01T00:00:00"), dec!(5)),
            ]
        );
        // A Sunday anchor moves to the following Monday under `SCF`.
        let mut sunday = terms.clone();
        sunday.cycle_anchor_date_of_dividend = Some(t("2017-01-01T00:00:00"));
        sunday.cycle_of_dividend = None;
        let events = StkEngine
            .evaluate(&sunday, &StateProvider::new())
            .expect("events");
        assert_eq!(events[0].time, t("2017-01-02T00:00:00"));
    }

    /// Section 3.4: a `CS*` convention calculates the dividend before the
    /// shift, so it observes the per-unit amount on the unshifted date and
    /// pays it on the shifted one; `SC*` observes on the shifted date.
    #[test]
    fn calculate_shift_conventions_observe_the_unshifted_date() {
        let mut raw = base_terms();
        raw.as_object_mut().unwrap().remove("terminationDate");
        raw["calendar"] = json!("MF");
        raw["businessDayConvention"] = json!("CSP");
        // 2016-01-30 is a Saturday, shifted to Friday 2016-01-29.
        raw["cycleAnchorDateOfDividend"] = json!("2016-01-30T00:00:00");
        raw.as_object_mut().unwrap().remove("cycleOfDividend");
        raw["marketObjectCodeOfDividends"] = json!("DIV");
        let risk = StateProvider::new()
            .with_rate("DIV", t("2016-01-29T00:00:00"), dec!(1))
            .with_rate("DIV", t("2016-01-30T00:00:00"), dec!(2));
        let dividend = |bdc: &str| {
            let mut raw = raw.clone();
            raw["businessDayConvention"] = json!(bdc);
            let events = StkEngine.evaluate(&terms(raw), &risk).expect("events");
            let dv = events
                .iter()
                .find(|e| e.event_type == EventType::DividendPayment)
                .expect("dividend");
            (dv.time, dv.payoff)
        };
        assert_eq!(dividend("CSP"), (t("2016-01-29T00:00:00"), dec!(200)));
        assert_eq!(dividend("SCP"), (t("2016-01-29T00:00:00"), dec!(100)));
    }

    /// Without a horizon an open dividend schedule rolls ten years past the
    /// status date, and the dividend falls back to the techspec `CID-DV`
    /// series, then to `nextDividendPaymentAmount`.
    #[test]
    fn open_dividends_without_a_horizon_roll_ten_years() {
        let mut raw = base_terms();
        raw.as_object_mut().unwrap().remove("terminationDate");
        raw["contractID"] = json!("ACME");
        raw["cycleOfDividend"] = json!("P1YL1");
        let risk = StateProvider::new().with_rate("ACME-DV", t("2016-02-15T00:00:00"), dec!(1));
        let events = StkEngine.evaluate(&terms(raw), &risk).expect("events");
        let dividends: Vec<&ContractEvent> = events
            .iter()
            .filter(|e| e.event_type == EventType::DividendPayment)
            .collect();
        // 2016-02-15 to 2025-02-15: strictly within ten years of 2016-01-01.
        assert_eq!(dividends.len(), 10);
        assert_eq!(dividends[0].payoff, dec!(100));
        assert_eq!(
            dividends.last().expect("last").time,
            t("2025-02-15T00:00:00")
        );
        let mut fixed = base_terms();
        fixed.as_object_mut().unwrap().remove("terminationDate");
        let events = StkEngine
            .evaluate(&terms(fixed), &StateProvider::new())
            .expect("events");
        assert!(events
            .iter()
            .filter(|e| e.event_type == EventType::DividendPayment)
            .all(|e| e.payoff == dec!(250)));
    }
}
