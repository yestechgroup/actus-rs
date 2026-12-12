//! Equity conversion shared by the non-standard SAFE and ECN engines
//! (SI-058 to SI-060): the observed trigger, the conversion price and the
//! event that settles the instrument.
//!
//! - **Trigger.** The earliest observed `CNV` (a priced round, its payoff
//!   the round's price per share), `LIQ` (a liquidity event, its payoff the
//!   price per share) or `DIS` (a dissolution) strictly after `after` and,
//!   when given, strictly before `before`.
//! - **Conversion price.** The round price, less `discountRate` when given,
//!   capped at the cap price when `valuationCap` is given: the cap divided
//!   by `capitalization`, after deducting the converting amount when the cap
//!   is post-money (`postMoney`, the default). Without either the
//!   instrument converts at the round price.
//! - **Settlement.** `CNV` pays nothing and delivers `amount / price` shares
//!   of `marketObjectCode` (default `EQUITY`); `LIQ` pays the larger of
//!   `amount` and the as-converted value at the cap price; `DIS` returns
//!   `amount`. Every leg carries the contract role sign, and the post-event
//!   state is terminated.

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{ContractTerms, EventType};

use crate::credit_enhancement::terminal_state;
use crate::daycount::normalize_timestamp;
use crate::event::{ContractEvent, Delivery};
use crate::num::ck;
use crate::risk::{ObservedEvent, RiskFactorProvider};
use crate::state::ContractStatus;
use crate::EngineError;

/// The asset a conversion delivers when `marketObjectCode` is not set.
pub(crate) const DEFAULT_ASSET: &str = "EQUITY";

/// The event types that trigger a conversion, liquidity payout or
/// dissolution.
const TRIGGERS: [EventType; 3] = [
    EventType::Conversion,
    EventType::LiquidityEvent,
    EventType::DissolutionEvent,
];

/// Rejects conversion terms no trigger could settle: a discount outside
/// `[0, 1)`, or a cap without a positive cap and capitalization.
pub(crate) fn check_terms(terms: &ContractTerms, kind: &str) -> Result<(), EngineError> {
    if let Some(discount) = terms.discount_rate {
        if discount < Decimal::ZERO || discount >= Decimal::ONE {
            return Err(EngineError::InvalidTransition(format!(
                "{kind} discountRate {discount} is not a share in [0, 1)"
            )));
        }
    }
    if let Some(cap) = terms.valuation_cap {
        if cap <= Decimal::ZERO {
            return Err(EngineError::InvalidTransition(format!(
                "{kind} valuationCap {cap} is not positive"
            )));
        }
        match terms.capitalization {
            None => return Err(EngineError::MissingAttribute("capitalization")),
            Some(shares) if shares <= Decimal::ZERO => {
                return Err(EngineError::InvalidTransition(format!(
                    "{kind} capitalization {shares} is not positive"
                )));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

/// The earliest observed trigger strictly after `after` and strictly before
/// `before` (when given), with its time normalised.
pub(crate) fn first_trigger(
    risk: &dyn RiskFactorProvider,
    after: NaiveDateTime,
    before: Option<NaiveDateTime>,
) -> Option<ObservedEvent> {
    risk.observed_events()
        .into_iter()
        .filter(|event| TRIGGERS.contains(&event.event_type))
        .map(|event| ObservedEvent {
            time: normalize_timestamp(event.time),
            ..event
        })
        .filter(|event| event.time > after && before.is_none_or(|end| event.time < end))
        .min_by_key(|event| event.time)
}

/// The cap price for a converting `amount`, when `valuationCap` is set.
fn cap_price(terms: &ContractTerms, amount: Decimal) -> Result<Option<Decimal>, EngineError> {
    let (Some(cap), Some(shares)) = (terms.valuation_cap, terms.capitalization) else {
        return Ok(None);
    };
    let basis = if terms.post_money.unwrap_or(true) {
        (ck(cap) - amount).get()?
    } else {
        cap
    };
    if basis <= Decimal::ZERO {
        return Err(EngineError::InvalidTransition(format!(
            "post-money valuationCap {cap} does not exceed the converting amount {amount}"
        )));
    }
    Ok(Some((ck(basis) / shares).get()?))
}

/// The conversion price per share for a converting `amount` at a priced
/// round of `round_price` per share.
pub(crate) fn conversion_price(
    terms: &ContractTerms,
    amount: Decimal,
    round_price: Decimal,
) -> Result<Decimal, EngineError> {
    let discounted = match terms.discount_rate {
        Some(discount) => (ck(Decimal::ONE) - discount) * round_price,
        None => ck(round_price),
    }
    .get()?;
    Ok(match cap_price(terms, amount)? {
        Some(cap) => cap.min(discounted),
        None => discounted,
    })
}

/// The event settling `amount` at `trigger` under the role sign `sign`.
pub(crate) fn settle(
    trigger: &ObservedEvent,
    amount: Decimal,
    sign: Decimal,
    terms: &ContractTerms,
) -> Result<ContractEvent, EngineError> {
    let price = trigger.payoff;
    let positive_price = || {
        if price > Decimal::ZERO {
            Ok(price)
        } else {
            Err(EngineError::InvalidTransition(format!(
                "observed {} at {} needs a positive price per share, got {price}",
                trigger.event_type, trigger.time
            )))
        }
    };
    let (payoff, delivery) = match trigger.event_type {
        EventType::Conversion => {
            let shares =
                (ck(amount) / conversion_price(terms, amount, positive_price()?)?).get()?;
            let asset = terms
                .market_object_code
                .clone()
                .unwrap_or_else(|| DEFAULT_ASSET.to_string());
            let quantity = (ck(sign) * shares).get()?;
            (Decimal::ZERO, Some(Delivery { asset, quantity }))
        }
        EventType::LiquidityEvent => {
            let price = positive_price()?;
            let converted = match cap_price(terms, amount)? {
                Some(cap) => (ck(amount) / cap * price).get()?,
                None => amount,
            };
            (amount.max(converted), None)
        }
        _ => (amount, None),
    };
    Ok(ContractEvent {
        event_type: trigger.event_type,
        time: trigger.time,
        payoff: (ck(sign) * payoff).get()?,
        currency: terms.currency.clone(),
        state: terminal_state(Decimal::ZERO, trigger.time, ContractStatus::Terminated),
        delivery,
    })
}
