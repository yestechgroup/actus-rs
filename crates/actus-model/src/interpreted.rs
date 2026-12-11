//! Applicability tables the engines read, for every contract type.
//!
//! The dictionary v1.4 applicability matrix has no column for `BNDCP`
//! (bond with a call or put option), `CDSWP` (Credit Default Swap) and
//! `MAR` (Margining): their generated tables
//! ([`crate::applicability::tables`]) are empty, so no attribute would be
//! applicable. The engines implement a preview reading of these types
//! (docs/spec-interpretations.md SI-031, SI-032 and SI-051), and this
//! module supplies the attributes those readings consume (SI-033). Every
//! other type returns its generated dictionary table unchanged.
//!
//! Use [`tables`] wherever terms are validated against what an engine
//! evaluates (the WASM validator, the Explorer forms); use the generated
//! [`crate::applicability::tables`] where the dictionary itself is shown.

use crate::generated::applicability::{self, Applicability};
use crate::generated::contract_type::ContractType;

/// `BNDCP` (preview reading, SI-051): the attributes the engine requires.
pub const BNDCP_REQUIRED: &[&str] = &[
    "contractID",
    "contractRole",
    "contractStructure",
    "contractType",
    "optionExerciseType",
    "optionStrike1",
    "optionType",
    "statusDate",
];

/// `BNDCP` (preview reading, SI-051): the base-required attributes.
pub const BNDCP_BASE_REQUIRED: &[&str] = &[
    "contractRole",
    "contractStructure",
    "optionExerciseType",
    "optionStrike1",
    "optionType",
    "statusDate",
];

/// `BNDCP` (preview reading, SI-051): the attributes the engine reads, plus
/// the administrative identifiers.
pub const BNDCP_APPLICABLE: &[&str] = &[
    "businessDayConvention",
    "calendar",
    "contractDealDate",
    "contractID",
    "contractRole",
    "contractStructure",
    "contractType",
    "counterpartyID",
    "creatorID",
    "currency",
    "endOfMonthConvention",
    "exerciseDate",
    "optionExerciseEndDate",
    "optionExerciseType",
    "optionStrike1",
    "optionType",
    "priceAtPurchaseDate",
    "priceAtTerminationDate",
    "purchaseDate",
    "settlementPeriod",
    "statusDate",
    "terminationDate",
];

/// `CDSWP` (preview reading, SI-031): the attributes the engine requires.
pub const CDSWP_REQUIRED: &[&str] = &[
    "contractID",
    "contractRole",
    "contractStructure",
    "contractType",
    "statusDate",
];

/// `CDSWP` (preview reading, SI-031): the base-required attributes.
pub const CDSWP_BASE_REQUIRED: &[&str] = &["contractRole", "contractStructure", "statusDate"];

/// `CDSWP` (preview reading, SI-031): the attributes the engine reads, plus
/// the administrative identifiers.
pub const CDSWP_APPLICABLE: &[&str] = &[
    "businessDayConvention",
    "calendar",
    "contractDealDate",
    "contractID",
    "contractRole",
    "contractStructure",
    "contractType",
    "counterpartyID",
    "coverageOfCreditEnhancement",
    "creatorID",
    "creditEventTypeCovered",
    "currency",
    "cycleAnchorDateOfFee",
    "cycleOfFee",
    "dayCountConvention",
    "endOfMonthConvention",
    "feeBasis",
    "feeRate",
    "guaranteedExposure",
    "maturityDate",
    "notionalPrincipal",
    "priceAtPurchaseDate",
    "purchaseDate",
    "settlementPeriod",
    "statusDate",
];

/// `MAR` (preview reading, SI-032): the attributes the engine requires.
pub const MAR_REQUIRED: &[&str] = &[
    "boundaryMonitoringAnchorDate",
    "boundaryMonitoringCycle",
    "contractID",
    "contractRole",
    "contractStructure",
    "contractType",
    "statusDate",
];

/// `MAR` (preview reading, SI-032): the base-required attributes.
pub const MAR_BASE_REQUIRED: &[&str] = &[
    "boundaryMonitoringAnchorDate",
    "boundaryMonitoringCycle",
    "contractRole",
    "contractStructure",
    "statusDate",
];

/// `MAR` (preview reading, SI-032): the attributes the engine reads, plus
/// the administrative identifiers.
pub const MAR_APPLICABLE: &[&str] = &[
    "boundaryMonitoringAnchorDate",
    "boundaryMonitoringCycle",
    "boundaryMonitoringEndDate",
    "boundaryValue",
    "businessDayConvention",
    "calendar",
    "contractDealDate",
    "contractID",
    "contractRole",
    "contractStructure",
    "contractType",
    "counterpartyID",
    "coverageOfCreditEnhancement",
    "creatorID",
    "currency",
    "endOfMonthConvention",
    "initialExchangeDate",
    "marketValueObserved",
    "maturityDate",
    "notionalPrincipal",
    "statusDate",
];

/// Whether the type's tables come from a preview reading rather than the
/// dictionary matrix (`BNDCP`, `CDSWP`, `MAR`).
#[must_use]
pub fn is_interpreted(t: ContractType) -> bool {
    matches!(
        t,
        ContractType::Bndcp | ContractType::Cdswp | ContractType::Mar
    )
}

/// The applicability tables of a contract type as the engines read them:
/// the preview readings for `BNDCP`, `CDSWP` and `MAR`, the dictionary
/// otherwise.
#[must_use]
pub fn tables(t: ContractType) -> Applicability {
    match t {
        ContractType::Bndcp => Applicability {
            required: BNDCP_REQUIRED,
            base_required: BNDCP_BASE_REQUIRED,
            applicable: BNDCP_APPLICABLE,
        },
        ContractType::Cdswp => Applicability {
            required: CDSWP_REQUIRED,
            base_required: CDSWP_BASE_REQUIRED,
            applicable: CDSWP_APPLICABLE,
        },
        ContractType::Mar => Applicability {
            required: MAR_REQUIRED,
            base_required: MAR_BASE_REQUIRED,
            applicable: MAR_APPLICABLE,
        },
        other => applicability::tables(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generated::attribute;

    #[test]
    fn dictionary_types_keep_their_generated_tables() {
        for t in ContractType::ALL {
            if is_interpreted(*t) {
                continue;
            }
            assert_eq!(tables(*t), applicability::tables(*t), "{t}");
        }
    }

    /// The preview tables only fill the dictionary's gaps: the generated
    /// matrices are empty, every listed attribute is a dictionary term, the
    /// lists are sorted, and every required attribute is applicable.
    #[test]
    fn preview_tables_are_consistent_dictionary_terms() {
        for t in [ContractType::Bndcp, ContractType::Cdswp, ContractType::Mar] {
            assert!(is_interpreted(t));
            assert!(applicability::tables(t).applicable.is_empty(), "{t}");
            let table = tables(t);
            for list in [table.required, table.base_required, table.applicable] {
                let mut sorted = list.to_vec();
                sorted.sort_unstable();
                assert_eq!(sorted, list, "{t}");
            }
            for id in table.applicable {
                assert!(attribute::lookup(id).is_some(), "{t}: {id}");
            }
            for id in table.required.iter().chain(table.base_required) {
                assert!(table.applicable.contains(id), "{t}: {id}");
            }
            for id in table.base_required {
                assert!(table.required.contains(id), "{t}: {id}");
            }
        }
        assert!(!is_interpreted(ContractType::Bcs));
    }

    /// The cycle anchors the techspec defaults (`IED + cycle`, CEG
    /// `PRD + FECL`; SI-037) are never required where they default.
    #[test]
    fn defaulted_cycle_anchors_are_not_required() {
        let fixed_income = [
            "cycleAnchorDateOfInterestPayment",
            "cycleAnchorDateOfPrincipalRedemption",
            "cycleAnchorDateOfRateReset",
            "cycleAnchorDateOfScalingIndex",
            "cycleAnchorDateOfInterestCalculationBase",
            "cycleAnchorDateOfFee",
        ];
        let cases: [(ContractType, &[&str]); 10] = [
            (ContractType::Pam, &fixed_income),
            (ContractType::Lam, &fixed_income),
            (ContractType::Nam, &fixed_income),
            (ContractType::Ann, &fixed_income),
            (ContractType::Lax, &fixed_income),
            (ContractType::Clm, &fixed_income),
            (ContractType::Ump, &fixed_income),
            (ContractType::Swppv, &fixed_income),
            (ContractType::Ceg, &["cycleAnchorDateOfFee"]),
            (ContractType::Cdswp, &["cycleAnchorDateOfFee"]),
        ];
        for (t, anchors) in cases {
            let table = tables(t);
            for anchor in anchors {
                assert!(
                    !table.required.contains(anchor) && !table.base_required.contains(anchor),
                    "{t}: {anchor}"
                );
            }
        }
    }
}
