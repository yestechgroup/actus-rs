//! OPTNS and FUTUR oracle (techspec sections "OPTNS: Option" and "FUTUR:
//! Future", with the SI-008 readings).
//!
//! Both types share one stream; they differ only in the exercise amount
//! `Xa` the `XD` transition fixes from the underlying `S_t`:
//!
//! - OPTNS: `max(S - OPS1, 0)` for a call, `max(OPS1 - S, 0)` for a put,
//!   and `max(S - OPS1, 0) + max(OPS2 - S, 0)` for `CP` (techspec OPTNS
//!   `MD`/`XD` rows: the put strike of a collar is `OPS2`).
//! - FUTUR: `S - PFUT`, which can be negative.
//!
//! The stream (SI-008, the testbed reading):
//!
//! - `PRD` at `purchaseDate` pays `-R x PPRD`.
//! - `MD` at `maturityDate` and `XD` at the exercise time pay 0. The
//!   exercise time is the `exerciseDate` attribute (the techspec
//!   `Xd(t0) = XD`), else the maturity: a European option is exercised at
//!   its maturity, also out of the money (SI-008). Neither is shifted:
//!   both are single attribute dates, not cycle elements (section 3.4).
//! - `STD` at the exercise time plus `settlementPeriod`, business-day
//!   shifted, pays `R x Xa`.
//! - `Xa` is fixed by the `XD` transition from the underlying observed at
//!   the exercise time; an exercise at or before `t0` already happened,
//!   and its amount is the `exerciseAmount` attribute (`Xa(t0) = XA`).
//! - `TD` at `terminationDate` pays `R x PTD`, signed as `PRD` is
//!   (SI-044), and ends the contract: events after it in time and sequence
//!   are not reported.
//! - Nothing at or before `t0` is reported, and every event reports zero
//!   states.
//!
//! The underlying is the `contractStructure` reference with role `UDL` and
//! type `MOC`, else `marketObjectCode`. Not covered: non-European exercise
//! (observed `XD` events), physical delivery (`DS = D`), the engine's
//! `IED` premium extension (`premiumDiscountAtIED`), and an exercise before
//! `t0` without `exerciseAmount`.

use rust_decimal::Decimal;

use actus_model::enums::{
    ContractReferenceRole, ContractReferenceType, OptionExerciseType, OptionType,
};
use actus_model::{ContractTerms, ContractType, DeliverySettlement, EventType};

use super::{
    normalized, role_sign, settlement_time, sort_by_sequence, status_date, Observations,
    SiblingEvent,
};
use crate::oracle::{checked_add, checked_mul, checked_sub, money_of};

/// Evaluates an OPTNS or FUTUR contract.
///
/// # Errors
/// When the terms are neither type, carry an attribute outside the oracle
/// scope, or lack a term or observation the events need.
pub fn evaluate(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    match terms.contract_type {
        ContractType::Optns => {
            if terms
                .option_exercise_type
                .is_some_and(|style| style != OptionExerciseType::European)
            {
                return Err("OPTNS oracle scope is European exercise".into());
            }
            let option_type = terms.option_type.ok_or("optionType required")?;
            let strike = money_of(terms.option_strike1.ok_or("optionStrike1 required")?)?;
            let put_strike = match option_type {
                OptionType::CallPut => {
                    money_of(terms.option_strike2.ok_or("optionStrike2 required")?)?
                }
                _ => strike,
            };
            exercised(terms, observations, |s| {
                let call = checked_sub(s, strike)?.max(0);
                let put = checked_sub(put_strike, s)?.max(0);
                Ok(match option_type {
                    OptionType::Call => call,
                    OptionType::Put => put,
                    OptionType::CallPut => checked_add(call, put)?,
                })
            })
        }
        ContractType::Futur => {
            let futures_price = money_of(terms.futures_price.ok_or("futuresPrice required")?)?;
            exercised(terms, observations, |s| checked_sub(s, futures_price))
        }
        other => Err(format!("OPTNS/FUTUR oracle given {other}")),
    }
}

/// The shared stream; `amount` maps the observed underlying (money fixed
/// point) to `Xa`.
fn exercised(
    terms: &ContractTerms,
    observations: &Observations,
    amount: impl Fn(i128) -> Result<i128, String>,
) -> Result<Vec<SiblingEvent>, String> {
    if terms.delivery_settlement == Some(DeliverySettlement::D) {
        return Err("oracle scope is cash settlement".into());
    }
    if terms.premium_discount_at_ied.is_some() {
        return Err("oracle scope excludes premiumDiscountAtIED".into());
    }
    let t0 = status_date(terms)?;
    let sgn = role_sign(terms.contract_role);
    let maturity = terms
        .maturity_date
        .map(normalized)
        .ok_or("maturityDate required")?;
    let exercise = terms.exercise_date.map(normalized).unwrap_or(maturity);
    let settlement = settlement_time(terms, exercise)?;
    let event = |event_type, time, payoff| SiblingEvent {
        event_type,
        time,
        payoff,
        notional: 0,
        rate: 0,
        accrued: 0,
    };

    let mut events = Vec::new();
    if let Some(prd) = terms.purchase_date.map(normalized) {
        let price = terms
            .price_at_purchase_date
            .ok_or("priceAtPurchaseDate required")?;
        events.push(event(
            EventType::Purchase,
            prd,
            checked_mul(-sgn, money_of(price)?)?,
        ));
    }
    events.push(event(EventType::Maturity, maturity, 0));
    events.push(event(EventType::Exercise, exercise, 0));
    let xa = if exercise <= t0 {
        money_of(
            terms
                .exercise_amount
                .ok_or("exerciseAmount required for an exercise before t0")?,
        )?
    } else {
        let code = underlying(terms).ok_or("underlying market object required")?;
        let s: Decimal = observations
            .observe(code, exercise)
            .ok_or_else(|| format!("no {code} observation at {exercise}"))?;
        amount(money_of(s)?)?
    };
    events.push(event(
        EventType::Settlement,
        settlement,
        checked_mul(sgn, xa)?,
    ));
    let termination = terms.termination_date.map(normalized);
    if let Some(td) = termination {
        let price = terms
            .price_at_termination_date
            .ok_or("priceAtTerminationDate required")?;
        events.push(event(
            EventType::Termination,
            td,
            checked_mul(sgn, money_of(price)?)?,
        ));
    }
    sort_by_sequence(&mut events);
    if let Some(td) = termination {
        let rank = EventType::Termination.priority();
        events.retain(|e| e.time < td || (e.time == td && e.event_type.priority() <= rank));
    }
    events.retain(|e| e.time > t0);
    Ok(events)
}

/// The underlying market object code: the `UDL`/`MOC` reference, else
/// `marketObjectCode`.
fn underlying(terms: &ContractTerms) -> Option<&str> {
    terms
        .contract_structure
        .iter()
        .flatten()
        .filter(|reference| {
            reference.reference_role == Some(ContractReferenceRole::Underlying)
                && reference.reference_type == Some(ContractReferenceType::MarketObjectIdentifier)
        })
        .find_map(|reference| reference.market_object_code())
        .or(terms.market_object_code.as_deref())
}
