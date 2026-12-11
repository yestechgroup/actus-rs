//! CAPFL oracle (techspec sections "Child Contract Observer" and "CAPFL:
//! Cap-Floor", with the SI-009 and SI-011 readings).
//!
//! - The underlying is the `contractStructure` reference with role `UDL`,
//!   an embedded PAM, LAM, NAM or ANN contract evaluated by the
//!   independent fixed-income oracle ([`crate::oracle::evaluate`]) under
//!   the role `RPA`, as the CAPFL schedule row states, twice: once with
//!   `RRLC` and `RRLF` undefined, and once with them set to the CAPFL
//!   terms' `lifeCap` and `lifeFloor` (SI-011). A strike the CAPFL terms
//!   leave unset is undefined in the capped run too (SI-045); at least one
//!   must be set.
//! - Every pair of congruent `IP` events (same time, the `k`-th `IP` of
//!   that time in each run) becomes one `IP` paying `R x |x - y|`.
//! - Only these `IP` events are reported, each with zero states (SI-009:
//!   the CAPFL schedule has no `MD`); the underlying's other events pay
//!   nothing of the cap or floor.
//! - The underlying is evaluated from its own status date, which the
//!   corpus keeps equal to the CAPFL `t0`.
//!
//! Not covered: the CAPFL `PRD`/`TD` rows (the engine emits neither), and
//! the engine's embedded PAM-like underlying built from the CAPFL terms
//! when no `contractStructure` is given.

use actus_model::{ContractReferenceRole, ContractRole, ContractTerms, ContractType, EventType};

use super::{role_sign, Observations, SiblingEvent};
use crate::oracle::{self, checked_mul, checked_sub, OracleEvent, OracleInputs};

/// Evaluates a CAPFL contract.
///
/// # Errors
/// When the terms are not CAPFL, carry no strike, or the underlying is
/// missing or outside the fixed-income oracle's scope.
pub fn evaluate(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    if terms.contract_type != ContractType::Capfl {
        return Err(format!("CAPFL oracle given {}", terms.contract_type));
    }
    if terms.purchase_date.is_some() || terms.termination_date.is_some() {
        return Err("CAPFL oracle scope excludes PRD and TD".into());
    }
    if terms.life_cap.is_none() && terms.life_floor.is_none() {
        return Err("CAPFL needs lifeCap or lifeFloor".into());
    }
    let sgn = role_sign(terms.contract_role);
    let underlying = terms
        .contract_structure
        .iter()
        .flatten()
        .find(|reference| reference.reference_role == Some(ContractReferenceRole::Underlying))
        .and_then(|reference| reference.embedded_contract())
        .ok_or("contractStructure lacks an embedded UDL contract")?;
    let mut uncapped = underlying.clone();
    uncapped.contract_role = Some(ContractRole::Rpa);
    uncapped.life_cap = None;
    uncapped.life_floor = None;
    let mut capped = uncapped.clone();
    capped.life_cap = terms.life_cap;
    capped.life_floor = terms.life_floor;
    let rates = underlying
        .market_object_code_of_rate_reset
        .as_deref()
        .map_or(&[][..], |code| observations.series_of(code));
    let inputs = OracleInputs {
        rates,
        ..OracleInputs::default()
    };
    let interest = |terms: &ContractTerms| -> Result<Vec<OracleEvent>, String> {
        Ok(oracle::evaluate(terms, &inputs)?
            .into_iter()
            .filter(|event| event.event_type == EventType::InterestPayment)
            .collect())
    };
    let x = interest(&uncapped)?;
    let y = interest(&capped)?;
    if x.len() != y.len() || x.iter().zip(&y).any(|(a, b)| a.time != b.time) {
        return Err("the capped and uncapped IP schedules differ".into());
    }
    x.iter()
        .zip(&y)
        .map(|(a, b)| {
            Ok(SiblingEvent {
                event_type: EventType::InterestPayment,
                time: a.time,
                payoff: checked_mul(sgn, checked_sub(a.payoff, b.payoff)?.abs())?,
                notional: 0,
                rate: 0,
                accrued: 0,
            })
        })
        .collect()
}
