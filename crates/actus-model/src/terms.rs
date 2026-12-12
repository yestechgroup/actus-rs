//! ACTUS contract terms: the attribute bag of the fixed-income family
//! (PAM/LAM/NAM/ANN testbed vocabulary).
//!
//! Every field is optional except [`ContractTerms::contract_type`]; unknown
//! wire keys are ignored, and missing/null keys deserialize to `None`. The
//! bag deserializes directly from a testbed `terms` object (camelCase keys).

use crate::cycle::Cycle;
use crate::enums::{
    ArrayFixVar, ArrayIncDec, BoundaryDirection, BoundaryEffect, BoundaryLeg,
    BusinessDayConvention, Calendar, ContractPerformance, ContractReferenceRole,
    ContractReferenceType, ContractRole, CreditEventType, CyclePoint, DayCountConvention,
    DeliverySettlement, EndOfMonthConvention, FeeBasis, GuaranteedExposure,
    InterestCalculationBase, OptionExerciseType, OptionType, PenaltyType, PrepaymentEffect,
    ScalingEffect,
};
use crate::generated::contract_type::ContractType;
use crate::serde_helpers::{decimal_option, timestamp_option};
use chrono::NaiveDateTime;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// ACTUS contract terms for the fixed-income family.
///
/// Field docs map each attribute to its dictionary acronym; `fixingDays` is
/// carried by the testbeds but missing from dictionary v1.4 (see the crate
/// documentation for the full gap list).
///
/// Terms deserialize from a testbed or wire `terms` object: camelCase keys,
/// decimals as strings or numbers, timestamps as `YYYY-MM-DDTHH:MM:SS`,
/// cycles in the ACTUS notation and enums as dictionary tokens.
///
/// ```
/// use actus_model::{ContractRole, ContractTerms, ContractType, Cycle, DayCountConvention};
/// use rust_decimal::Decimal;
///
/// let terms: ContractTerms = serde_json::from_str(r#"{
///     "contractType": "PAM", "contractID": "pam-1", "contractRole": "RPA",
///     "statusDate": "2025-12-31T00:00:00",
///     "initialExchangeDate": "2026-01-01T00:00:00",
///     "maturityDate": "2027-01-01T00:00:00",
///     "notionalPrincipal": "1000", "nominalInterestRate": 0.05,
///     "cycleAnchorDateOfInterestPayment": "2026-07-01T00:00:00",
///     "cycleOfInterestPayment": "P6ML0",
///     "dayCountConvention": "30E360", "currency": "USD"
/// }"#)?;
///
/// assert_eq!(terms.contract_type, ContractType::Pam);
/// assert_eq!(terms.contract_role, Some(ContractRole::Rpa));
/// assert_eq!(terms.notional_principal, Some(Decimal::from(1000)));
/// assert_eq!(terms.nominal_interest_rate, Some(Decimal::new(5, 2)));
/// assert_eq!(terms.cycle_of_interest_payment, Some("P6ML0".parse::<Cycle>()?));
/// assert_eq!(terms.day_count_convention, Some(DayCountConvention::ThirtyE360));
/// // Attributes the object leaves out are `None`.
/// assert_eq!(terms.purchase_date, None);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContractTerms {
    /// ACTUS attribute `CT` — Contract Type (required).
    #[serde(rename = "contractType")]
    pub contract_type: ContractType,
    /// ACTUS attribute `CID` — Contract Identifier.
    #[serde(
        rename = "contractID",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub contract_id: Option<String>,
    /// ACTUS attribute `CNTRL` — Contract Role.
    #[serde(
        rename = "contractRole",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub contract_role: Option<ContractRole>,
    /// ACTUS attribute `SD` — Status Date.
    #[serde(
        rename = "statusDate",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub status_date: Option<NaiveDateTime>,
    /// ACTUS attribute `CDD` — Contract Deal Date.
    #[serde(
        rename = "contractDealDate",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub contract_deal_date: Option<NaiveDateTime>,
    /// ACTUS attribute `IED` — Initial Exchange Date.
    #[serde(
        rename = "initialExchangeDate",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub initial_exchange_date: Option<NaiveDateTime>,
    /// ACTUS attribute `MD` — Maturity Date.
    #[serde(
        rename = "maturityDate",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub maturity_date: Option<NaiveDateTime>,
    /// ACTUS attribute `NT` — Notional Principal.
    #[serde(
        rename = "notionalPrincipal",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub notional_principal: Option<Decimal>,
    /// ACTUS attribute `IPNR` — Nominal Interest Rate.
    #[serde(
        rename = "nominalInterestRate",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub nominal_interest_rate: Option<Decimal>,
    /// ACTUS attribute `IPNR2` — Nominal Interest Rate 2: the initial rate
    /// of the floating leg of a plain vanilla swap (SWPPV).
    #[serde(
        rename = "nominalInterestRate2",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub nominal_interest_rate2: Option<Decimal>,
    /// ACTUS attribute `IPAC` — Accrued Interest.
    #[serde(
        rename = "accruedInterest",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub accrued_interest: Option<Decimal>,
    /// ACTUS attribute `IPANX` — Cycle Anchor Date Of Interest Payment.
    #[serde(
        rename = "cycleAnchorDateOfInterestPayment",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_anchor_date_of_interest_payment: Option<NaiveDateTime>,
    /// ACTUS attribute `IPCL` — Cycle Of Interest Payment.
    #[serde(
        rename = "cycleOfInterestPayment",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_of_interest_payment: Option<Cycle>,
    /// ACTUS attribute `ARIPANX` — Array Cycle Anchor Date Of Interest
    /// Payment (dictionary type `Timestamp[]`; paper §7.3).
    #[serde(
        rename = "arrayCycleAnchorDateOfInterestPayment",
        default,
        deserialize_with = "crate::serde_helpers::timestamp_vec_option::deserialize",
        serialize_with = "crate::serde_helpers::timestamp_vec_option::serialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub array_cycle_anchor_date_of_interest_payment: Option<Vec<NaiveDateTime>>,
    /// ACTUS attribute `ARIPCL` — Array Cycle Of Interest Payment
    /// (dictionary type `Cycle[]`; paper §7.3).
    #[serde(
        rename = "arrayCycleOfInterestPayment",
        default,
        deserialize_with = "crate::serde_helpers::one_or_many_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub array_cycle_of_interest_payment: Option<Vec<Cycle>>,
    /// ACTUS attribute `PRANX` — Cycle Anchor Date Of Principal Redemption.
    #[serde(
        rename = "cycleAnchorDateOfPrincipalRedemption",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_anchor_date_of_principal_redemption: Option<NaiveDateTime>,
    /// ACTUS attribute `PRCL` — Cycle Of Principal Redemption.
    #[serde(
        rename = "cycleOfPrincipalRedemption",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_of_principal_redemption: Option<Cycle>,
    /// ACTUS attribute `ARPRANX` — Array Cycle Anchor Date Of Principal
    /// Redemption (dictionary type `Timestamp[]`; paper §7.3).
    #[serde(
        rename = "arrayCycleAnchorDateOfPrincipalRedemption",
        default,
        deserialize_with = "crate::serde_helpers::timestamp_vec_option::deserialize",
        serialize_with = "crate::serde_helpers::timestamp_vec_option::serialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub array_cycle_anchor_date_of_principal_redemption: Option<Vec<NaiveDateTime>>,
    /// ACTUS attribute `ARPRCL` — Array Cycle Of Principal Redemption
    /// (dictionary type `Cycle[]`; paper §7.3).
    #[serde(
        rename = "arrayCycleOfPrincipalRedemption",
        default,
        deserialize_with = "crate::serde_helpers::one_or_many_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub array_cycle_of_principal_redemption: Option<Vec<Cycle>>,
    /// ACTUS attribute `ARPRNXT` — Array Next Principal Redemption Payment
    /// (dictionary type `Real[]`; paper §7.3). Element `i` is the next
    /// principal redemption payment of schedule segment `i`.
    #[serde(
        rename = "arrayNextPrincipalRedemptionPayment",
        default,
        deserialize_with = "crate::serde_helpers::decimal_vec_option::deserialize",
        serialize_with = "crate::serde_helpers::decimal_vec_option::serialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub array_next_principal_redemption_payment: Option<Vec<Decimal>>,
    /// ACTUS attribute `ARINCDEC` — Array Increase Decrease (dictionary
    /// type `Enum[]`; paper §7.3). Element `i` states whether segment `i`
    /// increases (`INC`) or decreases (`DEC`) the notional.
    #[serde(
        rename = "arrayIncreaseDecrease",
        default,
        deserialize_with = "crate::serde_helpers::one_or_many_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub array_increase_decrease: Option<Vec<ArrayIncDec>>,
    /// ACTUS attribute `RRANX` — Cycle Anchor Date Of Rate Reset.
    #[serde(
        rename = "cycleAnchorDateOfRateReset",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_anchor_date_of_rate_reset: Option<NaiveDateTime>,
    /// ACTUS attribute `RRCL` — Cycle Of Rate Reset.
    #[serde(
        rename = "cycleOfRateReset",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_of_rate_reset: Option<Cycle>,
    /// ACTUS attribute `ARRRANX` — Array Cycle Anchor Date Of Rate Reset
    /// (dictionary type `Timestamp[]`; paper §7.3).
    #[serde(
        rename = "arrayCycleAnchorDateOfRateReset",
        default,
        deserialize_with = "crate::serde_helpers::timestamp_vec_option::deserialize",
        serialize_with = "crate::serde_helpers::timestamp_vec_option::serialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub array_cycle_anchor_date_of_rate_reset: Option<Vec<NaiveDateTime>>,
    /// ACTUS attribute `ARRRCL` — Array Cycle Of Rate Reset (dictionary
    /// type `Cycle[]`; paper §7.3).
    #[serde(
        rename = "arrayCycleOfRateReset",
        default,
        deserialize_with = "crate::serde_helpers::one_or_many_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub array_cycle_of_rate_reset: Option<Vec<Cycle>>,
    /// ACTUS attribute `ARRATE` — Array Rate (dictionary type `Real[]`).
    /// Element `i` is the rate (`ARFIXVAR = F`) or the spread over the
    /// reference rate (`ARFIXVAR = V`) of rate schedule segment `i`.
    #[serde(
        rename = "arrayRate",
        default,
        deserialize_with = "crate::serde_helpers::decimal_vec_option::deserialize",
        serialize_with = "crate::serde_helpers::decimal_vec_option::serialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub array_rate: Option<Vec<Decimal>>,
    /// ACTUS attribute `ARFIXVAR` — Array Fixed Variable (dictionary
    /// `arrayFixedVariable`, type `Enum[]`). Element `i` defines the meaning
    /// of element `i` of [`ContractTerms::array_rate`] (#44).
    #[serde(
        rename = "arrayFixedVariable",
        default,
        deserialize_with = "crate::serde_helpers::one_or_many_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub array_fixed_variable: Option<Vec<ArrayFixVar>>,
    /// ACTUS attribute `IPCBANX` — Cycle Anchor Date Of Interest Calculation Base.
    #[serde(
        rename = "cycleAnchorDateOfInterestCalculationBase",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_anchor_date_of_interest_calculation_base: Option<NaiveDateTime>,
    /// ACTUS attribute `IPCBCL` — Cycle Of Interest Calculation Base.
    #[serde(
        rename = "cycleOfInterestCalculationBase",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_of_interest_calculation_base: Option<Cycle>,
    /// ACTUS attribute `SCANX` — Cycle Anchor Date Of Scaling Index.
    #[serde(
        rename = "cycleAnchorDateOfScalingIndex",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_anchor_date_of_scaling_index: Option<NaiveDateTime>,
    /// ACTUS attribute `SCCL` — Cycle Of Scaling Index.
    #[serde(
        rename = "cycleOfScalingIndex",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_of_scaling_index: Option<Cycle>,
    /// ACTUS attribute `IPDC` — Day Count Convention.
    #[serde(
        rename = "dayCountConvention",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub day_count_convention: Option<DayCountConvention>,
    /// ACTUS attribute `EOMC` — End Of Month Convention.
    #[serde(
        rename = "endOfMonthConvention",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub end_of_month_convention: Option<EndOfMonthConvention>,
    /// ACTUS attribute `BDC` — Business Day Convention.
    #[serde(
        rename = "businessDayConvention",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub business_day_convention: Option<BusinessDayConvention>,
    /// ACTUS attribute `CLDR` — Calendar.
    #[serde(rename = "calendar", default, skip_serializing_if = "Option::is_none")]
    pub calendar: Option<Calendar>,
    /// ACTUS attribute `RRMLT` — Rate Multiplier.
    #[serde(
        rename = "rateMultiplier",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub rate_multiplier: Option<Decimal>,
    /// ACTUS attribute `RRSP` — Rate Spread.
    #[serde(
        rename = "rateSpread",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub rate_spread: Option<Decimal>,
    /// ACTUS attribute `RRNXT` — Next Reset Rate.
    #[serde(
        rename = "nextResetRate",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub next_reset_rate: Option<Decimal>,
    /// Rate reset fixing offset (testbed values `P0D`/`P2D`). Carried by the
    /// testbeds but absent from dictionary v1.4, so it is kept as the raw
    /// ISO 8601 period string.
    #[serde(
        rename = "fixingDays",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub fixing_days: Option<String>,
    /// ACTUS attribute `RRMO` — Market Object Code Of Rate Reset.
    #[serde(
        rename = "marketObjectCodeOfRateReset",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub market_object_code_of_rate_reset: Option<String>,
    /// ACTUS attribute `PDIED` — Premium Discount At IED.
    #[serde(
        rename = "premiumDiscountAtIED",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub premium_discount_at_ied: Option<Decimal>,
    /// ACTUS attribute `IPCED` — Capitalization End Date.
    #[serde(
        rename = "capitalizationEndDate",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub capitalization_end_date: Option<NaiveDateTime>,
    /// ACTUS attribute `AMD` — Amortization Date.
    #[serde(
        rename = "amortizationDate",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub amortization_date: Option<NaiveDateTime>,
    /// ACTUS attribute `PRNXT` — Next Principal Redemption Payment.
    #[serde(
        rename = "nextPrincipalRedemptionPayment",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub next_principal_redemption_payment: Option<Decimal>,
    /// ACTUS attribute `IPCB` — Interest Calculation Base.
    #[serde(
        rename = "interestCalculationBase",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub interest_calculation_base: Option<InterestCalculationBase>,
    /// ACTUS attribute `IPCBA` — Interest Calculation Base Amount.
    #[serde(
        rename = "interestCalculationBaseAmount",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub interest_calculation_base_amount: Option<Decimal>,
    /// ACTUS attribute `SCEF` — Scaling Effect.
    #[serde(
        rename = "scalingEffect",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub scaling_effect: Option<ScalingEffect>,
    /// ACTUS attribute `SCMO` — Market Object Code Of Scaling Index.
    #[serde(
        rename = "marketObjectCodeOfScalingIndex",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub market_object_code_of_scaling_index: Option<String>,
    /// ACTUS attribute `SCCDD` — Scaling Index At Contract Deal Date.
    #[serde(
        rename = "scalingIndexAtContractDealDate",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub scaling_index_at_contract_deal_date: Option<Decimal>,
    /// ACTUS attribute `SCNT` — Notional Scaling Multiplier.
    #[serde(
        rename = "notionalScalingMultiplier",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub notional_scaling_multiplier: Option<Decimal>,
    /// ACTUS attribute `SCIP` — Interest Scaling Multiplier.
    #[serde(
        rename = "interestScalingMultiplier",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub interest_scaling_multiplier: Option<Decimal>,
    /// ACTUS attribute `PRF` — Contract Performance (dictionary default
    /// `PF`; carried as a term for contract types whose performance is set
    /// at deal time and by observed credit events).
    #[serde(
        rename = "contractPerformance",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub contract_performance: Option<ContractPerformance>,
    /// ACTUS attribute `SEN` — Seniority.
    #[serde(
        rename = "seniority",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub seniority: Option<String>,
    /// ACTUS attribute `GRP` — Grace Period (ISO 8601 period string).
    #[serde(
        rename = "gracePeriod",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub grace_period: Option<String>,
    /// ACTUS attribute `DQP` — Delinquency Period (ISO 8601 period string).
    #[serde(
        rename = "delinquencyPeriod",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub delinquency_period: Option<String>,
    /// ACTUS attribute `DQR` — Delinquency Rate.
    #[serde(
        rename = "delinquencyRate",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub delinquency_rate: Option<Decimal>,
    /// ACTUS attribute `MPFD` — Maximum Penalty Free Disbursement.
    #[serde(
        rename = "maximumPenaltyFreeDisbursement",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub maximum_penalty_free_disbursement: Option<Decimal>,
    /// ACTUS attribute `NPD` — Non Performing Date.
    #[serde(
        rename = "nonPerformingDate",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub non_performing_date: Option<NaiveDateTime>,
    /// ACTUS attribute `FER` — Fee Rate.
    #[serde(
        rename = "feeRate",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub fee_rate: Option<Decimal>,
    /// ACTUS attribute `FEB` — Fee Basis (dictionary default `N`).
    #[serde(rename = "feeBasis", default, skip_serializing_if = "Option::is_none")]
    pub fee_basis: Option<FeeBasis>,
    /// ACTUS attribute `FEAC` — Fee Accrued.
    #[serde(
        rename = "feeAccrued",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub fee_accrued: Option<Decimal>,
    /// ACTUS attribute `FEANX` — Cycle Anchor Date Of Fee.
    #[serde(
        rename = "cycleAnchorDateOfFee",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_anchor_date_of_fee: Option<NaiveDateTime>,
    /// ACTUS attribute `FECL` — Cycle Of Fee.
    #[serde(
        rename = "cycleOfFee",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_of_fee: Option<Cycle>,
    /// ACTUS attribute `DVANX` — Cycle Anchor Date Of Dividend. The STK
    /// testbed spells it `cycleAnchorDateOfDividendPayment` (accepted as an
    /// alias, vendor README known quirk 9).
    #[serde(
        rename = "cycleAnchorDateOfDividend",
        alias = "cycleAnchorDateOfDividendPayment",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_anchor_date_of_dividend: Option<NaiveDateTime>,
    /// ACTUS attribute `DVCL` — Cycle Of Dividend. The STK testbed spells it
    /// `cycleOfDividendPayment` (accepted as an alias, known quirk 9).
    #[serde(
        rename = "cycleOfDividend",
        alias = "cycleOfDividendPayment",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_of_dividend: Option<Cycle>,
    /// `marketObjectCodeOfDividends` — the market object whose observations
    /// are the per-unit dividends of an STK position. Carried by the STK
    /// testbed (stk06 to stk10), absent from dictionary v1.4 (SI-007).
    #[serde(
        rename = "marketObjectCodeOfDividends",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub market_object_code_of_dividends: Option<String>,
    /// ACTUS attribute `DVEX` — Ex Dividend Date.
    #[serde(
        rename = "exDividendDate",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub ex_dividend_date: Option<NaiveDateTime>,
    /// ACTUS attribute `DVNP` — Next Dividend Payment Amount.
    #[serde(
        rename = "nextDividendPaymentAmount",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub next_dividend_payment_amount: Option<Decimal>,
    /// ACTUS attribute `QT` — Quantity.
    #[serde(
        rename = "quantity",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub quantity: Option<Decimal>,
    /// ACTUS attribute `UT` — Unit.
    #[serde(
        rename = "unit",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub unit: Option<String>,
    /// ACTUS attribute `MVO` — Market Value Observed.
    #[serde(
        rename = "marketValueObserved",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub market_value_observed: Option<Decimal>,
    /// ACTUS attribute `CUR2` — Currency 2 (ISO 4217).
    #[serde(
        rename = "currency2",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub currency2: Option<String>,
    /// ACTUS attribute `NT2` — Notional Principal 2.
    #[serde(
        rename = "notionalPrincipal2",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub notional_principal2: Option<Decimal>,
    /// ACTUS attribute `XD` — Exercise Date.
    #[serde(
        rename = "exerciseDate",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub exercise_date: Option<NaiveDateTime>,
    /// ACTUS attribute `XA` — Exercise Amount.
    #[serde(
        rename = "exerciseAmount",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub exercise_amount: Option<Decimal>,
    /// ACTUS attribute `PRD` — Purchase Date.
    #[serde(
        rename = "purchaseDate",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub purchase_date: Option<NaiveDateTime>,
    /// ACTUS attribute `PPRD` — Price At Purchase Date.
    #[serde(
        rename = "priceAtPurchaseDate",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub price_at_purchase_date: Option<Decimal>,
    /// ACTUS attribute `TD` — Termination Date.
    #[serde(
        rename = "terminationDate",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub termination_date: Option<NaiveDateTime>,
    /// ACTUS attribute `PTD` — Price At Termination Date.
    #[serde(
        rename = "priceAtTerminationDate",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub price_at_termination_date: Option<Decimal>,
    /// ACTUS attribute `CUR` — Currency (ISO 4217).
    #[serde(
        rename = "currency",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub currency: Option<String>,
    /// ACTUS attribute `XDN` — X Day Notice (ISO 8601 period string).
    #[serde(
        rename = "xDayNotice",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub x_day_notice: Option<String>,
    /// ACTUS attribute `DS` — Delivery Settlement.
    #[serde(
        rename = "deliverySettlement",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub delivery_settlement: Option<DeliverySettlement>,
    /// ACTUS attribute `CETC` — Credit Event Type Covered (dictionary
    /// default `DF`).
    #[serde(
        rename = "creditEventTypeCovered",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub credit_event_type_covered: Option<CreditEventType>,
    /// ACTUS attribute `CECV` — Coverage Of Credit Enhancement (dictionary
    /// default `1`).
    #[serde(
        rename = "coverageOfCreditEnhancement",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub coverage_of_credit_enhancement: Option<Decimal>,
    /// ACTUS attribute `CEGE` — Guaranteed Exposure.
    #[serde(
        rename = "guaranteedExposure",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub guaranteed_exposure: Option<GuaranteedExposure>,
    /// ACTUS attribute `STP` — Settlement Period (ISO 8601 period string,
    /// dictionary default `P0D`).
    #[serde(
        rename = "settlementPeriod",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub settlement_period: Option<String>,
    /// ACTUS attribute `MOC` — Market Object Code of the contract's own
    /// market value observation (e.g. the commodity series of a `COM`
    /// covering object).
    #[serde(
        rename = "marketObjectCode",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub market_object_code: Option<String>,
    /// ACTUS attribute `CTS` — Contract Structure (contract references).
    #[serde(
        rename = "contractStructure",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub contract_structure: Option<Vec<ContractReference>>,
    /// ACTUS attribute `OPTP` — Option Type.
    #[serde(
        rename = "optionType",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub option_type: Option<OptionType>,
    /// ACTUS attribute `OPS1` — Option Strike 1 (strike price of the
    /// option).
    #[serde(
        rename = "optionStrike1",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub option_strike1: Option<Decimal>,
    /// ACTUS attribute `OPS2` — Option Strike 2 (put price in case of a
    /// call/put combination).
    #[serde(
        rename = "optionStrike2",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub option_strike2: Option<Decimal>,
    /// ACTUS attribute `OPXT` — Option Exercise Type.
    #[serde(
        rename = "optionExerciseType",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub option_exercise_type: Option<OptionExerciseType>,
    /// ACTUS attribute `OPXED` — Option Exercise End Date (final exercise
    /// date for American/Bermudan options, expiry for European ones).
    #[serde(
        rename = "optionExerciseEndDate",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub option_exercise_end_date: Option<NaiveDateTime>,
    /// ACTUS attribute `PFUT` — Futures Price (agreed exchange/settlement
    /// price of the underlying of a `FUTUR`).
    #[serde(
        rename = "futuresPrice",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub futures_price: Option<Decimal>,
    /// ACTUS attribute `RRFIX` — Fixing Period (ISO 8601 period string):
    /// period between the fixing of a rate reset and its application.
    #[serde(
        rename = "fixingPeriod",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub fixing_period: Option<String>,
    /// ACTUS attribute `RRLC` — Life Cap (lifetime interest rate cap; cap
    /// strike rate of a `CAPFL`).
    #[serde(
        rename = "lifeCap",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub life_cap: Option<Decimal>,
    /// ACTUS attribute `RRLF` — Life Floor (lifetime interest rate floor;
    /// floor strike rate of a `CAPFL`).
    #[serde(
        rename = "lifeFloor",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub life_floor: Option<Decimal>,
    /// ACTUS attribute `RRPC` — Period Cap (maximum positive rate change
    /// per rate reset cycle).
    #[serde(
        rename = "periodCap",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub period_cap: Option<Decimal>,
    /// ACTUS attribute `RRPF` — Period Floor (maximum negative rate change
    /// per rate reset cycle).
    #[serde(
        rename = "periodFloor",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub period_floor: Option<Decimal>,
    /// ACTUS attribute `CURS` — Settlement Currency (ISO 4217).
    #[serde(
        rename = "settlementCurrency",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub settlement_currency: Option<String>,
    /// ACTUS attribute `PPEF` — Prepayment Effect.
    #[serde(
        rename = "prepaymentEffect",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub prepayment_effect: Option<PrepaymentEffect>,
    /// ACTUS attribute `PPP` — Prepayment Period (ISO 8601 period string):
    /// a payment earlier than the scheduled date minus `PPP` counts as a
    /// prepayment.
    #[serde(
        rename = "prepaymentPeriod",
        default,
        deserialize_with = "crate::serde_helpers::string_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub prepayment_period: Option<String>,
    /// ACTUS attribute `PYRT` — Penalty Rate (rate or absolute amount of
    /// the prepayment penalty).
    #[serde(
        rename = "penaltyRate",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub penalty_rate: Option<Decimal>,
    /// ACTUS attribute `PYTP` — Penalty Type.
    #[serde(
        rename = "penaltyType",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub penalty_type: Option<PenaltyType>,
    /// ACTUS attribute `OPANX` — Cycle Anchor Date Of Optionality (begin
    /// of the exercise period of American/Bermudan options).
    #[serde(
        rename = "cycleAnchorDateOfOptionality",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_anchor_date_of_optionality: Option<NaiveDateTime>,
    /// ACTUS attribute `OPCL` — Cycle Of Optionality (cycle of the option
    /// exercise date schedule).
    #[serde(
        rename = "cycleOfOptionality",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_of_optionality: Option<Cycle>,
    /// ACTUS attribute `IPPNT` — Cycle Point Of Interest Payment
    /// (dictionary default `E`).
    #[serde(
        rename = "cyclePointOfInterestPayment",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_point_of_interest_payment: Option<CyclePoint>,
    /// ACTUS attribute `RRPNT` — Cycle Point Of Rate Reset (dictionary
    /// default `B`).
    #[serde(
        rename = "cyclePointOfRateReset",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub cycle_point_of_rate_reset: Option<CyclePoint>,
    /// ACTUS attribute `BV` — Boundary Value (`BCS`): the underlying value
    /// whose crossing triggers the boundary effect. The `MAR` reading uses
    /// it as the minimum transfer amount of a margin call (SI-032).
    #[serde(
        rename = "boundaryValue",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub boundary_value: Option<Decimal>,
    /// ACTUS attribute `BDR` — Boundary Direction (`BCS`).
    #[serde(
        rename = "boundaryDirection",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub boundary_direction: Option<BoundaryDirection>,
    /// ACTUS attribute `BEF` — Boundary Effect (`BCS`).
    #[serde(
        rename = "boundaryEffect",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub boundary_effect: Option<BoundaryEffect>,
    /// ACTUS attribute `BLIA` — Boundary Leg Initially Active (`BCS`,
    /// dictionary default: no active leg).
    #[serde(
        rename = "boundaryLegInitiallyActive",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub boundary_leg_initially_active: Option<BoundaryLeg>,
    /// ACTUS attribute `BMANX` — Boundary Monitoring Anchor Date (`BCS`;
    /// the `MAR` margining schedule anchor, SI-032).
    #[serde(
        rename = "boundaryMonitoringAnchorDate",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub boundary_monitoring_anchor_date: Option<NaiveDateTime>,
    /// ACTUS attribute `BMCL` — Boundary Monitoring Cycle (`BCS`; the `MAR`
    /// margining cycle, SI-032).
    #[serde(
        rename = "boundaryMonitoringCycle",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub boundary_monitoring_cycle: Option<Cycle>,
    /// ACTUS attribute `BMED` — Boundary Monitoring End Date (`BCS`; the
    /// last `MAR` margining date, SI-032).
    #[serde(
        rename = "boundaryMonitoringEndDate",
        default,
        deserialize_with = "timestamp_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub boundary_monitoring_end_date: Option<NaiveDateTime>,
    /// Non-standard attribute `VCAP` — Valuation Cap (SI-058; not in the
    /// dictionary).
    #[serde(
        rename = "valuationCap",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub valuation_cap: Option<Decimal>,
    /// Non-standard attribute `DSCR` — Discount Rate on the priced round
    /// (SI-058; not in the dictionary).
    #[serde(
        rename = "discountRate",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub discount_rate: Option<Decimal>,
    /// Non-standard attribute `CAPZ` — Capitalization: the shares the
    /// valuation cap is divided into (SI-058; not in the dictionary).
    #[serde(
        rename = "capitalization",
        default,
        deserialize_with = "decimal_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub capitalization: Option<Decimal>,
    /// Non-standard attribute `PMNY` — whether the valuation cap is
    /// post-money (default `true`; SI-058; not in the dictionary).
    #[serde(
        rename = "postMoney",
        default,
        deserialize_with = "crate::serde_helpers::bool_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub post_money: Option<bool>,
}

/// One entry of the `contractStructure` attribute `CTS` (dictionary
/// `contractReference`): a referenced child object, its reference type and
/// the role it plays in the referencing (parent) contract. Composed contract
/// types address their child contracts through these entries
/// (techspec sections 4 "Contract Composition" and 6 "Child Contract
/// Observer", e.g. the `FirstLeg`/`SecondLeg` references of SWAPS).
///
/// What `object` holds depends on the reference type (dictionary
/// `contractReference.type`): a `CID` reference names a contract by its
/// identifier (`{"contractIdentifier": "..."}`, the CEG testbed) and a `MOC`
/// reference names a market object (`{"marketObjectCode": "..."}`, the OPTNS
/// and FUTUR testbeds). Every other reference type (`CNT`, and `EID`, `CST`
/// or no type, which no testbed exercises) carries an embedded contract
/// terms bag.
#[derive(Debug, Clone, PartialEq)]
pub struct ContractReference {
    /// The referenced object.
    pub object: Option<ReferenceObject>,
    /// Reference type `RTP` (e.g. `CNT` for an embedded contract object).
    pub reference_type: Option<ContractReferenceType>,
    /// Reference role `RRL` (e.g. `FIL` first leg, `SEL` second leg).
    pub reference_role: Option<ContractReferenceRole>,
}

/// The object of a [`ContractReference`], by reference type.
#[derive(Debug, Clone, PartialEq)]
pub enum ReferenceObject {
    /// An embedded contract (`CNT`).
    Contract(Box<ContractTerms>),
    /// The identifier of a contract (`CID`): `{"contractIdentifier": id}`.
    ContractIdentifier(String),
    /// The code of a market object (`MOC`): `{"marketObjectCode": code}`.
    MarketObjectCode(String),
}

impl ContractReference {
    /// A `CNT` reference to an embedded contract in `role`.
    #[must_use]
    pub fn contract(terms: ContractTerms, role: ContractReferenceRole) -> ContractReference {
        ContractReference {
            object: Some(ReferenceObject::Contract(Box::new(terms))),
            reference_type: Some(ContractReferenceType::Contract),
            reference_role: Some(role),
        }
    }

    /// The embedded contract terms, for a contract (`CNT`) reference.
    #[must_use]
    pub fn embedded_contract(&self) -> Option<&ContractTerms> {
        match &self.object {
            Some(ReferenceObject::Contract(terms)) => Some(terms),
            _ => None,
        }
    }

    /// The referenced contract identifier: the identifier of a `CID`
    /// reference, or the `contractID` of an embedded contract.
    #[must_use]
    pub fn contract_identifier(&self) -> Option<&str> {
        match &self.object {
            Some(ReferenceObject::ContractIdentifier(id)) => Some(id),
            Some(ReferenceObject::Contract(terms)) => terms.contract_id.as_deref(),
            _ => None,
        }
    }

    /// The referenced market object code, for a market object (`MOC`)
    /// reference.
    #[must_use]
    pub fn market_object_code(&self) -> Option<&str> {
        match &self.object {
            Some(ReferenceObject::MarketObjectCode(code)) => Some(code),
            _ => None,
        }
    }
}

/// Wire shape of a [`ContractReference`]; the object is decoded once the
/// reference type is known.
#[derive(Deserialize)]
struct ContractReferenceWire {
    #[serde(default)]
    object: Option<serde_json::Value>,
    #[serde(rename = "referenceType", default)]
    reference_type: Option<ContractReferenceType>,
    #[serde(rename = "referenceRole", default)]
    reference_role: Option<ContractReferenceRole>,
}

/// Wire key of an identifier-valued reference object.
fn identifier_key(reference_type: Option<ContractReferenceType>) -> Option<&'static str> {
    match reference_type {
        Some(ContractReferenceType::ContractIdentifier) => Some("contractIdentifier"),
        Some(ContractReferenceType::MarketObjectIdentifier) => Some("marketObjectCode"),
        _ => None,
    }
}

impl<'de> Deserialize<'de> for ContractReference {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        let wire = ContractReferenceWire::deserialize(deserializer)?;
        let object = match wire.object {
            None | Some(serde_json::Value::Null) => None,
            Some(value) => Some(match identifier_key(wire.reference_type) {
                Some(key) => {
                    let id = value
                        .get(key)
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| {
                            D::Error::custom(format!(
                                "contract reference object must be {{\"{key}\": string}}"
                            ))
                        })?
                        .to_string();
                    if key == "contractIdentifier" {
                        ReferenceObject::ContractIdentifier(id)
                    } else {
                        ReferenceObject::MarketObjectCode(id)
                    }
                }
                None => ReferenceObject::Contract(Box::new(
                    ContractTerms::deserialize(value).map_err(D::Error::custom)?,
                )),
            }),
        };
        Ok(ContractReference {
            object,
            reference_type: wire.reference_type,
            reference_role: wire.reference_role,
        })
    }
}

impl Serialize for ContractReference {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        match &self.object {
            Some(ReferenceObject::Contract(terms)) => map.serialize_entry("object", terms)?,
            Some(ReferenceObject::ContractIdentifier(id)) => {
                map.serialize_entry("object", &serde_json::json!({ "contractIdentifier": id }))?;
            }
            Some(ReferenceObject::MarketObjectCode(code)) => {
                map.serialize_entry("object", &serde_json::json!({ "marketObjectCode": code }))?;
            }
            None => map.serialize_entry("object", &Option::<()>::None)?,
        }
        if let Some(reference_type) = &self.reference_type {
            map.serialize_entry("referenceType", reference_type)?;
        }
        if let Some(reference_role) = &self.reference_role {
            map.serialize_entry("referenceRole", reference_role)?;
        }
        map.end()
    }
}

impl ContractTerms {
    /// An all-`None` bag for the given contract type.
    #[must_use]
    pub fn new(contract_type: ContractType) -> ContractTerms {
        ContractTerms {
            contract_type,
            contract_id: None,
            contract_role: None,
            status_date: None,
            contract_deal_date: None,
            initial_exchange_date: None,
            maturity_date: None,
            notional_principal: None,
            nominal_interest_rate: None,
            nominal_interest_rate2: None,
            accrued_interest: None,
            cycle_anchor_date_of_interest_payment: None,
            cycle_of_interest_payment: None,
            array_cycle_anchor_date_of_interest_payment: None,
            array_cycle_of_interest_payment: None,
            cycle_anchor_date_of_principal_redemption: None,
            cycle_of_principal_redemption: None,
            array_cycle_anchor_date_of_principal_redemption: None,
            array_cycle_of_principal_redemption: None,
            array_next_principal_redemption_payment: None,
            array_increase_decrease: None,
            cycle_anchor_date_of_rate_reset: None,
            cycle_of_rate_reset: None,
            array_cycle_anchor_date_of_rate_reset: None,
            array_cycle_of_rate_reset: None,
            array_rate: None,
            array_fixed_variable: None,
            cycle_anchor_date_of_interest_calculation_base: None,
            cycle_of_interest_calculation_base: None,
            cycle_anchor_date_of_scaling_index: None,
            cycle_of_scaling_index: None,
            day_count_convention: None,
            end_of_month_convention: None,
            business_day_convention: None,
            calendar: None,
            rate_multiplier: None,
            rate_spread: None,
            next_reset_rate: None,
            fixing_days: None,
            market_object_code_of_dividends: None,
            market_object_code_of_rate_reset: None,
            premium_discount_at_ied: None,
            capitalization_end_date: None,
            amortization_date: None,
            next_principal_redemption_payment: None,
            interest_calculation_base: None,
            interest_calculation_base_amount: None,
            scaling_effect: None,
            market_object_code_of_scaling_index: None,
            scaling_index_at_contract_deal_date: None,
            notional_scaling_multiplier: None,
            interest_scaling_multiplier: None,
            contract_performance: None,
            seniority: None,
            grace_period: None,
            delinquency_period: None,
            delinquency_rate: None,
            maximum_penalty_free_disbursement: None,
            non_performing_date: None,
            fee_rate: None,
            fee_basis: None,
            fee_accrued: None,
            cycle_anchor_date_of_fee: None,
            cycle_of_fee: None,
            cycle_anchor_date_of_dividend: None,
            cycle_of_dividend: None,
            ex_dividend_date: None,
            next_dividend_payment_amount: None,
            quantity: None,
            unit: None,
            market_value_observed: None,
            currency2: None,
            notional_principal2: None,
            exercise_date: None,
            exercise_amount: None,
            purchase_date: None,
            price_at_purchase_date: None,
            termination_date: None,
            price_at_termination_date: None,
            currency: None,
            x_day_notice: None,
            delivery_settlement: None,
            credit_event_type_covered: None,
            coverage_of_credit_enhancement: None,
            guaranteed_exposure: None,
            settlement_period: None,
            market_object_code: None,
            contract_structure: None,
            option_type: None,
            option_strike1: None,
            option_strike2: None,
            option_exercise_type: None,
            option_exercise_end_date: None,
            futures_price: None,
            fixing_period: None,
            life_cap: None,
            life_floor: None,
            period_cap: None,
            period_floor: None,
            settlement_currency: None,
            prepayment_effect: None,
            prepayment_period: None,
            penalty_rate: None,
            penalty_type: None,
            cycle_anchor_date_of_optionality: None,
            cycle_of_optionality: None,
            cycle_point_of_interest_payment: None,
            cycle_point_of_rate_reset: None,
            boundary_value: None,
            boundary_direction: None,
            boundary_effect: None,
            boundary_leg_initially_active: None,
            boundary_monitoring_anchor_date: None,
            boundary_monitoring_cycle: None,
            boundary_monitoring_end_date: None,
            valuation_cap: None,
            discount_rate: None,
            capitalization: None,
            post_money: None,
        }
    }

    /// Dictionary identifier + set flag for every attribute, in field order.
    ///
    /// Builders use this against the generated applicability tables to enforce
    /// required and applicable sets.
    #[must_use]
    pub fn presence(&self) -> [(&'static str, bool); 119] {
        [
            ("contractType", true),
            ("contractID", self.contract_id.is_some()),
            ("contractRole", self.contract_role.is_some()),
            ("statusDate", self.status_date.is_some()),
            ("contractDealDate", self.contract_deal_date.is_some()),
            ("initialExchangeDate", self.initial_exchange_date.is_some()),
            ("maturityDate", self.maturity_date.is_some()),
            ("notionalPrincipal", self.notional_principal.is_some()),
            ("nominalInterestRate", self.nominal_interest_rate.is_some()),
            (
                "nominalInterestRate2",
                self.nominal_interest_rate2.is_some(),
            ),
            ("accruedInterest", self.accrued_interest.is_some()),
            (
                "cycleAnchorDateOfInterestPayment",
                self.cycle_anchor_date_of_interest_payment.is_some(),
            ),
            (
                "cycleOfInterestPayment",
                self.cycle_of_interest_payment.is_some(),
            ),
            (
                "arrayCycleAnchorDateOfInterestPayment",
                self.array_cycle_anchor_date_of_interest_payment.is_some(),
            ),
            (
                "arrayCycleOfInterestPayment",
                self.array_cycle_of_interest_payment.is_some(),
            ),
            (
                "cycleAnchorDateOfPrincipalRedemption",
                self.cycle_anchor_date_of_principal_redemption.is_some(),
            ),
            (
                "cycleOfPrincipalRedemption",
                self.cycle_of_principal_redemption.is_some(),
            ),
            (
                "arrayCycleAnchorDateOfPrincipalRedemption",
                self.array_cycle_anchor_date_of_principal_redemption
                    .is_some(),
            ),
            (
                "arrayCycleOfPrincipalRedemption",
                self.array_cycle_of_principal_redemption.is_some(),
            ),
            (
                "arrayNextPrincipalRedemptionPayment",
                self.array_next_principal_redemption_payment.is_some(),
            ),
            (
                "arrayIncreaseDecrease",
                self.array_increase_decrease.is_some(),
            ),
            (
                "cycleAnchorDateOfRateReset",
                self.cycle_anchor_date_of_rate_reset.is_some(),
            ),
            ("cycleOfRateReset", self.cycle_of_rate_reset.is_some()),
            (
                "arrayCycleAnchorDateOfRateReset",
                self.array_cycle_anchor_date_of_rate_reset.is_some(),
            ),
            (
                "arrayCycleOfRateReset",
                self.array_cycle_of_rate_reset.is_some(),
            ),
            ("arrayRate", self.array_rate.is_some()),
            ("arrayFixedVariable", self.array_fixed_variable.is_some()),
            (
                "cycleAnchorDateOfInterestCalculationBase",
                self.cycle_anchor_date_of_interest_calculation_base
                    .is_some(),
            ),
            (
                "cycleOfInterestCalculationBase",
                self.cycle_of_interest_calculation_base.is_some(),
            ),
            (
                "cycleAnchorDateOfScalingIndex",
                self.cycle_anchor_date_of_scaling_index.is_some(),
            ),
            ("cycleOfScalingIndex", self.cycle_of_scaling_index.is_some()),
            ("dayCountConvention", self.day_count_convention.is_some()),
            (
                "endOfMonthConvention",
                self.end_of_month_convention.is_some(),
            ),
            (
                "businessDayConvention",
                self.business_day_convention.is_some(),
            ),
            ("calendar", self.calendar.is_some()),
            ("rateMultiplier", self.rate_multiplier.is_some()),
            ("rateSpread", self.rate_spread.is_some()),
            ("nextResetRate", self.next_reset_rate.is_some()),
            ("fixingDays", self.fixing_days.is_some()),
            (
                "marketObjectCodeOfRateReset",
                self.market_object_code_of_rate_reset.is_some(),
            ),
            (
                "premiumDiscountAtIED",
                self.premium_discount_at_ied.is_some(),
            ),
            (
                "capitalizationEndDate",
                self.capitalization_end_date.is_some(),
            ),
            ("amortizationDate", self.amortization_date.is_some()),
            (
                "nextPrincipalRedemptionPayment",
                self.next_principal_redemption_payment.is_some(),
            ),
            (
                "interestCalculationBase",
                self.interest_calculation_base.is_some(),
            ),
            (
                "interestCalculationBaseAmount",
                self.interest_calculation_base_amount.is_some(),
            ),
            ("scalingEffect", self.scaling_effect.is_some()),
            (
                "marketObjectCodeOfScalingIndex",
                self.market_object_code_of_scaling_index.is_some(),
            ),
            (
                "scalingIndexAtContractDealDate",
                self.scaling_index_at_contract_deal_date.is_some(),
            ),
            (
                "notionalScalingMultiplier",
                self.notional_scaling_multiplier.is_some(),
            ),
            (
                "interestScalingMultiplier",
                self.interest_scaling_multiplier.is_some(),
            ),
            ("purchaseDate", self.purchase_date.is_some()),
            ("priceAtPurchaseDate", self.price_at_purchase_date.is_some()),
            ("terminationDate", self.termination_date.is_some()),
            (
                "priceAtTerminationDate",
                self.price_at_termination_date.is_some(),
            ),
            ("currency", self.currency.is_some()),
            ("xDayNotice", self.x_day_notice.is_some()),
            ("deliverySettlement", self.delivery_settlement.is_some()),
            (
                "creditEventTypeCovered",
                self.credit_event_type_covered.is_some(),
            ),
            (
                "coverageOfCreditEnhancement",
                self.coverage_of_credit_enhancement.is_some(),
            ),
            ("guaranteedExposure", self.guaranteed_exposure.is_some()),
            ("settlementPeriod", self.settlement_period.is_some()),
            ("marketObjectCode", self.market_object_code.is_some()),
            ("contractStructure", self.contract_structure.is_some()),
            ("contractPerformance", self.contract_performance.is_some()),
            ("seniority", self.seniority.is_some()),
            ("gracePeriod", self.grace_period.is_some()),
            ("delinquencyPeriod", self.delinquency_period.is_some()),
            ("delinquencyRate", self.delinquency_rate.is_some()),
            (
                "maximumPenaltyFreeDisbursement",
                self.maximum_penalty_free_disbursement.is_some(),
            ),
            ("nonPerformingDate", self.non_performing_date.is_some()),
            ("feeRate", self.fee_rate.is_some()),
            ("feeBasis", self.fee_basis.is_some()),
            ("feeAccrued", self.fee_accrued.is_some()),
            (
                "cycleAnchorDateOfFee",
                self.cycle_anchor_date_of_fee.is_some(),
            ),
            ("cycleOfFee", self.cycle_of_fee.is_some()),
            (
                "cycleAnchorDateOfDividend",
                self.cycle_anchor_date_of_dividend.is_some(),
            ),
            ("cycleOfDividend", self.cycle_of_dividend.is_some()),
            (
                "marketObjectCodeOfDividends",
                self.market_object_code_of_dividends.is_some(),
            ),
            ("exDividendDate", self.ex_dividend_date.is_some()),
            (
                "nextDividendPaymentAmount",
                self.next_dividend_payment_amount.is_some(),
            ),
            ("quantity", self.quantity.is_some()),
            ("unit", self.unit.is_some()),
            ("marketValueObserved", self.market_value_observed.is_some()),
            ("currency2", self.currency2.is_some()),
            ("notionalPrincipal2", self.notional_principal2.is_some()),
            ("exerciseDate", self.exercise_date.is_some()),
            ("exerciseAmount", self.exercise_amount.is_some()),
            ("optionType", self.option_type.is_some()),
            ("optionStrike1", self.option_strike1.is_some()),
            ("optionStrike2", self.option_strike2.is_some()),
            ("optionExerciseType", self.option_exercise_type.is_some()),
            (
                "optionExerciseEndDate",
                self.option_exercise_end_date.is_some(),
            ),
            ("futuresPrice", self.futures_price.is_some()),
            ("fixingPeriod", self.fixing_period.is_some()),
            ("lifeCap", self.life_cap.is_some()),
            ("lifeFloor", self.life_floor.is_some()),
            ("periodCap", self.period_cap.is_some()),
            ("periodFloor", self.period_floor.is_some()),
            ("settlementCurrency", self.settlement_currency.is_some()),
            ("prepaymentEffect", self.prepayment_effect.is_some()),
            ("prepaymentPeriod", self.prepayment_period.is_some()),
            ("penaltyRate", self.penalty_rate.is_some()),
            ("penaltyType", self.penalty_type.is_some()),
            (
                "cycleAnchorDateOfOptionality",
                self.cycle_anchor_date_of_optionality.is_some(),
            ),
            ("cycleOfOptionality", self.cycle_of_optionality.is_some()),
            (
                "cyclePointOfInterestPayment",
                self.cycle_point_of_interest_payment.is_some(),
            ),
            (
                "cyclePointOfRateReset",
                self.cycle_point_of_rate_reset.is_some(),
            ),
            ("boundaryValue", self.boundary_value.is_some()),
            ("boundaryDirection", self.boundary_direction.is_some()),
            ("boundaryEffect", self.boundary_effect.is_some()),
            (
                "boundaryLegInitiallyActive",
                self.boundary_leg_initially_active.is_some(),
            ),
            (
                "boundaryMonitoringAnchorDate",
                self.boundary_monitoring_anchor_date.is_some(),
            ),
            (
                "boundaryMonitoringCycle",
                self.boundary_monitoring_cycle.is_some(),
            ),
            (
                "boundaryMonitoringEndDate",
                self.boundary_monitoring_end_date.is_some(),
            ),
            ("valuationCap", self.valuation_cap.is_some()),
            ("discountRate", self.discount_rate.is_some()),
            ("capitalization", self.capitalization.is_some()),
            ("postMoney", self.post_money.is_some()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SI-058: the non-standard terms deserialize like dictionary ones;
    /// `postMoney` takes a boolean or a `"true"`/`"false"` string.
    #[test]
    fn non_standard_terms_deserialize() {
        let parse = |post_money: serde_json::Value| {
            serde_json::from_value::<ContractTerms>(serde_json::json!({
                "contractType": "SAFE",
                "valuationCap": "10000000",
                "discountRate": 0.2,
                "capitalization": "9000000",
                "postMoney": post_money
            }))
        };
        let terms = parse(serde_json::json!(true)).expect("terms");
        assert_eq!(terms.valuation_cap, Some(Decimal::from(10_000_000)));
        assert_eq!(terms.discount_rate, Some(Decimal::new(2, 1)));
        assert_eq!(terms.capitalization, Some(Decimal::from(9_000_000)));
        assert_eq!(terms.post_money, Some(true));
        assert_eq!(
            parse(serde_json::json!("FALSE")).expect("terms").post_money,
            Some(false)
        );
        assert_eq!(
            parse(serde_json::json!("")).expect("terms").post_money,
            None
        );
        assert_eq!(
            parse(serde_json::json!(null)).expect("terms").post_money,
            None
        );
        assert!(parse(serde_json::json!("maybe")).is_err());
        assert!(parse(serde_json::json!(1)).is_err());
    }

    #[test]
    fn deserializes_from_minimal_camel_case_json() {
        let json = serde_json::json!({
            "contractType": "PAM",
            "statusDate": "2012-12-30",
            "notionalPrincipal": 3000,
            "nominalInterestRate": 0.1,
            "unknownFutureKey": "ignored",
            "currency": null
        });
        let terms: ContractTerms = serde_json::from_value(json).expect("terms");
        assert_eq!(terms.contract_type, ContractType::Pam);
        assert_eq!(
            terms.status_date,
            Some(
                NaiveDateTime::parse_from_str("2012-12-30T00:00:00", "%Y-%m-%dT%H:%M:%S").unwrap()
            )
        );
        assert_eq!(terms.notional_principal, Some(Decimal::from(3000)));
        assert_eq!(
            terms.nominal_interest_rate,
            Some(Decimal::from_str_exact("0.1").unwrap())
        );
        assert_eq!(terms.currency, None);
        assert!(terms.contract_id.is_none());
    }

    #[test]
    fn date_shapes_all_parse() {
        for raw in ["2013-01-01", "2013-01-01T00:00", "2013-01-01T00:00:00"] {
            let json = serde_json::json!({
                "contractType": "PAM",
                "statusDate": raw
            });
            let terms: ContractTerms =
                serde_json::from_value(json).unwrap_or_else(|e| panic!("{raw}: {e}"));
            assert_eq!(
                terms.status_date,
                Some(
                    NaiveDateTime::parse_from_str("2013-01-01T00:00:00", "%Y-%m-%dT%H:%M:%S")
                        .unwrap()
                ),
                "{raw}"
            );
        }
        let bad: Result<ContractTerms, _> = serde_json::from_value(
            serde_json::json!({"contractType": "PAM", "statusDate": "01/02/2013"}),
        );
        assert!(bad.is_err());
    }

    #[test]
    fn contract_type_is_required_on_deserialization() {
        let missing: Result<ContractTerms, _> = serde_json::from_value(serde_json::json!({}));
        assert!(missing.is_err());
    }

    #[test]
    fn contract_structure_deserializes_reference_objects() {
        let json = serde_json::json!({
            "contractType": "SWAPS",
            "contractRole": "RFL",
            "deliverySettlement": "S",
            "contractStructure": [
                {
                    "object": {
                        "contractType": "PAM",
                        "contractID": "leg1",
                        "notionalPrincipal": "1000"
                    },
                    "referenceType": "CNT",
                    "referenceRole": "FIL"
                },
                {
                    "object": {
                        "contractType": "PAM",
                        "contractID": "leg2",
                        "contractRole": "RPA",
                        "notionalPrincipal": 1200
                    },
                    "referenceType": "CNT",
                    "referenceRole": "SEL"
                }
            ]
        });
        let terms: ContractTerms = serde_json::from_value(json).expect("terms");
        let structure = terms.contract_structure.expect("structure");
        assert_eq!(structure.len(), 2);
        assert_eq!(
            structure[0].reference_role,
            Some(crate::enums::ContractReferenceRole::FirstLeg)
        );
        assert_eq!(
            structure[0].reference_type,
            Some(crate::enums::ContractReferenceType::Contract)
        );
        let leg1 = structure[0].embedded_contract().expect("leg1 object");
        assert_eq!(leg1.contract_type, ContractType::Pam);
        assert_eq!(leg1.notional_principal, Some(Decimal::from(1000)));
        let leg2 = structure[1].embedded_contract().expect("leg2 object");
        assert_eq!(leg2.contract_role, Some(crate::enums::ContractRole::Rpa));
        assert_eq!(
            structure[1].reference_role,
            Some(crate::enums::ContractReferenceRole::SecondLeg)
        );
        let without = serde_json::from_value::<ContractTerms>(serde_json::json!({
            "contractType": "PAM"
        }))
        .expect("terms without structure");
        assert!(without.contract_structure.is_none());
    }

    #[test]
    fn array_attributes_deserialize_from_testbed_style_json() {
        let json = serde_json::json!({
            "contractType": "LAX",
            "arrayCycleAnchorDateOfPrincipalRedemption": ["2026-01-01T00:00:00", "2027-01-01"],
            "arrayCycleOfPrincipalRedemption": ["P1ML0", "P3ML0"],
            "arrayNextPrincipalRedemptionPayment": ["100", 60],
            "arrayIncreaseDecrease": ["INC", "DEC"],
            "arrayCycleAnchorDateOfInterestPayment": ["2026-01-01T00:00:00"],
            "arrayCycleOfInterestPayment": ["P1ML1"],
            "arrayCycleAnchorDateOfRateReset": ["2026-07-01T00:00:00"],
            "arrayCycleOfRateReset": ["P6ML0"],
            "arrayRate": ["0.05", 0.02],
            "arrayFixedVariable": "F"
        });
        let terms: ContractTerms = serde_json::from_value(json).expect("terms");
        assert_eq!(
            terms.array_cycle_anchor_date_of_principal_redemption,
            Some(vec![
                NaiveDateTime::parse_from_str("2026-01-01T00:00:00", "%Y-%m-%dT%H:%M:%S").unwrap(),
                NaiveDateTime::parse_from_str("2027-01-01T00:00:00", "%Y-%m-%dT%H:%M:%S").unwrap(),
            ])
        );
        assert_eq!(
            terms.array_cycle_of_principal_redemption,
            Some(vec![
                "P1ML0".parse::<Cycle>().unwrap(),
                "P3ML0".parse::<Cycle>().unwrap()
            ])
        );
        assert_eq!(
            terms.array_next_principal_redemption_payment,
            Some(vec![
                Decimal::from_str_exact("100").unwrap(),
                Decimal::from(60)
            ])
        );
        assert_eq!(
            terms.array_increase_decrease,
            Some(vec![
                crate::enums::ArrayIncDec::Inc,
                crate::enums::ArrayIncDec::Dec
            ])
        );
        assert_eq!(
            terms.array_rate,
            Some(vec![
                Decimal::from_str_exact("0.05").unwrap(),
                Decimal::try_from(0.02).unwrap()
            ])
        );
        assert_eq!(
            terms.array_fixed_variable,
            Some(vec![crate::enums::ArrayFixVar::Fixed])
        );
        let presence: Vec<(&str, bool)> = terms
            .presence()
            .into_iter()
            .filter(|(_, set)| *set)
            .collect();
        assert_eq!(presence.len(), 11);
    }

    /// A `contractStructure` object depends on the reference type: a market
    /// object code for `MOC` (option01), a contract identifier for `CID`
    /// (guarantee01), an embedded contract for `CNT` (swaps01).
    #[test]
    fn contract_reference_objects_follow_the_reference_type() {
        use crate::enums::{ContractReferenceRole as Role, ContractReferenceType as Type};
        let terms: ContractTerms = serde_json::from_value(serde_json::json!({
            "contractType": "CEG",
            "contractStructure": [
                {"object": {"marketObjectCode": "AAPL"}, "referenceType": "MOC", "referenceRole": "UDL"},
                {"object": {"contractIdentifier": "loan01"}, "referenceType": "CID", "referenceRole": "COVE"},
                {"object": {"contractType": "PAM", "contractID": "leg"}, "referenceType": "CNT", "referenceRole": "FIL"},
                {"object": null, "referenceRole": "SEL"}
            ]
        }))
        .expect("references parse");
        let s = terms.contract_structure.clone().expect("structure");
        assert_eq!(
            s[0].object,
            Some(ReferenceObject::MarketObjectCode("AAPL".into()))
        );
        assert_eq!(s[0].market_object_code(), Some("AAPL"));
        assert_eq!(s[0].embedded_contract(), None);
        assert_eq!(s[0].contract_identifier(), None);
        assert_eq!(s[0].reference_type, Some(Type::MarketObjectIdentifier));
        assert_eq!(s[1].contract_identifier(), Some("loan01"));
        assert_eq!(s[1].market_object_code(), None);
        assert_eq!(s[1].reference_role, Some(Role::CoveredContract));
        let leg = s[2].embedded_contract().expect("embedded");
        assert_eq!(leg.contract_type, ContractType::Pam);
        assert_eq!(s[2].contract_identifier(), Some("leg"));
        assert_eq!(s[3].object, None);
        assert_eq!(s[3].reference_type, None);
        assert_eq!(
            ContractReference::contract(leg.clone(), Role::FirstLeg),
            s[2]
        );

        // Round trip: identifier objects re-encode in their wire shape.
        let wire = serde_json::to_value(&terms).expect("wire");
        assert_eq!(
            wire["contractStructure"][0],
            serde_json::json!({"object": {"marketObjectCode": "AAPL"}, "referenceType": "MOC", "referenceRole": "UDL"})
        );
        assert_eq!(
            wire["contractStructure"][1]["object"],
            serde_json::json!({"contractIdentifier": "loan01"})
        );
        assert_eq!(
            wire["contractStructure"][3],
            serde_json::json!({"object": null, "referenceRole": "SEL"})
        );
        let back: ContractTerms = serde_json::from_value(wire).expect("round trip");
        assert_eq!(back, terms);

        for bad in [
            serde_json::json!([{"object": {"contractType": "PAM"}, "referenceType": "MOC"}]),
            serde_json::json!([{"object": {"contractIdentifier": 7}, "referenceType": "CID"}]),
            serde_json::json!([{"object": {"marketObjectCode": "X"}, "referenceType": "CNT"}]),
        ] {
            let raw = serde_json::json!({"contractType": "CEG", "contractStructure": bad});
            assert!(
                serde_json::from_value::<ContractTerms>(raw.clone()).is_err(),
                "{raw}"
            );
        }
    }

    /// #44: `arrayFixedVariable` is `Enum[]`, one `F`/`V` per rate segment,
    /// in either the acronym or the description spelling (lax17, lax18).
    #[test]
    fn array_fixed_variable_is_an_array() {
        use crate::enums::ArrayFixVar::{Fixed, Variable};
        let terms: ContractTerms = serde_json::from_value(serde_json::json!({
            "contractType": "LAX",
            "arrayFixedVariable": ["F", "V"]
        }))
        .expect("issue #44 reproduction parses");
        assert_eq!(terms.array_fixed_variable, Some(vec![Fixed, Variable]));
        let testbed: ContractTerms = serde_json::from_value(serde_json::json!({
            "contractType": "LAX",
            "arrayFixedVariable": ["VAR", "VAR", "FIX"]
        }))
        .expect("testbed spelling parses");
        assert_eq!(
            testbed.array_fixed_variable,
            Some(vec![Variable, Variable, Fixed])
        );
        let wire = serde_json::to_value(&terms).expect("wire");
        assert_eq!(wire["arrayFixedVariable"], serde_json::json!(["F", "V"]));
    }

    /// The LAX testbed writes one-segment arrays as bare scalars (lax01..11,
    /// lax16..18); each reads as a one-element array and serializes back
    /// as an array.
    #[test]
    fn bare_scalars_are_one_element_arrays() {
        let terms: ContractTerms = serde_json::from_value(serde_json::json!({
            "contractType": "LAX",
            "arrayCycleAnchorDateOfInterestPayment": "2021-01-01T00:00:00",
            "arrayCycleOfInterestPayment": "P1YL1",
            "arrayCycleAnchorDateOfPrincipalRedemption": "2021-01-01T00:00:00",
            "arrayCycleOfPrincipalRedemption": "P1YL1",
            "arrayNextPrincipalRedemptionPayment": 20,
            "arrayIncreaseDecrease": "DEC",
            "arrayCycleAnchorDateOfRateReset": "2022-01-01",
            "arrayCycleOfRateReset": "P1YL0",
            "arrayRate": "0.06",
            "arrayFixedVariable": "FIX"
        }))
        .expect("singleton arrays parse");
        let t = |s: &str| crate::serde_helpers::parse_timestamp(s).unwrap();
        assert_eq!(
            terms.array_cycle_anchor_date_of_interest_payment,
            Some(vec![t("2021-01-01T00:00:00")])
        );
        assert_eq!(
            terms.array_cycle_of_interest_payment,
            Some(vec![Cycle::parse("P1YL1").unwrap()])
        );
        assert_eq!(
            terms.array_cycle_of_principal_redemption,
            Some(vec![Cycle::parse("P1YL1").unwrap()])
        );
        assert_eq!(
            terms.array_next_principal_redemption_payment,
            Some(vec![Decimal::from(20)])
        );
        assert_eq!(
            terms.array_increase_decrease,
            Some(vec![crate::enums::ArrayIncDec::Dec])
        );
        assert_eq!(
            terms.array_cycle_anchor_date_of_rate_reset,
            Some(vec![t("2022-01-01")])
        );
        assert_eq!(
            terms.array_cycle_of_rate_reset,
            Some(vec![Cycle::parse("P1YL0").unwrap()])
        );
        assert_eq!(terms.array_rate, Some(vec![Decimal::new(6, 2)]));
        assert_eq!(
            terms.array_fixed_variable,
            Some(vec![crate::enums::ArrayFixVar::Fixed])
        );
        let float: ContractTerms = serde_json::from_value(serde_json::json!({
            "contractType": "LAX",
            "arrayNextPrincipalRedemptionPayment": 2.5
        }))
        .expect("float singleton");
        assert_eq!(
            float.array_next_principal_redemption_payment,
            Some(vec![Decimal::new(25, 1)])
        );
        let wire = serde_json::to_value(&terms).expect("wire");
        assert_eq!(
            wire["arrayCycleOfPrincipalRedemption"],
            serde_json::json!(["P1YL1"])
        );
        assert_eq!(
            wire["arrayNextPrincipalRedemptionPayment"],
            serde_json::json!(["20"])
        );
        for bad in [
            serde_json::json!({"contractType": "LAX", "arrayCycleOfInterestPayment": "P1X"}),
            serde_json::json!({"contractType": "LAX", "arrayIncreaseDecrease": "UP"}),
            serde_json::json!({"contractType": "LAX", "arrayRate": "x"}),
            serde_json::json!({"contractType": "LAX", "arrayRate": true}),
            serde_json::json!({"contractType": "LAX", "arrayCycleAnchorDateOfRateReset": "nope"}),
            serde_json::json!({"contractType": "LAX", "arrayIncreaseDecrease": 3}),
        ] {
            assert!(
                serde_json::from_value::<ContractTerms>(bad.clone()).is_err(),
                "{bad}"
            );
        }
    }

    /// The `BCS` boundary terms (dictionary group "Boundary") deserialize,
    /// count in the presence list and round-trip.
    #[test]
    fn boundary_terms_deserialize_and_round_trip() {
        use crate::enums::{BoundaryDirection, BoundaryEffect, BoundaryLeg};
        let terms: ContractTerms = serde_json::from_value(serde_json::json!({
            "contractType": "BCS",
            "boundaryValue": "120",
            "boundaryDirection": "INCR",
            "boundaryEffect": "INSEL",
            "boundaryLegInitiallyActive": "Null",
            "boundaryMonitoringAnchorDate": "2026-01-01",
            "boundaryMonitoringCycle": "P1ML0",
            "boundaryMonitoringEndDate": "2026-12-01T00:00:00"
        }))
        .expect("boundary terms parse");
        assert_eq!(terms.boundary_value, Some(Decimal::from(120)));
        assert_eq!(terms.boundary_direction, Some(BoundaryDirection::FromBelow));
        assert_eq!(
            terms.boundary_effect,
            Some(BoundaryEffect::KnockInSecondLeg)
        );
        assert_eq!(terms.boundary_leg_initially_active, Some(BoundaryLeg::Null));
        assert_eq!(
            terms.boundary_monitoring_cycle,
            Some(Cycle::parse("P1ML0").unwrap())
        );
        let set = terms.presence().into_iter().filter(|(_, s)| *s).count();
        // contractType plus the seven boundary terms.
        assert_eq!(set, 8);
        let wire = serde_json::to_value(&terms).expect("wire");
        let back: ContractTerms = serde_json::from_value(wire).expect("round trip");
        assert_eq!(back, terms);
    }

    #[test]
    fn array_attributes_default_to_none_and_skip_serialization() {
        let terms: ContractTerms =
            serde_json::from_value(serde_json::json!({"contractType": "PAM"})).expect("terms");
        assert!(terms
            .array_cycle_anchor_date_of_principal_redemption
            .is_none());
        assert!(terms.array_next_principal_redemption_payment.is_none());
        assert!(terms.array_fixed_variable.is_none());
        let wire = serde_json::to_value(&terms).expect("wire");
        assert!(wire.get("arrayRate").is_none());
        assert!(wire.get("arrayIncreaseDecrease").is_none());
    }
}
