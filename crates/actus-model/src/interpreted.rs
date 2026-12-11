//! Applicability tables the engines read, for every contract type.
//!
//! The dictionary v1.4 applicability matrix has no column for `CDSWP`
//! (Credit Default Swap), `MAR` (Margining) and the unreleased taxonomy
//! types `BNDCP`, `PBN`, `ANX`, `NAX` and `BNDWR`: their generated tables
//! ([`crate::applicability::tables`]) are empty, so no attribute would be
//! applicable. The engines implement a preview reading of these types
//! (docs/spec-interpretations.md SI-031, SI-032, SI-051 to SI-054), and
//! this module supplies the attributes those readings consume (SI-033).
//! Every other type returns its generated dictionary table unchanged.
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

/// `CLNTE` (preview reading, SI-055): the attributes the engine requires.
pub const CLNTE_REQUIRED: &[&str] = &[
    "contractID",
    "contractRole",
    "contractStructure",
    "contractType",
    "statusDate",
];

/// `CLNTE` (preview reading, SI-055): the base-required attributes.
pub const CLNTE_BASE_REQUIRED: &[&str] = &["contractRole", "contractStructure", "statusDate"];

/// `CLNTE` (preview reading, SI-055): the attributes the engine reads, plus
/// the administrative identifiers.
pub const CLNTE_APPLICABLE: &[&str] = &[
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
    "endOfMonthConvention",
    "priceAtPurchaseDate",
    "priceAtTerminationDate",
    "purchaseDate",
    "settlementPeriod",
    "statusDate",
    "terminationDate",
];

/// `REP` (preview reading, SI-056): the attributes the engine requires.
pub const REP_REQUIRED: &[&str] = &[
    "contractID",
    "contractRole",
    "contractStructure",
    "contractType",
    "initialExchangeDate",
    "maturityDate",
    "nominalInterestRate",
    "notionalPrincipal",
    "statusDate",
];

/// `REP` (preview reading, SI-056): the base-required attributes.
pub const REP_BASE_REQUIRED: &[&str] = &[
    "contractRole",
    "contractStructure",
    "initialExchangeDate",
    "maturityDate",
    "nominalInterestRate",
    "notionalPrincipal",
    "statusDate",
];

/// `REP` (preview reading, SI-056): the attributes the engine reads, plus
/// the administrative identifiers.
pub const REP_APPLICABLE: &[&str] = &[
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
    "dayCountConvention",
    "endOfMonthConvention",
    "initialExchangeDate",
    "maturityDate",
    "nominalInterestRate",
    "notionalPrincipal",
    "statusDate",
];

/// `TRSWP` (preview reading, SI-057): the attributes the engine requires.
pub const TRSWP_REQUIRED: &[&str] = &[
    "contractID",
    "contractRole",
    "contractStructure",
    "contractType",
    "notionalPrincipal",
    "statusDate",
];

/// `TRSWP` (preview reading, SI-057): the base-required attributes.
pub const TRSWP_BASE_REQUIRED: &[&str] = &[
    "contractRole",
    "contractStructure",
    "notionalPrincipal",
    "statusDate",
];

/// `TRSWP` (preview reading, SI-057): the attributes the engine reads, plus
/// the administrative identifiers.
pub const TRSWP_APPLICABLE: &[&str] = &[
    "contractDealDate",
    "contractID",
    "contractRole",
    "contractStructure",
    "contractType",
    "counterpartyID",
    "creatorID",
    "currency",
    "deliverySettlement",
    "notionalPrincipal",
    "statusDate",
];

/// `PBN` (preview reading, SI-052): the attributes the engine requires: PAM's, without `maturityDate`.
pub const PBN_REQUIRED: &[&str] = &[
    "contractDealDate",
    "contractID",
    "contractRole",
    "contractType",
    "counterpartyID",
    "creatorID",
    "currency",
    "dayCountConvention",
    "feeBasis",
    "initialExchangeDate",
    "interestScalingMultiplier",
    "marketObjectCodeOfRateReset",
    "marketObjectCodeOfScalingIndex",
    "nominalInterestRate",
    "notionalPrincipal",
    "notionalScalingMultiplier",
    "priceAtPurchaseDate",
    "priceAtTerminationDate",
    "rateSpread",
    "scalingIndexAtContractDealDate",
    "statusDate",
];

/// `PBN` (preview reading, SI-052): the base-required attributes: PAM's, without `maturityDate`.
pub const PBN_BASE_REQUIRED: &[&str] = &[
    "contractDealDate",
    "contractRole",
    "currency",
    "initialExchangeDate",
    "nominalInterestRate",
    "notionalPrincipal",
    "statusDate",
];

/// `PBN` (preview reading, SI-052): the attributes the engine reads, plus the administrative identifiers: PAM's, without `maturityDate`.
pub const PBN_APPLICABLE: &[&str] = &[
    "accruedInterest",
    "businessDayConvention",
    "calendar",
    "capitalizationEndDate",
    "contractDealDate",
    "contractID",
    "contractPerformance",
    "contractRole",
    "contractType",
    "counterpartyID",
    "creatorID",
    "creditLineAmount",
    "currency",
    "cycleAnchorDateOfFee",
    "cycleAnchorDateOfInterestPayment",
    "cycleAnchorDateOfOptionality",
    "cycleAnchorDateOfRateReset",
    "cycleAnchorDateOfScalingIndex",
    "cycleOfFee",
    "cycleOfInterestPayment",
    "cycleOfOptionality",
    "cycleOfRateReset",
    "cycleOfScalingIndex",
    "cyclePointOfInterestPayment",
    "cyclePointOfRateReset",
    "dayCountConvention",
    "delinquencyPeriod",
    "delinquencyRate",
    "endOfMonthConvention",
    "feeAccrued",
    "feeBasis",
    "feeRate",
    "fixingPeriod",
    "gracePeriod",
    "initialExchangeDate",
    "interestScalingMultiplier",
    "lifeCap",
    "lifeFloor",
    "marketObjectCode",
    "marketObjectCodeOfRateReset",
    "marketObjectCodeOfScalingIndex",
    "marketValueObserved",
    "nextResetRate",
    "nominalInterestRate",
    "nonPerformingDate",
    "notionalPrincipal",
    "notionalScalingMultiplier",
    "optionExerciseEndDate",
    "penaltyRate",
    "penaltyType",
    "periodCap",
    "periodFloor",
    "premiumDiscountAtIED",
    "prepaymentEffect",
    "prepaymentPeriod",
    "priceAtPurchaseDate",
    "priceAtTerminationDate",
    "purchaseDate",
    "rateMultiplier",
    "rateSpread",
    "scalingEffect",
    "scalingIndexAtContractDealDate",
    "seniority",
    "settlementCurrency",
    "statusDate",
    "terminationDate",
];

/// `ANX` (preview reading, SI-053): the attributes the engine requires: LAX's, with `maturityDate` required.
pub const ANX_REQUIRED: &[&str] = &[
    "arrayCycleAnchorDateOfPrincipalRedemption",
    "arrayFixedVariable",
    "arrayRate",
    "contractDealDate",
    "contractID",
    "contractRole",
    "contractType",
    "counterpartyID",
    "creatorID",
    "currency",
    "dayCountConvention",
    "feeBasis",
    "initialExchangeDate",
    "interestCalculationBaseAmount",
    "interestScalingMultiplier",
    "marketObjectCodeOfRateReset",
    "marketObjectCodeOfScalingIndex",
    "maturityDate",
    "nominalInterestRate",
    "notionalPrincipal",
    "notionalScalingMultiplier",
    "priceAtPurchaseDate",
    "priceAtTerminationDate",
    "scalingIndexAtContractDealDate",
    "statusDate",
];

/// `ANX` (preview reading, SI-053): the base-required attributes: LAX's, with `maturityDate` required.
pub const ANX_BASE_REQUIRED: &[&str] = &[
    "contractDealDate",
    "contractRole",
    "currency",
    "initialExchangeDate",
    "maturityDate",
    "nominalInterestRate",
    "notionalPrincipal",
    "statusDate",
];

/// `ANX` (preview reading, SI-053): the attributes the engine reads, plus the administrative identifiers: LAX's, with `maturityDate` required.
pub const ANX_APPLICABLE: &[&str] = &[
    "accruedInterest",
    "arrayCycleAnchorDateOfInterestPayment",
    "arrayCycleAnchorDateOfPrincipalRedemption",
    "arrayCycleAnchorDateOfRateReset",
    "arrayCycleOfInterestPayment",
    "arrayCycleOfPrincipalRedemption",
    "arrayCycleOfRateReset",
    "arrayFixedVariable",
    "arrayIncreaseDecrease",
    "arrayNextPrincipalRedemptionPayment",
    "arrayRate",
    "businessDayConvention",
    "calendar",
    "capitalizationEndDate",
    "contractDealDate",
    "contractID",
    "contractPerformance",
    "contractRole",
    "contractType",
    "counterpartyID",
    "creatorID",
    "currency",
    "cycleAnchorDateOfFee",
    "cycleAnchorDateOfInterestCalculationBase",
    "cycleAnchorDateOfOptionality",
    "cycleAnchorDateOfScalingIndex",
    "cycleOfFee",
    "cycleOfInterestCalculationBase",
    "cycleOfOptionality",
    "cycleOfScalingIndex",
    "cyclePointOfInterestPayment",
    "cyclePointOfRateReset",
    "dayCountConvention",
    "delinquencyPeriod",
    "delinquencyRate",
    "endOfMonthConvention",
    "feeAccrued",
    "feeBasis",
    "feeRate",
    "fixingPeriod",
    "gracePeriod",
    "initialExchangeDate",
    "interestCalculationBase",
    "interestCalculationBaseAmount",
    "interestScalingMultiplier",
    "lifeCap",
    "lifeFloor",
    "marketObjectCode",
    "marketObjectCodeOfRateReset",
    "marketObjectCodeOfScalingIndex",
    "marketValueObserved",
    "maturityDate",
    "nextResetRate",
    "nominalInterestRate",
    "nonPerformingDate",
    "notionalPrincipal",
    "notionalScalingMultiplier",
    "optionExerciseEndDate",
    "penaltyRate",
    "penaltyType",
    "periodCap",
    "periodFloor",
    "premiumDiscountAtIED",
    "prepaymentEffect",
    "prepaymentPeriod",
    "priceAtPurchaseDate",
    "priceAtTerminationDate",
    "purchaseDate",
    "rateMultiplier",
    "scalingEffect",
    "scalingIndexAtContractDealDate",
    "seniority",
    "settlementCurrency",
    "statusDate",
    "terminationDate",
];

/// `NAX` (preview reading, SI-053): the attributes the engine requires: LAX's, with `maturityDate` required.
pub const NAX_REQUIRED: &[&str] = &[
    "arrayCycleAnchorDateOfPrincipalRedemption",
    "arrayFixedVariable",
    "arrayRate",
    "contractDealDate",
    "contractID",
    "contractRole",
    "contractType",
    "counterpartyID",
    "creatorID",
    "currency",
    "dayCountConvention",
    "feeBasis",
    "initialExchangeDate",
    "interestCalculationBaseAmount",
    "interestScalingMultiplier",
    "marketObjectCodeOfRateReset",
    "marketObjectCodeOfScalingIndex",
    "maturityDate",
    "nominalInterestRate",
    "notionalPrincipal",
    "notionalScalingMultiplier",
    "priceAtPurchaseDate",
    "priceAtTerminationDate",
    "scalingIndexAtContractDealDate",
    "statusDate",
];

/// `NAX` (preview reading, SI-053): the base-required attributes: LAX's, with `maturityDate` required.
pub const NAX_BASE_REQUIRED: &[&str] = &[
    "contractDealDate",
    "contractRole",
    "currency",
    "initialExchangeDate",
    "maturityDate",
    "nominalInterestRate",
    "notionalPrincipal",
    "statusDate",
];

/// `NAX` (preview reading, SI-053): the attributes the engine reads, plus the administrative identifiers: LAX's, with `maturityDate` required.
pub const NAX_APPLICABLE: &[&str] = &[
    "accruedInterest",
    "arrayCycleAnchorDateOfInterestPayment",
    "arrayCycleAnchorDateOfPrincipalRedemption",
    "arrayCycleAnchorDateOfRateReset",
    "arrayCycleOfInterestPayment",
    "arrayCycleOfPrincipalRedemption",
    "arrayCycleOfRateReset",
    "arrayFixedVariable",
    "arrayIncreaseDecrease",
    "arrayNextPrincipalRedemptionPayment",
    "arrayRate",
    "businessDayConvention",
    "calendar",
    "capitalizationEndDate",
    "contractDealDate",
    "contractID",
    "contractPerformance",
    "contractRole",
    "contractType",
    "counterpartyID",
    "creatorID",
    "currency",
    "cycleAnchorDateOfFee",
    "cycleAnchorDateOfInterestCalculationBase",
    "cycleAnchorDateOfOptionality",
    "cycleAnchorDateOfScalingIndex",
    "cycleOfFee",
    "cycleOfInterestCalculationBase",
    "cycleOfOptionality",
    "cycleOfScalingIndex",
    "cyclePointOfInterestPayment",
    "cyclePointOfRateReset",
    "dayCountConvention",
    "delinquencyPeriod",
    "delinquencyRate",
    "endOfMonthConvention",
    "feeAccrued",
    "feeBasis",
    "feeRate",
    "fixingPeriod",
    "gracePeriod",
    "initialExchangeDate",
    "interestCalculationBase",
    "interestCalculationBaseAmount",
    "interestScalingMultiplier",
    "lifeCap",
    "lifeFloor",
    "marketObjectCode",
    "marketObjectCodeOfRateReset",
    "marketObjectCodeOfScalingIndex",
    "marketValueObserved",
    "maturityDate",
    "nextResetRate",
    "nominalInterestRate",
    "nonPerformingDate",
    "notionalPrincipal",
    "notionalScalingMultiplier",
    "optionExerciseEndDate",
    "penaltyRate",
    "penaltyType",
    "periodCap",
    "periodFloor",
    "premiumDiscountAtIED",
    "prepaymentEffect",
    "prepaymentPeriod",
    "priceAtPurchaseDate",
    "priceAtTerminationDate",
    "purchaseDate",
    "rateMultiplier",
    "scalingEffect",
    "scalingIndexAtContractDealDate",
    "seniority",
    "settlementCurrency",
    "statusDate",
    "terminationDate",
];

/// `BNDWR` (preview reading, SI-054): the attributes the engine requires.
pub const BNDWR_REQUIRED: &[&str] = &[
    "contractID",
    "contractRole",
    "contractStructure",
    "contractType",
    "statusDate",
];

/// `BNDWR` (preview reading, SI-054): the base-required attributes.
pub const BNDWR_BASE_REQUIRED: &[&str] = &["contractRole", "contractStructure", "statusDate"];

/// `BNDWR` (preview reading, SI-054): the attributes the engine reads, plus
/// the administrative identifiers.
pub const BNDWR_APPLICABLE: &[&str] = &[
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
    "priceAtPurchaseDate",
    "priceAtTerminationDate",
    "purchaseDate",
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
/// dictionary matrix.
#[must_use]
pub fn is_interpreted(t: ContractType) -> bool {
    PREVIEW_TYPES.contains(&t)
}

/// The types whose tables are preview readings rather than dictionary
/// matrices.
pub const PREVIEW_TYPES: [ContractType; 10] = [
    ContractType::Bndcp,
    ContractType::Clnte,
    ContractType::Rep,
    ContractType::Trswp,
    ContractType::Pbn,
    ContractType::Anx,
    ContractType::Nax,
    ContractType::Bndwr,
    ContractType::Cdswp,
    ContractType::Mar,
];

/// The applicability tables of a contract type as the engines read them:
/// the preview readings of [`PREVIEW_TYPES`], the dictionary otherwise.
#[must_use]
pub fn tables(t: ContractType) -> Applicability {
    match t {
        ContractType::Bndcp => Applicability {
            required: BNDCP_REQUIRED,
            base_required: BNDCP_BASE_REQUIRED,
            applicable: BNDCP_APPLICABLE,
        },
        ContractType::Clnte => Applicability {
            required: CLNTE_REQUIRED,
            base_required: CLNTE_BASE_REQUIRED,
            applicable: CLNTE_APPLICABLE,
        },
        ContractType::Rep => Applicability {
            required: REP_REQUIRED,
            base_required: REP_BASE_REQUIRED,
            applicable: REP_APPLICABLE,
        },
        ContractType::Trswp => Applicability {
            required: TRSWP_REQUIRED,
            base_required: TRSWP_BASE_REQUIRED,
            applicable: TRSWP_APPLICABLE,
        },
        ContractType::Pbn => Applicability {
            required: PBN_REQUIRED,
            base_required: PBN_BASE_REQUIRED,
            applicable: PBN_APPLICABLE,
        },
        ContractType::Anx => Applicability {
            required: ANX_REQUIRED,
            base_required: ANX_BASE_REQUIRED,
            applicable: ANX_APPLICABLE,
        },
        ContractType::Nax => Applicability {
            required: NAX_REQUIRED,
            base_required: NAX_BASE_REQUIRED,
            applicable: NAX_APPLICABLE,
        },
        ContractType::Bndwr => Applicability {
            required: BNDWR_REQUIRED,
            base_required: BNDWR_BASE_REQUIRED,
            applicable: BNDWR_APPLICABLE,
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
        for t in PREVIEW_TYPES {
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
