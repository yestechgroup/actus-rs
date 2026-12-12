//! Helpers shared by the composed types, which evaluate child contracts
//! of `contractStructure` through their own engines (SWAPS, SWPPV, CAPFL,
//! CEC, CEG, CDSWP, BCS, BNDCP, BNDWR, CLNTE):
//!
//! - the child registries ([`registry`] over [`FIXED_INCOME_CHILDREN`] or
//!   [`LEG_TYPES`]) and the bond types of the packages ([`BOND_TYPES`]);
//! - finding a child by reference role ([`leg`]) and reading its embedded
//!   terms ([`embedded`]), then evaluating it ([`evaluate_child`]);
//! - the swap leg orientation ([`swap_leg_role`]);
//! - the parent role sign on a child event ([`signed`]), the parent
//!   purchase and termination window ([`apply_window`], SI-030) and the cut
//!   of a bond at an exercise or credit event ([`cut_events`]).
//!
//! Spec readings (docs/spec-interpretations.md): SI-030, SI-051, SI-054,
//! SI-055.

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{
    ContractReference, ContractReferenceRole, ContractRole, ContractTerms, ContractType, EventType,
};

use crate::credit_enhancement::{projected_accrued, settlement_date, terminal_state};
use crate::daycount::normalize_timestamp;
use crate::engine::EngineRegistry;
use crate::event::ContractEvent;
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::state::{ContractState, ContractStatus};
use crate::EngineError;

/// The schedule-driven children of SWAPS, SWPPV, CAPFL and the credit
/// enhancements (their testbeds use PAM, LAM and ANN children).
pub(crate) const FIXED_INCOME_CHILDREN: [ContractType; 5] = [
    ContractType::Pam,
    ContractType::Lam,
    ContractType::Nam,
    ContractType::Ann,
    ContractType::Clm,
];

/// The leg types of BCS, BNDCP and BNDWR: every non-composed engine.
pub(crate) const LEG_TYPES: [ContractType; 17] = [
    ContractType::Pam,
    ContractType::Pbn,
    ContractType::Anx,
    ContractType::Nax,
    ContractType::Lam,
    ContractType::Lax,
    ContractType::Nam,
    ContractType::Ann,
    ContractType::Clm,
    ContractType::Ump,
    ContractType::Csh,
    ContractType::Stk,
    ContractType::Com,
    ContractType::Fxout,
    ContractType::Swppv,
    ContractType::Optns,
    ContractType::Futur,
];

/// The registry a composed type evaluates its children with: the engines of
/// `types` only, so an unsupported child is reported as such.
pub(crate) fn registry(types: &[ContractType]) -> EngineRegistry {
    EngineRegistry::restricted_to(types)
}

/// The `contractStructure` of a composed contract.
pub(crate) fn structure(terms: &ContractTerms) -> Result<&[ContractReference], EngineError> {
    terms
        .contract_structure
        .as_deref()
        .ok_or(EngineError::MissingAttribute("contractStructure"))
}

/// The child with reference role `role`, else the entry at `fallback`
/// (array order: the official fixtures carry both the roles and the
/// canonical order).
pub(crate) fn leg(
    structure: &[ContractReference],
    role: ContractReferenceRole,
    fallback: usize,
) -> Option<&ContractReference> {
    structure
        .iter()
        .find(|r| r.reference_role == Some(role))
        .or_else(|| structure.get(fallback))
}

/// The embedded contract of a child reference; `what` names the child in
/// the error ("{what} reference without an embedded contract object").
pub(crate) fn embedded<'a>(
    reference: &'a ContractReference,
    what: &str,
) -> Result<&'a ContractTerms, EngineError> {
    reference.embedded_contract().ok_or_else(|| {
        EngineError::InvalidTransition(format!(
            "{what} reference without an embedded contract object"
        ))
    })
}

/// Evaluates a child through `types`' engines, under `role` when given (the
/// swap legs take their orientation from the parent, techspec Example 14),
/// else under its own role. The child observes the parent's risk factors.
pub(crate) fn evaluate_child(
    child: &ContractTerms,
    role: Option<ContractRole>,
    types: &[ContractType],
    risk: &dyn RiskFactorProvider,
) -> Result<Vec<ContractEvent>, EngineError> {
    match role {
        Some(role) => {
            let mut child = child.clone();
            child.contract_role = Some(role);
            registry(types).evaluate(&child, risk)
        }
        None => registry(types).evaluate(child, risk),
    }
}

/// The swap leg role for the parent role sign: `+1` evaluates the first leg
/// as `RPA` and the second as `RPL`, `-1` flips the assignment.
pub(crate) fn swap_leg_role(parent_sign: Decimal, first: bool) -> ContractRole {
    if parent_sign.is_sign_positive() == first {
        ContractRole::Rpa
    } else {
        ContractRole::Rpl
    }
}

/// The `XD` and `STD` that end a bond at `at` (a BNDCP exercise, a CLNTE
/// credit event). `XD` pays nothing and carries the bond state with the
/// interest accrued from the bond's last event to `at`; `STD`, after the
/// parent's `settlementPeriod`, pays `sgn x redemption(Nt, Ipac)` and
/// terminates. `bond_events` are the bond's events up to `at`.
pub(crate) fn cut_events(
    at: NaiveDateTime,
    sign: Decimal,
    terms: &ContractTerms,
    bond_terms: &ContractTerms,
    bond_events: &[ContractEvent],
    redemption: impl Fn(Decimal, Decimal) -> Result<Decimal, EngineError>,
) -> Result<[ContractEvent; 2], EngineError> {
    let before = bond_events
        .last()
        .map(|event| event.state.clone())
        .unwrap_or_else(|| ContractState::initial(bond_terms));
    let accrued = projected_accrued(&before, at, bond_terms)?;
    let paid = redemption(before.notional_principal, accrued)?;
    let std = settlement_date(terms, at)?;
    let currency = terms.currency.clone().or(bond_terms.currency.clone());
    Ok([
        ContractEvent {
            delivery: None,
            event_type: EventType::Exercise,
            time: at,
            payoff: Decimal::ZERO,
            currency: currency.clone(),
            state: ContractState {
                notional_principal: (ck(sign) * before.notional_principal).get()?,
                accrued_interest: (ck(sign) * accrued).get()?,
                status_date: at,
                ..before
            },
        },
        ContractEvent {
            delivery: None,
            event_type: EventType::Settlement,
            time: std,
            payoff: (ck(sign) * paid).get()?,
            currency,
            state: terminal_state(Decimal::ZERO, std, ContractStatus::Terminated),
        },
    ])
}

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
    if let Some(delivery) = event.delivery.as_mut() {
        delivery.quantity = (ck(sign) * delivery.quantity).get()?;
    }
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
            delivery: None,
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
            delivery: None,
            event_type: EventType::Termination,
            time: td,
            payoff: (ck(sign) * price).get()?,
            currency: terms.currency.clone(),
            state: terminal_state(Decimal::ZERO, td, ContractStatus::Terminated),
        });
    }
    Ok(())
}
