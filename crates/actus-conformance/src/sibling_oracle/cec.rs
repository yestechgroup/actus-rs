//! CEC oracle (techspec section "CEC: Credit Enhancement Collateral", with
//! the SI-035 reading; covered contracts per the `enhancement` module).
//!
//! - The collateral values `v_j` observe the `marketObjectCode` of each
//!   `COVI` reference at the credit event time.
//! - A trigger emits `XD` (zero payoff) at the credit event time with
//!   `Nt = sgn x CECV x sum(n_i)`, not capped, and `STD` at `t_x + STP`,
//!   shifted, paying `sgn x min(sum(v_j), CECV x sum(n_i))`.
//! - Without a trigger a zero `MD` closes the stream at `Md`.
//! - Only events after `t0` are reported.
//!
//! Scope: no observed `AD` or credit events at or before `t0`.

use actus_model::{ContractReferenceRole, ContractTerms, ContractType, EventType};

use super::enhancement;
use super::{role_sign, settlement_time, sort_by_sequence, status_date};
use super::{Observations, SiblingEvent};
use crate::oracle::{self, checked_add, checked_div, checked_mul, money_of, rate_of, RATE_ONE};

/// Evaluates a CEC contract.
///
/// # Errors
/// When the terms are not CEC or fall outside the oracle scope.
pub fn evaluate(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    if terms.contract_type != ContractType::Cec {
        return Err(format!("CEC oracle given {}", terms.contract_type));
    }
    if observations
        .events
        .iter()
        .any(|event| event.event_type != EventType::CreditEvent)
    {
        return Err("CEC oracle scope excludes observed events".into());
    }
    let t0 = status_date(terms)?;
    let sgn = role_sign(terms.contract_role);
    let covered = enhancement::covered(terms, observations)?;
    let md = enhancement::maturity(terms, &covered)?;
    let mut events = Vec::new();
    match enhancement::trigger(terms, &covered, observations, md) {
        Some(tx) => {
            let exposure = enhancement::exposure(terms, &covered, observations, tx)?;
            let coverage = terms
                .coverage_of_credit_enhancement
                .map_or(Ok(RATE_ONE), rate_of)?;
            let covered_value = checked_div(checked_mul(coverage, exposure)?, RATE_ONE)?;
            let mut collateral = 0;
            for reference in terms.contract_structure.iter().flatten() {
                if reference.reference_role != Some(ContractReferenceRole::CoveringContract) {
                    continue;
                }
                let code = reference
                    .embedded_contract()
                    .and_then(|c| c.market_object_code.as_deref())
                    .ok_or("a COVI reference needs a marketObjectCode")?;
                let value = oracle::observe(observations.series_of(code), code, tx)?;
                collateral = checked_add(collateral, money_of(value)?)?;
            }
            events.push(SiblingEvent {
                event_type: EventType::Exercise,
                time: tx,
                payoff: 0,
                notional: checked_mul(sgn, covered_value)?,
                rate: 0,
                accrued: 0,
            });
            events.push(SiblingEvent {
                event_type: EventType::Settlement,
                time: settlement_time(terms, tx)?,
                payoff: checked_mul(sgn, collateral.min(covered_value))?,
                notional: 0,
                rate: 0,
                accrued: 0,
            });
        }
        None => events.push(SiblingEvent {
            event_type: EventType::Maturity,
            time: md,
            payoff: 0,
            notional: 0,
            rate: 0,
            accrued: 0,
        }),
    }
    events.retain(|event| event.time > t0);
    sort_by_sequence(&mut events);
    Ok(events)
}
