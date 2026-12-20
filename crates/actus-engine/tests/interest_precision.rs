//! Interest payoffs are correctly rounded (#79): `Y(s, t) × IPNR × Nt` is
//! evaluated as one quotient, `days × IPNR × Nt / basis`, so the only
//! rounding is the final division to `Decimal`'s 28 significant digits.
//! Rounding the year fraction first (`90 / 365 = 0.2465…`) and scaling it
//! by the notional and the rate loses the last two digits.
//!
//! Every contract is 500 000 at 8 % (A365) from 2027-01-01 to 2028-01-01
//! with quarterly interest from 2027-04-01.

use actus_engine::{evaluate, ContractEvent, StateProvider};
use actus_model::{ContractTerms, EventType};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde_json::{json, Value};

/// The exact interest of 500 000 at 8 % over `days` days, A365.
fn interest(days: i64) -> Decimal {
    dec!(500000) * dec!(0.08) * Decimal::from(days) / dec!(365)
}

fn contract(contract_type: &str) -> Value {
    let mut raw = json!({
        "contractType": contract_type,
        "contractID": "precision01",
        "contractRole": "RPA",
        "statusDate": "2026-12-31T00:00:00",
        "initialExchangeDate": "2027-01-01T00:00:00",
        "maturityDate": "2028-01-01T00:00:00",
        "notionalPrincipal": "500000",
        "nominalInterestRate": "0.08",
        "dayCountConvention": "A365",
        "currency": "USD",
        "cycleAnchorDateOfInterestPayment": "2027-04-01T00:00:00",
        "cycleOfInterestPayment": "P3ML0"
    });
    let extra = match contract_type {
        "LAM" | "NAM" | "ANN" => json!({
            "cycleAnchorDateOfPrincipalRedemption": "2027-04-01T00:00:00",
            "cycleOfPrincipalRedemption": "P3ML0",
            "nextPrincipalRedemptionPayment": "125000"
        }),
        "LAX" => json!({
            "arrayCycleAnchorDateOfPrincipalRedemption": ["2027-04-01T00:00:00"],
            "arrayCycleOfPrincipalRedemption": ["P3ML0"],
            "arrayNextPrincipalRedemptionPayment": ["125000"],
            "arrayIncreaseDecrease": ["DEC"]
        }),
        _ => json!({}),
    };
    if let (Some(base), Value::Object(extra)) = (raw.as_object_mut(), extra) {
        base.extend(extra);
    }
    raw
}

fn run(raw: &Value) -> Vec<ContractEvent> {
    let terms: ContractTerms = serde_json::from_value(raw.clone()).expect("terms");
    evaluate(&terms, &StateProvider::new()).expect("events")
}

fn interest_payments(events: &[ContractEvent]) -> Vec<Decimal> {
    events
        .iter()
        .filter(|e| e.event_type == EventType::InterestPayment)
        .map(|e| e.payoff)
        .collect()
}

#[test]
fn pam_interest_is_correctly_rounded() {
    let payments = interest_payments(&run(&contract("PAM")));
    // 2027-01-01 → 04-01 → 07-01 → 10-01 → 2028-01-01.
    let expected: Vec<Decimal> = [90, 91, 92, 92].into_iter().map(interest).collect();
    assert_eq!(payments, expected);
    assert_eq!(payments[0], dec!(9863.013698630136986301369863));
}

#[test]
fn the_first_interest_payment_of_every_loan_is_correctly_rounded() {
    for contract_type in ["PAM", "LAM", "NAM", "ANN", "LAX"] {
        let payments = interest_payments(&run(&contract(contract_type)));
        assert_eq!(
            payments.first().copied(),
            Some(interest(90)),
            "{contract_type}"
        );
    }
}
