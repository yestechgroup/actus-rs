//! Property tests for every engine type (milestone v0.4, #11).
//!
//! The inputs are the seed contracts of every engine type
//! (`actus_testgen::seed_cases`) and, through proptest, the structure-aware
//! mutations of them (`actus_testgen::generate`). Whenever a contract
//! evaluates, these must hold:
//!
//! - **Idempotence:** evaluating the same input twice gives byte-identical
//!   output.
//! - **Monotone schedules:** event dates never decrease.
//! - **Notional conservation (loan family):** while no scaling, capitalization
//!   or purchase/termination is involved, every change in the notional state
//!   is paid out by that event's payoff.
//!
//! Parity relationships between types are checked with independent
//! evaluations:
//!
//! - **Cap − floor = swap leg:** a CAPFL cap at strike `K` minus a CAPFL floor
//!   at `K` pays, on each date, what the floating underlying pays minus the
//!   same contract fixed at `K`.
//! - **Call − put = forward:** an OPTNS call minus a put at strike `K` pays
//!   what a FUTUR at futures price `K` on the same underlying pays.
//! - **Exercised bond (BNDCP):** an American BNDCP exercised on any day of
//!   its window is its bond up to `XD`, then one `STD` paying
//!   `OPS1 · Nt + Ipac` of the `XD` state; unexercised it is its bond.

use std::collections::BTreeMap;

use actus_wasm::dto::evaluate_json_with_risk;
use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use rust_decimal::Decimal;
use serde_json::{json, Value};

fn evaluate(terms: &str, scenario: &str) -> Option<Vec<Value>> {
    let result = evaluate_json_with_risk(terms, scenario).ok()?;
    let parsed: Value = serde_json::from_str(&result).ok()?;
    parsed["events"].as_array().cloned()
}

fn decimal(value: &Value) -> Decimal {
    value
        .as_str()
        .and_then(|s| s.parse().ok())
        .unwrap_or_default()
}

/// A date string that sorts chronologically. ACTUS reads `9999-12-31T23:59:59`
/// as the next midnight (techspec "Date/Time"), so derived dates can reach
/// the year 10000, which chrono writes as `+10000-…`; zero-pad the year.
fn sortable_date(date: &str) -> String {
    let date = date.trim_start_matches('+');
    let (year, rest) = date.split_once('-').unwrap_or((date, ""));
    format!("{year:0>6}-{rest}")
}

fn assert_idempotent_and_monotone(terms: &str, scenario: &str) {
    let first = evaluate_json_with_risk(terms, scenario);
    let second = evaluate_json_with_risk(terms, scenario);
    assert_eq!(first, second, "re-evaluation differs\n{terms}\n{scenario}");
    let Some(events) = evaluate(terms, scenario) else {
        return;
    };
    let dates: Vec<String> = events
        .iter()
        .map(|e| sortable_date(e["eventDate"].as_str().unwrap_or_default()))
        .collect();
    assert!(
        dates.windows(2).all(|w| w[0] <= w[1]),
        "event dates decrease: {dates:?}\n{terms}"
    );
}

#[test]
fn seeds_evaluate_idempotently_with_monotone_schedules() {
    let seeds = actus_testgen::seed_cases();
    assert!(seeds.len() > 100);
    for seed in &seeds {
        assert_idempotent_and_monotone(&seed.terms, &seed.scenario);
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 256,
        rng_seed: RngSeed::Fixed(0x00AC_7004),
        failure_persistence: None,
        max_shrink_iters: 64,
        ..ProptestConfig::default()
    })]

    #[test]
    fn generated_cases_evaluate_idempotently_with_monotone_schedules(
        bytes in proptest::collection::vec(any::<u8>(), 0..256)
    ) {
        let case = actus_testgen::generate(&bytes);
        assert_idempotent_and_monotone(&case.terms, &case.scenario);
    }
}

/// Loan types whose `NT` state is the role-signed outstanding principal.
const LOAN_TYPES: [&str; 6] = ["PAM", "LAM", "NAM", "ANN", "LAX", "CLM"];

/// Terms that legitimately move the notional without a matching payoff, or
/// scale the payoff away from it.
const NON_CONSERVING_TERMS: [&str; 6] = [
    "scalingEffect",
    "cycleAnchorDateOfInterestCalculationBase",
    "capitalizationEndDate",
    "purchaseDate",
    "terminationDate",
    "contractPerformance",
];

/// Events that settle principal: the payoff is the notional change, with
/// the sign flipped (a positive payoff to the holder reduces what is owed).
/// `MD` carries only principal because the same-date `IP` pays the final
/// accrual first.
const PRINCIPAL_EVENTS: [&str; 5] = ["PR", "MD", "PP", "PI", "IED"];

/// Decimal division rounds in the 28th significant digit; allow a relative
/// 1e-20 so only real leaks fail.
fn tolerance(amount: Decimal) -> Decimal {
    Decimal::new(1, 12).max(amount.abs() * Decimal::new(1, 20))
}

#[test]
fn loan_family_notional_changes_are_paid_out() {
    let mut checked = 0;
    for seed in actus_testgen::seed_cases() {
        let terms: Value = serde_json::from_str(&seed.terms).expect("seed terms");
        let contract_type = terms["contractType"].as_str().unwrap_or_default();
        if !LOAN_TYPES.contains(&contract_type)
            || NON_CONSERVING_TERMS
                .iter()
                .any(|t| !terms[*t].is_null() && terms[*t] != json!("PF"))
            || !terms["premiumDiscountAtIED"].is_null()
            || seed.scenario.contains("\"IPCI\"")
        {
            continue;
        }
        let Some(events) = evaluate(&seed.terms, &seed.scenario) else {
            continue;
        };
        // A progressed contract (IED before the status date) starts from the
        // role-signed terms notional rather than from zero.
        let mut notional = if events.first().is_some_and(|e| e["eventType"] != "IED") {
            let role = terms["contractRole"].as_str().unwrap_or_default();
            let amount: Decimal = terms["notionalPrincipal"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .parse()
                .unwrap_or_default();
            if role == "RPL" {
                -amount
            } else {
                amount
            }
        } else {
            Decimal::ZERO
        };
        for event in &events {
            let event_type = event["eventType"].as_str().unwrap_or_default();
            let after = decimal(&event["notionalPrincipal"]);
            let change = after - notional;
            notional = after;
            if event_type == "IPCI" || event_type == "AD" || event_type.starts_with("IPCB") {
                continue;
            }
            let payoff = decimal(&event["payoff"]);
            let expected = if PRINCIPAL_EVENTS.contains(&event_type) {
                -change
            } else {
                // Any other event leaves the notional alone.
                Decimal::ZERO
            };
            let actual = if PRINCIPAL_EVENTS.contains(&event_type) {
                payoff
            } else {
                change
            };
            assert!(
                (actual - expected).abs() <= tolerance(expected),
                "{contract_type} {event_type} {}: {actual} != {expected}\n{}\n{:?}",
                event["eventDate"],
                seed.terms,
                events
                    .iter()
                    .map(|e| format!(
                        "{} {} {}",
                        e["eventDate"], e["eventType"], e["notionalPrincipal"]
                    ))
                    .take(6)
                    .collect::<Vec<_>>()
            );
        }
        checked += 1;
    }
    assert!(checked >= 40, "only {checked} loan seeds checked");
}

/// Sums payoffs of the given event types per event date.
fn payoffs_by_date(events: &[Value], types: &[&str]) -> BTreeMap<String, Decimal> {
    let mut sums = BTreeMap::new();
    for event in events {
        if types.contains(&event["eventType"].as_str().unwrap_or_default()) {
            *sums
                .entry(event["eventDate"].as_str().unwrap_or_default().to_string())
                .or_insert(Decimal::ZERO) += decimal(&event["payoff"]);
        }
    }
    sums
}

fn capfl_terms(strike: Decimal, cap: bool) -> Value {
    let mut terms = json!({
        "contractType": "CAPFL",
        "contractID": "parity",
        "contractRole": "RPA",
        "currency": "USD",
        "statusDate": "2025-01-01T00:00:00",
        "initialExchangeDate": "2025-01-01T00:00:00",
        "maturityDate": "2026-01-01T00:00:00",
        "notionalPrincipal": "1000000",
        "nominalInterestRate": "0.02",
        "cycleAnchorDateOfInterestPayment": "2025-01-01T00:00:00",
        "cycleOfInterestPayment": "P3ML0",
        "cycleAnchorDateOfRateReset": "2025-01-01T00:00:00",
        "cycleOfRateReset": "P3ML0",
        "marketObjectCodeOfRateReset": "IDX",
        "dayCountConvention": "30E360"
    });
    terms[if cap { "lifeCap" } else { "lifeFloor" }] = json!(strike.to_string());
    terms
}

fn rate_scenario(rates: &[Decimal; 4]) -> String {
    let times = [
        "2025-01-01T00:00:00",
        "2025-04-01T00:00:00",
        "2025-07-01T00:00:00",
        "2025-10-01T00:00:00",
    ];
    let series: serde_json::Map<String, Value> = times
        .iter()
        .zip(rates)
        .map(|(t, r)| ((*t).to_string(), json!(r.to_string())))
        .collect();
    json!({
        "rates": { "IDX": series },
        "fxRates": {},
        "unitPrices": {},
        "observedEvents": [],
        "creditEvents": []
    })
    .to_string()
}

fn basis_points() -> impl Strategy<Value = Decimal> {
    (0i64..1500).prop_map(|bp| Decimal::new(bp, 4))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    #[test]
    fn cap_minus_floor_is_the_swap_leg(
        strike in basis_points(),
        rates in [basis_points(), basis_points(), basis_points(), basis_points()],
    ) {
        let scenario = rate_scenario(&rates);
        let run = |terms: &Value| {
            evaluate(&terms.to_string(), &scenario).expect("parity contract evaluates")
        };
        let cap = payoffs_by_date(&run(&capfl_terms(strike, true)), &["IP"]);
        let floor = payoffs_by_date(&run(&capfl_terms(strike, false)), &["IP"]);

        let mut floating = capfl_terms(strike, true);
        floating["contractType"] = json!("PAM");
        floating.as_object_mut().expect("object").remove("lifeCap");
        let mut fixed = floating.clone();
        for key in [
            "cycleAnchorDateOfRateReset",
            "cycleOfRateReset",
            "marketObjectCodeOfRateReset",
        ] {
            fixed.as_object_mut().expect("object").remove(key);
        }
        fixed["nominalInterestRate"] = json!(strike.to_string());
        let floating = payoffs_by_date(&run(&floating), &["IP"]);
        let fixed = payoffs_by_date(&run(&fixed), &["IP"]);

        prop_assert!(floating.len() >= 4 && !cap.is_empty() && !floor.is_empty());
        for (date, float_pay) in &floating {
            let swap_leg = float_pay - fixed.get(date).copied().unwrap_or_default();
            let options = cap.get(date).copied().unwrap_or_default()
                - floor.get(date).copied().unwrap_or_default();
            prop_assert!(
                (options - swap_leg).abs() <= Decimal::new(1, 6),
                "{date}: cap - floor = {options}, swap leg = {swap_leg}"
            );
        }
    }

    #[test]
    fn call_minus_put_is_the_forward(
        strike in 1i64..500,
        spot in 1i64..500,
        quantity in 1i64..1000,
    ) {
        let scenario = json!({
            "rates": {},
            "fxRates": {},
            "unitPrices": { "EQ": { "2025-06-30T00:00:00": spot.to_string() } },
            "observedEvents": [],
            "creditEvents": []
        })
        .to_string();
        let option = |option_type: &str| {
            json!({
                "contractType": "OPTNS",
                "contractID": "parity",
                "contractRole": "RPA",
                "currency": "USD",
                "statusDate": "2025-01-01T00:00:00",
                "maturityDate": "2025-06-30T00:00:00",
                "notionalPrincipal": quantity.to_string(),
                "optionType": option_type,
                "optionStrike1": strike.to_string(),
                "exerciseDate": "2025-06-30T00:00:00",
                "marketObjectCode": "EQ"
            })
        };
        let forward = json!({
            "contractType": "FUTUR",
            "contractID": "parity",
            "contractRole": "RPA",
            "currency": "USD",
            "statusDate": "2025-01-01T00:00:00",
            "maturityDate": "2025-06-30T00:00:00",
            "notionalPrincipal": quantity.to_string(),
            "futuresPrice": strike.to_string(),
            "marketObjectCode": "EQ"
        });
        let total = |terms: &Value| -> Decimal {
            evaluate(&terms.to_string(), &scenario)
                .expect("parity contract evaluates")
                .iter()
                .map(|e| decimal(&e["payoff"]))
                .sum()
        };
        let call = total(&option("C"));
        let put = total(&option("P"));
        let fwd = total(&forward);
        // Not vacuous: exactly one of the two options is in the money unless
        // spot equals strike.
        prop_assert_eq!(call.is_zero() && put.is_zero(), spot == strike);
        prop_assert_eq!(call - put, fwd, "call {} put {} forward {}", call, put, fwd);
    }
}

/// A BNDCP holding (or, with `RPL`, issuing) an American callable over a
/// 1M two-year 4% A365 bullet bond with quarterly coupons.
fn bndcp_terms(role: &str, strike: Decimal) -> Value {
    json!({
        "contractType": "BNDCP",
        "contractID": "callable",
        "contractRole": role,
        "statusDate": "2025-01-01T00:00:00",
        "currency": "USD",
        "optionType": "C",
        "optionExerciseType": "A",
        "optionStrike1": strike.to_string(),
        "contractStructure": [{
            "object": {
                "contractType": "PAM",
                "contractID": "bond",
                "contractRole": "RPA",
                "statusDate": "2025-01-01T00:00:00",
                "contractDealDate": "2025-01-01T00:00:00",
                "currency": "USD",
                "notionalPrincipal": "1000000",
                "initialExchangeDate": "2025-01-02T00:00:00",
                "maturityDate": "2027-01-02T00:00:00",
                "nominalInterestRate": "0.04",
                "cycleAnchorDateOfInterestPayment": "2025-04-02T00:00:00",
                "cycleOfInterestPayment": "P3ML0",
                "dayCountConvention": "A365"
            },
            "referenceType": "CNT",
            "referenceRole": "UDL"
        }]
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    #[test]
    fn an_exercised_bond_is_the_bond_up_to_xd_then_redeemed(
        month in 0i64..24,
        day in 3i64..29,
        strike_bp in 9000i64..11000,
        issuer in any::<bool>(),
    ) {
        let role = if issuer { "RPL" } else { "RPA" };
        let sign = if issuer { -Decimal::ONE } else { Decimal::ONE };
        let strike = Decimal::new(strike_bp, 4);
        let terms = bndcp_terms(role, strike);
        let xd = format!(
            "{}-{:02}-{:02}T00:00:00",
            2025 + month / 12,
            month % 12 + 1,
            day
        );
        let scenario = |observed: Value| {
            json!({
                "rates": {},
                "fxRates": {},
                "unitPrices": {},
                "observedEvents": observed,
                "creditEvents": []
            })
            .to_string()
        };
        let bond = evaluate(&terms["contractStructure"][0]["object"].to_string(), &scenario(json!([])))
            .expect("bond evaluates");
        let unexercised = evaluate(&terms.to_string(), &scenario(json!([])))
            .expect("unexercised evaluates");
        prop_assert_eq!(unexercised.len(), bond.len());
        for (wrapped, own) in unexercised.iter().zip(&bond) {
            prop_assert_eq!(decimal(&wrapped["payoff"]), sign * decimal(&own["payoff"]));
        }

        let events = evaluate(
            &terms.to_string(),
            &scenario(json!([{ "eventType": "XD", "time": xd }])),
        )
        .expect("exercised evaluates");
        let at = events
            .iter()
            .position(|e| e["eventType"] == "XD")
            .expect("one XD");
        prop_assert_eq!(events[at]["eventDate"].as_str(), Some(xd.as_str()));
        prop_assert_eq!(at + 2, events.len(), "XD, STD end the stream");
        let kept: Vec<&Value> = bond
            .iter()
            .filter(|e| sortable_date(e["eventDate"].as_str().unwrap_or_default()) <= sortable_date(&xd))
            .collect();
        prop_assert_eq!(kept.len(), at);
        for (wrapped, own) in events[..at].iter().zip(kept) {
            prop_assert_eq!(&wrapped["eventType"], &own["eventType"]);
            prop_assert_eq!(decimal(&wrapped["payoff"]), sign * decimal(&own["payoff"]));
        }
        let state = &events[at];
        let redemption = strike * decimal(&state["notionalPrincipal"]) + decimal(&state["accruedInterest"]);
        let std = &events[at + 1];
        prop_assert_eq!(&std["eventType"], "STD");
        prop_assert_eq!(decimal(&std["payoff"]), redemption);
        prop_assert!(sign * redemption >= strike * Decimal::new(1_000_000, 0));
    }
}
