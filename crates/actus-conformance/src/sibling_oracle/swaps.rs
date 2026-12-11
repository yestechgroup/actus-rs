//! SWAPS oracle (techspec sections "Contract Composition", "Child Contract
//! Observer" and "SWAPS: Swap", with the SI-042 readings).
//!
//! - Legs: the `contractStructure` references with roles `FIL` and `SEL`
//!   (else the first and second entries), each an embedded PAM, LAM, NAM or
//!   ANN contract evaluated by the independent fixed-income oracle
//!   ([`crate::oracle::evaluate`]) with the role the techspec assigns:
//!   `r1 = RPA` and `r2 = RPL` for `CNTRL = RFL` (and an unset role),
//!   flipped for `PFL`. Each leg reads its own rate series by its
//!   `marketObjectCodeOfRateReset`.
//! - `DS = D` (and an unset `DS`, the dictionary default): the union of the
//!   leg streams; every event keeps its leg's payoff and post-event state.
//! - `DS = S`: congruent leg events (same time, same type) of the types the
//!   techspec merges, `IED`, `IP` and `PR` — with the maturity `MD`, the
//!   fixed-income family's final principal event — become one aggregate
//!   event: payoffs and notionals add, and the rate and accrual report the
//!   parent's own (unset, zero) values (swaps11). Every other event, such
//!   as two same-day `RR` resets, stays a leg event (SI-042).
//! - `PRD`/`TD`: the parent event pays `R x PPRD` respectively `R x PTD`
//!   with a zero state (swaps09, swaps10; the techspec rows add the legs'
//!   accruals). Leg events before the purchase, and those at the purchase
//!   time that precede `PRD` in the sequence, are not observed (SI-041);
//!   leg events after the termination are not observed.
//! - Events order by time and dictionary sequence; equal keys keep the
//!   first leg before the second.

use chrono::NaiveDateTime;

use actus_model::{
    ContractReference, ContractReferenceRole, ContractRole, ContractTerms, ContractType,
    DeliverySettlement, EventType,
};

use super::{normalized, Observations, SiblingEvent};
use crate::oracle::{self, checked_add, checked_mul, money_of, sequence_rank, OracleInputs};

/// Evaluates a SWAPS contract.
///
/// # Errors
/// When the terms are not SWAPS, the legs are missing or outside the leg
/// oracle's scope, or the parent role is no swap role.
pub fn evaluate(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    if terms.contract_type != ContractType::Swaps {
        return Err(format!("SWAPS oracle given {}", terms.contract_type));
    }
    let sgn: i128 = match terms.contract_role {
        Some(ContractRole::Rfl) | None => 1,
        Some(ContractRole::Pfl) => -1,
        Some(other) => return Err(format!("{other} is no SWAPS role")),
    };
    let structure = terms
        .contract_structure
        .as_deref()
        .ok_or("contractStructure required")?;
    let first = leg(structure, ContractReferenceRole::FirstLeg, 0)?;
    let second = leg(structure, ContractReferenceRole::SecondLeg, 1)?;
    let (first_role, second_role) = if sgn > 0 {
        (ContractRole::Rpa, ContractRole::Rpl)
    } else {
        (ContractRole::Rpl, ContractRole::Rpa)
    };
    let mut events = leg_events(first, first_role, observations)?;
    events.extend(leg_events(second, second_role, observations)?);

    if let Some(prd) = terms.purchase_date.map(normalized) {
        let rank = sequence_rank(EventType::Purchase);
        events.retain(|event| {
            event.time > prd || (event.time == prd && sequence_rank(event.event_type) >= rank)
        });
        let price = terms.price_at_purchase_date.unwrap_or_default();
        events.push(parent_event(
            EventType::Purchase,
            prd,
            checked_mul(sgn, money_of(price)?)?,
        ));
    }
    if let Some(td) = terms.termination_date.map(normalized) {
        events.retain(|event| event.time <= td);
        let price = terms.price_at_termination_date.unwrap_or_default();
        events.push(parent_event(
            EventType::Termination,
            td,
            checked_mul(sgn, money_of(price)?)?,
        ));
    }
    // The fixed-income effective sequence (`PRF` after a same-day reset).
    events.sort_by_key(|event| (event.time, sequence_rank(event.event_type)));
    if terms.delivery_settlement == Some(DeliverySettlement::S) {
        events = merged(events)?;
    }
    Ok(events)
}

/// The leg reference of `role`, else the `position`-th entry.
fn leg(
    structure: &[ContractReference],
    role: ContractReferenceRole,
    position: usize,
) -> Result<&ContractTerms, String> {
    structure
        .iter()
        .find(|reference| reference.reference_role == Some(role))
        .or_else(|| structure.get(position))
        .and_then(ContractReference::embedded_contract)
        .ok_or_else(|| format!("contractStructure lacks the {role:?} contract"))
}

/// One leg's events under the role the parent assigns it.
fn leg_events(
    leg: &ContractTerms,
    role: ContractRole,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    let mut terms = leg.clone();
    terms.contract_role = Some(role);
    let rates = terms
        .market_object_code_of_rate_reset
        .as_deref()
        .map_or(&[][..], |code| observations.series_of(code));
    let inputs = OracleInputs {
        rates,
        ..OracleInputs::default()
    };
    Ok(oracle::evaluate(&terms, &inputs)?
        .into_iter()
        .map(|event| SiblingEvent {
            event_type: event.event_type,
            time: event.time,
            payoff: event.payoff,
            notional: event.notional,
            rate: event.rate,
            accrued: event.accrued,
        })
        .collect())
}

/// A parent-level `PRD`/`TD` event with a zero state.
fn parent_event(event_type: EventType, time: NaiveDateTime, payoff: i128) -> SiblingEvent {
    SiblingEvent {
        event_type,
        time,
        payoff,
        notional: 0,
        rate: 0,
        accrued: 0,
    }
}

/// Whether congruent events of this type merge in single settlement.
fn merges(event_type: EventType) -> bool {
    matches!(
        event_type,
        EventType::InitialExchange
            | EventType::InterestPayment
            | EventType::PrincipalRedemption
            | EventType::Maturity
    )
}

/// The single-settlement stream: congruent mergeable events become one
/// aggregate event with the parent's zero rate and accrual.
fn merged(events: Vec<SiblingEvent>) -> Result<Vec<SiblingEvent>, String> {
    let mut out: Vec<SiblingEvent> = Vec::with_capacity(events.len());
    for event in events {
        if let Some(last) = out.last_mut() {
            if merges(event.event_type)
                && last.event_type == event.event_type
                && last.time == event.time
            {
                last.payoff = checked_add(last.payoff, event.payoff)?;
                last.notional = checked_add(last.notional, event.notional)?;
                last.rate = 0;
                last.accrued = 0;
                continue;
            }
        }
        out.push(event);
    }
    Ok(out)
}
