//! Boundary cases of the fixed-income family (PAM, LAM, NAM, ANN) that the
//! testbeds and the oracle corpus do not reach. Each test pins a value the
//! techspec defines and that a mutation of the engine (cargo-mutants, #11)
//! changed without any other test noticing.

use actus_engine::{evaluate, ContractEvent, StateProvider};
use actus_model::{ContractPerformance, ContractTerms, EventType};
use chrono::NaiveDateTime;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde_json::{json, Value};

const LOANS: [&str; 4] = ["PAM", "LAM", "NAM", "ANN"];

fn t(s: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
}

fn assert_close(actual: Decimal, expected: Decimal, label: &str) {
    assert!(
        (actual - expected).abs() <= dec!(0.000000001),
        "{label}: expected {expected}, actual {actual}"
    );
}

/// 1000 at 4 % (A365) from 2013-01-01 to 2014-01-01, status date a month
/// before the initial exchange; the amortizers redeem 100 half-yearly.
fn loan(contract_type: &str, extra: Value) -> Value {
    let mut raw = json!({
        "contractType": contract_type,
        "contractRole": "RPA",
        "statusDate": "2012-12-01T00:00:00",
        "initialExchangeDate": "2013-01-01T00:00:00",
        "maturityDate": "2014-01-01T00:00:00",
        "notionalPrincipal": "1000",
        "nominalInterestRate": "0.04",
        "dayCountConvention": "A365",
        "currency": "USD"
    });
    if contract_type != "PAM" {
        raw["nextPrincipalRedemptionPayment"] = json!("100");
        raw["cycleAnchorDateOfPrincipalRedemption"] = json!("2013-07-01T00:00:00");
        raw["cycleOfPrincipalRedemption"] = json!("P6ML1");
    }
    for (key, value) in extra.as_object().expect("object") {
        raw[key] = value.clone();
    }
    raw
}

fn run(raw: Value, risk: &StateProvider) -> Vec<ContractEvent> {
    let terms: ContractTerms = serde_json::from_value(raw).expect("terms");
    evaluate(&terms, risk).expect("evaluation")
}

fn only(events: &[ContractEvent], event_type: EventType) -> &ContractEvent {
    let mut matching = events.iter().filter(|e| e.event_type == event_type);
    let event = matching.next().expect("one event of the type");
    assert!(matching.next().is_none(), "more than one {event_type:?}");
    event
}

/// `POF_IED = R(CNTRL) × (-1) × (NT + PDIED)`.
#[test]
fn premium_discount_shifts_the_ied_payoff_of_every_loan() {
    for contract_type in LOANS {
        let events = run(
            loan(contract_type, json!({ "premiumDiscountAtIED": "-200" })),
            &StateProvider::new(),
        );
        let ied = only(&events, EventType::InitialExchange);
        assert_eq!(ied.payoff, dec!(-800), "{contract_type}");
        assert_eq!(ied.state.notional_principal, dec!(1000), "{contract_type}");
    }
}

/// `POF_MD = Nsc⁻ × Nt⁻ + Isc⁻ × Ipac⁻ + Feac⁻`. Without an interest
/// payment schedule the half-year accrual of the rate reset is still
/// outstanding at maturity, and so is the fee accrued since the last event
/// (`FEB = N`, no `FP` schedule).
#[test]
fn maturity_pays_the_interest_and_fees_still_accrued() {
    let risk = StateProvider::new().with_rate("RATE", t("2013-07-01T00:00:00"), dec!(0.05));
    for contract_type in LOANS {
        let events = run(
            loan(
                contract_type,
                json!({
                    "cycleAnchorDateOfRateReset": "2013-07-01T00:00:00",
                    "cycleOfRateReset": "P6ML1",
                    "marketObjectCodeOfRateReset": "RATE",
                    "feeRate": "0.01",
                    "feeBasis": "N"
                }),
            ),
            &risk,
        );
        let md = events.len() - 1;
        assert_eq!(
            events[md].event_type,
            EventType::Maturity,
            "{contract_type}"
        );
        let before = &events[md - 1].state;
        assert_close(
            before.accrued_interest,
            dec!(1000) * dec!(0.04) * Decimal::from(181) / dec!(365),
            contract_type,
        );
        let fee_to_maturity =
            before.notional_principal * dec!(0.01) * Decimal::from(184) / dec!(365);
        assert_close(
            events[md].payoff,
            before.notional_principal
                + before.accrued_interest
                + before.fee_accrued
                + fee_to_maturity,
            contract_type,
        );
    }
}

/// The states before `IED` come from the terms (techspec states tables):
/// the initial exchange changes the monetary states only, so a carried
/// `PRF` shows on it.
#[test]
fn the_pre_ied_state_carries_the_contract_performance() {
    for contract_type in LOANS {
        let events = run(
            loan(contract_type, json!({ "contractPerformance": "DL" })),
            &StateProvider::new(),
        );
        let ied = only(&events, EventType::InitialExchange);
        assert_eq!(
            ied.state.contract_performance,
            ContractPerformance::Delayed,
            "{contract_type}"
        );
    }
}

/// NAM without `MD`: `t⁻ = PRANX` when `PRANX ≥ SD`. Here one period of
/// interest from `PRANX` (92 days at 36.5 %) leaves 99 of the payment of
/// 191 for principal, so 11 redemptions repay 1000 and maturity is the
/// tenth quarterly roll of `PRANX`. Starting the period from the first roll
/// after `IED` instead (91 days) would leave 100 and give 10 redemptions.
#[test]
fn nam_infers_maturity_from_the_redemption_anchor_after_the_status_date() {
    let mut raw = loan(
        "NAM",
        json!({
            "nominalInterestRate": "0.365",
            "nextPrincipalRedemptionPayment": "191",
            "cycleAnchorDateOfPrincipalRedemption": "2013-03-01T00:00:00",
            "cycleOfPrincipalRedemption": "P3ML1",
            "cycleAnchorDateOfInterestPayment": "2013-03-01T00:00:00",
            "cycleOfInterestPayment": "P3ML1"
        }),
    );
    raw.as_object_mut().expect("object").remove("maturityDate");
    let events = run(raw, &StateProvider::new());
    let md = only(&events, EventType::Maturity);
    assert_eq!(md.time, t("2015-09-01T00:00:00"));
}

/// `RRNXT` applies at the first rate reset after the status date (`RRF`);
/// a reset on the status date itself is still a market reset (`RR`).
#[test]
fn the_next_reset_rate_applies_at_the_first_reset_after_the_status_date() {
    let raw = loan(
        "PAM",
        json!({
            "statusDate": "2013-07-01T00:00:00",
            "maturityDate": "2015-01-01T00:00:00",
            "cycleAnchorDateOfInterestPayment": "2013-07-01T00:00:00",
            "cycleOfInterestPayment": "P6ML1",
            "cycleAnchorDateOfRateReset": "2013-01-01T00:00:00",
            "cycleOfRateReset": "P6ML1",
            "marketObjectCodeOfRateReset": "RATE",
            "nextResetRate": "0.07"
        }),
    );
    let risk = StateProvider::new()
        .with_rate("RATE", t("2013-07-01T00:00:00"), dec!(0.05))
        .with_rate("RATE", t("2014-01-01T00:00:00"), dec!(0.06))
        .with_rate("RATE", t("2014-07-01T00:00:00"), dec!(0.08));
    let resets: Vec<_> = run(raw, &risk)
        .into_iter()
        .filter(|e| {
            matches!(
                e.event_type,
                EventType::RateResetVariable | EventType::RateResetFixed
            )
        })
        .map(|e| (e.time, e.event_type, e.state.nominal_interest_rate))
        .collect();
    assert_eq!(
        resets,
        vec![
            (
                t("2013-07-01T00:00:00"),
                EventType::RateResetVariable,
                dec!(0.05)
            ),
            (
                t("2014-01-01T00:00:00"),
                EventType::RateResetFixed,
                dec!(0.07)
            ),
            (
                t("2014-07-01T00:00:00"),
                EventType::RateResetVariable,
                dec!(0.08)
            ),
        ]
    );
}

/// `FP` without `FECL` is `{FEANX, MD}` within `[IED, MD]`: an anchor on
/// the maturity gives a single payment, and an anchor before `IED` leaves
/// only the maturity.
#[test]
fn a_fee_without_a_cycle_pays_once_within_the_contract_life() {
    for (status_date, anchor) in [
        ("2012-12-01T00:00:00", "2014-01-01T00:00:00"),
        ("2012-01-01T00:00:00", "2012-06-01T00:00:00"),
    ] {
        let events = run(
            loan(
                "PAM",
                json!({
                    "statusDate": status_date,
                    "feeRate": "0.01",
                    "feeBasis": "N",
                    "cycleAnchorDateOfFee": anchor
                }),
            ),
            &StateProvider::new(),
        );
        let fp = only(&events, EventType::FeePayment);
        assert_eq!(fp.time, t("2014-01-01T00:00:00"), "FEANX {anchor}");
        assert_close(fp.payoff, dec!(10), anchor);
    }
}

/// `Feac(t0) = Y(t^FP-, t0) × Nt × FER` with `t^FP- = sup{t ∈ FP | t < t0}`:
/// a status date on a fee payment date accrues from the payment before it,
/// which the `FP` on the status date then pays.
#[test]
fn a_progressed_fee_accrues_from_the_payment_strictly_before_the_status_date() {
    let events = run(
        loan(
            "PAM",
            json!({
                "statusDate": "2013-07-01T00:00:00",
                "feeRate": "0.01",
                "feeBasis": "N",
                "cycleAnchorDateOfFee": "2013-04-01T00:00:00",
                "cycleOfFee": "P3ML1"
            }),
        ),
        &StateProvider::new(),
    );
    let first = &events[0];
    assert_eq!(first.event_type, EventType::FeePayment);
    assert_eq!(first.time, t("2013-07-01T00:00:00"));
    assert_close(
        first.payoff,
        dec!(1000) * dec!(0.01) * Decimal::from(91) / dec!(365),
        "FP on the status date",
    );
}

/// A fee anchor after the maturity leaves no `FP` within `[IED, MD]`.
#[test]
fn a_fee_anchored_after_maturity_is_never_paid() {
    let events = run(
        loan(
            "PAM",
            json!({
                "feeRate": "0.01",
                "feeBasis": "N",
                "cycleAnchorDateOfFee": "2014-06-01T00:00:00"
            }),
        ),
        &StateProvider::new(),
    );
    assert!(events.iter().all(|e| e.event_type != EventType::FeePayment));
    assert_eq!(
        events.last().map(|e| e.event_type),
        Some(EventType::Maturity)
    );
}
