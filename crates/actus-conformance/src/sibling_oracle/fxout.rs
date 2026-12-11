//! FXOUT oracle (techspec section "FXOUT: Foreign Exchange Outright", with
//! the SI-009 readings).
//!
//! - `DS = D` or unset (the dictionary default): the two delivered legs
//!   `STD(1)`/`STD(2)` at the maturity, reported as two `MD` events (the
//!   testbed's name for them, fxout01): `R x NT` in `CUR`, then
//!   `-R x NT2` in `CUR2`.
//! - `DS = S`: one `STD` paying `R x (NT - O(CUR2/CUR, MD) x NT2)`, the
//!   rate observed at the maturity, paid at the maturity plus
//!   `settlementPeriod`, business-day shifted (fxout11).
//! - `PRD` pays `-R x PPRD` (STK row).
//! - `TD` before the maturity pays the unsigned `PTD` (SI-009) and ends
//!   the contract: no settlement follows.
//! - Nothing at or before `t0` is reported; every event reports zero
//!   states (`Md`, `Prf` and `Sd` only).
//!
//! Not covered: the engine's `IED` premium extension, the `exerciseAmount`
//! fallback for a missing fx observation, and a termination at or after
//! the maturity.

use actus_model::{ContractTerms, ContractType, DeliverySettlement, EventType};

use super::{
    normalized, role_sign, settlement_time, sort_by_sequence, status_date, Observations,
    SiblingEvent,
};
use crate::oracle::{checked_div, checked_mul, checked_sub, money_of, rate_of, RATE_ONE};

/// Evaluates an FXOUT contract.
///
/// # Errors
/// When the terms are not FXOUT, carry an attribute outside the oracle
/// scope, or lack a term or observation the events need.
pub fn evaluate(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    if terms.contract_type != ContractType::Fxout {
        return Err(format!("FXOUT oracle given {}", terms.contract_type));
    }
    if terms.initial_exchange_date.is_some() {
        return Err("FXOUT oracle scope excludes initialExchangeDate".into());
    }
    let t0 = status_date(terms)?;
    let sgn = role_sign(terms.contract_role);
    let nt = money_of(
        terms
            .notional_principal
            .ok_or("notionalPrincipal required")?,
    )?;
    let nt2 = money_of(
        terms
            .notional_principal2
            .ok_or("notionalPrincipal2 required")?,
    )?;
    let maturity = terms
        .maturity_date
        .map(normalized)
        .ok_or("maturityDate required")?;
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
    match terms.termination_date.map(normalized) {
        Some(td) if td < maturity => {
            let price = terms
                .price_at_termination_date
                .ok_or("priceAtTerminationDate required")?;
            events.push(event(EventType::Termination, td, money_of(price)?));
        }
        Some(_) => return Err("FXOUT oracle scope is a termination before MD".into()),
        None if terms.delivery_settlement == Some(DeliverySettlement::S) => {
            let code = format!(
                "{}/{}",
                terms.currency2.as_deref().ok_or("currency2 required")?,
                terms.currency.as_deref().unwrap_or_default()
            );
            let fx = rate_of(
                observations
                    .observe(&code, maturity)
                    .ok_or_else(|| format!("no {code} observation at {maturity}"))?,
            )?;
            let second = checked_div(checked_mul(fx, nt2)?, RATE_ONE)?;
            events.push(event(
                EventType::Settlement,
                settlement_time(terms, maturity)?,
                checked_mul(sgn, checked_sub(nt, second)?)?,
            ));
        }
        None => {
            events.push(event(EventType::Maturity, maturity, checked_mul(sgn, nt)?));
            events.push(event(
                EventType::Maturity,
                maturity,
                checked_mul(-sgn, nt2)?,
            ));
        }
    }
    sort_by_sequence(&mut events);
    events.retain(|e| e.time > t0);
    Ok(events)
}
