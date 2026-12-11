//! STK oracle (techspec section "STK: Stock", with the SI-007 readings).
//!
//! - States: `Prf` and `Sd` only, so every event reports a zero notional,
//!   rate and accrual (SI-007).
//! - Payoffs are per unit times the quantity `QT`, which defaults to 1
//!   (SI-007): `PRD` pays `-R x QT x PPRD`, `TD` pays `R x QT x PTD`, a
//!   dividend `R x QT x d` (techspec STK functions table, `X = 1`).
//! - Dividend schedule: `S(DVANX, DVCL, tmax)` without stub correction,
//!   each element business-day shifted. With a termination date it rolls
//!   strictly before `TD`; an open position rolls up to and including
//!   `tmax`, which is then a dividend date only when it is a cycle roll
//!   (stk09: `tmax` off the yearly cycle pays nothing). Without `DVCL` the
//!   anchor alone pays (SI-007).
//! - Dividend per unit `d` (SI-007): the observation of
//!   `marketObjectCodeOfDividends`, else of the techspec series `CID-DV`,
//!   else the fixed `DVNP` (paid on every schedule date rather than as the
//!   separate `DV(fix)` at `DVANX`), else zero. The observation is taken at
//!   the calculation time of section 3.4: the shifted date under `SC*`
//!   conventions, the unshifted one under `CS*`.
//! - Reporting: nothing at or before `t0`; a dividend at or before the
//!   purchase belongs to the seller (it sorts before `PRD`, sequence 13
//!   against 14); nothing at or after `TD` but `TD` itself.
//!
//! Not covered: `initialExchangeDate` (the techspec STK schedule has no
//! `IED`; the engine's entry-exchange extension is not specified), the
//! termination price observed from `marketObjectCode` (an engine extension
//! beyond `POF_TD`), and the ten-year default horizon of an open schedule
//! without `tmax` (an engine convention; the oracle requires `tmax`).

use chrono::NaiveDateTime;

use actus_model::{
    BusinessDayConvention, Calendar, ContractTerms, ContractType, EndOfMonthConvention, EventType,
};

use super::{normalized, role_sign, sort_by_sequence, status_date, Observations, SiblingEvent};
use crate::oracle::{
    calculation_time, checked_div, checked_mul, money_of, rate_of, roll, shift, RATE_ONE,
};

/// Evaluates an STK contract.
///
/// # Errors
/// When the terms are not STK, carry an attribute outside the oracle scope,
/// or lack a price the scheduled events need.
pub fn evaluate(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    if terms.contract_type != ContractType::Stk {
        return Err(format!("STK oracle given {}", terms.contract_type));
    }
    position(terms, observations, true)
}

/// The STK position stream, with or without the dividend schedule (COM is
/// "Same as STK" without dividends).
pub(crate) fn position(
    terms: &ContractTerms,
    observations: &Observations,
    dividends: bool,
) -> Result<Vec<SiblingEvent>, String> {
    let name = terms.contract_type;
    if terms.initial_exchange_date.is_some() {
        return Err(format!("{name} oracle scope excludes initialExchangeDate"));
    }
    if terms.market_object_code.is_some() && terms.termination_date.is_some() {
        return Err(format!(
            "{name} oracle scope excludes an observed termination price"
        ));
    }
    let t0 = status_date(terms)?;
    let sgn = role_sign(terms.contract_role);
    let quantity = rate_of(terms.quantity.unwrap_or(rust_decimal::Decimal::ONE))?;
    // `R x QT x amount`, money fixed point.
    let pay = |amount: rust_decimal::Decimal| -> Result<i128, String> {
        let per_unit = checked_mul(sgn, money_of(amount)?)?;
        checked_div(checked_mul(per_unit, quantity)?, RATE_ONE)
    };
    let event = |event_type, time, payoff| SiblingEvent {
        event_type,
        time,
        payoff,
        notional: 0,
        rate: 0,
        accrued: 0,
    };

    let purchase = terms.purchase_date.map(normalized);
    let termination = terms.termination_date.map(normalized);
    let mut events = Vec::new();
    if let Some(prd) = purchase.filter(|prd| *prd > t0) {
        let price = terms
            .price_at_purchase_date
            .ok_or("priceAtPurchaseDate required")?;
        events.push(event(EventType::Purchase, prd, pay(-price)?));
    }
    let schedule = if dividends {
        dividend_dates(terms, observations, termination)?
    } else {
        Vec::new()
    };
    for (calc, emit) in schedule {
        if emit <= t0
            || purchase.is_some_and(|prd| emit <= prd)
            || termination.is_some_and(|td| emit >= td)
        {
            continue;
        }
        let per_unit = dividend_per_unit(terms, observations, calc);
        events.push(event(EventType::DividendPayment, emit, pay(per_unit)?));
    }
    if let Some(td) = termination.filter(|td| *td > t0) {
        let price = terms
            .price_at_termination_date
            .ok_or("priceAtTerminationDate required")?;
        events.push(event(EventType::Termination, td, pay(price)?));
    }
    sort_by_sequence(&mut events);
    Ok(events)
}

/// The dividend schedule as (calculation time, emission time) pairs.
fn dividend_dates(
    terms: &ContractTerms,
    observations: &Observations,
    termination: Option<NaiveDateTime>,
) -> Result<Vec<(NaiveDateTime, NaiveDateTime)>, String> {
    let Some(anchor) = terms.cycle_anchor_date_of_dividend.map(normalized) else {
        return Ok(Vec::new());
    };
    let bdc = terms
        .business_day_convention
        .unwrap_or(BusinessDayConvention::Nos);
    let calendar = terms.calendar.unwrap_or(Calendar::Nc);
    let eomc = terms
        .end_of_month_convention
        .unwrap_or(EndOfMonthConvention::Sd);
    let mut unshifted = vec![anchor];
    if let Some(cycle) = terms.cycle_of_dividend {
        // Strictly before `TD`, or up to and including `tmax`.
        let (end, inclusive) = match termination {
            Some(td) => (td, false),
            None => (
                observations
                    .horizon
                    .map(normalized)
                    .ok_or("STK oracle needs tmax for an open dividend schedule")?,
                true,
            ),
        };
        let mut index = 1;
        loop {
            let next = roll(anchor, index, &cycle, eomc);
            if next > end || (next == end && !inclusive) {
                break;
            }
            unshifted.push(next);
            index += 1;
        }
    }
    Ok(unshifted
        .into_iter()
        .map(|t| {
            let emit = shift(t, bdc, calendar);
            (calculation_time(bdc, t, emit), emit)
        })
        .collect())
}

/// The per-unit dividend at `at` (SI-007 resolution order).
fn dividend_per_unit(
    terms: &ContractTerms,
    observations: &Observations,
    at: NaiveDateTime,
) -> rust_decimal::Decimal {
    let named = terms
        .market_object_code_of_dividends
        .as_deref()
        .and_then(|code| observations.observe(code, at));
    let techspec = || {
        terms
            .contract_id
            .as_deref()
            .and_then(|cid| observations.observe(&format!("{cid}-DV"), at))
    };
    named
        .or_else(techspec)
        .or(terms.next_dividend_payment_amount)
        .unwrap_or_default()
}
