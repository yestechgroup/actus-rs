//! Scaling (`SC`) in the fixed-income family (SI-016): every type of PAM,
//! LAM, NAM and ANN schedules the `SC` series of the techspec ("Same as
//! PAM"), starts its multipliers from the `SCNT`/`SCIP` terms (default 1)
//! and re-fixes them to `O(SCMO, t) / SCCDD`; the NAM/ANN `PR` row lowers
//! the notional by the unscaled net redemption and only the payoff carries
//! `Nsc` (techspec NAM `STF_PR`: `Nt+ = Nt- - (Prnxt - Ipac+)`).
//!
//! Every contract is 1000 at 4 % (A365) from 2013-01-01 to 2014-01-01 with
//! quarterly interest (and, for the amortizers, redemptions) from
//! 2013-04-01; the index stands at 100 at the deal date and at 110, 120 and
//! 125 at the three quarterly fixings.

use actus_engine::{evaluate, ContractEvent, StateProvider};
use actus_model::{ContractTerms, EventType};
use chrono::NaiveDateTime;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde_json::{json, Value};

fn t(s: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
}

fn assert_close(actual: Decimal, expected: Decimal, label: &str) {
    assert!(
        (actual - expected).abs() <= dec!(0.000000001),
        "{label}: expected {expected}, actual {actual}"
    );
}

/// The accrual of `notional` at 4 % over `days` days (A365).
fn accrual(notional: Decimal, days: i64) -> Decimal {
    notional * dec!(0.04) * Decimal::from(days) / dec!(365)
}

fn contract(contract_type: &str, extra: Value) -> ContractTerms {
    let mut raw = json!({
        "contractType": contract_type,
        "contractRole": "RPA",
        "statusDate": "2013-01-01T00:00:00",
        "initialExchangeDate": "2013-01-01T00:00:00",
        "maturityDate": "2014-01-01T00:00:00",
        "notionalPrincipal": "1000",
        "nominalInterestRate": "0.04",
        "dayCountConvention": "A365",
        "currency": "USD",
        "cycleAnchorDateOfInterestPayment": "2013-04-01T00:00:00",
        "cycleOfInterestPayment": "P3ML0"
    });
    if contract_type != "PAM" {
        raw["cycleAnchorDateOfPrincipalRedemption"] = json!("2013-04-01T00:00:00");
        raw["cycleOfPrincipalRedemption"] = json!("P3ML0");
        raw["nextPrincipalRedemptionPayment"] = json!("300");
    }
    for (key, value) in extra.as_object().expect("object") {
        raw[key] = value.clone();
    }
    serde_json::from_value(raw).expect("terms")
}

fn indexed() -> Value {
    json!({
        "scalingEffect": "IN0",
        "cycleAnchorDateOfScalingIndex": "2013-04-01T00:00:00",
        "cycleOfScalingIndex": "P3ML0",
        "marketObjectCodeOfScalingIndex": "IDX",
        "scalingIndexAtContractDealDate": "100"
    })
}

fn index_provider() -> StateProvider {
    StateProvider::new()
        .with_index("IDX", t("2013-01-01T00:00:00"), dec!(100))
        .with_index("IDX", t("2013-04-01T00:00:00"), dec!(110))
        .with_index("IDX", t("2013-07-01T00:00:00"), dec!(120))
        .with_index("IDX", t("2013-10-01T00:00:00"), dec!(125))
}

fn event_at(events: &[ContractEvent], event_type: EventType, at: &str) -> ContractEvent {
    events
        .iter()
        .find(|event| event.event_type == event_type && event.time == t(at))
        .unwrap_or_else(|| panic!("no {event_type} at {at}: {events:?}"))
        .clone()
}

#[test]
fn every_fixed_income_type_schedules_the_scaling_series() {
    for contract_type in ["PAM", "LAM", "NAM", "ANN"] {
        let events = evaluate(&contract(contract_type, indexed()), &index_provider())
            .unwrap_or_else(|e| panic!("{contract_type}: {e}"));
        let fixings: Vec<NaiveDateTime> = events
            .iter()
            .filter(|event| event.event_type == EventType::ScalingIndexFixing)
            .map(|event| event.time)
            .collect();
        assert_eq!(
            fixings,
            vec![
                t("2013-04-01T00:00:00"),
                t("2013-07-01T00:00:00"),
                t("2013-10-01T00:00:00"),
            ],
            "{contract_type}: the maturity element belongs to MD"
        );
        let last = event_at(
            &events,
            EventType::ScalingIndexFixing,
            "2013-10-01T00:00:00",
        );
        assert_eq!(last.state.notional_scaling_multiplier, dec!(1.25));
        assert_eq!(last.state.interest_scaling_multiplier, dec!(1.25));
    }
}

#[test]
fn pam_payoffs_carry_the_refixed_multipliers() {
    let events = evaluate(&contract("PAM", indexed()), &index_provider()).expect("pam");
    // The 2013-04-01 IP precedes the same-day SC (sequence 8 before 17).
    let first = event_at(&events, EventType::InterestPayment, "2013-04-01T00:00:00");
    assert_close(first.payoff, accrual(dec!(1000), 90), "first IP");
    let second = event_at(&events, EventType::InterestPayment, "2013-07-01T00:00:00");
    assert_close(
        second.payoff,
        dec!(1.1) * accrual(dec!(1000), 91),
        "second IP",
    );
    let maturity = event_at(&events, EventType::Maturity, "2014-01-01T00:00:00");
    assert_close(maturity.payoff, dec!(1250), "MD");
}

#[test]
fn pam_multipliers_start_from_the_terms_not_the_index_level() {
    let mut extra = indexed();
    extra["cycleOfScalingIndex"] = Value::Null;
    extra["cycleAnchorDateOfScalingIndex"] = Value::Null;
    extra["interestScalingMultiplier"] = json!("1.5");
    let events = evaluate(&contract("PAM", extra), &StateProvider::new()).expect("pam");
    let ied = event_at(&events, EventType::InitialExchange, "2013-01-01T00:00:00");
    assert_eq!(ied.state.interest_scaling_multiplier, dec!(1.5));
    assert_eq!(ied.state.notional_scaling_multiplier, Decimal::ONE);
    let first = event_at(&events, EventType::InterestPayment, "2013-04-01T00:00:00");
    assert_close(first.payoff, dec!(1.5) * accrual(dec!(1000), 90), "IP");
    let maturity = event_at(&events, EventType::Maturity, "2014-01-01T00:00:00");
    assert_close(maturity.payoff, dec!(1000), "MD");
}

#[test]
fn nam_and_ann_redeem_the_unscaled_net_principal() {
    for contract_type in ["NAM", "ANN"] {
        let terms = contract(
            contract_type,
            json!({ "scalingEffect": "0N0", "notionalScalingMultiplier": "2" }),
        );
        let events = evaluate(&terms, &StateProvider::new())
            .unwrap_or_else(|e| panic!("{contract_type}: {e}"));
        let pr = event_at(
            &events,
            EventType::PrincipalRedemption,
            "2013-04-01T00:00:00",
        );
        let net = dec!(300) - accrual(dec!(1000), 90);
        assert_close(pr.payoff, dec!(2) * net, contract_type);
        assert_close(pr.state.notional_principal, dec!(1000) - net, contract_type);
    }
}
