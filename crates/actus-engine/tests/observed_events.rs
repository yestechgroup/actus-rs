//! Observed events in the loan family (SI-012): analysis dates (`AD`, #50),
//! principal prepayments (`PP`, #2) and the UMP principal increase (`PI`,
//! #51), all supplied through `RiskFactorProvider::observed_events`.
//!
//! No official testbed carries an observed `PP` or `PI`, and only `ad0`
//! carries an `AD` for a fixed-income type, so these cases pin the techspec
//! rows by hand: `STF_AD` folds the period accrual into `IPAC` at a zero
//! payoff; `PP` pays the observed amount, accrues and lowers `Nt` (and
//! `Ipcb` under `IPCB = NT`); UMP `PI` raises `Nt` by the observed amount.
//!
//! Every contract is 1000 at 4 % (A365) from 2013-01-01 to 2014-01-01 with
//! quarterly interest from 2013-04-01; 2013-01-01 to 2013-02-15 and
//! 2013-02-15 to 2013-04-01 are both 45 days.

use actus_engine::{evaluate, ContractEvent, ObservedEvent, StateProvider};
use actus_model::{ContractTerms, EventType};
use chrono::NaiveDateTime;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde_json::{json, Value};

const FIXED_INCOME: [&str; 5] = ["PAM", "LAM", "NAM", "ANN", "LAX"];
const LOANS: [&str; 7] = ["PAM", "LAM", "NAM", "ANN", "LAX", "CLM", "UMP"];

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
        "currency": "USD",
        "cycleAnchorDateOfInterestPayment": "2013-04-01T00:00:00",
        "cycleOfInterestPayment": "P3ML0"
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
        // CLM interest is paid at maturity only.
        "CLM" => json!({
            "cycleAnchorDateOfInterestPayment": null,
            "cycleOfInterestPayment": null
        }),
        "UMP" => json!({
            "maturityDate": null,
            "terminationDate": "2014-01-01T00:00:00",
            "priceAtTerminationDate": "1000"
        }),
        _ => json!({}),
    };
    merge(&mut raw, extra);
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

fn run(raw: &Value, observed: &[ObservedEvent]) -> Vec<ContractEvent> {
    let terms: ContractTerms = serde_json::from_value(raw.clone()).expect("terms");
    let risk = observed.iter().fold(StateProvider::new(), |risk, event| {
        risk.with_observed_event(*event)
    });
    evaluate(&terms, &risk).expect("events")
}

fn observed(time: &str, event_type: EventType, payoff: Decimal) -> ObservedEvent {
    ObservedEvent::new(t(time), event_type).with_payoff(payoff)
}

fn only(events: &[ContractEvent], event_type: EventType, label: &str) -> ContractEvent {
    let matching: Vec<&ContractEvent> = events
        .iter()
        .filter(|e| e.event_type == event_type)
        .collect();
    assert_eq!(matching.len(), 1, "{label}: one {event_type:?} event");
    matching[0].clone()
}

fn total_payoff(events: &[ContractEvent]) -> Decimal {
    events.iter().map(|e| e.payoff).sum()
}

/// The first event of `event_type` at `time`.
fn at(events: &[ContractEvent], event_type: EventType, time: &str, label: &str) -> ContractEvent {
    events
        .iter()
        .find(|e| e.event_type == event_type && e.time == t(time))
        .unwrap_or_else(|| panic!("{label}: no {event_type:?} at {time}"))
        .clone()
}

#[test]
fn analysis_dates_accrue_at_a_zero_payoff() {
    let ad = [observed(
        "2013-02-15T00:00:00",
        EventType::Monitoring,
        Decimal::ZERO,
    )];
    for ct in LOANS {
        let raw = contract(ct);
        let plain = run(&raw, &[]);
        let events = run(&raw, &ad);
        let analysis = only(&events, EventType::Monitoring, ct);
        assert_eq!(analysis.time, t("2013-02-15T00:00:00"), "{ct}");
        assert_eq!(analysis.payoff, Decimal::ZERO, "{ct}");
        assert_close(analysis.state.accrued_interest, accrual(dec!(1000), 45), ct);
        assert_eq!(analysis.state.notional_principal, dec!(1000), "{ct}");
        // Splitting the accrual period moves no cash.
        assert_eq!(events.len(), plain.len() + 1, "{ct}");
        assert_close(total_payoff(&events), total_payoff(&plain), ct);
    }
}

/// An analysis date at `23:59:59` stays on its day: it precedes the next
/// day's events and accrues up to midnight (the ad0 testbed shape).
#[test]
fn end_of_day_analysis_dates_precede_the_next_days_events() {
    let ad = [observed(
        "2013-03-31T23:59:59",
        EventType::Monitoring,
        Decimal::ZERO,
    )];
    for ct in FIXED_INCOME {
        let events = run(&contract(ct), &ad);
        let index = events
            .iter()
            .position(|e| e.event_type == EventType::Monitoring)
            .unwrap_or_else(|| panic!("{ct}: no AD"));
        let analysis = &events[index];
        assert_eq!(analysis.time, t("2013-03-31T23:59:59"), "{ct}");
        assert_close(analysis.state.accrued_interest, accrual(dec!(1000), 90), ct);
        assert!(
            events[index + 1..]
                .iter()
                .all(|e| e.time >= t("2013-04-01T00:00:00")),
            "{ct}: AD sorts after a 2013-04-01 event"
        );
        assert!(
            events[..index]
                .iter()
                .all(|e| e.time < t("2013-04-01T00:00:00")),
            "{ct}: AD sorts before a 2013-03-31 event"
        );
    }
}

#[test]
fn analysis_dates_outside_the_contract_life_are_not_reported() {
    let ad = [
        observed("2012-12-01T00:00:00", EventType::Monitoring, Decimal::ZERO),
        observed("2014-06-01T00:00:00", EventType::Monitoring, Decimal::ZERO),
    ];
    for ct in LOANS {
        let events = run(&contract(ct), &ad);
        assert!(
            events.iter().all(|e| e.event_type != EventType::Monitoring),
            "{ct}"
        );
    }
}

const PREPAID: [&str; 6] = ["PAM", "LAM", "NAM", "ANN", "LAX", "UMP"];

fn prepayment(amount: Decimal) -> [ObservedEvent; 1] {
    [observed(
        "2013-02-15T00:00:00",
        EventType::PrincipalPrepayment,
        amount,
    )]
}

#[test]
fn prepayments_lower_the_notional_and_pay_the_observed_amount() {
    for ct in PREPAID {
        let events = run(&contract(ct), &prepayment(dec!(200)));
        let pp = only(&events, EventType::PrincipalPrepayment, ct);
        assert_eq!(pp.time, t("2013-02-15T00:00:00"), "{ct}");
        assert_eq!(pp.payoff, dec!(200), "{ct}");
        assert_eq!(pp.state.notional_principal, dec!(800), "{ct}");
        assert_close(pp.state.accrued_interest, accrual(dec!(1000), 45), ct);
    }
}

/// Interest after the prepayment accrues on the prepaid notional (for LAM
/// through `Ipcb`, which tracks the notional under `IPCB = NT`).
#[test]
fn interest_after_a_prepayment_accrues_on_the_lower_notional() {
    for ct in ["PAM", "LAM"] {
        let events = run(&contract(ct), &prepayment(dec!(200)));
        let ip = at(
            &events,
            EventType::InterestPayment,
            "2013-04-01T00:00:00",
            ct,
        );
        assert_close(
            ip.payoff,
            accrual(dec!(1000), 45) + accrual(dec!(800), 45),
            ct,
        );
    }
}

#[test]
fn prepayments_are_role_signed() {
    for ct in PREPAID {
        let mut raw = contract(ct);
        raw["contractRole"] = json!("RPL");
        let events = run(&raw, &prepayment(dec!(200)));
        let pp = only(&events, EventType::PrincipalPrepayment, ct);
        assert_eq!(pp.payoff, dec!(-200), "{ct}");
        assert_eq!(pp.state.notional_principal, dec!(-800), "{ct}");
    }
}

#[test]
fn prepayments_are_capped_at_the_outstanding_notional() {
    for ct in PREPAID {
        let events = run(&contract(ct), &prepayment(dec!(5000)));
        let pp = only(&events, EventType::PrincipalPrepayment, ct);
        assert_eq!(pp.payoff, dec!(1000), "{ct}");
        assert_eq!(pp.state.notional_principal, Decimal::ZERO, "{ct}");
    }
}

/// `prepaymentEffect = N` rules prepayment out (techspec `t^PP` undefined);
/// without the attribute, and with `A` or `M`, an observed `PP` applies.
#[test]
fn prepayment_effect_n_ignores_observed_prepayments() {
    for ct in PREPAID {
        let mut raw = contract(ct);
        raw["prepaymentEffect"] = json!("N");
        let ignored = run(&raw, &prepayment(dec!(200)));
        assert_eq!(ignored, run(&raw, &[]), "{ct}");
        for effect in ["A", "M"] {
            raw["prepaymentEffect"] = json!(effect);
            let events = run(&raw, &prepayment(dec!(200)));
            only(&events, EventType::PrincipalPrepayment, ct);
        }
    }
}

/// UMP: an observed `PI` is a principal increase (techspec UMP schedule
/// `t^PR = O^ev(CID, i, t0)`, `i ∈ {PR, PI}`), not an interest payment (#51).
#[test]
fn ump_principal_increases_raise_the_notional() {
    let pi = [observed(
        "2013-02-15T00:00:00",
        EventType::PrincipalIncrease,
        dec!(200),
    )];
    let events = run(&contract("UMP"), &pi);
    let increase = only(&events, EventType::PrincipalIncrease, "UMP");
    assert_eq!(increase.payoff, dec!(-200));
    assert_eq!(increase.state.notional_principal, dec!(1200));
    assert_close(
        increase.state.accrued_interest,
        accrual(dec!(1000), 45),
        "UMP PI",
    );
    // The next capitalization adds the accrual on the increased notional.
    let ipci = at(
        &events,
        EventType::InterestCapitalization,
        "2013-04-01T00:00:00",
        "UMP",
    );
    assert_close(
        ipci.state.notional_principal,
        dec!(1200) + accrual(dec!(1000), 45) + accrual(dec!(1200), 45),
        "UMP IPCI",
    );

    let mut raw = contract("UMP");
    raw["contractRole"] = json!("RPL");
    let mirror = run(&raw, &pi);
    let increase = only(&mirror, EventType::PrincipalIncrease, "UMP RPL");
    assert_eq!(increase.payoff, dec!(200));
    assert_eq!(increase.state.notional_principal, dec!(-1200));
}
