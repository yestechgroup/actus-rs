//! WASM bindings for the ACTUS engine: contract metadata, terms validation
//! and schedule evaluation for browser clients (issue #1 web visualizer).
//!
//! Architecture: a pure-Rust core in [`dto`] (natively testable) plus the
//! thin `#[wasm_bindgen]` functions below, which exchange **JSON strings**
//! (never `JsValue` structs). JavaScript sees them under their Rust names
//! (`evaluate_with_risk`, ...).
//!
//! Wire conventions, shared by every function:
//!
//! - all wire objects use camelCase keys;
//! - decimal values are strings (`"12.34"`), exact `Decimal` renderings;
//! - timestamps are `YYYY-MM-DDTHH:MM:SS` strings;
//! - errors reject the promise / throw with a plain message string.
//!
//! Each function documents its JSON shape. The same calls are available
//! natively through [`dto`], for example [`dto::evaluate_json`].

#![forbid(unsafe_code)]
#![warn(missing_docs)]
pub mod dto;
pub mod specs;

use wasm_bindgen::prelude::*;

/// Metadata of every released/implemented contract type as a JSON array
/// of [`ContractTypeInfo`](actus_model::ContractTypeInfo):
///
/// ```json
/// [{"acronym": "PAM", "identifier": "principalAtMaturity",
///   "name": "Principal at Maturity (Released)", "category": "Basic"}]
/// ```
#[must_use]
#[wasm_bindgen]
pub fn contract_types() -> String {
    serde_json::to_string(&actus_model::metadata::contract_types())
        .unwrap_or_else(|_| "[]".to_string())
}

/// Applicability tables of one contract type (case-insensitive acronym) as a
/// JSON object; unknown acronyms throw.
///
/// ```json
/// {"required": ["contractRole", "statusDate", "..."],
///  "baseRequired": ["contractRole", "..."],
///  "applicable": ["accruedInterest", "..."]}
/// ```
///
/// # Errors
/// The acronym is not a known contract type.
#[wasm_bindgen]
pub fn applicability(contract_type: String) -> Result<String, JsValue> {
    dto::applicability_json(&contract_type).map_err(|e| JsValue::from_str(&e))
}

/// The full applicability matrix (one entry per contract type) as a JSON
/// array.
///
/// ```json
/// [{"acronym": "PAM", "required": ["..."], "baseRequired": ["..."],
///   "applicable": ["..."]}]
/// ```
#[must_use]
#[wasm_bindgen]
pub fn applicability_matrix() -> String {
    serde_json::to_string(&dto::applicability_matrix()).unwrap_or_else(|_| "[]".to_string())
}

/// The labelled attribute dictionary as a JSON array.
///
/// ```json
/// [{"acronym": "NT", "name": "Notional Principal",
///   "description": "Current nominal value ...", "dataType": "Real"}]
/// ```
#[must_use]
#[wasm_bindgen]
pub fn attribute_meta() -> String {
    serde_json::to_string(&actus_model::metadata::attribute_meta())
        .unwrap_or_else(|_| "[]".to_string())
}

/// Validates a terms object (JSON string) against the applicability tables
/// of its contract type; returns the report as a JSON string.
///
/// The semantics are the builders': errors are `AttributeNotApplicable`,
/// `MissingAttribute` (base-required and absent) and `UnknownAttribute`;
/// each attribute's status is `required-set`, `required-missing`,
/// `optional-set` or `optional-unset`. `contractType` itself is always
/// allowed.
///
/// ```json
/// {"valid": false,
///  "errors": [{"code": "MissingAttribute", "attribute": "notionalPrincipal"}],
///  "termStatus": {"notionalPrincipal": "required-missing",
///                 "accruedInterest": "optional-unset"}}
/// ```
///
/// # Errors
/// `termsJson` is not a JSON object or does not carry a parseable
/// `contractType`.
#[wasm_bindgen]
pub fn validate(terms_json: String) -> Result<String, JsValue> {
    dto::validate_json(&terms_json).map_err(|e| JsValue::from_str(&e))
}

/// Evaluates the full event schedule of a terms object (JSON string) and
/// returns the events plus final contract status as a JSON string. The risk
/// factor environment is empty, so only scheduled events are produced.
///
/// ```json
/// {"events": [{"eventDate": "2026-01-01T00:00:00", "eventType": "IED",
///              "payoff": "-1000", "currency": "USD",
///              "notionalPrincipal": "1000", "nominalInterestRate": "0.05",
///              "accruedInterest": "0", "contractPerformance": "PF",
///              "nonPerformingDate": null, "feeAccrued": "0",
///              "nextPrincipalRedemptionPayment": "0",
///              "interestCalculationBaseAmount": "0",
///              "notionalScalingMultiplier": "1",
///              "interestScalingMultiplier": "1"}],
///  "contractStatus": "active|matured|terminated"}
/// ```
///
/// # Errors
/// `termsJson` does not parse into contract terms, or the engine rejects the
/// evaluation (unsupported type, missing attribute, ...).
#[wasm_bindgen]
pub fn evaluate(terms_json: String) -> Result<String, JsValue> {
    dto::evaluate_json(&terms_json).map_err(|e| JsValue::from_str(&e))
}

/// Evaluates the full event schedule of a terms object (JSON string) under a
/// risk factor scenario (JSON string) and returns the events plus final
/// contract status, shaped as for [`evaluate`]. The scenario:
///
/// ```json
/// {"rates": {"<marketObjectCode>": {"<timestamp>": 0.02}},
///  "fxRates": {"<CUR2/CUR>": {"<timestamp>": 1.1}},
///  "unitPrices": {"<marketObjectCode>": {"<timestamp>": 105}},
///  "observedEvents": [{"eventType": "PP", "time": "...", "payoff": "1000"}],
///  "creditEvents": [{"time": "...", "performance": "DF"}]}
/// ```
///
/// Series lookups are step functions: the latest observation at or before
/// the requested time applies.
///
/// # Errors
/// `termsJson` or `scenarioJson` does not parse, or the engine rejects the
/// evaluation (unsupported type, missing attribute, missing observation,
/// ...).
#[wasm_bindgen]
pub fn evaluate_with_risk(terms_json: String, scenario_json: String) -> Result<String, JsValue> {
    dto::evaluate_json_with_risk(&terms_json, &scenario_json).map_err(|e| JsValue::from_str(&e))
}

/// The parameter form specification of one contract type (case-insensitive
/// acronym) as a JSON array; unknown acronyms throw.
///
/// Each entry: `{key, label, kind, value, step?, options?}` where `kind` is
/// `number` | `date` | `select` | `text` and `value` is the default.
///
/// # Errors
/// The acronym is not a known contract type.
#[wasm_bindgen]
pub fn contract_param_specs(contract_type: String) -> Result<String, JsValue> {
    dto::param_specs_json(&contract_type).map_err(|e| JsValue::from_str(&e))
}

/// Builds the contract terms JSON (string) for one contract type from form
/// values (JSON object `{key: value}`, empty values unset). Virtual
/// composed-contract keys are expanded into `contractStructure` entries.
///
/// # Errors
/// The acronym is not a known contract type.
#[wasm_bindgen]
pub fn build_terms_json(contract_type: String, values_json: String) -> Result<String, JsValue> {
    dto::build_terms_json(&contract_type, &values_json).map_err(|e| JsValue::from_str(&e))
}
