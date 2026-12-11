//! COM oracle (techspec section "COM: Commodity", with the SI-007
//! readings).
//!
//! The techspec COM schedule, states and functions are "Same as STK" for
//! `PRD` and `TD` and carry no dividend schedule, so COM is the STK
//! position stream of [`super::stk`] without dividends:
//!
//! - `PRD` pays `-R x QT x PPRD` and `TD` pays `R x QT x PTD`, `QT`
//!   defaulting to 1 (SI-007: com03 multiplies, `QT = 3`, `PRD = -2100`).
//! - Every event reports zero states (`Prf` and `Sd` only).
//! - Nothing at or before `t0` is reported; an open holding has no
//!   terminal event.
//! - Dividend attributes on COM terms are ignored: the COM schedule has no
//!   `DV`.
//!
//! Not covered, as for STK: `initialExchangeDate`, a termination price
//! observed from `marketObjectCode`, and the `marketValueObserved`
//! fallback for a missing `priceAtTerminationDate` (engine extensions
//! beyond `POF_TD`).

use actus_model::{ContractTerms, ContractType};

use super::{stk, Observations, SiblingEvent};

/// Evaluates a COM contract.
///
/// # Errors
/// When the terms are not COM, carry an attribute outside the oracle scope,
/// or lack a price the scheduled events need.
pub fn evaluate(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    if terms.contract_type != ContractType::Com {
        return Err(format!("COM oracle given {}", terms.contract_type));
    }
    stk::position(terms, observations, false)
}
