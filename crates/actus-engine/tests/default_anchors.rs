//! Default cycle anchors in the fixed-income family (SI-037): an unset
//! `IPANX`, `PRANX`, `RRANX`, `SCANX` or `IPCBANX` with its cycle set reads
//! as `IED + cycle` (techspec PAM schedule rows `IP`, `IPCI`, `RR`, `RRF`,
//! `SC`, the LAM rows `PR` and `IPCB`, and the `t^-` rules of the LAM/NAM
//! `Md` and LAM `Prnxt` states).
//!
//! Every contract is 1000 at 5 % (30E360) from 2026-01-01 to 2027-01-01
//! with half-yearly cycles, so each half-year accrues exactly 25 per 1000.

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

fn contract(contract_type: &str, extra: Value) -> ContractTerms {
    let mut raw = json!({
        "contractType": contract_type,
        "contractID": "x",
        "contractRole": "RPA",
        "currency": "USD",
        "statusDate": "2025-12-31T00:00:00",
        "initialExchangeDate": "2026-01-01T00:00:00",
        "maturityDate": "2027-01-01T00:00:00",
        "notionalPrincipal": "1000",
        "nominalInterestRate": "0.05",
        "dayCountConvention": "30E360",
        "cycleOfInterestPayment": "P6ML0"
    });
    if contract_type != "PAM" {
        raw["cycleOfPrincipalRedemption"] = json!("P6ML0");
    }
    for (key, value) in extra.as_object().expect("object") {
        raw[key] = value.clone();
    }
    serde_json::from_value(raw).expect("terms")
}

fn run(terms: &ContractTerms, risk: &StateProvider) -> Vec<ContractEvent> {
    evaluate(terms, risk).expect("evaluates")
}

/// `(type, date, payoff)` of every event, in emission order.
fn flows(events: &[ContractEvent]) -> Vec<(EventType, String, Decimal)> {
    events
        .iter()
        .map(|e| {
            (
                e.event_type,
                e.time.format("%Y-%m-%d").to_string(),
                e.payoff,
            )
        })
        .collect()
}

fn assert_flows(events: &[ContractEvent], expected: &[(EventType, &str, Decimal)]) {
    let actual = flows(events);
    assert_eq!(actual.len(), expected.len(), "{actual:?}");
    for ((ty, at, payoff), (ety, eat, epayoff)) in actual.iter().zip(expected) {
        assert_eq!((ty, at.as_str()), (ety, *eat), "{actual:?}");
        assert_close(*payoff, *epayoff, &format!("{ety:?} {eat}"));
    }
}

/// Omitting `anchor` evaluates exactly as setting it to `IED + cycle`.
fn assert_default_equals_explicit(
    terms: &ContractTerms,
    anchor: &str,
    at: &str,
    risk: &StateProvider,
) {
    let mut raw = serde_json::to_value(terms).expect("serializes");
    raw[anchor] = json!(at);
    let explicit: ContractTerms = serde_json::from_value(raw).expect("terms");
    assert_eq!(run(terms, risk), run(&explicit, risk), "{anchor}");
}

use EventType::{
    InitialExchange as Ied, InterestCalculationBaseFixing as Ipcb, InterestPayment as Ip,
    Maturity as Md, PrincipalPaymentAmountFixing as Prf, PrincipalRedemption as Pr,
    RateResetFixed as Rrf, RateResetVariable as Rr, ScalingIndexFixing as Sc,
};

#[test]
fn pam_interest_defaults_to_ied_plus_cycle() {
    let pam = contract("PAM", json!({}));
    let risk = StateProvider::new();
    assert_flows(
        &run(&pam, &risk),
        &[
            (Ied, "2026-01-01", dec!(-1000)),
            (Ip, "2026-07-01", dec!(25)),
            (Ip, "2027-01-01", dec!(25)),
            (Md, "2027-01-01", dec!(1000)),
        ],
    );
    assert_default_equals_explicit(
        &pam,
        "cycleAnchorDateOfInterestPayment",
        "2026-07-01T00:00:00",
        &risk,
    );
}

#[test]
fn lam_redemption_defaults_to_ied_plus_cycle() {
    let lam = contract("LAM", json!({"nextPrincipalRedemptionPayment": "500"}));
    let risk = StateProvider::new();
    assert_flows(
        &run(&lam, &risk),
        &[
            (Ied, "2026-01-01", dec!(-1000)),
            (Pr, "2026-07-01", dec!(500)),
            (Ip, "2026-07-01", dec!(25)),
            (Ip, "2027-01-01", dec!(12.5)),
            (Md, "2027-01-01", dec!(500)),
        ],
    );
    assert_default_equals_explicit(
        &lam,
        "cycleAnchorDateOfPrincipalRedemption",
        "2026-07-01T00:00:00",
        &risk,
    );
}

#[test]
fn lam_maturity_inference_starts_at_the_default_anchor() {
    // Md = t^- + (ceil(NT / PRNXT) - 1) x PRCL with t^- = IED + PRCL (SI-026).
    let mut lam = contract("LAM", json!({"nextPrincipalRedemptionPayment": "500"}));
    lam.maturity_date = None;
    let events = run(&lam, &StateProvider::new());
    let md = events.iter().find(|e| e.event_type == Md).expect("MD");
    assert_eq!(md.time, t("2027-01-01T00:00:00"));
    assert_close(md.payoff, dec!(500), "MD");
}

#[test]
fn nam_redemption_defaults_to_ied_plus_cycle() {
    let nam = contract("NAM", json!({"nextPrincipalRedemptionPayment": "600"}));
    let risk = StateProvider::new();
    // PR pays PRNXT net of the period interest: 600 - 25; 425 remain.
    assert_flows(
        &run(&nam, &risk),
        &[
            (Ied, "2026-01-01", dec!(-1000)),
            (Pr, "2026-07-01", dec!(575)),
            (Ip, "2026-07-01", dec!(25)),
            (Ip, "2027-01-01", dec!(10.625)),
            (Md, "2027-01-01", dec!(425)),
        ],
    );
    assert_default_equals_explicit(
        &nam,
        "cycleAnchorDateOfPrincipalRedemption",
        "2026-07-01T00:00:00",
        &risk,
    );
}

#[test]
fn ann_redemption_and_annuity_default_to_ied_plus_cycle() {
    let ann = contract("ANN", json!({}));
    let risk = StateProvider::new();
    // Two half-yearly periods at 2.5 %: A = 1000 x 0.025 x 1.025^2 / (1.025^2 - 1).
    let annuity = dec!(26.265625) / dec!(0.050625);
    let first = annuity - dec!(25);
    let remaining = dec!(1000) - first;
    let events = run(&ann, &risk);
    assert_flows(
        &events,
        &[
            (Ied, "2026-01-01", dec!(-1000)),
            (Prf, "2026-06-30", dec!(0)),
            (Pr, "2026-07-01", first),
            (Ip, "2026-07-01", dec!(25)),
            (Ip, "2027-01-01", remaining * dec!(0.025)),
            (Md, "2027-01-01", remaining),
        ],
    );
    assert_default_equals_explicit(
        &ann,
        "cycleAnchorDateOfPrincipalRedemption",
        "2026-07-01T00:00:00",
        &risk,
    );
}

fn rate_provider() -> StateProvider {
    StateProvider::new()
        .with_rate("RATE", t("2025-12-01T00:00:00"), dec!(0.05))
        .with_rate("RATE", t("2026-06-01T00:00:00"), dec!(0.06))
}

#[test]
fn rate_reset_defaults_to_ied_plus_cycle() {
    let pam = contract(
        "PAM",
        json!({"cycleOfRateReset": "P6ML1", "marketObjectCodeOfRateReset": "RATE"}),
    );
    let risk = rate_provider();
    assert_flows(
        &run(&pam, &risk),
        &[
            (Ied, "2026-01-01", dec!(-1000)),
            (Ip, "2026-07-01", dec!(25)),
            (Rr, "2026-07-01", dec!(0)),
            (Ip, "2027-01-01", dec!(30)),
            (Md, "2027-01-01", dec!(1000)),
        ],
    );
    assert_default_equals_explicit(
        &pam,
        "cycleAnchorDateOfRateReset",
        "2026-07-01T00:00:00",
        &risk,
    );
}

#[test]
fn fixed_rate_reset_defaults_to_ied_plus_cycle() {
    let pam = contract(
        "PAM",
        json!({
            "cycleOfRateReset": "P6ML1",
            "marketObjectCodeOfRateReset": "RATE",
            "nextResetRate": "0.07"
        }),
    );
    let risk = rate_provider();
    let events = run(&pam, &risk);
    let rrf = events.iter().find(|e| e.event_type == Rrf).expect("RRF");
    assert_eq!(rrf.time, t("2026-07-01T00:00:00"));
    let last_ip = events.iter().rfind(|e| e.event_type == Ip).expect("IP");
    assert_close(last_ip.payoff, dec!(35), "IP after RRF");
    assert_default_equals_explicit(
        &pam,
        "cycleAnchorDateOfRateReset",
        "2026-07-01T00:00:00",
        &risk,
    );
}

#[test]
fn scaling_index_defaults_to_ied_plus_cycle() {
    let pam = contract(
        "PAM",
        json!({
            "scalingEffect": "I00",
            "cycleOfScalingIndex": "P6ML1",
            "marketObjectCodeOfScalingIndex": "IDX",
            "scalingIndexAtContractDealDate": "100"
        }),
    );
    let risk = StateProvider::new()
        .with_index("IDX", t("2025-12-01T00:00:00"), dec!(100))
        .with_index("IDX", t("2026-06-01T00:00:00"), dec!(110));
    assert_flows(
        &run(&pam, &risk),
        &[
            (Ied, "2026-01-01", dec!(-1000)),
            (Ip, "2026-07-01", dec!(25)),
            (Sc, "2026-07-01", dec!(0)),
            (Ip, "2027-01-01", dec!(27.5)),
            (Md, "2027-01-01", dec!(1000)),
        ],
    );
    assert_default_equals_explicit(
        &pam,
        "cycleAnchorDateOfScalingIndex",
        "2026-07-01T00:00:00",
        &risk,
    );
}

#[test]
fn interest_calculation_base_defaults_to_ied_plus_cycle() {
    let lam = contract(
        "LAM",
        json!({
            "nextPrincipalRedemptionPayment": "500",
            "interestCalculationBase": "NTL",
            "interestCalculationBaseAmount": "800",
            "cycleOfInterestCalculationBase": "P3ML1"
        }),
    );
    let risk = StateProvider::new();
    // Base 800 to 2026-04-01 (10), then 1000 (12.5); after the PR the
    // 2026-07-01 fixing re-fixes it to 500 (IPCB sorts after PR).
    assert_flows(
        &run(&lam, &risk),
        &[
            (Ied, "2026-01-01", dec!(-1000)),
            (Ipcb, "2026-04-01", dec!(0)),
            (Pr, "2026-07-01", dec!(500)),
            (Ip, "2026-07-01", dec!(22.5)),
            (Ipcb, "2026-07-01", dec!(0)),
            (Ipcb, "2026-10-01", dec!(0)),
            (Ip, "2027-01-01", dec!(12.5)),
            (Md, "2027-01-01", dec!(500)),
        ],
    );
    assert_default_equals_explicit(
        &lam,
        "cycleAnchorDateOfInterestCalculationBase",
        "2026-04-01T00:00:00",
        &risk,
    );
}

#[test]
fn progressed_contracts_roll_the_default_anchor_past_the_status_date() {
    // IED + IPCL = 2024-07-01 precedes the status date: the accrual at the
    // status date runs from the last schedule point 2025-07-01.
    let progressed = json!({"initialExchangeDate": "2024-01-01T00:00:00"});
    let pam = contract("PAM", progressed.clone());
    let risk = StateProvider::new();
    assert_flows(
        &run(&pam, &risk),
        &[
            (Ip, "2026-01-01", dec!(25)),
            (Ip, "2026-07-01", dec!(25)),
            (Ip, "2027-01-01", dec!(25)),
            (Md, "2027-01-01", dec!(1000)),
        ],
    );
    let mut lam_extra = progressed;
    lam_extra["nextPrincipalRedemptionPayment"] = json!("100");
    let lam = contract("LAM", lam_extra);
    assert_flows(
        &run(&lam, &risk),
        &[
            (Pr, "2026-01-01", dec!(100)),
            (Ip, "2026-01-01", dec!(25)),
            (Pr, "2026-07-01", dec!(100)),
            (Ip, "2026-07-01", dec!(22.5)),
            (Ip, "2027-01-01", dec!(20)),
            (Md, "2027-01-01", dec!(800)),
        ],
    );
    assert_default_equals_explicit(
        &lam,
        "cycleAnchorDateOfPrincipalRedemption",
        "2024-07-01T00:00:00",
        &risk,
    );
}

#[test]
fn explicit_anchors_and_absent_cycles_are_untouched() {
    // An explicit anchor wins over the default.
    let anchored = contract(
        "PAM",
        json!({"cycleAnchorDateOfInterestPayment": "2026-04-01T00:00:00"}),
    );
    let ip_dates: Vec<String> = flows(&run(&anchored, &StateProvider::new()))
        .into_iter()
        .filter(|(ty, _, _)| *ty == Ip)
        .map(|(_, at, _)| at)
        .collect();
    // The long last stub folds 2026-10-01 into the final period.
    assert_eq!(ip_dates, ["2026-04-01", "2027-01-01"]);
    // Neither an anchor nor a cycle: no interest schedule.
    let mut bullet = contract("PAM", json!({}));
    bullet.cycle_of_interest_payment = None;
    let events = run(&bullet, &StateProvider::new());
    assert!(events.iter().all(|e| e.event_type != Ip));
}

/// Every event of `events` falls at or before `end`.
fn assert_nothing_after(events: &[ContractEvent], end: &str, label: &str) {
    let end = t(end);
    let late: Vec<_> = flows(events)
        .into_iter()
        .zip(events)
        .filter(|(_, e)| e.time > end)
        .map(|(flow, _)| flow)
        .collect();
    assert!(late.is_empty(), "{label}: events after {end}: {late:?}");
}

/// A cycle anchor at or after the schedule end `T` yields the single
/// element `T` (SI-038): no cyclic event is reported after maturity, and
/// the period interest is paid at `MD`.
#[test]
fn anchors_past_maturity_schedule_nothing_after_it() {
    let short = json!({
        "maturityDate": "2026-09-01T00:00:00",
        "cycleOfInterestPayment": "P1YL0"
    });
    let risk = rate_provider();
    // 1000 x 5 % x 240/360 for the eight months to maturity.
    let interest = dec!(1000) * dec!(0.05) * dec!(240) / dec!(360);
    for anchor in [
        None,
        Some("2027-01-01T00:00:00"),
        Some("2026-09-01T00:00:00"),
    ] {
        let mut extra = short.clone();
        if let Some(anchor) = anchor {
            extra["cycleAnchorDateOfInterestPayment"] = json!(anchor);
        }
        let pam = contract("PAM", extra);
        assert_flows(
            &run(&pam, &risk),
            &[
                (Ied, "2026-01-01", dec!(-1000)),
                (Ip, "2026-09-01", interest),
                (Md, "2026-09-01", dec!(1000)),
            ],
        );
    }
    // Reset, scaling and fee anchors past maturity schedule nothing.
    let mut extra = short.clone();
    extra["cycleOfRateReset"] = json!("P1YL1");
    extra["marketObjectCodeOfRateReset"] = json!("RATE");
    extra["scalingEffect"] = json!("I00");
    extra["cycleAnchorDateOfScalingIndex"] = json!("2026-12-01T00:00:00");
    extra["cycleOfScalingIndex"] = json!("P1ML1");
    extra["marketObjectCodeOfScalingIndex"] = json!("IDX");
    extra["scalingIndexAtContractDealDate"] = json!("100");
    extra["feeRate"] = json!("0.01");
    extra["cycleAnchorDateOfFee"] = json!("2026-12-01T00:00:00");
    extra["cycleOfFee"] = json!("P1ML1");
    let pam = contract("PAM", extra);
    let events = run(
        &pam,
        &risk
            .clone()
            .with_index("IDX", t("2025-01-01T00:00:00"), dec!(100)),
    );
    assert_nothing_after(&events, "2026-09-01T00:00:00", "PAM");
    assert!(events
        .iter()
        .all(|e| !matches!(e.event_type, Rr | Sc) || e.time <= t("2026-09-01T00:00:00")));
}

#[test]
fn redemption_anchors_past_maturity_redeem_at_maturity() {
    for contract_type in ["LAM", "NAM", "ANN", "LAX"] {
        let lam = contract(
            contract_type,
            json!({
                "maturityDate": "2026-09-01T00:00:00",
                "cycleAnchorDateOfPrincipalRedemption": "2027-01-01T00:00:00",
                "cycleOfInterestPayment": "P1YL0",
                "nextPrincipalRedemptionPayment": "100"
            }),
        );
        let events = run(&lam, &StateProvider::new());
        assert_nothing_after(&events, "2026-09-01T00:00:00", contract_type);
        assert!(
            events.iter().all(|e| e.event_type != Pr),
            "{contract_type}: {:?}",
            flows(&events)
        );
        let md = events.iter().find(|e| e.event_type == Md).expect("MD");
        assert_close(md.payoff, dec!(1000), contract_type);
    }
}

#[test]
fn clm_and_swppv_anchors_past_maturity_schedule_nothing_after_it() {
    let base = json!({
        "contractID": "x",
        "contractRole": "RPA",
        "currency": "USD",
        "statusDate": "2025-12-31T00:00:00",
        "initialExchangeDate": "2026-01-01T00:00:00",
        "maturityDate": "2026-09-01T00:00:00",
        "notionalPrincipal": "1000",
        "nominalInterestRate": "0.05",
        "dayCountConvention": "30E360",
        "cycleAnchorDateOfInterestPayment": "2027-01-01T00:00:00",
        "cycleOfInterestPayment": "P1ML1",
        "cycleAnchorDateOfRateReset": "2027-01-01T00:00:00",
        "cycleOfRateReset": "P1ML1",
        "marketObjectCodeOfRateReset": "RATE"
    });
    for (contract_type, role) in [("CLM", "RPA"), ("SWPPV", "RFL")] {
        let mut raw = base.clone();
        raw["contractType"] = json!(contract_type);
        raw["contractRole"] = json!(role);
        let terms: ContractTerms = serde_json::from_value(raw).expect("terms");
        let events = run(&terms, &rate_provider());
        assert_nothing_after(&events, "2026-09-01T00:00:00", contract_type);
        assert!(
            events
                .iter()
                .any(|e| e.event_type == Ip && e.time == t("2026-09-01T00:00:00")),
            "{contract_type}: {:?}",
            flows(&events)
        );
    }
}

#[test]
fn lax_array_anchors_past_maturity_are_dropped() {
    let lax = contract(
        "LAX",
        json!({
            "maturityDate": "2026-09-01T00:00:00",
            "arrayCycleAnchorDateOfPrincipalRedemption": ["2026-03-01T00:00:00", "2027-01-01T00:00:00"],
            "arrayCycleOfPrincipalRedemption": ["P1ML1"],
            "arrayNextPrincipalRedemptionPayment": ["100", "100"],
            "arrayIncreaseDecrease": ["DEC", "DEC"]
        }),
    );
    let events = run(&lax, &StateProvider::new());
    assert_nothing_after(&events, "2026-09-01T00:00:00", "LAX");
    // Monthly 100 from March to August, the rest at maturity.
    assert_eq!(
        events.iter().filter(|e| e.event_type == Pr).count(),
        6,
        "{:?}",
        flows(&events)
    );
    let md = events.iter().find(|e| e.event_type == Md).expect("MD");
    assert_close(md.payoff, dec!(400), "LAX MD");
}
