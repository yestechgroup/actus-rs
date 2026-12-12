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
//! - **Bond with warrant (BNDWR):** the package pays its bond plus each
//!   warrant times its quantity, under the parent role, at any spot price.
//! - **Exotic annuity (ANX):** with one segment and no rate reset it pays
//!   what ANN pays.
//! - **Perpetual bond (PBN):** no principal is repaid before termination;
//!   the notional holds from `IED` until `TD`.
//! - **Credit-linked note (CLNTE):** without a credit event it is its note;
//!   after a default it is the note up to the event, then `XD` and one `STD`
//!   paying `(1 - CECV) · Nt`.
//! - **Repurchase agreement (REP):** margining never changes the cash leg,
//!   and every margin called is returned by maturity (the `MR` payoffs sum
//!   to zero).
//! - **Total return swap (TRSWP):** each return payment is
//!   `Nt · (I_i / I_{i-1} - 1)`, and net settlement pays per date what gross
//!   settlement pays.
//! - **SAFE (non-standard):** a priced round converts the investment into
//!   shares at the lower of the cap price and the discounted round price;
//!   a liquidity event pays at least the investment.
//! - **Equity-convertible note (ECN, non-standard):** it is its PAM up to
//!   the trigger, then converts the notional plus the interest accrued.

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

/// Sorted `(date, type, payoff)` triples, comparable across packages.
fn triples(events: &[Value], scale: Decimal) -> Vec<(String, String, Decimal)> {
    let mut out: Vec<(String, String, Decimal)> = events
        .iter()
        .map(|e| {
            (
                sortable_date(e["eventDate"].as_str().unwrap_or_default()),
                e["eventType"].as_str().unwrap_or_default().to_string(),
                scale * decimal(&e["payoff"]),
            )
        })
        .collect();
    out.sort();
    out
}

fn empty_scenario_with_price(code: &str, time: &str, price: Decimal) -> String {
    json!({
        "rates": {},
        "fxRates": {},
        "unitPrices": { code: { time: price.to_string() } },
        "observedEvents": [],
        "creditEvents": []
    })
    .to_string()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn a_bond_with_warrant_is_its_bond_plus_scaled_warrants(
        spot in 20i64..90,
        quantity in 1i64..5000,
        issuer in any::<bool>(),
    ) {
        let role = if issuer { "RPL" } else { "RPA" };
        let sign = if issuer { -Decimal::ONE } else { Decimal::ONE };
        let quantity = Decimal::from(quantity);
        let bond = json!({
            "contractType": "PAM",
            "contractID": "bond",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "contractDealDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "1000000",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2029-01-01T00:00:00",
            "nominalInterestRate": "0.03",
            "cycleOfInterestPayment": "P6ML0",
            "dayCountConvention": "30E360"
        });
        let warrant = json!({
            "contractType": "OPTNS",
            "contractID": "warrant",
            "contractRole": "BUY",
            "currency": "USD",
            "statusDate": "2025-12-31T00:00:00",
            "maturityDate": "2027-06-30T00:00:00",
            "quantity": quantity.to_string(),
            "optionExerciseType": "E",
            "optionType": "C",
            "optionStrike1": "50",
            "deliverySettlement": "S",
            "contractStructure": [{
                "object": {"marketObjectCode": "EQ"},
                "referenceType": "MOC",
                "referenceRole": "UDL"
            }]
        });
        let package = json!({
            "contractType": "BNDWR",
            "contractID": "package",
            "contractRole": role,
            "statusDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "contractStructure": [
                {"object": bond, "referenceType": "CNT", "referenceRole": "FIL"},
                {"object": warrant, "referenceType": "CNT", "referenceRole": "SEL"}
            ]
        });
        let scenario = empty_scenario_with_price("EQ", "2027-06-30T00:00:00", Decimal::from(spot));
        let bond_events = evaluate(&bond.to_string(), &scenario).expect("bond evaluates");
        let warrant_events = evaluate(&warrant.to_string(), &scenario).expect("warrant evaluates");
        let package_events = evaluate(&package.to_string(), &scenario).expect("package evaluates");
        let mut expected = triples(&bond_events, sign);
        expected.extend(triples(&warrant_events, sign * quantity));
        expected.sort();
        prop_assert_eq!(triples(&package_events, Decimal::ONE), expected);
    }

    #[test]
    fn a_single_segment_exotic_annuity_is_an_annuity(
        rate_bp in 100i64..1500,
        notional in 10i64..1000,
        years in 2i64..15,
    ) {
        let rate = Decimal::new(rate_bp, 4).to_string();
        let notional = Decimal::from(notional * 1000).to_string();
        let maturity = format!("{}-01-01T00:00:00", 2026 + years);
        let shared = json!({
            "contractID": "loan",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "contractDealDate": "2025-12-31T00:00:00",
            "currency": "EUR",
            "notionalPrincipal": notional,
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": maturity,
            "nominalInterestRate": rate,
            "dayCountConvention": "30E360"
        });
        let mut ann = shared.clone();
        for (key, value) in [
            ("contractType", "ANN"),
            ("cycleAnchorDateOfPrincipalRedemption", "2027-01-01T00:00:00"),
            ("cycleOfPrincipalRedemption", "P1YL0"),
            ("cycleAnchorDateOfInterestPayment", "2027-01-01T00:00:00"),
            ("cycleOfInterestPayment", "P1YL0"),
        ] {
            ann[key] = json!(value);
        }
        let mut anx = shared;
        anx["contractType"] = json!("ANX");
        anx["arrayCycleAnchorDateOfPrincipalRedemption"] = json!(["2027-01-01T00:00:00"]);
        anx["arrayCycleOfPrincipalRedemption"] = json!(["P1YL0"]);
        anx["arrayIncreaseDecrease"] = json!(["DEC"]);
        anx["arrayCycleAnchorDateOfInterestPayment"] = json!(["2027-01-01T00:00:00"]);
        anx["arrayCycleOfInterestPayment"] = json!(["P1YL0"]);
        let empty = "{}";
        let paid = |events: Vec<Value>| -> Vec<(String, String, Decimal)> {
            triples(&events, Decimal::ONE)
                .into_iter()
                .filter(|(_, kind, _)| matches!(kind.as_str(), "IED" | "IP" | "PR" | "MD"))
                // The two engines round the 28th significant digit apart.
                .map(|(date, kind, payoff)| (date, kind, payoff.round_dp(8)))
                .collect()
        };
        let ann_events = paid(evaluate(&ann.to_string(), empty).expect("ANN evaluates"));
        let anx_events = paid(evaluate(&anx.to_string(), empty).expect("ANX evaluates"));
        prop_assert_eq!(anx_events, ann_events);
    }

    #[test]
    fn a_perpetual_bond_repays_no_principal_before_termination(
        termination_month in 1u32..120,
        terminated in any::<bool>(),
        semiannual in any::<bool>(),
    ) {
        let mut terms = json!({
            "contractType": "PBN",
            "contractID": "perpetual",
            "contractRole": "RPA",
            "statusDate": "2025-12-31T00:00:00",
            "contractDealDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "1000000",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "nominalInterestRate": "0.05",
            "cycleOfInterestPayment": if semiannual { "P6ML0" } else { "P1YL0" },
            "dayCountConvention": "30E360"
        });
        let termination = format!(
            "{}-{:02}-15T00:00:00",
            2026 + termination_month / 12,
            termination_month % 12 + 1
        );
        if terminated {
            terms["terminationDate"] = json!(termination);
            terms["priceAtTerminationDate"] = json!("1000000");
        }
        let events = evaluate(&terms.to_string(), "{}").expect("PBN evaluates");
        prop_assert!(events.len() >= 2);
        for event in &events[1..] {
            let kind = event["eventType"].as_str().unwrap_or_default();
            prop_assert!(!matches!(kind, "PR" | "MD" | "PRD"), "{kind} in a perpetual");
            if kind == "TD" {
                prop_assert_eq!(event["eventDate"].as_str(), Some(termination.as_str()));
                continue;
            }
            prop_assert_eq!(decimal(&event["notionalPrincipal"]), Decimal::from(1_000_000));
            if terminated {
                prop_assert!(
                    sortable_date(event["eventDate"].as_str().unwrap_or_default())
                        < sortable_date(&termination)
                );
            }
        }
        prop_assert_eq!(events.iter().any(|e| e["eventType"] == "TD"), terminated);
    }
}

/// A CLNTE on a 1M two-year quarterly 5% A365 note, reference entity `ref01`.
fn clnte_terms(role: &str, coverage: Decimal) -> Value {
    json!({
        "contractType": "CLNTE",
        "contractID": "cln",
        "contractRole": role,
        "statusDate": "2025-01-01T00:00:00",
        "currency": "USD",
        "coverageOfCreditEnhancement": coverage.to_string(),
        "contractStructure": [
            {
                "object": {
                    "contractType": "PAM",
                    "contractID": "note",
                    "contractRole": "RPA",
                    "statusDate": "2025-01-01T00:00:00",
                    "contractDealDate": "2025-01-01T00:00:00",
                    "currency": "USD",
                    "notionalPrincipal": "1000000",
                    "initialExchangeDate": "2025-01-02T00:00:00",
                    "maturityDate": "2027-01-02T00:00:00",
                    "nominalInterestRate": "0.05",
                    "cycleAnchorDateOfInterestPayment": "2025-04-02T00:00:00",
                    "cycleOfInterestPayment": "P3ML0",
                    "dayCountConvention": "A365"
                },
                "referenceType": "CNT",
                "referenceRole": "UDL"
            },
            {
                "object": {"contractIdentifier": "ref01"},
                "referenceType": "CID",
                "referenceRole": "COVE"
            }
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    #[test]
    fn a_credit_linked_note_is_its_note_until_the_credit_event(
        month in 0i64..24,
        day in 3i64..29,
        coverage_bp in 0i64..=10000,
        issuer in any::<bool>(),
    ) {
        let role = if issuer { "RPL" } else { "RPA" };
        let sign = if issuer { -Decimal::ONE } else { Decimal::ONE };
        let coverage = Decimal::new(coverage_bp, 4);
        let terms = clnte_terms(role, coverage);
        let at = format!("{}-{:02}-{:02}T00:00:00", 2025 + month / 12, month % 12 + 1, day);
        let scenario = |credit: Value| {
            json!({
                "rates": {},
                "fxRates": {},
                "unitPrices": {},
                "observedEvents": [],
                "creditEvents": credit
            })
            .to_string()
        };
        let note = evaluate(&terms["contractStructure"][0]["object"].to_string(), &scenario(json!([])))
            .expect("note evaluates");
        let quiet = evaluate(&terms.to_string(), &scenario(json!([]))).expect("CLNTE evaluates");
        prop_assert_eq!(triples(&quiet, Decimal::ONE), triples(&note, sign));

        let events = evaluate(
            &terms.to_string(),
            &scenario(json!([{ "time": at, "contractId": "ref01", "performance": "DF" }])),
        )
        .expect("defaulted CLNTE evaluates");
        let cut = events
            .iter()
            .position(|e| e["eventType"] == "XD")
            .expect("one XD");
        prop_assert_eq!(cut + 2, events.len(), "XD, STD end the stream");
        let kept: Vec<Value> = note
            .iter()
            .filter(|e| sortable_date(e["eventDate"].as_str().unwrap_or_default()) <= sortable_date(&at))
            .cloned()
            .collect();
        prop_assert_eq!(triples(&events[..cut], Decimal::ONE), triples(&kept, sign));
        let recovery = (Decimal::ONE - coverage) * Decimal::from(1_000_000);
        prop_assert_eq!(decimal(&events[cut + 1]["payoff"]), sign * recovery);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn repo_margin_is_returned_and_leaves_the_cash_leg(
        prices in proptest::collection::vec(900_000i64..1_100_000, 5),
        ratio_bp in 10000i64..10500,
        threshold in 0i64..20_000,
        borrower in any::<bool>(),
    ) {
        let mut terms = json!({
            "contractType": "REP",
            "contractID": "rep",
            "contractRole": if borrower { "RPL" } else { "RPA" },
            "statusDate": "2025-12-31T00:00:00",
            "contractDealDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "1000000",
            "nominalInterestRate": "0.04",
            "dayCountConvention": "30E360",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2026-07-01T00:00:00",
            "contractStructure": [{
                "object": {"marketObjectCode": "BOND"},
                "referenceType": "MOC",
                "referenceRole": "COVI"
            }]
        });
        let plain = evaluate(&terms.to_string(), "{}").expect("cash leg evaluates");
        terms["coverageOfCreditEnhancement"] = json!(Decimal::new(ratio_bp, 4).to_string());
        terms["boundaryValue"] = json!(threshold.to_string());
        terms["boundaryMonitoringAnchorDate"] = json!("2026-01-31T00:00:00");
        terms["boundaryMonitoringCycle"] = json!("P1ML0");
        let mut series = serde_json::Map::new();
        for (month, price) in prices.iter().enumerate() {
            let date = ["2026-01-31", "2026-02-28", "2026-03-31", "2026-04-30", "2026-05-31"][month];
            series.insert(format!("{date}T00:00:00"), json!(price.to_string()));
        }
        let scenario = json!({
            "rates": {},
            "fxRates": {},
            "unitPrices": {"BOND": series},
            "observedEvents": [],
            "creditEvents": []
        })
        .to_string();
        let margined = evaluate(&terms.to_string(), &scenario).expect("REP evaluates");
        let (calls, cash): (Vec<Value>, Vec<Value>) = margined
            .into_iter()
            .partition(|e| e["eventType"] == "MR");
        prop_assert_eq!(triples(&cash, Decimal::ONE), triples(&plain, Decimal::ONE));
        let total: Decimal = calls.iter().map(|e| decimal(&e["payoff"])).sum();
        prop_assert_eq!(total, Decimal::ZERO);
    }

    #[test]
    fn a_total_return_swap_pays_the_index_growth(
        levels in proptest::collection::vec(50i64..200, 4),
        receiver in any::<bool>(),
    ) {
        let sign = if receiver { Decimal::ONE } else { -Decimal::ONE };
        let dates = ["2026-01-01", "2027-01-01", "2028-01-01", "2029-01-01"];
        let mut series = serde_json::Map::new();
        for (date, level) in dates.iter().zip(&levels) {
            series.insert(format!("{date}T00:00:00"), json!(level.to_string()));
        }
        let scenario = json!({
            "rates": {},
            "fxRates": {},
            "unitPrices": {"IDX": series},
            "observedEvents": [],
            "creditEvents": []
        })
        .to_string();
        let mut terms = json!({
            "contractType": "TRSWP",
            "contractID": "trs",
            "contractRole": if receiver { "RPA" } else { "RPL" },
            "statusDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "500000",
            "contractStructure": [
                {
                    "object": {
                        "contractType": "PAM",
                        "contractID": "funding",
                        "contractRole": "RPA",
                        "statusDate": "2025-12-31T00:00:00",
                        "contractDealDate": "2025-12-31T00:00:00",
                        "currency": "USD",
                        "notionalPrincipal": "500000",
                        "initialExchangeDate": "2026-01-01T00:00:00",
                        "maturityDate": "2029-01-01T00:00:00",
                        "nominalInterestRate": "0.02",
                        "cycleOfInterestPayment": "P1YL0",
                        "dayCountConvention": "30E360"
                    },
                    "referenceType": "CNT",
                    "referenceRole": "FIL"
                },
                {"object": {"marketObjectCode": "IDX"}, "referenceType": "MOC", "referenceRole": "UDL"}
            ]
        });
        let gross = evaluate(&terms.to_string(), &scenario).expect("gross evaluates");
        let funding = -sign * Decimal::from(10_000);
        let returns: Vec<Decimal> = gross
            .iter()
            .filter(|e| e["eventType"] == "IP" && decimal(&e["payoff"]) != funding)
            .map(|e| decimal(&e["payoff"]))
            .collect();
        let expected: Vec<Decimal> = levels
            .windows(2)
            .map(|w| sign * Decimal::from(500_000) * (Decimal::from(w[1]) / Decimal::from(w[0]) - Decimal::ONE))
            .filter(|r| *r != funding)
            .collect();
        prop_assert_eq!(returns, expected);

        terms["deliverySettlement"] = json!("S");
        let net = evaluate(&terms.to_string(), &scenario).expect("net evaluates");
        let per_date = |events: &[Value]| {
            let mut sums: BTreeMap<String, Decimal> = BTreeMap::new();
            for e in events {
                *sums.entry(e["eventDate"].as_str().unwrap_or_default().to_string()).or_default() +=
                    decimal(&e["payoff"]);
            }
            sums
        };
        prop_assert_eq!(per_date(&net), per_date(&gross));
        prop_assert!(net.len() < gross.len());
    }
}

fn observed(event_type: &str, time: &str, price: Decimal) -> String {
    json!({
        "rates": {},
        "fxRates": {},
        "unitPrices": {},
        "observedEvents": [{"eventType": event_type, "time": time, "payoff": price.to_string()}],
        "creditEvents": []
    })
    .to_string()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn a_safe_converts_at_the_lower_of_cap_and_discounted_round_price(
        round_cents in 10i64..1_000,
        discount_pct in 0i64..50,
        cap_millions in 2i64..50,
        investor in any::<bool>(),
    ) {
        let sign = if investor { Decimal::ONE } else { -Decimal::ONE };
        let round = Decimal::new(round_cents, 2);
        let terms = json!({
            "contractType": "SAFE",
            "contractID": "safe",
            "contractRole": if investor { "RPA" } else { "RPL" },
            "statusDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "1000000",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "valuationCap": (cap_millions * 1_000_000).to_string(),
            "capitalization": "10000000",
            "discountRate": Decimal::new(discount_pct, 2).to_string(),
        })
        .to_string();
        let events = evaluate(&terms, &observed("CNV", "2027-01-01T00:00:00", round))
            .expect("SAFE evaluates");
        prop_assert_eq!(events.len(), 2);
        prop_assert_eq!(decimal(&events[0]["payoff"]), -sign * Decimal::from(1_000_000));
        let cnv = &events[1];
        prop_assert_eq!(decimal(&cnv["payoff"]), Decimal::ZERO);
        let shares = sign * decimal(&cnv["deliveredQuantity"]);
        let price = Decimal::from(1_000_000) / shares;
        let cap_price =
            Decimal::from(cap_millions * 1_000_000 - 1_000_000) / Decimal::from(10_000_000);
        let discounted = round * (Decimal::ONE - Decimal::new(discount_pct, 2));
        prop_assert!((price - cap_price.min(discounted)).abs() < Decimal::new(1, 12));

        let liquidity = evaluate(&terms, &observed("LIQ", "2027-01-01T00:00:00", round))
            .expect("SAFE evaluates");
        prop_assert!(sign * decimal(&liquidity[1]["payoff"]) >= Decimal::from(1_000_000));
    }

    #[test]
    fn a_convertible_note_is_its_loan_until_it_converts(
        month in 1u32..24,
        rate_bp in 100i64..1500,
        holder in any::<bool>(),
    ) {
        let sign = if holder { Decimal::ONE } else { -Decimal::ONE };
        let mut terms = json!({
            "contractType": "ECN",
            "contractID": "ecn",
            "contractRole": if holder { "RPA" } else { "RPL" },
            "statusDate": "2025-12-31T00:00:00",
            "currency": "USD",
            "notionalPrincipal": "1000000",
            "nominalInterestRate": Decimal::new(rate_bp, 4).to_string(),
            "dayCountConvention": "30E360",
            "initialExchangeDate": "2026-01-01T00:00:00",
            "maturityDate": "2028-01-01T00:00:00",
        });
        let at = format!("{}-{:02}-01T00:00:00", 2026 + (month / 12), month % 12 + 1);
        let converted = evaluate(&terms.to_string(), &observed("CNV", &at, Decimal::ONE))
            .expect("ECN evaluates");
        terms["contractType"] = json!("PAM");
        terms["cycleAnchorDateOfInterestPayment"] = json!("2028-01-01T00:00:00");
        terms["cycleOfInterestPayment"] = json!("P1YL0");
        let loan = evaluate(&terms.to_string(), "{}").expect("PAM evaluates");
        let (cnv, before) = converted.split_last().expect("events");
        let earlier: Vec<Value> = loan
            .into_iter()
            .filter(|e| e["eventDate"].as_str() <= Some(at.as_str()))
            .collect();
        prop_assert_eq!(triples(before, Decimal::ONE), triples(&earlier, Decimal::ONE));
        prop_assert_eq!(&cnv["eventType"], "CNV");
        // 30E360 from 2026-01-01 to the first of the trigger month: `month`
        // twelfths of a year, converting at the round price 1.
        let accrued = Decimal::from(1_000_000) * Decimal::new(rate_bp, 4) * Decimal::from(month)
            / Decimal::from(12);
        let shares = sign * decimal(&cnv["deliveredQuantity"]);
        prop_assert!((shares - Decimal::from(1_000_000) - accrued).abs() < Decimal::new(1, 6));
    }
}
