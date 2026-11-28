//! Contract performance in the loan family (SI-015, #4): observed credit
//! events (`DL`, `DQ`, `DF`, a `PF` cure) on the contract itself, and the
//! escalations from `gracePeriod` and `delinquencyPeriod`.
//!
//! No official testbed moves the performance of a fixed-income contract, so
//! these cases pin the reading by hand:
//! - every change is a `CE` with a zero payoff and the `AD` transition;
//! - `DL` and `DQ` leave the payoffs unchanged;
//! - `DF` is absorbing: the schedule stops at the `CE`, whose state holds the
//!   exposure at default.
//!
//! Every contract is 1000 at 4 % (A365) from 2013-01-01 to 2014-01-01 with
//! quarterly interest from 2013-04-01; 2013-01-01 to 2013-02-15 is 45 days.

use actus_engine::{evaluate, ContractEvent, ObservedCreditEvent, StateProvider};
use actus_model::{ContractPerformance, ContractTerms, EventType};
use chrono::NaiveDateTime;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde_json::{json, Value};

use ContractPerformance::{Default as DF, Delayed as DL, Delinquent as DQ, Performant as PF};

const LOANS: [&str; 6] = ["PAM", "LAM", "NAM", "ANN", "LAX", "UMP"];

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
        "contractID": "loan01",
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
        "UMP" => json!({
            "maturityDate": null,
            "terminationDate": "2014-01-01T00:00:00",
            "priceAtTerminationDate": "1000"
        }),
        _ => json!({}),
    };
    with(raw.take(), extra)
}

fn with(mut raw: Value, extra: Value) -> Value {
    if let (Some(base), Value::Object(extra)) = (raw.as_object_mut(), extra) {
        for (key, value) in extra {
            if value.is_null() {
                base.remove(&key);
            } else {
                base.insert(key, value);
            }
        }
    }
    raw
}

fn credit(id: &str, time: &str, performance: ContractPerformance) -> ObservedCreditEvent {
    ObservedCreditEvent {
        time: t(time),
        contract_id: Some(id.to_string()),
        performance: Some(performance),
    }
}

fn run(raw: &Value, credit_events: &[ObservedCreditEvent]) -> Vec<ContractEvent> {
    let terms: ContractTerms = serde_json::from_value(raw.clone()).expect("terms");
    let risk = credit_events
        .iter()
        .fold(StateProvider::new(), |risk, event| {
            risk.with_observed_credit_event(event.clone())
        });
    evaluate(&terms, &risk).expect("events")
}

/// The events other than the credit events, as (type, time, payoff).
fn cash_flows(events: &[ContractEvent]) -> Vec<(EventType, NaiveDateTime, Decimal)> {
    events
        .iter()
        .filter(|e| e.event_type != EventType::CreditEvent)
        .map(|e| (e.event_type, e.time, e.payoff))
        .collect()
}

/// The same cash flows up to the rounding of a split accrual period: the
/// `CE` folds the accrual into `IPAC` early, as an `AD` does.
fn assert_same_cash_flows(events: &[ContractEvent], baseline: &[ContractEvent], label: &str) {
    let (actual, expected) = (cash_flows(events), cash_flows(baseline));
    assert_eq!(actual.len(), expected.len(), "{label}");
    for (a, e) in actual.iter().zip(&expected) {
        assert_eq!((a.0, a.1), (e.0, e.1), "{label}");
        assert_close(a.2, e.2, label);
    }
}

fn credit_events(events: &[ContractEvent]) -> Vec<(NaiveDateTime, ContractPerformance)> {
    events
        .iter()
        .filter(|e| e.event_type == EventType::CreditEvent)
        .map(|e| (e.time, e.state.contract_performance))
        .collect()
}

#[test]
fn a_default_stops_the_schedule_and_keeps_the_exposure() {
    for ct in LOANS {
        let events = run(
            &contract(ct),
            &[credit("loan01", "2013-02-15T00:00:00", DF)],
        );
        let last = events.last().expect("events");
        assert_eq!(last.event_type, EventType::CreditEvent, "{ct}");
        assert_eq!(last.time, t("2013-02-15T00:00:00"), "{ct}");
        assert_eq!(last.payoff, Decimal::ZERO, "{ct}");
        assert_eq!(last.state.contract_performance, DF, "{ct}");
        assert_eq!(
            last.state.non_performing_date,
            Some(t("2013-02-15T00:00:00")),
            "{ct}"
        );
        assert_eq!(last.state.status_date, t("2013-02-15T00:00:00"), "{ct}");
        assert_close(last.state.notional_principal, dec!(1000), ct);
        assert_close(last.state.accrued_interest, accrual(dec!(1000), 45), ct);
        assert_eq!(
            events
                .iter()
                .filter(|e| e.event_type == EventType::CreditEvent)
                .count(),
            1,
            "{ct}"
        );
    }
}

#[test]
fn a_borrower_default_keeps_the_role_signed_exposure() {
    let raw = with(contract("PAM"), json!({"contractRole": "RPL"}));
    let events = run(&raw, &[credit("loan01", "2013-02-15T00:00:00", DF)]);
    let last = events.last().expect("events");
    assert_close(last.state.notional_principal, dec!(-1000), "RPL Nt");
    assert_close(
        last.state.accrued_interest,
        -accrual(dec!(1000), 45),
        "RPL IPAC",
    );
}

#[test]
fn delays_and_delinquencies_leave_the_payoffs_unchanged() {
    for ct in LOANS {
        let raw = contract(ct);
        let baseline = run(&raw, &[]);
        let events = run(
            &raw,
            &[
                credit("loan01", "2013-02-15T00:00:00", DL),
                credit("loan01", "2013-05-15T00:00:00", DQ),
            ],
        );
        assert_same_cash_flows(&events, &baseline, ct);
        assert_eq!(
            credit_events(&events),
            vec![
                (t("2013-02-15T00:00:00"), DL),
                (t("2013-05-15T00:00:00"), DQ)
            ],
            "{ct}"
        );
        let ce = &events[events
            .iter()
            .position(|e| e.event_type == EventType::CreditEvent)
            .expect("CE")];
        assert_eq!(ce.payoff, Decimal::ZERO, "{ct}");
        assert_close(ce.state.accrued_interest, accrual(dec!(1000), 45), ct);
        // The stage is carried in every later state, with the date of the
        // first missed payment.
        let after: Vec<&ContractEvent> = events
            .iter()
            .filter(|e| e.time > t("2013-05-15T00:00:00"))
            .collect();
        assert!(!after.is_empty(), "{ct}");
        for event in after {
            assert_eq!(event.state.contract_performance, DQ, "{ct}");
            assert_eq!(
                event.state.non_performing_date,
                Some(t("2013-02-15T00:00:00")),
                "{ct}"
            );
        }
    }
}

#[test]
fn a_cure_clears_the_non_performing_date() {
    let events = run(
        &contract("PAM"),
        &[
            credit("loan01", "2013-02-15T00:00:00", DL),
            credit("loan01", "2013-03-01T00:00:00", PF),
        ],
    );
    let ip = events
        .iter()
        .find(|e| e.event_type == EventType::InterestPayment)
        .expect("IP");
    assert_eq!(ip.state.contract_performance, PF);
    assert_eq!(ip.state.non_performing_date, None);
    assert_eq!(credit_events(&events).len(), 2);
}

#[test]
fn grace_and_delinquency_periods_escalate_to_default() {
    let raw = with(
        contract("PAM"),
        json!({"gracePeriod": "P1M", "delinquencyPeriod": "P3M"}),
    );
    let events = run(&raw, &[credit("loan01", "2013-02-15T00:00:00", DL)]);
    assert_eq!(
        credit_events(&events),
        vec![
            (t("2013-02-15T00:00:00"), DL),
            (t("2013-03-15T00:00:00"), DQ),
            (t("2013-05-15T00:00:00"), DF),
        ]
    );
    let ip = events
        .iter()
        .find(|e| e.event_type == EventType::InterestPayment)
        .expect("IP");
    assert_eq!(ip.time, t("2013-04-01T00:00:00"));
    assert_eq!(ip.state.contract_performance, DQ);
    assert_eq!(
        events.last().expect("events").state.contract_performance,
        DF
    );
    assert!(events.iter().all(|e| e.time <= t("2013-05-15T00:00:00")));
}

#[test]
fn a_cure_within_the_grace_period_stops_the_escalation() {
    let raw = with(
        contract("LAM"),
        json!({"gracePeriod": "P1M", "delinquencyPeriod": "P3M"}),
    );
    let events = run(
        &raw,
        &[
            credit("loan01", "2013-02-15T00:00:00", DL),
            credit("loan01", "2013-03-01T00:00:00", PF),
        ],
    );
    assert_eq!(
        credit_events(&events),
        vec![
            (t("2013-02-15T00:00:00"), DL),
            (t("2013-03-01T00:00:00"), PF)
        ]
    );
    assert_eq!(
        events.last().expect("events").event_type,
        EventType::Maturity
    );
}

#[test]
fn same_time_events_before_the_credit_event_still_apply() {
    let raw = contract("PAM");
    let events = run(&raw, &[credit("loan01", "2013-04-01T00:00:00", DF)]);
    let tail: Vec<EventType> = events.iter().rev().take(2).map(|e| e.event_type).collect();
    assert_eq!(
        tail,
        vec![EventType::CreditEvent, EventType::InterestPayment]
    );
    // The interest was paid, so nothing is accrued at the default.
    assert_close(
        events.last().expect("events").state.accrued_interest,
        Decimal::ZERO,
        "IPAC",
    );

    // A default on the maturity date pays the last interest but not the
    // redemption.
    let events = run(&raw, &[credit("loan01", "2014-01-01T00:00:00", DF)]);
    assert!(events.iter().all(|e| e.event_type != EventType::Maturity));
    assert_eq!(
        events.last().expect("events").event_type,
        EventType::CreditEvent
    );
}

#[test]
fn unrelated_and_out_of_life_observations_change_nothing() {
    for ct in LOANS {
        let raw = contract(ct);
        let baseline = run(&raw, &[]);
        let events = run(
            &raw,
            &[
                credit("other", "2013-02-15T00:00:00", DF),
                credit("loan01", "2013-03-01T00:00:00", PF),
                credit(
                    "loan01",
                    "2013-03-15T00:00:00",
                    ContractPerformance::Matured,
                ),
                credit("loan01", "2014-06-01T00:00:00", DF),
                ObservedCreditEvent {
                    time: t("2013-04-15T00:00:00"),
                    contract_id: None,
                    performance: Some(DF),
                },
                ObservedCreditEvent {
                    time: t("2013-04-15T00:00:00"),
                    contract_id: Some("loan01".to_string()),
                    performance: None,
                },
            ],
        );
        assert_eq!(events, baseline, "{ct}");
    }
}

#[test]
fn a_contract_in_default_at_the_status_date_reports_nothing() {
    for ct in LOANS {
        let raw = with(contract(ct), json!({"contractPerformance": "DF"}));
        assert!(run(&raw, &[]).is_empty(), "{ct}");
    }
}

#[test]
fn an_initial_stage_escalates_from_the_non_performing_date_term() {
    let raw = with(
        contract("ANN"),
        json!({
            "contractPerformance": "DL",
            "nonPerformingDate": "2012-12-15T00:00:00",
            "delinquencyPeriod": "P3M"
        }),
    );
    let events = run(&raw, &[]);
    assert_eq!(events[0].state.contract_performance, DL);
    assert_eq!(
        events[0].state.non_performing_date,
        Some(t("2012-12-15T00:00:00"))
    );
    assert_eq!(credit_events(&events), vec![(t("2013-03-15T00:00:00"), DF)]);
    assert_eq!(
        events.last().expect("events").time,
        t("2013-03-15T00:00:00")
    );
}
