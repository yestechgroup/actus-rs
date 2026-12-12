//! Helpers shared by the package types that wrap leg contracts in
//! `contractStructure` (BNDCP, BNDWR): which types may stand as the bond,
//! the parent role sign on a leg event, and the parent purchase (`PRD`) and
//! termination (`TD`) window (the BCS window, SI-030).
//!
//! Spec readings (docs/spec-interpretations.md): SI-030, SI-051, SI-054.

use rust_decimal::Decimal;

use actus_model::{ContractTerms, ContractType, EventType};

use crate::credit_enhancement::terminal_state;
use crate::daycount::normalize_timestamp;
use crate::event::ContractEvent;
use crate::num::ck;
use crate::state::ContractStatus;
use crate::EngineError;

/// The fixed-income types a package may hold as its bond.
pub(crate) const BOND_TYPES: [ContractType; 8] = [
    ContractType::Pam,
    ContractType::Lam,
    ContractType::Lax,
    ContractType::Nam,
    ContractType::Ann,
    ContractType::Pbn,
    ContractType::Anx,
    ContractType::Nax,
];

/// Rejects a bond leg whose type is not in [`BOND_TYPES`]; `parent` names the
/// package in the error.
pub(crate) fn check_bond(bond: &ContractTerms, parent: &str) -> Result<(), EngineError> {
    if BOND_TYPES.contains(&bond.contract_type) {
        return Ok(());
    }
    Err(EngineError::InvalidTransition(format!(
        "the {parent} bond must be a PAM, LAM, LAX, NAM, ANN, PBN, ANX or NAX contract"
    )))
}

/// A leg event seen from the parent: payoff, notional and accrued interest
/// times the parent role sign (SI-030 reading 4).
pub(crate) fn signed(
    mut event: ContractEvent,
    sign: Decimal,
) -> Result<ContractEvent, EngineError> {
    event.payoff = (ck(sign) * event.payoff).get()?;
    event.state.notional_principal = (ck(sign) * event.state.notional_principal).get()?;
    event.state.accrued_interest = (ck(sign) * event.state.accrued_interest).get()?;
    Ok(event)
}

/// The parent purchase (`PRD`) and termination (`TD`) window: `PRD` pays
/// `-sgn x PPRD` and hides earlier events, `TD` pays `sgn x PTD` and hides
/// later ones.
pub(crate) fn apply_window(
    terms: &ContractTerms,
    sign: Decimal,
    events: &mut Vec<ContractEvent>,
) -> Result<(), EngineError> {
    if let Some(prd) = terms.purchase_date.map(normalize_timestamp) {
        let price = terms
            .price_at_purchase_date
            .ok_or(EngineError::MissingAttribute("priceAtPurchaseDate"))?;
        events.retain(|event| event.time >= prd);
        events.push(ContractEvent {
            event_type: EventType::Purchase,
            time: prd,
            payoff: (-ck(sign) * price).get()?,
            currency: terms.currency.clone(),
            state: terminal_state(Decimal::ZERO, prd, ContractStatus::Active),
        });
    }
    if let Some(td) = terms.termination_date.map(normalize_timestamp) {
        let price = terms.price_at_termination_date.unwrap_or(Decimal::ZERO);
        events.retain(|event| event.time <= td);
        events.push(ContractEvent {
            event_type: EventType::Termination,
            time: td,
            payoff: (ck(sign) * price).get()?,
            currency: terms.currency.clone(),
            state: terminal_state(Decimal::ZERO, td, ContractStatus::Terminated),
        });
    }
    Ok(())
}
