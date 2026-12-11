//! Fees (`FP`, `Feac`) in the fixed-income family (SI-021): PAM, LAM, NAM,
//! ANN and LAX schedule the techspec `FP` series `S(FEANX, FECL, MD)`
//! (anchor `IED + FECL` when `FEANX` is unset), accrue `Feac` in every state
//! transition, pay `sgn × FER` (`FEB = A`) or `Feac⁻ + Y(Sd⁻, t) × Nt⁻ × FER`
//! (`FEB = N`) at `FP` and reset `Feac` to zero there.
//!
//! Every contract is 1000 at 4 % (A365) from 2013-01-01 to 2014-01-01 with
//! quarterly interest (and, for the amortizers, quarterly redemptions of
//! 300) from 2013-04-01. The quarters have 90, 91, 92 and 92 days; the
//! half-years 181 and 184.

use actus_engine::{evaluate, ContractEvent, StateProvider};
use actus_model::{ContractTerms, EventType};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde_json::{json, Value};

fn assert_close(actual: Decimal, expected: Decimal, label: &str) {
    assert!(
        (actual - expected).abs() <= dec!(0.000000001),
        "{label}: expected {expected}, actual {actual}"
    );
}

/// `amount × days / 365`.
fn a365(amount: Decimal, days: i64) -> Decimal {
    amount * Decimal::from(days) / dec!(365)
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
        "currency": "USD"
    });
    if contract_type == "LAX" {
        raw["arrayCycleAnchorDateOfInterestPayment"] = json!("2013-04-01T00:00:00");
        raw["arrayCycleOfInterestPayment"] = json!("P3ML0");
        raw["arrayCycleAnchorDateOfPrincipalRedemption"] = json!("2013-04-01T00:00:00");
        raw["arrayCycleOfPrincipalRedemption"] = json!("P3ML0");
        raw["arrayNextPrincipalRedemptionPayment"] = json!(300);
        raw["arrayIncreaseDecrease"] = json!("DEC");
    } else {
        raw["cycleAnchorDateOfInterestPayment"] = json!("2013-04-01T00:00:00");
        raw["cycleOfInterestPayment"] = json!("P3ML0");
    }
    if matches!(contract_type, "LAM" | "NAM" | "ANN") {
        raw["cycleAnchorDateOfPrincipalRedemption"] = json!("2013-04-01T00:00:00");
        raw["cycleOfPrincipalRedemption"] = json!("P3ML0");
        raw["nextPrincipalRedemptionPayment"] = json!("300");
    }
    for (key, value) in extra.as_object().expect("object") {
        raw[key] = value.clone();
    }
    serde_json::from_value(raw).expect("terms")
}

/// A notional fee of 1 % p.a. paid half-yearly from `IED + P6M`.
fn notional_fee() -> Value {
    json!({ "feeRate": "0.01", "feeBasis": "N", "cycleOfFee": "P6ML0" })
}

/// An absolute fee of 5 paid at 2013-04-01, 2013-10-01 and maturity (a
/// short last stub).
fn absolute_fee() -> Value {
    json!({
        "feeRate": "5",
        "feeBasis": "A",
        "cycleAnchorDateOfFee": "2013-04-01T00:00:00",
        "cycleOfFee": "P6ML1"
    })
}

fn merged(mut base: Value, extra: Value) -> Value {
    for (key, value) in extra.as_object().expect("object") {
        base[key] = value.clone();
    }
    base
}

fn run(terms: &ContractTerms) -> Vec<ContractEvent> {
    evaluate(terms, &StateProvider::new()).expect("evaluates")
}

fn events_of(events: &[ContractEvent], event_type: EventType) -> Vec<&ContractEvent> {
    events
        .iter()
        .filter(|event| event.event_type == event_type)
        .collect()
}

fn at<'a>(events: &'a [ContractEvent], event_type: EventType, day: &str) -> &'a ContractEvent {
    events
        .iter()
        .find(|event| {
            event.event_type == event_type && event.time.format("%Y-%m-%d").to_string() == day
        })
        .unwrap_or_else(|| panic!("no {event_type:?} at {day}"))
}

fn fp_days(events: &[ContractEvent]) -> Vec<String> {
    events_of(events, EventType::FeePayment)
        .iter()
        .map(|event| event.time.format("%Y-%m-%d").to_string())
        .collect()
}

#[test]
fn contracts_without_a_fee_rate_schedule_no_fee_payment() {
    for contract_type in ["PAM", "LAM", "NAM", "ANN", "LAX"] {
        let events = run(&contract(contract_type, json!({})));
        assert!(fp_days(&events).is_empty(), "{contract_type}");
        assert!(events
            .iter()
            .all(|event| event.state.fee_accrued == Decimal::ZERO));
        // A zero fee rate leaves the FP schedule undefined too.
        let zero = run(&contract(
            contract_type,
            json!({ "feeRate": "0", "cycleOfFee": "P6ML0" }),
        ));
        assert!(fp_days(&zero).is_empty(), "{contract_type} FER = 0");
    }
}

#[test]
fn the_fp_series_anchors_at_ied_plus_fecl_and_ends_at_maturity() {
    for contract_type in ["PAM", "LAM", "NAM", "ANN", "LAX"] {
        let events = run(&contract(contract_type, notional_fee()));
        assert_eq!(
            fp_days(&events),
            ["2013-07-01", "2014-01-01"],
            "{contract_type}"
        );
        let anchored = run(&contract(contract_type, absolute_fee()));
        assert_eq!(
            fp_days(&anchored),
            ["2013-04-01", "2013-10-01", "2014-01-01"],
            "{contract_type}"
        );
    }
}

#[test]
fn an_anchor_without_a_cycle_pays_at_the_anchor_and_at_maturity() {
    let events = run(&contract(
        "PAM",
        json!({
            "feeRate": "5",
            "feeBasis": "A",
            "cycleAnchorDateOfFee": "2013-05-15T00:00:00"
        }),
    ));
    assert_eq!(fp_days(&events), ["2013-05-15", "2014-01-01"]);
}

#[test]
fn pam_notional_fee_accrues_on_the_notional_and_resets_at_fp() {
    let events = run(&contract("PAM", notional_fee()));
    let fee = |days| a365(dec!(10), days); // 1000 × 1 %
    assert_close(
        at(&events, EventType::InterestPayment, "2013-04-01")
            .state
            .fee_accrued,
        fee(90),
        "Feac at the first IP",
    );
    let fp1 = at(&events, EventType::FeePayment, "2013-07-01");
    assert_close(fp1.payoff, fee(181), "FP 2013-07-01");
    assert_eq!(fp1.state.fee_accrued, Decimal::ZERO);
    // The IP at the FP date follows FP (sequence 2 < 8): nothing accrued.
    assert_eq!(
        at(&events, EventType::InterestPayment, "2013-07-01")
            .state
            .fee_accrued,
        Decimal::ZERO
    );
    assert_close(
        at(&events, EventType::InterestPayment, "2013-10-01")
            .state
            .fee_accrued,
        fee(92),
        "Feac at 2013-10-01",
    );
    assert_close(
        at(&events, EventType::FeePayment, "2014-01-01").payoff,
        fee(184),
        "FP at maturity",
    );
    // The FP at maturity already paid the fee; MD pays the notional only.
    assert_close(
        at(&events, EventType::Maturity, "2014-01-01").payoff,
        dec!(1000),
        "MD",
    );
}

#[test]
fn a_liability_pays_the_notional_fee() {
    let events = run(&contract(
        "PAM",
        merged(notional_fee(), json!({ "contractRole": "RPL" })),
    ));
    assert_close(
        at(&events, EventType::FeePayment, "2013-07-01").payoff,
        -a365(dec!(10), 181),
        "RPL FP",
    );
}

#[test]
fn pam_absolute_fee_pays_the_rate_and_accrues_pro_rata() {
    let events = run(&contract("PAM", absolute_fee()));
    for fp in events_of(&events, EventType::FeePayment) {
        assert_eq!(fp.payoff, dec!(5), "{}", fp.time);
        assert_eq!(fp.state.fee_accrued, Decimal::ZERO);
    }
    // Before the first FP the period runs from IED: 90 of 90 days.
    assert_eq!(
        at(&events, EventType::InitialExchange, "2013-01-01")
            .state
            .fee_accrued,
        Decimal::ZERO
    );
    // The IP at the first FP date follows it and sees the reset.
    assert_eq!(
        at(&events, EventType::InterestPayment, "2013-04-01")
            .state
            .fee_accrued,
        Decimal::ZERO
    );
    // 91 of the 183 days from 2013-04-01 to 2013-10-01.
    assert_close(
        at(&events, EventType::InterestPayment, "2013-07-01")
            .state
            .fee_accrued,
        dec!(5) * dec!(91) / dec!(183),
        "Feac at 2013-07-01",
    );
    let liability = run(&contract(
        "PAM",
        merged(absolute_fee(), json!({ "contractRole": "RPL" })),
    ));
    for fp in events_of(&liability, EventType::FeePayment) {
        assert_eq!(fp.payoff, dec!(-5));
    }
    assert_close(
        at(&liability, EventType::InterestPayment, "2013-07-01")
            .state
            .fee_accrued,
        dec!(-5) * dec!(91) / dec!(183),
        "RPL Feac",
    );
}

#[test]
fn a_carried_fee_accrual_is_role_signed_and_paid_at_the_first_fp() {
    let events = run(&contract(
        "PAM",
        merged(
            notional_fee(),
            json!({ "contractRole": "RPL", "feeAccrued": "2" }),
        ),
    ));
    assert_eq!(
        at(&events, EventType::InitialExchange, "2013-01-01")
            .state
            .fee_accrued,
        dec!(-2)
    );
    assert_close(
        at(&events, EventType::FeePayment, "2013-07-01").payoff,
        -(dec!(2) + a365(dec!(10), 181)),
        "FP with a carried FEAC",
    );
}

#[test]
fn maturity_pays_a_fee_accrual_left_without_fp_schedule() {
    // FER = 0 leaves FP undefined; the carried FEAC is paid at MD.
    let events = run(&contract(
        "PAM",
        json!({ "feeRate": "0", "feeAccrued": "3" }),
    ));
    assert!(fp_days(&events).is_empty());
    let md = at(&events, EventType::Maturity, "2014-01-01");
    assert_close(md.payoff, dec!(1003), "MD with Feac");
    assert_eq!(md.state.fee_accrued, Decimal::ZERO);
}

#[test]
fn termination_resets_the_fee_accrual() {
    let events = run(&contract(
        "PAM",
        merged(
            notional_fee(),
            json!({
                "terminationDate": "2013-05-15T00:00:00",
                "priceAtTerminationDate": "1000"
            }),
        ),
    ));
    let td = at(&events, EventType::Termination, "2013-05-15");
    assert_eq!(td.state.fee_accrued, Decimal::ZERO);
    assert!(fp_days(&events).is_empty());
}

#[test]
fn a_progressed_contract_starts_from_the_accrual_since_the_last_fp() {
    let notional = run(&contract(
        "PAM",
        merged(
            notional_fee(),
            json!({ "statusDate": "2013-08-15T00:00:00" }),
        ),
    ));
    // Feac(t0) = Y(2013-07-01, 2013-08-15) × 1000 × 1 % (45 days); the
    // maturity FP pays the whole half-year.
    assert_close(
        at(&notional, EventType::InterestPayment, "2013-10-01")
            .state
            .fee_accrued,
        a365(dec!(10), 45 + 47),
        "N Feac after t0",
    );
    assert_close(
        at(&notional, EventType::FeePayment, "2014-01-01").payoff,
        a365(dec!(10), 184),
        "N FP after t0",
    );
    let absolute = run(&contract(
        "PAM",
        merged(
            absolute_fee(),
            json!({ "statusDate": "2013-08-15T00:00:00" }),
        ),
    ));
    // 2013-04-01 to 2013-10-01 is 183 days; the IP on 2013-10-01 follows
    // the FP there.
    assert_eq!(
        at(&absolute, EventType::InterestPayment, "2013-10-01")
            .state
            .fee_accrued,
        Decimal::ZERO
    );
    assert_eq!(
        at(&absolute, EventType::FeePayment, "2013-10-01").payoff,
        dec!(5)
    );
    // 2013-10-01 to 2014-01-01 is 92 days; no event in between, so check a
    // progressed start inside it: Feac(t0) = 61 / 92 × 5.
    let late = run(&contract(
        "PAM",
        merged(
            absolute_fee(),
            json!({
                "statusDate": "2013-12-01T00:00:00",
                "cycleAnchorDateOfInterestPayment": "2013-04-01T00:00:00",
                "cycleOfInterestPayment": "P1ML0"
            }),
        ),
    ));
    // The first event after t0 is the IP on 2013-12-01 itself (calc = t0).
    assert_close(
        at(&late, EventType::InterestPayment, "2013-12-01")
            .state
            .fee_accrued,
        dec!(5) * dec!(61) / dec!(92),
        "A Feac at t0",
    );
}

/// The notionals after each quarterly redemption, LAM: 700, 400, 100.
#[test]
fn lam_and_lax_notional_fee_accrues_on_the_amortizing_notional() {
    for contract_type in ["LAM", "LAX"] {
        let events = run(&contract(contract_type, notional_fee()));
        let fp1 = at(&events, EventType::FeePayment, "2013-07-01");
        // 1000 for 90 days, then 700 for 91 days (FP precedes PR on 07-01).
        assert_close(
            fp1.payoff,
            dec!(0.01) * (a365(dec!(1000), 90) + a365(dec!(700), 91)),
            contract_type,
        );
        let fp2 = at(&events, EventType::FeePayment, "2014-01-01");
        assert_close(
            fp2.payoff,
            dec!(0.01) * (a365(dec!(400), 92) + a365(dec!(100), 92)),
            contract_type,
        );
        assert_close(
            at(&events, EventType::Maturity, "2014-01-01").payoff,
            dec!(100),
            contract_type,
        );
    }
}

#[test]
fn nam_and_ann_notional_fee_accrues_on_the_net_amortizing_notional() {
    for contract_type in ["NAM", "ANN"] {
        let events = run(&contract(contract_type, notional_fee()));
        // The first PR redeems 300 net of the 90-day interest.
        let nt1 = dec!(1000) - (dec!(300) - a365(dec!(40), 90));
        let fp1 = at(&events, EventType::FeePayment, "2013-07-01");
        assert_close(
            fp1.payoff,
            dec!(0.01) * (a365(dec!(1000), 90) + a365(nt1, 91)),
            contract_type,
        );
        assert_close(
            at(&events, EventType::PrincipalRedemption, "2013-04-01")
                .state
                .notional_principal,
            nt1,
            contract_type,
        );
    }
}

#[test]
fn amortizers_pay_the_absolute_fee_at_each_fp() {
    for contract_type in ["LAM", "NAM", "ANN", "LAX"] {
        let events = run(&contract(contract_type, absolute_fee()));
        let fps = events_of(&events, EventType::FeePayment);
        assert_eq!(fps.len(), 3, "{contract_type}");
        for fp in fps {
            assert_eq!(fp.payoff, dec!(5), "{contract_type}");
            assert_eq!(fp.state.fee_accrued, Decimal::ZERO);
        }
        assert_close(
            at(&events, EventType::PrincipalRedemption, "2013-07-01")
                .state
                .fee_accrued,
            dec!(5) * dec!(91) / dec!(183),
            contract_type,
        );
    }
}

#[test]
fn fees_leave_the_interest_and_principal_flows_unchanged() {
    for contract_type in ["PAM", "LAM", "NAM", "ANN", "LAX"] {
        let plain = run(&contract(contract_type, json!({})));
        let fees = run(&contract(contract_type, notional_fee()));
        let strip = |events: &[ContractEvent]| -> Vec<(EventType, String, Decimal, Decimal)> {
            events
                .iter()
                .filter(|event| event.event_type != EventType::FeePayment)
                .map(|event| {
                    (
                        event.event_type,
                        event.time.to_string(),
                        event.payoff,
                        event.state.notional_principal,
                    )
                })
                .collect()
        };
        let mut expected = strip(&plain);
        let mut actual = strip(&fees);
        // MD pays the notional and interest in both (the FP at maturity
        // already paid the fee).
        expected.sort_by_key(|row| row.1.clone());
        actual.sort_by_key(|row| row.1.clone());
        assert_eq!(expected, actual, "{contract_type}");
    }
}
