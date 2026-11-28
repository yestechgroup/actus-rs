//! Rate reset caps and floors (issue #43): the techspec `STF_RR` transition
//! of PAM, LAM, LAX, NAM, ANN (and CLM, UMP: "Same as PAM") bounds the
//! variable reset,
//!
//! - `Δr = min(max(O(RRMO, t) x RRMLT + RRSP - Ipnr⁻, RRPF), RRPC)`
//! - `Ipnr⁺ = min(max(Ipnr⁻ + Δr, RRLF), RRLC)`
//!
//! while the fixed reset `RRF` applies `RRNXT` as is. No official testbed
//! sets `RRLC`/`RRLF`/`RRPC`/`RRPF`, so these cases pin the transition.

use actus_engine::{evaluate, ContractEvent, RiskFactorProvider};
use actus_model::{ContractTerms, EventType};
use chrono::NaiveDateTime;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde_json::{json, Value};

/// A market whose reference rate is `rate` on every date.
struct Flat(Decimal);

impl RiskFactorProvider for Flat {
    fn rate(&self, _code: &str, _at: NaiveDateTime) -> Option<Decimal> {
        Some(self.0)
    }
}

/// One rate-bearing contract of `contract_type` at 4 % with quarterly
/// variable resets observing `IDX` from 2013-04-01 on.
fn contract(contract_type: &str) -> Value {
    let mut raw = json!({
        "contractType": contract_type,
        "contractRole": "RPA",
        "statusDate": "2013-01-01T00:00:00",
        "initialExchangeDate": "2013-01-01T00:00:00",
        "maturityDate": "2014-01-01T00:00:00",
        "notionalPrincipal": "1000",
        "nominalInterestRate": "0.04",
        "dayCountConvention": "A365",
        "cycleAnchorDateOfInterestPayment": "2013-04-01T00:00:00",
        "cycleOfInterestPayment": "P3ML0",
        "cycleAnchorDateOfRateReset": "2013-04-01T00:00:00",
        "cycleOfRateReset": "P3ML0",
        "marketObjectCodeOfRateReset": "IDX"
    });
    let extra = match contract_type {
        "LAM" | "NAM" | "ANN" => json!({
            "cycleAnchorDateOfPrincipalRedemption": "2013-04-01T00:00:00",
            "cycleOfPrincipalRedemption": "P3ML0",
            "nextPrincipalRedemptionPayment": "100",
            "interestCalculationBase": "NT"
        }),
        "LAX" => json!({
            "arrayCycleAnchorDateOfPrincipalRedemption": ["2013-04-01T00:00:00"],
            "arrayCycleOfPrincipalRedemption": ["P3ML0"],
            "arrayNextPrincipalRedemptionPayment": ["100"],
            "arrayIncreaseDecrease": ["DEC"],
            "interestCalculationBase": "NT"
        }),
        "CLM" | "UMP" => json!({ "maturityDate": null }),
        _ => json!({}),
    };
    merge(&mut raw, extra);
    if contract_type == "UMP" {
        merge(
            &mut raw,
            json!({
                "terminationDate": "2014-01-01T00:00:00",
                "priceAtTerminationDate": "1000"
            }),
        );
    }
    if contract_type == "CLM" {
        // CLM interest is paid at maturity only; the reset cycle stays.
        merge(
            &mut raw,
            json!({
                "maturityDate": "2014-01-01T00:00:00",
                "cycleAnchorDateOfInterestPayment": null,
                "cycleOfInterestPayment": null
            }),
        );
    }
    raw
}

fn merge(raw: &mut Value, extra: Value) {
    let (Some(base), Value::Object(extra)) = (raw.as_object_mut(), extra) else {
        return;
    };
    for (key, value) in extra {
        if value.is_null() {
            base.remove(&key);
        } else {
            base.insert(key, value);
        }
    }
}

fn run(raw: Value, observed: Decimal) -> Vec<ContractEvent> {
    let terms: ContractTerms = serde_json::from_value(raw).expect("terms");
    evaluate(&terms, &Flat(observed)).expect("events")
}

/// The post-event rates of the variable resets, in order.
fn reset_rates(raw: Value, observed: Decimal) -> Vec<Decimal> {
    run(raw, observed)
        .iter()
        .filter(|e| e.event_type == EventType::RateResetVariable)
        .map(|e| e.state.nominal_interest_rate)
        .collect()
}

fn first_reset(contract_type: &str, bounds: Value, observed: Decimal) -> Decimal {
    let mut raw = contract(contract_type);
    merge(&mut raw, bounds);
    *reset_rates(raw, observed).first().unwrap_or_else(|| {
        panic!("{contract_type}: no variable rate reset");
    })
}

const ENGINES: [&str; 7] = ["PAM", "LAM", "LAX", "NAM", "ANN", "CLM", "UMP"];

#[test]
fn unbounded_resets_apply_the_observed_rate() {
    for ct in ENGINES {
        assert_eq!(first_reset(ct, json!({}), dec!(0.05)), dec!(0.05), "{ct}");
    }
}

#[test]
fn life_cap_bounds_the_reset_rate() {
    for ct in ENGINES {
        let rate = first_reset(ct, json!({ "lifeCap": "0.03" }), dec!(0.05));
        assert_eq!(rate, dec!(0.03), "{ct}");
    }
}

#[test]
fn life_floor_bounds_the_reset_rate() {
    for ct in ENGINES {
        let rate = first_reset(ct, json!({ "lifeFloor": "0.08" }), dec!(0.05));
        assert_eq!(rate, dec!(0.08), "{ct}");
    }
}

#[test]
fn period_cap_bounds_the_rate_increase() {
    for ct in ENGINES {
        let rate = first_reset(ct, json!({ "periodCap": "0.004" }), dec!(0.05));
        assert_eq!(rate, dec!(0.044), "{ct}");
    }
}

#[test]
fn period_floor_bounds_the_rate_decrease() {
    // The period floor enters `max(Δr, RRPF)` signed: -0.004 lets the rate
    // fall by at most 40 basis points per reset.
    for ct in ENGINES {
        let rate = first_reset(ct, json!({ "periodFloor": "-0.004" }), dec!(0.02));
        assert_eq!(rate, dec!(0.036), "{ct}");
    }
}

#[test]
fn period_bounds_step_from_the_previous_reset() {
    let mut raw = contract("PAM");
    merge(&mut raw, json!({ "periodCap": "0.004" }));
    assert_eq!(
        reset_rates(raw, dec!(0.05)),
        vec![dec!(0.044), dec!(0.048), dec!(0.05)]
    );
}

#[test]
fn life_bounds_apply_after_the_period_bounds() {
    // Δr = min(0.01, 0.004) = 0.004, then min(0.044, 0.042) = 0.042.
    let rate = first_reset(
        "PAM",
        json!({ "periodCap": "0.004", "lifeCap": "0.042" }),
        dec!(0.05),
    );
    assert_eq!(rate, dec!(0.042));
}

#[test]
fn multiplier_and_spread_apply_before_the_bounds() {
    // 2 x 0.03 + 0.01 = 0.07, capped at 0.06.
    let rate = first_reset(
        "PAM",
        json!({ "rateMultiplier": "2", "rateSpread": "0.01", "lifeCap": "0.06" }),
        dec!(0.03),
    );
    assert_eq!(rate, dec!(0.06));
}

#[test]
fn lax_variable_array_segments_are_bounded() {
    // ARFIXVAR = V: the segment rate is the spread on the reference rate.
    let mut raw = contract("LAX");
    merge(
        &mut raw,
        json!({
            "cycleAnchorDateOfRateReset": null,
            "cycleOfRateReset": null,
            "arrayCycleAnchorDateOfRateReset": ["2013-04-01T00:00:00"],
            "arrayCycleOfRateReset": ["P3ML0"],
            "arrayRate": ["0.01"],
            "arrayFixedVariable": "V",
            "lifeCap": "0.045"
        }),
    );
    let rates: Vec<Decimal> = run(raw, dec!(0.05))
        .iter()
        .filter(|e| {
            matches!(
                e.event_type,
                EventType::RateResetVariable | EventType::RateResetFixed
            )
        })
        .map(|e| e.state.nominal_interest_rate)
        .collect();
    assert!(!rates.is_empty());
    assert!(rates.iter().all(|r| *r == dec!(0.045)), "{rates:?}");
}

#[test]
fn fixed_resets_apply_the_next_reset_rate_unbounded() {
    // Techspec RRF row: `Ipnr⁺ = RRNXT`, no bounds.
    let mut raw = contract("PAM");
    merge(
        &mut raw,
        json!({ "nextResetRate": "0.09", "lifeCap": "0.03" }),
    );
    let events = run(raw, dec!(0.05));
    let fixed = events
        .iter()
        .find(|e| e.event_type == EventType::RateResetFixed)
        .expect("RRF");
    assert_eq!(fixed.state.nominal_interest_rate, dec!(0.09));
}
