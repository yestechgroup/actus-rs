//! CEG oracle (techspec section "CEG: Credit Enhancement Guarantee", with
//! the SI-010, SI-037 and SI-050 readings; covered contracts per the
//! `enhancement` module).
//!
//! - The guaranteed notional is `G(t) = sgn x CECV x E(t)`, the exposure
//!   `E` being `NT` when set, else `sum(n_i)` at `t`; coverage applies once.
//! - `PRD` pays `-sgn x PPRD` and reports `G(PRD)`.
//! - `FP` on `S(s, FECL, Md)`, `s = FEANX`, else `PRD + FECL`, kept up to
//!   the trigger: `FEB = A` pays `sgn x FER`, `FEB = N` pays
//!   `FER x Y(t_prev, t) x G(t_prev)` (`Nt(t-)`, SI-050), the first element
//!   zero; each reports `G` at its emission time.
//! - A trigger emits `XD` (zero payoff, `G(t_x)`) at the credit event time
//!   and `STD` at `t_x + STP`, shifted, paying `G(t_x)` plus the fee
//!   accrued since the last fee date: `sgn x FER x Y(t_prev, t_x) /
//!   Y(t_prev, t_prev + FECL)` for `A`, `FER x Y(t_prev, t_x) x G(t_prev)`
//!   for `N`. Without a trigger a zero `MD` closes the stream at `Md`.
//! - Only events after `t0` are reported.
//!
//! Scope: no `FEAC`, `TD`, observed `AD` or credit events at or before
//! `t0`.

use chrono::NaiveDateTime;

use actus_model::enums::FeeBasis;
use actus_model::{
    BusinessDayConvention, Calendar, ContractTerms, ContractType, DayCountConvention,
    EndOfMonthConvention, EventType,
};

use super::enhancement::{self, Covered};
use super::{normalized, role_sign, settlement_time, sort_by_sequence, status_date};
use super::{Observations, SiblingEvent};
use crate::oracle::{
    calculation_time, checked_add, checked_div, checked_mul, interest, money_of, rate_of, roll,
    schedule_series, year_fraction, RATE_ONE,
};

/// Evaluates a CEG contract.
///
/// # Errors
/// When the terms are not CEG or fall outside the oracle scope.
pub fn evaluate(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    if terms.contract_type != ContractType::Ceg {
        return Err(format!("CEG oracle given {}", terms.contract_type));
    }
    if terms.fee_accrued.is_some() || terms.termination_date.is_some() {
        return Err("CEG oracle scope excludes FEAC and TD".into());
    }
    if observations
        .events
        .iter()
        .any(|event| event.event_type != EventType::CreditEvent)
    {
        return Err("CEG oracle scope excludes observed events".into());
    }
    let t0 = status_date(terms)?;
    let sgn = role_sign(terms.contract_role);
    let covered = enhancement::covered(terms, observations)?;
    let md = enhancement::maturity(terms, &covered)?;
    let trigger = enhancement::trigger(terms, &covered, observations, md);
    let guaranteed = |t: NaiveDateTime| -> Result<i128, String> {
        guaranteed_at(terms, &covered, observations, sgn, t)
    };
    let mut events = Vec::new();
    let mut push = |event_type, time, payoff, notional| {
        if time > t0 {
            events.push(SiblingEvent {
                event_type,
                time,
                payoff,
                notional,
                rate: 0,
                accrued: 0,
            });
        }
    };
    if let Some(prd) = terms.purchase_date.map(normalized) {
        let price = money_of(terms.price_at_purchase_date.unwrap_or_default())?;
        push(
            EventType::Purchase,
            prd,
            checked_mul(-sgn, price)?,
            guaranteed(prd)?,
        );
    }
    let fees = fee_dates(terms, md)?;
    let rate = terms.fee_rate.unwrap_or_default();
    let basis = terms.fee_basis.unwrap_or(FeeBasis::NominalValue);
    let dcc = terms
        .day_count_convention
        .unwrap_or(DayCountConvention::A365);
    // The previous fee date (calculation time) and its notional `G`.
    let mut previous: Option<(NaiveDateTime, i128)> = None;
    for &(calc, emit) in &fees {
        if trigger.is_some_and(|tx| emit > tx) {
            break;
        }
        let payoff = match (basis, previous) {
            (FeeBasis::AbsoluteValue, _) => checked_mul(sgn, money_of(rate)?)?,
            (_, None) => 0,
            (_, Some((prev, notional))) => {
                interest(year_fraction(prev, calc, dcc)?, rate_of(rate)?, notional)?
            }
        };
        let notional = guaranteed(emit)?;
        push(EventType::FeePayment, emit, payoff, notional);
        previous = Some((calc, notional));
    }
    match trigger {
        Some(tx) => {
            let notional = guaranteed(tx)?;
            push(EventType::Exercise, tx, 0, notional);
            let fee = match previous {
                None => 0,
                Some((prev, prev_notional)) => match basis {
                    FeeBasis::AbsoluteValue => {
                        let cycle = terms.cycle_of_fee.as_ref().ok_or("FECL missing")?;
                        let eomc = terms
                            .end_of_month_convention
                            .unwrap_or(EndOfMonthConvention::Sd);
                        let next = roll(prev, 1, cycle, eomc);
                        let part = year_fraction(prev, tx, dcc)?;
                        let whole = year_fraction(prev, next, dcc)?;
                        checked_div(
                            checked_mul(checked_mul(sgn, money_of(rate)?)?, part)?,
                            whole,
                        )?
                    }
                    _ => interest(year_fraction(prev, tx, dcc)?, rate_of(rate)?, prev_notional)?,
                },
            };
            push(
                EventType::Settlement,
                settlement_time(terms, tx)?,
                checked_add(notional, fee)?,
                0,
            );
        }
        None => push(EventType::Maturity, md, 0, 0),
    }
    sort_by_sequence(&mut events);
    Ok(events)
}

/// `G(t) = sgn x CECV x E(t)`.
fn guaranteed_at(
    terms: &ContractTerms,
    covered: &[Covered],
    observations: &Observations,
    sgn: i128,
    t: NaiveDateTime,
) -> Result<i128, String> {
    let exposure = match terms.notional_principal {
        Some(nt) => money_of(nt)?,
        None => enhancement::exposure(terms, covered, observations, t)?,
    };
    let coverage = terms
        .coverage_of_credit_enhancement
        .map_or(Ok(RATE_ONE), rate_of)?;
    checked_mul(
        sgn,
        checked_div(checked_mul(coverage, exposure)?, RATE_ONE)?,
    )
}

/// The fee schedule `S(s, FECL, Md)` as (calculation, emission) pairs,
/// empty without a fee rate, a cycle or an anchor.
fn fee_dates(
    terms: &ContractTerms,
    md: NaiveDateTime,
) -> Result<Vec<(NaiveDateTime, NaiveDateTime)>, String> {
    let Some(cycle) = terms.cycle_of_fee.as_ref() else {
        return Ok(Vec::new());
    };
    if terms.fee_rate.is_none_or(|r| r.is_zero()) {
        return Ok(Vec::new());
    }
    let eomc = terms
        .end_of_month_convention
        .unwrap_or(EndOfMonthConvention::Sd);
    let anchor = match (terms.cycle_anchor_date_of_fee, terms.purchase_date) {
        (Some(anchor), _) => normalized(anchor),
        (None, Some(prd)) => roll(normalized(prd), 1, cycle, eomc),
        (None, None) => return Ok(Vec::new()),
    };
    let bdc = terms
        .business_day_convention
        .unwrap_or(BusinessDayConvention::Nos);
    let calendar = terms.calendar.unwrap_or(Calendar::Nc);
    Ok(schedule_series(anchor, cycle, md, eomc, bdc, calendar)
        .into_iter()
        .map(|(t, shifted)| (calculation_time(bdc, t, shifted), shifted))
        .collect())
}
