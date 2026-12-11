//! CSH oracle (techspec section "CSH: Cash").
//!
//! - State at `t0`: `Nt = R(CNTRL) x NT` (CSH states table); a cash
//!   position carries no rate and no accrual, reported as zero.
//! - Schedule: only the analysis dates `AD` ("Same as PAM": custom input
//!   times), which are the observed `AD` events. Repeated observations of
//!   one time are one analysis date; observations of other event types do
//!   not belong to the CSH schedule.
//! - `AD`: payoff zero (`POF_AD_PAM`), `Sd = t`; the notional is unchanged.
//! - Status date filter (SI-040): an analysis date before `t0` is not
//!   reported (techspec section "t0-Time": nothing is derived for times
//!   before `t0`); one at `t0` is, as the loan family reports a replayed
//!   `AD` at its status date (SI-012).

use actus_model::{ContractTerms, ContractType, EventType};

use super::{normalized, role_sign, status_date, Observations, SiblingEvent};
use crate::oracle::{checked_mul, money_of};

/// Evaluates a CSH contract.
///
/// # Errors
/// When the terms are not CSH or lack `notionalPrincipal` or `statusDate`.
pub fn evaluate(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    if terms.contract_type != ContractType::Csh {
        return Err(format!("CSH oracle given {}", terms.contract_type));
    }
    let t0 = status_date(terms)?;
    let notional = terms
        .notional_principal
        .ok_or("notionalPrincipal required")?;
    let nt = checked_mul(role_sign(terms.contract_role), money_of(notional)?)?;
    let mut times: Vec<_> = observations
        .events
        .iter()
        .filter(|event| event.event_type == EventType::Monitoring)
        .map(|event| normalized(event.time))
        .filter(|time| *time >= t0)
        .collect();
    times.sort();
    times.dedup();
    Ok(times
        .into_iter()
        .map(|time| SiblingEvent {
            event_type: EventType::Monitoring,
            time,
            payoff: 0,
            notional: nt,
            rate: 0,
            accrued: 0,
        })
        .collect())
}
