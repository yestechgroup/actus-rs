//! Contract parameter form specifications: which dictionary attributes to
//! show per contract type, with labels, input kinds, defaults and select
//! options, plus the mapping from form values to contract terms JSON.
//!
//! Shared by the SSR state builder (server render) and the browser client
//! (via the WASM bindings) so both build identical terms from the same
//! form. Values are strings: decimal strings for numbers, `YYYY-MM-DD` for
//! dates, dictionary tokens for selects; an empty value means "unset" and
//! the attribute is omitted from the terms.

use std::collections::BTreeMap;

use actus_model::ContractType;
use serde::Serialize;

/// Start date of generated example terms when the values carry no deal or
/// status date. A `const` so an invalid date would fail to compile.
const DEFAULT_START: chrono::NaiveDate = match chrono::NaiveDate::from_ymd_opt(2026, 1, 1) {
    Some(date) => date,
    // INVARIANT: evaluated at compile time, so this arm cannot run.
    None => panic!("2026-01-01 is a valid date"),
};

/// Input kind of a numeric parameter field.
pub const KIND_NUMBER: &str = "number";
/// Input kind of a date parameter field.
pub const KIND_DATE: &str = "date";
/// Input kind of a parameter field chosen from a fixed list of options.
pub const KIND_SELECT: &str = "select";
/// Input kind of a free-text parameter field.
pub const KIND_TEXT: &str = "text";

/// One parameter field of a contract type's form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamSpec {
    /// Dictionary identifier of the attribute (the terms JSON key), or a
    /// virtual key such as `leg1.notionalPrincipal` for composed contracts.
    pub key: String,
    /// Display label, e.g. `Notional (NT)`.
    pub label: String,
    /// Input kind: `number` | `date` | `select` | `text`.
    pub kind: String,
    /// Default value as a string.
    pub value: String,
    /// `step` attribute of number inputs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// Options of select inputs, each with a friendly English label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<OptionChoice>>,
}

/// One selectable option: the raw terms value plus its display label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionChoice {
    /// The value written into the terms JSON.
    pub value: String,
    /// The human-facing label, e.g. `Quarterly` for `P3ML0`.
    pub label: String,
}

const CYCLE_OPTIONS: [&str; 5] = ["P1ML0", "P3ML0", "P6ML0", "P1YL0", "P2YL0"];
const DAY_COUNT_OPTIONS: [&str; 6] = ["30E360", "A365", "AA", "A360", "30E360ISDA", "28E336"];
const ROLE_OPTIONS: [&str; 8] = ["RPA", "RPL", "RFL", "PFL", "RF", "PF", "BUY", "SEL"];
const CURRENCY_OPTIONS: [&str; 5] = ["USD", "EUR", "GBP", "JPY", "CHF"];

/// English label of a coded option value (cycles, day counts, roles,
/// currencies, fee bases, option types). Unknown values pass through.
#[must_use]
pub fn friendly_option_label(value: &str) -> String {
    match value {
        // Day count conventions.
        "30E360" => "30E/360".into(),
        "A365" => "Act/365".into(),
        "AA" => "Act/Act".into(),
        "A360" => "Act/360".into(),
        "30E360ISDA" => "30E/360 ISDA".into(),
        "28E336" => "28E/336".into(),
        // Contract roles: the sign convention matters to the user.
        "RPA" => "Lender (+)".into(),
        "RPL" => "Borrower (\u{2212})".into(),
        "RFL" => "Receive leg (+)".into(),
        "PFL" => "Pay leg (\u{2212})".into(),
        "RF" => "Receive (+)".into(),
        "PF" => "Pay (\u{2212})".into(),
        "BUY" => "Buy protection (+)".into(),
        "SEL" => "Sell protection (\u{2212})".into(),
        "LG" => "Long (+)".into(),
        "ST" => "Short (\u{2212})".into(),
        // Fee basis.
        "N" => "On notional".into(),
        "A" => "Absolute amount".into(),
        // Option types.
        "C" => "Call".into(),
        "P" => "Put".into(),
        "CP" => "Call or put".into(),
        // Currencies.
        "USD" => "USD \u{b7} US dollar".into(),
        "EUR" => "EUR \u{b7} Euro".into(),
        "GBP" => "GBP \u{b7} Pound sterling".into(),
        "JPY" => "JPY \u{b7} Japanese yen".into(),
        "CHF" => "CHF \u{b7} Swiss franc".into(),
        other => cycle_label(other).unwrap_or_else(|| other.to_string()),
    }
}

/// `P<n><D|W|M|Y>` (with optional stub/index suffix, e.g. `P1ML0`) as English.
fn cycle_label(value: &str) -> Option<String> {
    let no_index = value
        .strip_suffix(|c: char| c.is_ascii_digit())
        .unwrap_or(value);
    let core = no_index.strip_suffix(['L', 'R', 'U']).unwrap_or(no_index);
    let body = core.strip_prefix('P')?;
    let split = body
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(body.len());
    let (digits, rest) = body.split_at(split);
    if digits.is_empty() || rest.len() != 1 {
        return None;
    }
    let unit = rest.chars().next()?;
    let n: u32 = digits.parse().ok()?;
    let unit_name = match unit {
        'D' => "day",
        'W' => "week",
        'M' => "month",
        'Y' => "year",
        _ => return None,
    };
    let special = match (unit, n) {
        ('D', 1) => Some("Daily"),
        ('W', 1) => Some("Weekly"),
        ('M', 1) => Some("Monthly"),
        ('M', 3) => Some("Quarterly"),
        ('M', 6) => Some("Semiannual"),
        ('Y', 1) => Some("Annual"),
        ('Y', 2) => Some("Every 2 years"),
        ('Y', 3) => Some("Every 3 years"),
        ('Y', 5) => Some("Every 5 years"),
        ('Y', 10) => Some("Every 10 years"),
        _ => None,
    };
    Some(
        special
            .map(String::from)
            .unwrap_or_else(|| format!("Every {n} {unit_name}s")),
    )
}

fn choice(value: &str) -> OptionChoice {
    OptionChoice {
        value: value.to_string(),
        label: friendly_option_label(value),
    }
}

fn spec(key: &str, label: &str, kind: &str, value: &str) -> ParamSpec {
    ParamSpec {
        key: key.to_string(),
        label: label.to_string(),
        kind: kind.to_string(),
        value: value.to_string(),
        step: None,
        options: None,
    }
}

fn number(key: &str, label: &str, value: &str, step: &str) -> ParamSpec {
    let mut s = spec(key, label, KIND_NUMBER, value);
    s.step = Some(step.to_string());
    s
}

fn date(key: &str, label: &str, value: &str) -> ParamSpec {
    spec(key, label, KIND_DATE, value)
}

fn select(key: &str, label: &str, value: &str, options: &[&str]) -> ParamSpec {
    let mut s = spec(key, label, KIND_SELECT, value);
    s.options = Some(options.iter().map(|o| choice(o)).collect());
    s
}

fn cycle(key: &str, label: &str, value: &str) -> ParamSpec {
    select(key, label, value, &CYCLE_OPTIONS)
}

/// The default field of one dictionary attribute, if it has a sensible
/// web-form rendering. Drives every form field, including the required
/// attributes a type's authored list leaves out.
#[must_use]
pub fn field_default(identifier: &str) -> Option<ParamSpec> {
    let field = match identifier {
        "contractRole" => select(identifier, "Contract Role (CNTRL)", "RPA", &ROLE_OPTIONS),
        "marketObjectCodeOfRateReset" => spec(
            identifier,
            "Rate Reset Market Object (RRMO)",
            KIND_TEXT,
            "ADR-MKT",
        ),
        "marketObjectCodeOfScalingIndex" => spec(
            identifier,
            "Scaling Index Market Object (SCMO)",
            KIND_TEXT,
            "",
        ),
        "marketObjectCode" => spec(identifier, "Market Object Code (MOC)", KIND_TEXT, "GOLD"),
        // Non-standard attributes (SI-058): labelled so, never as ACTUS terms.
        "valuationCap" => number(
            identifier,
            "Valuation Cap (VCAP, non-standard)",
            "10000000",
            "100000",
        ),
        "discountRate" => number(
            identifier,
            "Discount Rate (DSCR, non-standard)",
            "0.2",
            "0.05",
        ),
        "capitalization" => number(
            identifier,
            "Capitalization in Shares (CAPZ, non-standard)",
            "9000000",
            "1000",
        ),
        "postMoney" => select(
            identifier,
            "Cap Basis (PMNY, non-standard)",
            "true",
            &["true", "false"],
        ),
        "currency" => select(identifier, "Currency (CUR)", "USD", &CURRENCY_OPTIONS),
        "currency2" => select(identifier, "Currency 2 (CUR2)", "EUR", &CURRENCY_OPTIONS),
        "dayCountConvention" => select(identifier, "Day Count (DCC)", "30E360", &DAY_COUNT_OPTIONS),
        "notionalPrincipal" => number(identifier, "Notional (NT)", "1000000", "1000"),
        "notionalPrincipal2" => number(identifier, "Notional 2 (NT2)", "920000", "1000"),
        "nominalInterestRate" => number(identifier, "Interest Rate (IPNR)", "0.05", "0.001"),
        "nominalInterestRate2" => number(identifier, "Interest Rate 2 (IPNR2)", "0.025", "0.001"),
        "nextPrincipalRedemptionPayment" => {
            number(identifier, "Principal Payment (PRNXT)", "100000", "1000")
        }
        "premiumDiscountAtIED" => number(identifier, "Premium / Discount (PDIED)", "0", "1"),
        "feeRate" => number(identifier, "Fee Rate (FER)", "0.005", "0.001"),
        "feeBasis" => select(identifier, "Fee Basis (FEB)", "N", &["N", "A"]),
        "nextDividendPaymentAmount" => number(identifier, "Dividend Amount (DVNP)", "2.5", "0.1"),
        "penaltyRate" => number(identifier, "Penalty Rate (PTR)", "0.01", "0.001"),
        "rateMultiplier" => number(identifier, "Rate Multiplier (RRMLT)", "1", "0.1"),
        "rateSpread" => number(identifier, "Rate Spread (RRSP)", "0", "0.001"),
        "periodCap" => number(identifier, "Period Cap (RRPC)", "0", "0.001"),
        "periodFloor" => number(identifier, "Period Floor (RRPF)", "0", "0.001"),
        "lifeCap" => number(identifier, "Life Cap (RRLC)", "0", "0.001"),
        "lifeFloor" => number(identifier, "Life Floor (RRLF)", "0", "0.001"),
        "coverageOfCreditEnhancement" => number(identifier, "Coverage Ratio (CECVR)", "1.2", "0.1"),
        "creditEventTypeCovered" => select(
            identifier,
            "Credit Event Covered (CETC)",
            "DF",
            &["DL", "DQ", "DF"],
        ),
        "guaranteedExposure" => select(
            identifier,
            "Guaranteed Exposure (CEGE)",
            "NO",
            &["NO", "NI", "MV"],
        ),
        "optionType" => select(identifier, "Option Type (OPTP)", "C", &["C", "P"]),
        "optionStrike1" => number(identifier, "Strike Price (OPS1)", "100", "0.1"),
        "optionExerciseType" => select(identifier, "Exercise Type (OPXT)", "E", &["E"]),
        "optionExerciseEndDate" => date(identifier, "Exercise End Date (OPXED)", "2026-12-31"),
        "exerciseAmount" => number(identifier, "Exercise Amount (XA)", "10", "0.1"),
        "futuresPrice" => number(identifier, "Forward Price (PFUT)", "100", "0.1"),
        "priceAtPurchaseDate" => number(identifier, "Purchase Price (PPRD)", "75.5", "0.1"),
        "priceAtTerminationDate" => number(identifier, "Termination Price (PPTD)", "80", "0.1"),
        "quantity" => number(identifier, "Quantity (QNTR)", "1000", "1"),
        "unit" => spec(identifier, "Unit (UNT)", KIND_TEXT, "ONC"),
        "deliverySettlement" => select(identifier, "Delivery / Settlement (DS)", "D", &["D", "S"]),
        "contractDealDate" => date(identifier, "Deal Date (CD)", "2025-12-30"),
        "statusDate" => date(identifier, "Status Date (STD)", "2026-01-01"),
        "initialExchangeDate" => date(identifier, "Initial Exchange (IED)", "2026-01-01"),
        "maturityDate" => date(identifier, "Maturity (MD)", "2031-01-01"),
        "exerciseDate" => date(identifier, "Exercise Date (XD)", "2026-07-01"),
        "settlementDate" => date(identifier, "Settlement Date (STD)", "2026-07-01"),
        "purchaseDate" => date(identifier, "Purchase Date (PRD)", "2026-01-15"),
        "terminationDate" => date(identifier, "Termination Date (TD)", "2026-07-01"),
        "capitalizationEndDate" => date(identifier, "Capitalization End (IPCED)", "2026-07-01"),
        "cycleAnchorDateOfInterestPayment" => {
            date(identifier, "Interest Anchor (IPANX)", "2027-01-01")
        }
        "cycleAnchorDateOfPrincipalRedemption" => {
            date(identifier, "Principal Anchor (PRANX)", "2027-01-01")
        }
        "cycleAnchorDateOfRateReset" => date(identifier, "Rate Reset Anchor (RRANX)", ""),
        "cycleAnchorDateOfScalingIndex" => date(identifier, "Scaling Anchor (SCANX)", "2027-01-01"),
        "cycleAnchorDateOfFee" => date(identifier, "Fee Anchor (FEANX)", "2027-01-01"),
        "cycleAnchorDateOfDividend" => date(identifier, "Dividend Anchor (DVANX)", "2026-04-01"),
        "cycleAnchorDateOfOptionality" => {
            date(identifier, "Optionality Anchor (OPANX)", "2027-01-01")
        }
        "cycleOfInterestPayment" => cycle(identifier, "Interest Cycle (IPCL)", "P1YL0"),
        "cycleOfPrincipalRedemption" => cycle(identifier, "Principal Cycle (PRCL)", "P1YL0"),
        "cycleOfRateReset" => cycle(identifier, "Rate Reset Cycle (RRCL)", ""),
        "cycleOfScalingIndex" => cycle(identifier, "Scaling Cycle (SCCL)", "P1YL0"),
        "cycleOfFee" => cycle(identifier, "Fee Cycle (FECL)", "P3ML0"),
        "cycleOfDividend" => cycle(identifier, "Dividend Cycle (DVCL)", "P3ML0"),
        "cycleOfOptionality" => cycle(identifier, "Optionality Cycle (OPCL)", "P1YL0"),
        // LAX array schedules: one segment per comma-separated value.
        "arrayNextPrincipalRedemptionPayment" => spec(
            identifier,
            "Principal Payments (ARPRNXT)",
            KIND_TEXT,
            "100000",
        ),
        "arrayIncreaseDecrease" => select(
            identifier,
            "Increase / Decrease (ARINCDEC)",
            "DEC",
            &["DEC", "INC"],
        ),
        "arrayCycleOfPrincipalRedemption" => {
            cycle(identifier, "Principal Cycles (ARPRCL)", "P1YL0")
        }
        "arrayCycleAnchorDateOfPrincipalRedemption" => {
            date(identifier, "Principal Anchors (ARPRANX)", "2027-01-01")
        }
        "arrayCycleOfInterestPayment" => cycle(identifier, "Interest Cycles (ARIPCL)", "P1YL0"),
        "arrayCycleAnchorDateOfInterestPayment" => {
            date(identifier, "Interest Anchors (ARIPANX)", "2027-01-01")
        }
        "xDayNotice" => date(identifier, "Notice Day (XDN)", "2026-04-01"),
        "prepaymentEffect" => select(identifier, "Prepayment Effect (PYE)", "N", &["N", "A", "M"]),
        "marketValueObserved" => {
            number(identifier, "Market Value Observed (MVO)", "1000000", "1000")
        }
        "boundaryValue" => number(identifier, "Boundary Value (BV)", "120", "1"),
        "boundaryDirection" => select(
            identifier,
            "Boundary Direction (BDR)",
            "INCR",
            &["INCR", "DECR"],
        ),
        "boundaryEffect" => select(
            identifier,
            "Boundary Effect (BEF)",
            "INSEL",
            &["INFIL", "INSEL", "OUT"],
        ),
        "boundaryLegInitiallyActive" => select(
            identifier,
            "Leg Initially Active (BLIA)",
            "FIL",
            &["FIL", "SEL", "Null"],
        ),
        "boundaryMonitoringAnchorDate" => {
            date(identifier, "Monitoring Anchor (BMANX)", "2026-04-01")
        }
        "boundaryMonitoringCycle" => cycle(identifier, "Monitoring Cycle (BMCL)", "P3ML0"),
        "boundaryMonitoringEndDate" => date(identifier, "Monitoring End (BMED)", "2030-10-01"),
        _ => return None,
    };
    Some(field)
}

/// Ordered dictionary identifiers of the authored parameter list of every
/// contract type, mirroring the issue #1 prototype's per-type forms
/// (extended with the attributes the engines and validator actually need).
fn authored_order(acronym: ContractType) -> Vec<&'static str> {
    use ContractType::*;
    match acronym {
        Pam => [
            "contractRole",
            "notionalPrincipal",
            "nominalInterestRate",
            "dayCountConvention",
            "cycleOfInterestPayment",
            "cycleAnchorDateOfInterestPayment",
            "initialExchangeDate",
            "maturityDate",
            "marketObjectCodeOfRateReset",
            "cycleOfRateReset",
            "cycleAnchorDateOfRateReset",
            "premiumDiscountAtIED",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Lam => [
            "contractRole",
            "notionalPrincipal",
            "nominalInterestRate",
            "dayCountConvention",
            "nextPrincipalRedemptionPayment",
            "cycleOfPrincipalRedemption",
            "cycleAnchorDateOfPrincipalRedemption",
            "cycleOfInterestPayment",
            "cycleAnchorDateOfInterestPayment",
            "initialExchangeDate",
            "maturityDate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Nam => [
            "contractRole",
            "notionalPrincipal",
            "nominalInterestRate",
            "dayCountConvention",
            "rateSpread",
            "marketObjectCodeOfRateReset",
            "nextPrincipalRedemptionPayment",
            "cycleOfPrincipalRedemption",
            "cycleAnchorDateOfPrincipalRedemption",
            "cycleOfInterestPayment",
            "cycleAnchorDateOfInterestPayment",
            "initialExchangeDate",
            "maturityDate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Ann => [
            "contractRole",
            "notionalPrincipal",
            "nominalInterestRate",
            "dayCountConvention",
            "nextPrincipalRedemptionPayment",
            "cycleOfPrincipalRedemption",
            "cycleAnchorDateOfPrincipalRedemption",
            "cycleOfInterestPayment",
            "cycleAnchorDateOfInterestPayment",
            "initialExchangeDate",
            "maturityDate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Csh => [
            "contractRole",
            "notionalPrincipal",
            "currency",
            "statusDate",
        ]
        .to_vec(),
        Clm => [
            "contractRole",
            "notionalPrincipal",
            "nominalInterestRate",
            "dayCountConvention",
            "cycleOfInterestPayment",
            "cycleAnchorDateOfInterestPayment",
            "initialExchangeDate",
            "maturityDate",
            "xDayNotice",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Swaps => [
            "contractRole",
            "leg1.notionalPrincipal",
            "leg1.nominalInterestRate",
            "leg2.notionalPrincipal",
            "leg2.nominalInterestRate",
            "deliverySettlement",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Cec => [
            "contractRole",
            "covered.notionalPrincipal",
            "covered.nominalInterestRate",
            "coverageOfCreditEnhancement",
            "creditEventTypeCovered",
            "guaranteedExposure",
            "collateral.quantity",
            "collateral.marketObjectCode",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Lax => [
            "contractRole",
            "notionalPrincipal",
            "nominalInterestRate",
            "dayCountConvention",
            "arrayNextPrincipalRedemptionPayment",
            "arrayIncreaseDecrease",
            "arrayCycleOfPrincipalRedemption",
            "arrayCycleAnchorDateOfPrincipalRedemption",
            "arrayCycleOfInterestPayment",
            "arrayCycleAnchorDateOfInterestPayment",
            "initialExchangeDate",
            "maturityDate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Ump => [
            "contractRole",
            "notionalPrincipal",
            "nominalInterestRate",
            "dayCountConvention",
            "cycleOfInterestPayment",
            "cycleAnchorDateOfInterestPayment",
            "initialExchangeDate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Stk => [
            "contractRole",
            "quantity",
            "priceAtPurchaseDate",
            "purchaseDate",
            "nextDividendPaymentAmount",
            "cycleOfDividend",
            "cycleAnchorDateOfDividend",
            "priceAtTerminationDate",
            "terminationDate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Com => [
            "contractRole",
            "quantity",
            "unit",
            "priceAtPurchaseDate",
            "purchaseDate",
            "priceAtTerminationDate",
            "terminationDate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Fxout => [
            "contractRole",
            "notionalPrincipal",
            "currency",
            "notionalPrincipal2",
            "currency2",
            "deliverySettlement",
            "maturityDate",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Swppv => [
            "contractRole",
            "notionalPrincipal",
            "nominalInterestRate",
            "nominalInterestRate2",
            "marketObjectCodeOfRateReset",
            "cycleAnchorDateOfRateReset",
            "dayCountConvention",
            "cycleOfInterestPayment",
            "cycleAnchorDateOfInterestPayment",
            "initialExchangeDate",
            "maturityDate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Capfl => [
            "contractRole",
            "lifeCap",
            "lifeFloor",
            "underlying.notionalPrincipal",
            "underlying.nominalInterestRate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Optns => [
            "contractRole",
            "optionType",
            "optionStrike1",
            "underlying.marketObjectCode",
            "optionExerciseType",
            "optionExerciseEndDate",
            "exerciseAmount",
            "maturityDate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Futur => [
            "contractRole",
            "futuresPrice",
            "underlying.marketObjectCode",
            "exerciseAmount",
            "maturityDate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Ceg => [
            "contractRole",
            "covered.notionalPrincipal",
            "covered.nominalInterestRate",
            "coverageOfCreditEnhancement",
            "creditEventTypeCovered",
            "guaranteedExposure",
            "feeRate",
            "feeBasis",
            "cycleOfFee",
            "cycleAnchorDateOfFee",
            "maturityDate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Bcs => [
            "contractRole",
            "marketObjectCode",
            "boundaryValue",
            "boundaryDirection",
            "boundaryEffect",
            "boundaryLegInitiallyActive",
            "boundaryMonitoringAnchorDate",
            "boundaryMonitoringCycle",
            "boundaryMonitoringEndDate",
            "leg1.notionalPrincipal",
            "leg1.nominalInterestRate",
            "leg2.notionalPrincipal",
            "leg2.nominalInterestRate",
            "purchaseDate",
            "priceAtPurchaseDate",
            "maturityDate",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Cdswp => [
            "contractRole",
            "notionalPrincipal",
            "feeRate",
            "cycleOfFee",
            "cycleAnchorDateOfFee",
            "coverageOfCreditEnhancement",
            "creditEventTypeCovered",
            "covered.notionalPrincipal",
            "covered.nominalInterestRate",
            "maturityDate",
            "dayCountConvention",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Mar => [
            "contractRole",
            "notionalPrincipal",
            "marketValueObserved",
            "coverageOfCreditEnhancement",
            "boundaryValue",
            "boundaryMonitoringAnchorDate",
            "boundaryMonitoringCycle",
            "boundaryMonitoringEndDate",
            "covered.marketObjectCode",
            "maturityDate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Bndcp => [
            "contractRole",
            "optionType",
            "optionExerciseType",
            "optionStrike1",
            "optionExerciseEndDate",
            "exerciseDate",
            "covered.notionalPrincipal",
            "covered.nominalInterestRate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Pbn => [
            "contractRole",
            "notionalPrincipal",
            "nominalInterestRate",
            "dayCountConvention",
            "cycleOfInterestPayment",
            "cycleAnchorDateOfInterestPayment",
            "initialExchangeDate",
            "terminationDate",
            "priceAtTerminationDate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Anx | Nax => {
            let mut order = vec![
                "contractRole",
                "notionalPrincipal",
                "nominalInterestRate",
                "dayCountConvention",
            ];
            if acronym == Nax {
                order.push("arrayNextPrincipalRedemptionPayment");
            }
            order.extend([
                "arrayIncreaseDecrease",
                "arrayCycleOfPrincipalRedemption",
                "arrayCycleAnchorDateOfPrincipalRedemption",
                "arrayCycleOfInterestPayment",
                "arrayCycleAnchorDateOfInterestPayment",
                "initialExchangeDate",
                "maturityDate",
                "currency",
                "contractDealDate",
                "statusDate",
            ]);
            order
        }
        Rep => [
            "contractRole",
            "notionalPrincipal",
            "nominalInterestRate",
            "dayCountConvention",
            "initialExchangeDate",
            "maturityDate",
            "coverageOfCreditEnhancement",
            "boundaryValue",
            "boundaryMonitoringAnchorDate",
            "boundaryMonitoringCycle",
            "collateral.marketObjectCode",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Trswp => [
            "contractRole",
            "notionalPrincipal",
            "deliverySettlement",
            "covered.notionalPrincipal",
            "covered.nominalInterestRate",
            "underlying.marketObjectCode",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Clnte => [
            "contractRole",
            "coverageOfCreditEnhancement",
            "creditEventTypeCovered",
            "covered.notionalPrincipal",
            "covered.nominalInterestRate",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Safe => [
            "contractRole",
            "notionalPrincipal",
            "initialExchangeDate",
            "valuationCap",
            "postMoney",
            "capitalization",
            "discountRate",
            "marketObjectCode",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Ecn => [
            "contractRole",
            "notionalPrincipal",
            "nominalInterestRate",
            "dayCountConvention",
            "initialExchangeDate",
            "maturityDate",
            "valuationCap",
            "postMoney",
            "capitalization",
            "discountRate",
            "marketObjectCode",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
        Bndwr => [
            "contractRole",
            "covered.notionalPrincipal",
            "covered.nominalInterestRate",
            "warrant.quantity",
            "warrant.optionStrike1",
            "warrant.exerciseAmount",
            "warrant.maturityDate",
            "underlying.marketObjectCode",
            "currency",
            "contractDealDate",
            "statusDate",
        ]
        .to_vec(),
    }
}

/// Whether the form builds the type's `contractStructure` from virtual
/// `group.attribute` keys instead of offering it as a field.
fn is_composed(contract_type: ContractType) -> bool {
    matches!(
        contract_type,
        ContractType::Swaps
            | ContractType::Capfl
            | ContractType::Optns
            | ContractType::Futur
            | ContractType::Cec
            | ContractType::Ceg
            | ContractType::Bcs
            | ContractType::Cdswp
            | ContractType::Mar
            | ContractType::Bndcp
            | ContractType::Bndwr
            | ContractType::Clnte
            | ContractType::Rep
            | ContractType::Trswp
    )
}

/// Per-type default values that differ from the shared [`field_default`]
/// ones, so that each default contract evaluates to a meaningful stream.
fn type_overrides(contract_type: ContractType) -> &'static [(&'static str, &'static str)] {
    use ContractType::*;
    match contract_type {
        // The parent swap role: RFL receives the first (fixed) leg.
        Swaps => &[("contractRole", "RFL")],
        // No reset before maturity: the floating leg runs at IPNR2 until the
        // user moves the anchor and supplies rate observations.
        Swppv => &[
            ("contractRole", "RFL"),
            ("maturityDate", "2028-01-01"),
            ("cycleAnchorDateOfRateReset", "2028-01-01"),
        ],
        // Events at the status date are not observed: start after it.
        Ump => &[("initialExchangeDate", "2026-01-15")],
        Fxout => &[
            ("currency", "EUR"),
            ("currency2", "USD"),
            ("maturityDate", "2026-07-15"),
        ],
        Capfl => &[("lifeCap", "0.06"), ("lifeFloor", "0.02")],
        Optns | Futur => &[
            ("maturityDate", "2026-12-31"),
            ("underlying.marketObjectCode", "EQ-ABC"),
        ],
        Ceg => &[
            ("contractRole", "BUY"),
            ("maturityDate", "2027-01-01"),
            ("cycleAnchorDateOfFee", "2026-04-01"),
        ],
        Bcs => &[
            ("contractRole", "BUY"),
            ("marketObjectCode", "IDX"),
            ("priceAtPurchaseDate", "1000"),
        ],
        Cdswp => &[
            ("contractRole", "BUY"),
            ("notionalPrincipal", "10000000"),
            ("feeRate", "0.01"),
            ("cycleAnchorDateOfFee", "2026-04-01"),
            ("coverageOfCreditEnhancement", "1"),
        ],
        Mar => &[
            ("notionalPrincipal", "50000"),
            ("coverageOfCreditEnhancement", "1"),
            ("boundaryValue", "10000"),
            ("boundaryMonitoringAnchorDate", "2026-01-31"),
            ("boundaryMonitoringCycle", "P1ML0"),
            ("boundaryMonitoringEndDate", "2026-12-31"),
            ("maturityDate", "2026-12-31"),
        ],
        // A par call on the 2028-01-01 coupon date of the five-year bond.
        Bndcp => &[
            ("optionExerciseType", "B"),
            ("optionStrike1", "1"),
            ("optionExerciseEndDate", "2030-01-01"),
            ("exerciseDate", "2028-01-01"),
        ],
        // Coupons run to the default ten-year horizon; no termination.
        Pbn => &[
            ("cycleOfInterestPayment", "P1YL0"),
            ("terminationDate", ""),
            ("priceAtTerminationDate", ""),
        ],
        // A six-month repo at 102% collateral, margined monthly.
        Rep => &[
            ("maturityDate", "2026-07-01"),
            ("coverageOfCreditEnhancement", "1.02"),
            ("boundaryValue", "10000"),
            ("boundaryMonitoringAnchorDate", "2026-01-31"),
            ("boundaryMonitoringCycle", "P1ML0"),
            ("collateral.marketObjectCode", "BOND-X"),
        ],
        Trswp => &[
            ("deliverySettlement", "S"),
            ("underlying.marketObjectCode", "EQ-TR"),
        ],
        // The holder loses 60% of the notional at a credit event.
        Clnte => &[("coverageOfCreditEnhancement", "0.6")],
        // A 1M post-money SAFE with a cap price of 1 (10M cap, 9M shares)
        // and a 20% discount; it converts at an observed CNV.
        Safe => &[("marketObjectCode", "ACME-PREF")],
        // A two-year 8% note: 1.08M after one year converts at a cap price
        // of 1 (11.08M post-money cap, 10M shares).
        Ecn => &[
            ("nominalInterestRate", "0.08"),
            ("maturityDate", "2028-01-01"),
            ("valuationCap", "11080000"),
            ("capitalization", "10000000"),
            ("marketObjectCode", "ACME-PREF"),
        ],
        // A payment below the 1,000,000 x 5% interest: the notional grows.
        Nax => &[("arrayNextPrincipalRedemptionPayment", "40000")],
        // 1,000 warrants on EQ-ABC expiring after one year; without a price
        // observation each settles at the exercise amount.
        Bndwr => &[
            ("warrant.optionStrike1", "50"),
            ("warrant.maturityDate", "2026-12-31"),
            ("underlying.marketObjectCode", "EQ-ABC"),
        ],
        _ => &[],
    }
}

/// Per-type labels that differ from the shared [`field_default`] ones: the
/// preview types read existing dictionary terms in their own sense
/// (SI-031, SI-032).
fn type_labels(contract_type: ContractType) -> &'static [(&'static str, &'static str)] {
    use ContractType::*;
    match contract_type {
        Bcs => &[("marketObjectCode", "Underlying Market Object (MOC)")],
        Cdswp => &[
            ("notionalPrincipal", "Protected Notional (NT)"),
            ("feeRate", "Premium Rate (FER)"),
            ("cycleOfFee", "Premium Cycle (FECL)"),
            ("cycleAnchorDateOfFee", "Premium Anchor (FEANX)"),
        ],
        Mar => &[
            ("notionalPrincipal", "Initial Margin (NT)"),
            ("boundaryValue", "Minimum Transfer Amount (BV)"),
            ("boundaryMonitoringAnchorDate", "Margining Anchor (BMANX)"),
            ("boundaryMonitoringCycle", "Margining Cycle (BMCL)"),
            ("boundaryMonitoringEndDate", "Margining End (BMED)"),
        ],
        Bndcp => &[
            ("optionType", "Call (issuer) / Put (holder) (OPTP)"),
            ("optionStrike1", "Redemption Price per Notional (OPS1)"),
            ("exerciseDate", "Exercised On (XD)"),
            ("covered.notionalPrincipal", "Bond Notional"),
            ("covered.nominalInterestRate", "Bond Coupon Rate"),
        ],
        Rep => &[
            ("notionalPrincipal", "Purchase Price (NT)"),
            ("nominalInterestRate", "Repo Rate (IPNR)"),
            ("maturityDate", "Repurchase Date (MD)"),
            ("coverageOfCreditEnhancement", "Collateral Ratio (CECV)"),
            ("boundaryValue", "Minimum Transfer Amount (BV)"),
            ("boundaryMonitoringAnchorDate", "Margining Anchor (BMANX)"),
            ("boundaryMonitoringCycle", "Margining Cycle (BMCL)"),
            (
                "collateral.marketObjectCode",
                "Collateral Value Market Object",
            ),
        ],
        Trswp => &[
            ("notionalPrincipal", "Return Notional (NT)"),
            ("covered.notionalPrincipal", "Funding Notional"),
            ("covered.nominalInterestRate", "Funding Rate"),
            ("underlying.marketObjectCode", "Total Return Index"),
        ],
        Clnte => &[
            ("coverageOfCreditEnhancement", "Protected Share (CECV)"),
            ("covered.notionalPrincipal", "Note Notional"),
            ("covered.nominalInterestRate", "Note Coupon Rate"),
        ],
        Bndwr => &[
            ("covered.notionalPrincipal", "Bond Notional"),
            ("covered.nominalInterestRate", "Bond Coupon Rate"),
        ],
        Nax => &[(
            "arrayNextPrincipalRedemptionPayment",
            "Fixed Payments (ARPRNXT)",
        )],
        Safe => &[
            ("notionalPrincipal", "Purchase Amount (NT)"),
            ("initialExchangeDate", "Signing Date (IED)"),
            ("marketObjectCode", "Shares Delivered (MOC)"),
        ],
        Ecn => &[
            ("notionalPrincipal", "Principal (NT)"),
            ("marketObjectCode", "Shares Delivered (MOC)"),
        ],
        _ => &[],
    }
}

/// Per-type select options that differ from the shared [`field_default`]
/// ones: BNDCP exercises European, Bermudan (on coupon dates) or American
/// (SI-051), where OPTNS supports European exercise only.
fn type_options(
    contract_type: ContractType,
) -> &'static [(&'static str, &'static [(&'static str, &'static str)])] {
    match contract_type {
        ContractType::Bndcp => &[(
            "optionExerciseType",
            &[
                ("E", "European"),
                ("B", "Bermudan (coupon dates)"),
                ("A", "American"),
            ],
        )],
        ContractType::Safe | ContractType::Ecn => &[(
            "postMoney",
            &[("true", "Post-money"), ("false", "Pre-money")],
        )],
        _ => &[],
    }
}

/// The parameter form of one contract type: its authored list (mirroring
/// the issue #1 prototype), completed with every validator-required
/// attribute of its applicability table (the preview tables for CDSWP and
/// MAR, [`actus_model::interpreted`]).
#[must_use]
pub fn param_specs(contract_type: ContractType) -> Vec<ParamSpec> {
    let tables = actus_model::interpreted::tables(contract_type);
    let mut specs: Vec<ParamSpec> = Vec::new();
    for key in authored_order(contract_type) {
        if let Some(spec) = param_spec_for_key(key) {
            specs.push(spec);
        }
    }
    // Ensure every validator-required attribute is on the form, even
    // dictionary gaps without a curated default (rendered as text).
    // Composed contracts provide `contractStructure` virtually.
    for required in tables.base_required {
        if is_composed(contract_type) && *required == "contractStructure" {
            continue;
        }
        if !specs.iter().any(|s| s.key == *required) {
            let synthesized = spec(required, required, KIND_TEXT, "");
            specs.push(field_default(required).unwrap_or(synthesized));
        }
    }
    for (key, value) in type_overrides(contract_type) {
        for s in &mut specs {
            if s.key == *key {
                s.value = (*value).to_string();
            }
        }
    }
    for (key, label) in type_labels(contract_type) {
        for s in &mut specs {
            if s.key == *key {
                s.label = (*label).to_string();
            }
        }
    }
    for (key, options) in type_options(contract_type) {
        for s in &mut specs {
            if s.key == *key {
                s.options = Some(
                    options
                        .iter()
                        .map(|(value, label)| OptionChoice {
                            value: (*value).to_string(),
                            label: (*label).to_string(),
                        })
                        .collect(),
                );
            }
        }
    }
    specs
}

/// The form field of one (possibly virtual, `group.attribute`) key.
fn param_spec_for_key(key: &str) -> Option<ParamSpec> {
    match key.split_once('.') {
        Some((_, tail)) => {
            let mut spec = field_default(tail)?;
            spec.key = key.to_string();
            spec.label = virtual_leg_label(key).unwrap_or(spec.label);
            Some(spec)
        }
        None => field_default(key),
    }
}

fn virtual_leg_label(key: &str) -> Option<String> {
    Some(match key {
        "leg1.notionalPrincipal" => "Leg 1 Notional".to_string(),
        "leg1.nominalInterestRate" => "Leg 1 Fixed Rate".to_string(),
        "leg2.notionalPrincipal" => "Leg 2 Notional".to_string(),
        "leg2.nominalInterestRate" => "Leg 2 Floating Rate".to_string(),
        "underlying.marketObjectCode" => "Underlying Market Object".to_string(),
        "underlying.notionalPrincipal" => "Underlying Notional".to_string(),
        "underlying.nominalInterestRate" => "Underlying Interest Rate".to_string(),
        "covered.notionalPrincipal" => "Covered Notional".to_string(),
        "covered.nominalInterestRate" => "Covered Interest Rate".to_string(),
        "collateral.quantity" => "Collateral Quantity".to_string(),
        "collateral.marketObjectCode" => "Collateral Market Object".to_string(),
        "covered.marketObjectCode" => "Covered Value Market Object".to_string(),
        "warrant.quantity" => "Warrants".to_string(),
        "warrant.optionStrike1" => "Warrant Strike".to_string(),
        "warrant.exerciseAmount" => "Warrant Settlement per Unit".to_string(),
        "warrant.maturityDate" => "Warrant Expiry".to_string(),
        _ => return None,
    })
}

/// Builds the contract terms JSON from form values: `{identifier: value}`
/// with empty strings meaning "unset". `array*` attributes become JSON
/// arrays of their comma-separated values. Virtual composed-contract keys
/// (`leg1.*`/`leg2.*` for `SWAPS` and `BCS`, `covered.*`/`collateral.*` for
/// `CEC`, `underlying.*` for `CAPFL`, `OPTNS` and `FUTUR`, `covered.*` for
/// `CEG`, `CDSWP`, `MAR` and `BNDCP`, `covered.*`/`warrant.*`/`underlying.*` for
/// `BNDWR`, `covered.*` for `CLNTE`, `collateral.*` for `REP`, `covered.*`/
/// `underlying.*` for `TRSWP`) are expanded into the
/// `contractStructure` references.
///
/// # Errors
/// The contract type acronym is unknown.
pub fn terms_json(
    contract_type: ContractType,
    values: &BTreeMap<String, String>,
) -> serde_json::Value {
    let mut terms = serde_json::Map::new();
    terms.insert(
        "contractType".to_string(),
        serde_json::Value::String(contract_type.as_acronym().to_string()),
    );
    for (key, value) in values {
        let value = value.trim();
        if value.is_empty() || key == "contractType" || key.contains('.') {
            continue;
        }
        let value = if key.starts_with("array") {
            // Array attributes: one element per comma-separated value.
            serde_json::Value::Array(
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(|v| serde_json::Value::String(term_value(v)))
                    .collect(),
            )
        } else {
            serde_json::Value::String(term_value(value))
        };
        terms.insert(key.clone(), value);
    }
    match contract_type {
        ContractType::Swaps => apply_swaps_structure(&mut terms, values),
        ContractType::Capfl => apply_capfl_structure(&mut terms, values),
        ContractType::Optns | ContractType::Futur => {
            apply_underlying_market_object(&mut terms, values)
        }
        ContractType::Cec => apply_cec_structure(&mut terms, values),
        ContractType::Ceg => apply_ceg_structure(&mut terms, values),
        ContractType::Bcs => apply_bcs_structure(&mut terms, values),
        ContractType::Cdswp => apply_cdswp_structure(&mut terms, values),
        ContractType::Mar => apply_mar_structure(&mut terms, values),
        ContractType::Bndcp => apply_bndcp_structure(&mut terms, values),
        ContractType::Bndwr => apply_bndwr_structure(&mut terms, values),
        ContractType::Clnte => apply_clnte_structure(&mut terms, values),
        ContractType::Rep => apply_rep_structure(&mut terms, values),
        ContractType::Trswp => apply_trswp_structure(&mut terms, values),
        _ => {}
    }
    serde_json::Value::Object(terms)
}

/// Normalizes one form value into the terms wire format: bare dates
/// (`YYYY-MM-DD`) become full `YYYY-MM-DDTHH:MM:SS` timestamps.
fn term_value(value: &str) -> String {
    if value.len() == 10
        && value.as_bytes().get(4) == Some(&b'-')
        && value.as_bytes().get(7) == Some(&b'-')
    {
        format!("{value}T00:00:00")
    } else {
        value.to_string()
    }
}

/// One embedded contract object of a `contractStructure` reference.
fn structure_reference(
    object: serde_json::Map<String, serde_json::Value>,
    role: &str,
) -> serde_json::Value {
    serde_json::json!({
        "object": serde_json::Value::Object(object),
        "referenceType": "CNT",
        "referenceRole": role,
    })
}

/// Shared context fields the parent hands down to every embedded leg.
fn leg_shared(
    terms: &serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
) -> serde_json::Map<String, serde_json::Value> {
    let mut object = serde_json::Map::new();
    for key in keys {
        if let Some(value) = terms.get(*key) {
            if !value.is_null() && value != &serde_json::Value::String(String::new()) {
                object.insert((*key).to_string(), value.clone());
            }
        }
    }
    object
}

fn leg_insert(
    object: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
    value: Option<serde_json::Value>,
) {
    if let Some(value) = value {
        if value != serde_json::Value::String(String::new()) && !value.is_null() {
            object.insert(key.to_string(), value);
        }
    }
}

fn virtual_value(values: &BTreeMap<String, String>, key: &str) -> Option<serde_json::Value> {
    values
        .get(key)
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(serde_json::Value::String)
}

fn apply_swaps_structure(
    terms: &mut serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
) {
    let legs = pam_legs(terms, values, None);
    terms.insert(
        "contractStructure".to_string(),
        serde_json::Value::Array(legs),
    );
    terms
        .entry("deliverySettlement".to_string())
        .or_insert(serde_json::Value::String("D".to_string()));
}

/// The two leg references of `SWAPS` and `BCS`: internally fixed PAM
/// schedules (annual interest, IED at max(deal date, status date), 5y
/// maturity); the form drives the two notionals and rates. `role` sets the
/// legs' own contract role (a SWAPS parent overrides it).
fn pam_legs(
    terms: &serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
    role: Option<&str>,
) -> Vec<serde_json::Value> {
    let ied = composed_start(terms);
    let maturity = ied
        .date()
        .checked_add_months(chrono::Months::new(60))
        .unwrap_or(ied.date())
        .and_time(chrono::NaiveTime::MIN);
    let ied_text = ied.format("%Y-%m-%dT%H:%M:%S").to_string();
    let maturity_text = maturity.format("%Y-%m-%dT%H:%M:%S").to_string();

    let mut legs = Vec::new();
    for (prefix, leg_role) in [("leg1", "FIL"), ("leg2", "SEL")] {
        let mut object = leg_shared(terms, &["contractDealDate", "statusDate", "currency"]);
        for (key, value) in [
            ("contractType", "PAM"),
            ("dayCountConvention", "30E360"),
            ("initialExchangeDate", ied_text.as_str()),
            ("maturityDate", maturity_text.as_str()),
            ("cycleAnchorDateOfInterestPayment", ied_text.as_str()),
            ("cycleOfInterestPayment", "P1YL0"),
            ("premiumDiscountAtIED", "0"),
        ] {
            object.insert(
                key.to_string(),
                serde_json::Value::String(value.to_string()),
            );
        }
        for key in ["notionalPrincipal", "nominalInterestRate"] {
            leg_insert(
                &mut object,
                key,
                virtual_value(values, &format!("{prefix}.{key}")),
            );
        }
        leg_insert(
            &mut object,
            "contractRole",
            role.map(|r| serde_json::Value::String(r.to_string())),
        );
        legs.push(structure_reference(object, leg_role));
    }
    legs
}

/// `BCS`: the two PAM legs (each held as `RPA`; the parent role signs
/// them), first leg `FIL`, second leg `SEL`.
fn apply_bcs_structure(
    terms: &mut serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
) {
    let legs = pam_legs(terms, values, Some("RPA"));
    terms.insert(
        "contractStructure".to_string(),
        serde_json::Value::Array(legs),
    );
}

/// OPTNS / FUTUR: the underlying is a market object (`MOC` reference with
/// the `UDL` role) whose price is observed at exercise; without an
/// observation the settlement falls back to `exerciseAmount`.
fn apply_underlying_market_object(
    terms: &mut serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
) {
    let mut object = serde_json::Map::new();
    leg_insert(
        &mut object,
        "marketObjectCode",
        virtual_value(values, "underlying.marketObjectCode"),
    );
    terms.insert(
        "contractStructure".to_string(),
        serde_json::json!([{
            "object": serde_json::Value::Object(object),
            "referenceType": "MOC",
            "referenceRole": "UDL",
        }]),
    );
}

/// CAPFL: the underlying (`UDL`) is a two-year annual-interest PAM on the
/// `ADR-MKT` rate. Without a rate-reset schedule and market observations
/// the cap and floor never bind, so the default pays zero on every `IP`.
fn apply_capfl_structure(
    terms: &mut serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
) {
    let start = composed_start(terms);
    let after = |months: u32| {
        start
            .date()
            .checked_add_months(chrono::Months::new(months))
            .unwrap_or(start.date())
            .and_time(chrono::NaiveTime::MIN)
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string()
    };
    let start_text = start.format("%Y-%m-%dT%H:%M:%S").to_string();
    let first_year = after(12);
    let maturity = after(24);
    let mut underlying = leg_shared(terms, &["contractDealDate", "statusDate", "currency"]);
    for (key, value) in [
        ("contractType", "PAM"),
        ("contractRole", "RPA"),
        ("dayCountConvention", "30E360"),
        ("initialExchangeDate", start_text.as_str()),
        ("maturityDate", maturity.as_str()),
        ("cycleAnchorDateOfInterestPayment", first_year.as_str()),
        ("cycleOfInterestPayment", "P1YL0"),
        ("marketObjectCodeOfRateReset", "ADR-MKT"),
    ] {
        underlying.insert(
            key.to_string(),
            serde_json::Value::String(value.to_string()),
        );
    }
    for key in ["notionalPrincipal", "nominalInterestRate"] {
        leg_insert(
            &mut underlying,
            key,
            virtual_value(values, &format!("underlying.{key}")),
        );
    }
    terms.insert(
        "contractStructure".to_string(),
        serde_json::Value::Array(vec![structure_reference(underlying, "UDL")]),
    );
}

/// The composed contract's start: the later of deal and status date.
fn composed_start(terms: &serde_json::Map<String, serde_json::Value>) -> chrono::NaiveDateTime {
    let parse = |key: &str| {
        terms
            .get(key)
            .and_then(|v| v.as_str())
            .and_then(|s| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").ok())
    };
    parse("contractDealDate")
        .into_iter()
        .chain(parse("statusDate"))
        .max()
        .unwrap_or_else(|| DEFAULT_START.and_time(chrono::NaiveTime::MIN))
}

/// The covered PAM of a credit enhancement (`COVE` reference): a monthly
/// interest loan from `ied_text` to `maturity_text`, driven by the
/// `covered.*` form values.
fn covered_pam(
    terms: &serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
    ied_text: &str,
    maturity_text: &str,
) -> serde_json::Map<String, serde_json::Value> {
    let mut covered = leg_shared(terms, &["contractDealDate", "statusDate"]);
    for (key, value) in [
        ("contractType", "PAM"),
        ("contractRole", "RPA"),
        ("dayCountConvention", "30E360"),
        ("initialExchangeDate", ied_text),
        ("maturityDate", maturity_text),
        ("cycleAnchorDateOfInterestPayment", ied_text),
        ("cycleOfInterestPayment", "P1ML0"),
    ] {
        covered.insert(
            key.to_string(),
            serde_json::Value::String(value.to_string()),
        );
    }
    leg_insert(
        &mut covered,
        "notionalPrincipal",
        virtual_value(values, "covered.notionalPrincipal"),
    );
    leg_insert(
        &mut covered,
        "nominalInterestRate",
        virtual_value(values, "covered.nominalInterestRate"),
    );
    covered
}

fn apply_cec_structure(
    terms: &mut serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
) {
    let ied = composed_start(terms);
    let maturity = ied
        .date()
        .checked_add_months(chrono::Months::new(12))
        .unwrap_or(ied.date())
        .and_time(chrono::NaiveTime::MIN);
    let ied_text = ied.format("%Y-%m-%dT%H:%M:%S").to_string();
    let maturity_text = maturity.format("%Y-%m-%dT%H:%M:%S").to_string();
    let covered = covered_pam(terms, values, &ied_text, &maturity_text);

    let mut collateral = leg_shared(terms, &["contractDealDate", "statusDate"]);
    collateral.insert(
        "contractType".to_string(),
        serde_json::Value::String("COM".to_string()),
    );
    collateral.insert(
        "contractRole".to_string(),
        serde_json::Value::String("RPA".to_string()),
    );
    collateral.insert(
        "quantity".to_string(),
        virtual_value(values, "collateral.quantity")
            .unwrap_or_else(|| serde_json::Value::String("1".to_string())),
    );
    leg_insert(
        &mut collateral,
        "marketObjectCode",
        virtual_value(values, "collateral.marketObjectCode"),
    );

    terms.insert(
        "contractStructure".to_string(),
        serde_json::Value::Array(vec![
            structure_reference(covered, "COVE"),
            structure_reference(collateral, "COVI"),
        ]),
    );
}

/// CEG: one covered PAM (`COVE`) running from the guarantee's start to its
/// maturity (12 months when unset).
fn apply_ceg_structure(
    terms: &mut serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
) {
    let covered = guaranteed_pam(terms, values);
    terms.insert(
        "contractStructure".to_string(),
        serde_json::Value::Array(vec![structure_reference(covered, "COVE")]),
    );
}

/// `CDSWP`: the reference entity, the covered PAM of the CEG form, under
/// its own contract identifier.
fn apply_cdswp_structure(
    terms: &mut serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
) {
    let mut covered = guaranteed_pam(terms, values);
    covered.insert(
        "contractID".to_string(),
        serde_json::Value::String("ref01".to_string()),
    );
    terms.insert(
        "contractStructure".to_string(),
        serde_json::Value::Array(vec![structure_reference(covered, "COVE")]),
    );
}

/// `BNDCP`: the bond (`UDL`), the covered PAM of the CEC form, a five-year
/// monthly coupon loan from the composed start.
fn apply_bndcp_structure(
    terms: &mut serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
) {
    let ied = composed_start(terms);
    let maturity = ied
        .date()
        .checked_add_months(chrono::Months::new(60))
        .unwrap_or(ied.date())
        .and_time(chrono::NaiveTime::MIN);
    let mut bond = covered_pam(
        terms,
        values,
        &ied.format("%Y-%m-%dT%H:%M:%S").to_string(),
        &maturity.format("%Y-%m-%dT%H:%M:%S").to_string(),
    );
    bond.insert(
        "contractID".to_string(),
        serde_json::Value::String("bond01".to_string()),
    );
    leg_insert(&mut bond, "currency", terms.get("currency").cloned());
    terms.insert(
        "contractStructure".to_string(),
        serde_json::Value::Array(vec![structure_reference(bond, "UDL")]),
    );
}

/// `BNDWR`: the bond (`FIL`), the five-year monthly coupon PAM of the
/// BNDCP form, and one cash-settled European call warrant (`SEL`) on the
/// `underlying.marketObjectCode` series.
fn apply_bndwr_structure(
    terms: &mut serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
) {
    apply_bndcp_structure(terms, values);
    let bond = terms
        .remove("contractStructure")
        .and_then(|s| s.as_array().and_then(|a| a.first().cloned()))
        .and_then(|r| r.get("object").cloned())
        .and_then(|o| o.as_object().cloned())
        .unwrap_or_default();
    let mut warrant = leg_shared(terms, &["contractDealDate", "statusDate", "currency"]);
    for (key, value) in [
        ("contractType", "OPTNS"),
        ("contractID", "warrant01"),
        ("contractRole", "BUY"),
        ("optionType", "C"),
        ("optionExerciseType", "E"),
        ("deliverySettlement", "S"),
    ] {
        warrant.insert(
            key.to_string(),
            serde_json::Value::String(value.to_string()),
        );
    }
    for key in ["quantity", "optionStrike1", "exerciseAmount"] {
        leg_insert(
            &mut warrant,
            key,
            virtual_value(values, &format!("warrant.{key}")),
        );
    }
    leg_insert(
        &mut warrant,
        "maturityDate",
        virtual_value(values, "warrant.maturityDate")
            .map(|v| serde_json::Value::String(term_value(v.as_str().unwrap_or_default()))),
    );
    apply_underlying_market_object(&mut warrant, values);
    terms.insert(
        "contractStructure".to_string(),
        serde_json::Value::Array(vec![
            structure_reference(bond, "FIL"),
            structure_reference(warrant, "SEL"),
        ]),
    );
}

/// `CLNTE`: the note (`UDL`), the five-year monthly coupon PAM of the
/// BNDCP form, and the reference entity `ref01` (`COVE`, by identifier) whose
/// observed credit events trigger the loss.
fn apply_clnte_structure(
    terms: &mut serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
) {
    apply_bndcp_structure(terms, values);
    if let Some(serde_json::Value::Array(structure)) = terms.get_mut("contractStructure") {
        if let Some(note) = structure
            .first_mut()
            .and_then(|r| r.get_mut("object"))
            .and_then(serde_json::Value::as_object_mut)
        {
            note.insert(
                "contractID".to_string(),
                serde_json::Value::String("note01".to_string()),
            );
        }
        structure.push(serde_json::json!({
            "object": {"contractIdentifier": "ref01"},
            "referenceType": "CID",
            "referenceRole": "COVE",
        }));
    }
}

/// `REP`: the collateral (`COVI`), a market object valued by the
/// `collateral.marketObjectCode` series (`BOND-X` when unset).
fn apply_rep_structure(
    terms: &mut serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
) {
    let code = virtual_value(values, "collateral.marketObjectCode")
        .unwrap_or_else(|| serde_json::Value::String("BOND-X".to_string()));
    terms.insert(
        "contractStructure".to_string(),
        serde_json::json!([{
            "object": {"marketObjectCode": code},
            "referenceType": "MOC",
            "referenceRole": "COVI",
        }]),
    );
}

/// `TRSWP`: the funding leg (`FIL`), the five-year monthly coupon PAM of
/// the BNDCP form, and the total return index (`UDL`), the
/// `underlying.marketObjectCode` series.
fn apply_trswp_structure(
    terms: &mut serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
) {
    apply_bndcp_structure(terms, values);
    let funding = terms
        .remove("contractStructure")
        .and_then(|s| s.as_array().and_then(|a| a.first().cloned()))
        .and_then(|r| r.get("object").cloned())
        .and_then(|o| o.as_object().cloned())
        .unwrap_or_default();
    apply_underlying_market_object(terms, values);
    let asset = terms
        .remove("contractStructure")
        .and_then(|s| s.as_array().and_then(|a| a.first().cloned()))
        .unwrap_or_default();
    terms.insert(
        "contractStructure".to_string(),
        serde_json::Value::Array(vec![structure_reference(funding, "FIL"), asset]),
    );
}

/// `MAR`: one covered position valued by its market object (a `COM`
/// holding of the `covered.marketObjectCode` series, `PORT` when unset).
fn apply_mar_structure(
    terms: &mut serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
) {
    let mut covered = leg_shared(terms, &["contractDealDate", "statusDate"]);
    for (key, value) in [
        ("contractType", "COM"),
        ("contractRole", "RPA"),
        ("quantity", "1"),
    ] {
        covered.insert(
            key.to_string(),
            serde_json::Value::String(value.to_string()),
        );
    }
    covered.insert(
        "marketObjectCode".to_string(),
        virtual_value(values, "covered.marketObjectCode")
            .unwrap_or_else(|| serde_json::Value::String("PORT".to_string())),
    );
    terms.insert(
        "contractStructure".to_string(),
        serde_json::Value::Array(vec![structure_reference(covered, "COVE")]),
    );
}

/// The covered PAM of `CEG` and `CDSWP`: it runs from the contract's start
/// to its maturity (12 months when unset).
fn guaranteed_pam(
    terms: &serde_json::Map<String, serde_json::Value>,
    values: &BTreeMap<String, String>,
) -> serde_json::Map<String, serde_json::Value> {
    let ied = composed_start(terms);
    let maturity_text = terms
        .get("maturityDate")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| {
            ied.date()
                .checked_add_months(chrono::Months::new(12))
                .unwrap_or(ied.date())
                .and_time(chrono::NaiveTime::MIN)
                .format("%Y-%m-%dT%H:%M:%S")
                .to_string()
        });
    let ied_text = ied.format("%Y-%m-%dT%H:%M:%S").to_string();
    covered_pam(terms, values, &ied_text, &maturity_text)
}

/// The default form values of one contract type, keyed by parameter key.
#[must_use]
pub fn default_values(contract_type: ContractType) -> BTreeMap<String, String> {
    param_specs(contract_type)
        .into_iter()
        .map(|s| (s.key, s.value))
        .collect()
}

/// The default terms JSON of one contract type (all form defaults set).
#[must_use]
pub fn default_terms_json(contract_type: ContractType) -> serde_json::Value {
    terms_json(contract_type, &default_values(contract_type))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto;

    #[test]
    fn friendly_labels_map_cycles_and_codes() {
        assert_eq!(friendly_option_label("P1ML0"), "Monthly");
        assert_eq!(friendly_option_label("P3ML0"), "Quarterly");
        assert_eq!(friendly_option_label("P6ML0"), "Semiannual");
        assert_eq!(friendly_option_label("P1YL0"), "Annual");
        assert_eq!(friendly_option_label("P2YL0"), "Every 2 years");
        assert_eq!(friendly_option_label("P1M"), "Monthly");
        assert_eq!(friendly_option_label("P3ML1"), "Quarterly");
        assert_eq!(friendly_option_label("P10YL0"), "Every 10 years");
        assert_eq!(friendly_option_label("RPA"), "Lender (+)");
        assert_eq!(friendly_option_label("A365"), "Act/365");
        assert_eq!(friendly_option_label("ZZZ"), "ZZZ");
    }

    fn terms_for(acronym: &str) -> serde_json::Value {
        let t: ContractType = acronym.parse().expect("known type");
        default_terms_json(t)
    }

    #[test]
    fn every_engine_type_default_terms_validate_and_evaluate() {
        let mut checked = 0;
        for t in ContractType::ALL {
            let acronym = t.as_acronym();
            let terms = default_terms_json(*t);
            let raw = serde_json::to_string(&terms).unwrap();
            let report = dto::validate_json(&raw)
                .unwrap_or_else(|e| panic!("{acronym} default terms must validate: {e}"));
            let report: dto::ValidationReport =
                serde_json::from_str(&report).expect("report parses");
            assert!(
                report.valid,
                "{acronym} default terms must validate: {:?}",
                report.errors
            );
            let result = dto::evaluate_json(&raw)
                .unwrap_or_else(|e| panic!("{acronym} default terms must evaluate: {e}"));
            let value: serde_json::Value = serde_json::from_str(&result).unwrap();
            let events: Vec<&str> = value["events"]
                .as_array()
                .expect("events")
                .iter()
                .map(|e| e["eventType"].as_str().expect("event type"))
                .collect();
            let minimum = match t {
                // A static cash position: without observed analysis dates
                // its event stream is legitimately empty.
                ContractType::Csh => 0,
                // Collateral settles (STD) only when the covered contract
                // defaults; without a credit event only MD remains.
                ContractType::Cec => 1,
                // A SAFE settles only at an observed CNV, LIQ or DIS:
                // without one only the investment (IED) remains.
                ContractType::Safe => 1,
                _ => 2,
            };
            assert!(
                events.len() >= minimum,
                "{acronym} must produce at least {minimum} events, got {events:?}"
            );
            checked += 1;
        }
        assert_eq!(checked, 31, "every engine type is covered");
    }

    /// Evaluates default form terms into `(eventType, payoff)` pairs.
    fn evaluated(terms: &serde_json::Value) -> Vec<(String, String)> {
        let raw = serde_json::to_string(terms).unwrap();
        let result = dto::evaluate_json(&raw).expect("evaluates");
        let value: serde_json::Value = serde_json::from_str(&result).unwrap();
        value["events"]
            .as_array()
            .expect("events")
            .iter()
            .map(|e| {
                (
                    e["eventType"].as_str().expect("type").to_string(),
                    e["payoff"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect()
    }

    /// The default PBN form pays coupons to the ten-year horizon and never
    /// repays principal: no `MD`, `PR` or `TD`.
    #[test]
    fn pbn_terms_pay_coupons_without_maturity() {
        let terms = terms_for("PBN");
        assert!(terms.get("maturityDate").is_none());
        assert!(terms.get("terminationDate").is_none());
        let events = evaluated(&terms);
        assert_eq!(events[0].0, "IED");
        assert!(events.iter().filter(|e| e.0 == "IP").count() >= 9);
        assert!(events
            .iter()
            .all(|e| !matches!(e.0.as_str(), "MD" | "PR" | "TD")));
    }

    /// The default ANX form computes a level annuity: every `PR` but the
    /// last redeems a growing share of one level payment.
    #[test]
    fn anx_terms_amortize_by_annuity() {
        let terms = terms_for("ANX");
        assert!(terms.get("arrayNextPrincipalRedemptionPayment").is_none());
        let events = evaluated(&terms);
        let redemptions: Vec<rust_decimal::Decimal> = events
            .iter()
            .filter(|e| e.0 == "PR")
            .map(|e| e.1.parse().expect("payoff"))
            .collect();
        assert!(redemptions.len() >= 2);
        assert!(redemptions.windows(2).all(|w| w[1] > w[0]));
        assert_eq!(events.last().expect("events").0, "MD");
    }

    /// The default NAX form pays 40,000 against 50,000 of interest: the
    /// redemptions are negative and the notional grows.
    #[test]
    fn nax_terms_grow_the_notional() {
        let terms = terms_for("NAX");
        assert_eq!(
            terms["arrayNextPrincipalRedemptionPayment"],
            serde_json::json!(["40000"])
        );
        let events = evaluated(&terms);
        let first = events.iter().find(|e| e.0 == "PR").expect("a PR event");
        assert!(
            first.1.parse::<rust_decimal::Decimal>().expect("payoff") < rust_decimal::Decimal::ZERO
        );
    }

    /// The default BNDWR form holds the bond (`FIL`) and 1,000 call warrants
    /// (`SEL`): the warrant settles and the bond still matures.
    #[test]
    fn bndwr_terms_build_bond_and_warrant() {
        let terms = terms_for("BNDWR");
        let structure = terms["contractStructure"].as_array().expect("legs");
        assert_eq!(structure.len(), 2);
        assert_eq!(structure[0]["referenceRole"], "FIL");
        assert_eq!(structure[0]["object"]["contractType"], "PAM");
        assert_eq!(structure[1]["referenceRole"], "SEL");
        assert_eq!(structure[1]["object"]["contractType"], "OPTNS");
        assert_eq!(structure[1]["object"]["quantity"], "1000");
        assert_eq!(
            structure[1]["object"]["maturityDate"],
            "2026-12-31T00:00:00"
        );
        let events = evaluated(&terms);
        assert!(events.iter().any(|e| e.0 == "STD"));
        assert_eq!(events.last().expect("events").0, "MD");
    }

    /// The default REP form is a six-month 1M repo on `BOND-X`: without
    /// prices the cash leg alone (`IED`, `IP`, `MD`); with a price drop the
    /// lender calls margin.
    #[test]
    fn rep_terms_build_the_collateral() {
        let terms = terms_for("REP");
        let structure = terms["contractStructure"].as_array().expect("collateral");
        assert_eq!(structure.len(), 1);
        assert_eq!(structure[0]["referenceRole"], "COVI");
        assert_eq!(structure[0]["object"]["marketObjectCode"], "BOND-X");
        let kinds: Vec<String> = evaluated(&terms).into_iter().map(|e| e.0).collect();
        assert_eq!(kinds, ["IED", "IP", "MD"]);

        let raw = serde_json::to_string(&terms).unwrap();
        let scenario = serde_json::json!({
            "rates": {},
            "fxRates": {},
            "unitPrices": {"BOND-X": {"2026-03-31T00:00:00": "900000"}},
            "observedEvents": [],
            "creditEvents": []
        })
        .to_string();
        let result = dto::evaluate_json_with_risk(&raw, &scenario).expect("evaluates");
        assert!(result.contains("\"MR\""));
    }

    /// The default TRSWP form funds a total return on `EQ-TR`: without
    /// index levels only the funding leg pays, netted (`S`).
    #[test]
    fn trswp_terms_build_funding_and_asset() {
        let terms = terms_for("TRSWP");
        let structure = terms["contractStructure"].as_array().expect("legs");
        assert_eq!(structure.len(), 2);
        assert_eq!(structure[0]["referenceRole"], "FIL");
        assert_eq!(structure[0]["object"]["contractType"], "PAM");
        assert_eq!(structure[1]["referenceRole"], "UDL");
        assert_eq!(structure[1]["object"]["marketObjectCode"], "EQ-TR");
        let events = evaluated(&terms);
        assert!(events.iter().filter(|e| e.0 == "IP").count() >= 12);
        assert!(events.iter().all(|e| e.0 != "IED"));
        assert_eq!(events.last().expect("events").0, "MD");
    }

    /// Evaluates default form terms under observed `events` into the wire
    /// event objects.
    fn evaluated_with(
        terms: &serde_json::Value,
        events: serde_json::Value,
    ) -> Vec<serde_json::Value> {
        let raw = serde_json::to_string(terms).unwrap();
        let scenario = serde_json::json!({
            "rates": {},
            "fxRates": {},
            "unitPrices": {},
            "observedEvents": events,
            "creditEvents": []
        })
        .to_string();
        let result = dto::evaluate_json_with_risk(&raw, &scenario).expect("evaluates");
        let value: serde_json::Value = serde_json::from_str(&result).unwrap();
        value["events"].as_array().expect("events").clone()
    }

    /// The default SAFE form (non-standard, SI-059) invests 1M; an observed
    /// round at 1 per share converts it at the 20% discount into 1.25M
    /// ACME-PREF shares, reported as the delivered leg of `CNV`.
    #[test]
    fn safe_terms_convert_at_an_observed_round() {
        let terms = terms_for("SAFE");
        assert_eq!(terms["valuationCap"], "10000000");
        assert_eq!(terms["postMoney"], "true");
        let kinds: Vec<String> = evaluated(&terms).into_iter().map(|e| e.0).collect();
        assert_eq!(kinds, ["IED"]);
        let events = evaluated_with(
            &terms,
            serde_json::json!([{"eventType": "CNV", "time": "2027-03-01", "payoff": "1"}]),
        );
        let cnv = &events[1];
        assert_eq!(cnv["eventType"], "CNV");
        assert_eq!(cnv["payoff"], "0");
        assert_eq!(cnv["deliveredAsset"], "ACME-PREF");
        assert_eq!(cnv["deliveredQuantity"], "1250000");
        assert!(events[0].get("deliveredAsset").is_none());
        let labels: Vec<String> = param_specs(ContractType::Safe)
            .into_iter()
            .filter(|s| s.key == "valuationCap" || s.key == "postMoney")
            .map(|s| s.label)
            .collect();
        assert!(
            labels.iter().all(|l| l.contains("non-standard")),
            "{labels:?}"
        );
    }

    /// The default ECN form (non-standard, SI-060) repays 1M plus two years
    /// of 8% interest; a liquidity event after one year pays the 1.08M as
    /// converted at the cap price, times 2.
    #[test]
    fn ecn_terms_repay_or_pay_out() {
        let terms = terms_for("ECN");
        let kinds: Vec<String> = evaluated(&terms).into_iter().map(|e| e.0).collect();
        assert_eq!(kinds, ["IED", "IP", "MD"]);
        let events = evaluated_with(
            &terms,
            serde_json::json!([{"eventType": "LIQ", "time": "2027-01-01", "payoff": "2"}]),
        );
        let liq = events.last().expect("LIQ");
        assert_eq!(liq["eventType"], "LIQ");
        assert_eq!(liq["payoff"], "2160000");
    }

    /// The default CLNTE form holds the note (`UDL`) on the reference entity
    /// `ref01` (`COVE`): without a credit event it pays the note's stream;
    /// a default on 2028-03-15 cuts it and recovers 40% of the notional.
    #[test]
    fn clnte_terms_build_note_and_reference_entity() {
        let terms = terms_for("CLNTE");
        let structure = terms["contractStructure"].as_array().expect("parts");
        assert_eq!(structure.len(), 2);
        assert_eq!(structure[0]["referenceRole"], "UDL");
        assert_eq!(structure[0]["object"]["contractID"], "note01");
        assert_eq!(structure[1]["referenceRole"], "COVE");
        assert_eq!(structure[1]["object"]["contractIdentifier"], "ref01");
        let events = evaluated(&terms);
        assert_eq!(events.last().expect("events").0, "MD");

        let raw = serde_json::to_string(&terms).unwrap();
        let scenario = serde_json::json!({
            "rates": {},
            "fxRates": {},
            "unitPrices": {},
            "observedEvents": [],
            "creditEvents": [{
                "time": "2028-03-15T00:00:00",
                "contractId": "ref01",
                "performance": "DF"
            }]
        })
        .to_string();
        let result = dto::evaluate_json_with_risk(&raw, &scenario).expect("evaluates");
        let value: serde_json::Value = serde_json::from_str(&result).unwrap();
        let events = value["events"].as_array().expect("events");
        let last = &events[events.len() - 1];
        assert_eq!(last["eventType"], "STD");
        assert_eq!(last["payoff"], "400000.0");
    }

    /// The default BNDCP form is a par call of a five-year monthly coupon
    /// bond on 2028-01-01: the coupon, then `XD` and the `STD` redemption,
    /// and nothing after.
    #[test]
    fn bndcp_terms_build_the_called_bond() {
        let terms = terms_for("BNDCP");
        let structure = terms["contractStructure"].as_array().expect("bond");
        assert_eq!(structure.len(), 1);
        assert_eq!(structure[0]["referenceRole"], "UDL");
        assert_eq!(structure[0]["object"]["contractType"], "PAM");
        assert_eq!(structure[0]["object"]["contractID"], "bond01");
        assert_eq!(
            structure[0]["object"]["maturityDate"],
            "2031-01-01T00:00:00"
        );
        assert_eq!(terms["optionExerciseType"], "B");

        let raw = serde_json::to_string(&terms).unwrap();
        let result = dto::evaluate_json(&raw).expect("evaluates");
        let value: serde_json::Value = serde_json::from_str(&result).unwrap();
        let events = value["events"].as_array().expect("events");
        let last: Vec<&str> = events[events.len() - 3..]
            .iter()
            .map(|e| e["eventType"].as_str().expect("event type"))
            .collect();
        assert_eq!(last, ["IP", "XD", "STD"]);
        let settlement = &events[events.len() - 1];
        assert_eq!(settlement["eventDate"], "2028-01-01T00:00:00");
        assert_eq!(settlement["payoff"], "1000000");

        let specs = param_specs(ContractType::Bndcp);
        let style = specs
            .iter()
            .find(|s| s.key == "optionExerciseType")
            .expect("exercise style field");
        let values: Vec<&str> = style
            .options
            .as_ref()
            .expect("options")
            .iter()
            .map(|o| o.value.as_str())
            .collect();
        assert_eq!(values, ["E", "B", "A"]);
    }

    #[test]
    fn every_type_has_a_form_with_required_attributes() {
        for t in ContractType::ALL {
            let specs = param_specs(*t);
            // CDSWP and MAR have no dictionary matrix: their forms follow
            // the preview tables the engines read.
            let tables = actus_model::interpreted::tables(*t);
            assert!(!specs.is_empty(), "{} has no form fields", t.as_acronym());
            for required in tables.base_required {
                // Composed contracts provide `contractStructure` virtually.
                if is_composed(*t) && *required == "contractStructure" {
                    continue;
                }
                assert!(
                    specs.iter().any(|s| s.key == *required),
                    "{} form misses base-required attribute {}",
                    t.as_acronym(),
                    required
                );
            }
        }
    }

    #[test]
    fn swaps_terms_build_leg_structure() {
        let terms = terms_for("SWAPS");
        let structure = terms["contractStructure"].as_array().expect("legs");
        assert_eq!(structure.len(), 2);
        assert_eq!(structure[0]["object"]["notionalPrincipal"], "1000000");
        assert_eq!(structure[0]["referenceRole"], "FIL");
        assert_eq!(structure[1]["object"]["notionalPrincipal"], "1000000");
        assert_eq!(structure[1]["referenceRole"], "SEL");
        assert_eq!(structure[1]["object"]["dayCountConvention"], "30E360");
    }

    #[test]
    fn cec_terms_build_covered_and_collateral() {
        let terms = terms_for("CEC");
        let structure = terms["contractStructure"].as_array().expect("legs");
        assert_eq!(structure.len(), 2);
        assert_eq!(structure[0]["referenceRole"], "COVE");
        assert_eq!(structure[1]["object"]["contractType"], "COM");
        assert_eq!(structure[1]["object"]["quantity"], "1000");
        assert_eq!(terms["coverageOfCreditEnhancement"], "1.2");
    }

    #[test]
    fn ceg_terms_build_covered_structure() {
        let terms = terms_for("CEG");
        let structure = terms["contractStructure"].as_array().expect("covered");
        assert_eq!(structure.len(), 1);
        assert_eq!(structure[0]["referenceRole"], "COVE");
        assert_eq!(structure[0]["object"]["contractType"], "PAM");
        assert_eq!(structure[0]["object"]["notionalPrincipal"], "1000000");
        assert_eq!(
            structure[0]["object"]["maturityDate"],
            terms["maturityDate"]
        );
        assert_eq!(terms["contractRole"], "BUY");
    }

    #[test]
    fn bcs_terms_build_two_held_legs() {
        let terms = terms_for("BCS");
        let structure = terms["contractStructure"].as_array().expect("legs");
        assert_eq!(structure.len(), 2);
        assert_eq!(structure[0]["referenceRole"], "FIL");
        assert_eq!(structure[1]["referenceRole"], "SEL");
        assert_eq!(structure[0]["object"]["contractRole"], "RPA");
        assert_eq!(terms["contractRole"], "BUY");
        assert_eq!(terms["marketObjectCode"], "IDX");
        assert_eq!(terms["boundaryEffect"], "INSEL");
        assert!(terms.get("deliverySettlement").is_none());
        assert!(terms.get("currency").is_none(), "CUR is not applicable");
        let specs = param_specs(ContractType::Bcs);
        let moc = specs.iter().find(|s| s.key == "marketObjectCode");
        assert_eq!(
            moc.map(|s| s.label.as_str()),
            Some("Underlying Market Object (MOC)")
        );
    }

    #[test]
    fn cdswp_and_mar_terms_build_their_covered_reference() {
        let cds = terms_for("CDSWP");
        let structure = cds["contractStructure"].as_array().expect("covered");
        assert_eq!(structure.len(), 1);
        assert_eq!(structure[0]["referenceRole"], "COVE");
        assert_eq!(structure[0]["object"]["contractType"], "PAM");
        assert_eq!(structure[0]["object"]["contractID"], "ref01");
        assert_eq!(structure[0]["object"]["maturityDate"], cds["maturityDate"]);
        assert_eq!(cds["coverageOfCreditEnhancement"], "1");

        let mar = terms_for("MAR");
        let structure = mar["contractStructure"].as_array().expect("covered");
        assert_eq!(structure[0]["object"]["contractType"], "COM");
        assert_eq!(structure[0]["object"]["marketObjectCode"], "GOLD");
        let mut values = default_values(ContractType::Mar);
        values.remove("covered.marketObjectCode");
        let mar = terms_json(ContractType::Mar, &values);
        assert_eq!(
            mar["contractStructure"][0]["object"]["marketObjectCode"],
            "PORT"
        );
    }

    #[test]
    fn array_values_become_json_arrays() {
        let t: ContractType = "LAX".parse().unwrap();
        let mut values = default_values(t);
        values.insert(
            "arrayCycleAnchorDateOfPrincipalRedemption".to_string(),
            "2027-01-01, 2028-01-01".to_string(),
        );
        let terms = terms_json(t, &values);
        assert_eq!(
            terms["arrayCycleAnchorDateOfPrincipalRedemption"],
            serde_json::json!(["2027-01-01T00:00:00", "2028-01-01T00:00:00"])
        );
        assert_eq!(terms["arrayIncreaseDecrease"], serde_json::json!(["DEC"]));
    }

    #[test]
    fn empty_values_are_omitted() {
        let t: ContractType = "PAM".parse().unwrap();
        let mut values = default_values(t);
        values.insert("nominalInterestRate".to_string(), String::new());
        let terms = terms_json(t, &values);
        assert!(terms.get("nominalInterestRate").is_none());
        assert_eq!(terms["contractType"], "PAM");
    }
}
