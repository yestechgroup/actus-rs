//! The covered contracts of the credit enhancements CEG and CEC (techspec
//! sections "Child Contract Observer", "CEG" and "CEC" states, with the
//! SI-010 and SI-035 readings): the covered references, their streams, the
//! maturity, the trigger and the exposure `sum(n_i)`.
//!
//! - Covered references are the `COVE` entries, else every embedded `CNT`
//!   one; an embedded contract is evaluated by the fixed-income oracle
//!   ([`crate::oracle::evaluate`]) under its own role, an identifier
//!   reference carries no stream.
//! - A covered contract reacts to its own credit events (SI-015): from an
//!   observed `DF` after its status date and within its life its stream
//!   stops, so its last state is the exposure at default.
//! - `Md` is `MD`, else the latest covered event time without defaults
//!   (cec collateral07: a covered default the CEC does not cover leaves
//!   `MD` at the covered maturity).
//! - The trigger is the earliest observed `CE` naming a covered contract
//!   with the performance `CET` (default `DF`), at or before `Md`.
//! - `n_i` reads the covered contract's last event at or before `t`: `NO`
//!   its notional, `NI` the notional plus `IPAC` plus the accrual
//!   `Y(t_e, t) x IPNR x IPCB` projected under its day count, `MV` the
//!   observation of its `marketObjectCode`.

use chrono::NaiveDateTime;

use actus_model::{
    ContractPerformance, ContractReferenceRole, ContractReferenceType, ContractTerms,
    CreditEventType, DayCountConvention, GuaranteedExposure,
};

use super::{normalized, Observations};
use crate::oracle::{
    self, checked_add, interest, money_of, year_fraction, OracleEvent, OracleInputs,
};

/// One covered contract: its identifier and, when embedded, its terms and
/// oracle stream.
pub(crate) struct Covered {
    id: Option<String>,
    terms: Option<ContractTerms>,
    events: Vec<OracleEvent>,
    /// The last event time of the stream without defaults.
    end: Option<NaiveDateTime>,
}

/// The covered contracts of `terms` with their oracle streams.
pub(crate) fn covered(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<Covered>, String> {
    let structure = terms.contract_structure.as_deref().unwrap_or(&[]);
    let tagged: Vec<_> = structure
        .iter()
        .filter(|r| r.reference_role == Some(ContractReferenceRole::CoveredContract))
        .collect();
    let references = if tagged.is_empty() {
        structure
            .iter()
            .filter(|r| r.reference_type == Some(ContractReferenceType::Contract))
            .collect()
    } else {
        tagged
    };
    references
        .into_iter()
        .map(|reference| {
            let id = reference.contract_identifier().map(str::to_string);
            let Some(child) = reference.embedded_contract() else {
                return Ok(Covered {
                    id,
                    terms: None,
                    events: Vec::new(),
                    end: None,
                });
            };
            let rates = child
                .market_object_code_of_rate_reset
                .as_deref()
                .map_or(&[][..], |code| observations.series_of(code));
            let inputs = OracleInputs {
                rates,
                ..OracleInputs::default()
            };
            let mut events = oracle::evaluate(child, &inputs)?;
            let start = child.status_date.map(normalized);
            let end = events.iter().map(|e| e.time).max();
            let default = observations
                .credit_events
                .iter()
                .filter(|ce| Some(&ce.contract_id) == id.as_ref())
                .filter(|ce| ce.performance == ContractPerformance::Default)
                .map(|ce| normalized(ce.time))
                .filter(|t| start.is_none_or(|s| *t > s) && end.is_some_and(|e| *t <= e))
                .min();
            if let Some(t) = default {
                events.retain(|e| e.time <= t);
            }
            Ok(Covered {
                id,
                terms: Some(child.clone()),
                events,
                end,
            })
        })
        .collect()
}

/// `Md`: `MD`, else the latest covered event time.
pub(crate) fn maturity(
    terms: &ContractTerms,
    covered: &[Covered],
) -> Result<NaiveDateTime, String> {
    if let Some(md) = terms.maturity_date {
        return Ok(normalized(md));
    }
    covered
        .iter()
        .filter_map(|c| c.end)
        .max()
        .ok_or_else(|| "no maturity and no covered events".to_string())
}

/// The earliest qualifying credit event time, if any.
pub(crate) fn trigger(
    terms: &ContractTerms,
    covered: &[Covered],
    observations: &Observations,
    md: NaiveDateTime,
) -> Option<NaiveDateTime> {
    let wanted = terms
        .credit_event_type_covered
        .unwrap_or(CreditEventType::Default)
        .as_token();
    observations
        .credit_events
        .iter()
        .filter(|ce| ce.performance.as_token() == wanted)
        .filter(|ce| {
            covered
                .iter()
                .any(|c| c.id.as_deref() == Some(&ce.contract_id))
        })
        .map(|ce| normalized(ce.time))
        .filter(|t| *t <= md)
        .min()
}

/// The exposure `sum(n_i)` at `t` before coverage and the parent sign.
pub(crate) fn exposure(
    terms: &ContractTerms,
    covered: &[Covered],
    observations: &Observations,
    t: NaiveDateTime,
) -> Result<i128, String> {
    let basis = terms
        .guaranteed_exposure
        .unwrap_or(GuaranteedExposure::NominalValue);
    let mut total = 0;
    for c in covered {
        let Some(child) = &c.terms else { continue };
        let n = match basis {
            GuaranteedExposure::MarketValue => {
                let code = child
                    .market_object_code
                    .as_deref()
                    .ok_or("an MV exposure needs the covered marketObjectCode")?;
                money_of(oracle::observe(observations.series_of(code), code, t)?)?
            }
            _ => {
                let Some(last) = c.events.iter().rfind(|e| e.time <= t) else {
                    continue;
                };
                if basis == GuaranteedExposure::NominalValue {
                    last.notional
                } else {
                    let dcc = child
                        .day_count_convention
                        .unwrap_or(DayCountConvention::A365);
                    let accrual = interest(
                        year_fraction(last.time, t, dcc)?,
                        last.rate,
                        last.calculation_base,
                    )?;
                    checked_add(checked_add(last.notional, last.accrued)?, accrual)?
                }
            }
        };
        total = checked_add(total, n)?;
    }
    Ok(total)
}
