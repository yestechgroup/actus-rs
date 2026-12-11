//! Differential gates for the sibling oracles (v0.4, #11): CSH, STK, COM,
//! FXOUT, SWPPV, SWAPS, CAPFL, OPTNS, FUTUR, LAX, CLM, UMP, CEG and CEC, each
//! a pinned, hash-locked corpus slice of [`sibling_corpus::SIBLING_CASES`] cases
//! evaluated by the engine and by its independent oracle
//! (`actus_conformance::sibling_oracle`) and compared event by event.
//!
//! | Gate | Type | Cases | Main features |
//! |---|---|---|---|
//! | csh | CSH | 384 | every role, observed `AD` around `t0` |
//! | stk | STK | 384 | roles, `QT`, `PRD`/`TD`, dividend schedules and sources, `tmax` |
//! | swppv | SWPPV | 384 | roles, `DS` `D`/`S`/unset, day counts, conventions, resets, `PRD`/`TD` |
//! | swaps | SWAPS | 384 | PAM/LAM/NAM/ANN legs, fixed and floating, `DS`, `PRD`/`TD` |
//! | com | COM | 384 | roles, `QT`, `PRD`/`TD` around `t0`, ignored dividend terms |
//! | optns | OPTNS | 384 | roles, `C`/`P`/`CP`, settlement periods, conventions, exercised before `t0`, `TD` |
//! | futur | FUTUR | 384 | as optns, with `PFUT` |
//! | fxout | FXOUT | 384 | roles, `DS` `D`/`S`/unset, settlement periods, `PRD`/`TD`, `t0` at maturity |
//! | capfl | CAPFL | 384 | PAM/LAM/NAM/ANN underlyings, cap, floor or both, underlying strikes |
//! | lax | LAX | 384 | array `PR`/`PI` segments, cycle arrays of any length, inferred `MD`, array `IP`, `RR`/`RRF`, `TD` |
//! | clm | CLM | 384 | roles, `MD` or an observed call with `XDN`, `IPCI` stubs, resets, `RRNXT`, progressed, `AD` |
//! | ump | UMP | 384 | roles, observed `PR`/`PI`/`IP`/`AD`, `IPCI`, `RR`/`RRF` with caps, `EOM`, `TD` or a horizon |
//! | ceg | CEG | 384 | identifier or embedded covered contracts, `NO`/`NI`/`MV`, coverage, `PRD`, `A`/`N` fees, credit events, settlement periods |
//! | cec | CEC | 384 | embedded covered contracts, `NO`/`NI`/`MV`, coverage, collateral series, credit events, settlement periods |
//!
//! Event types and times must match exactly; payoffs and the `NT`/`IPNR`/
//! `IPAC` states must agree within the bound derived in the
//! `sibling_oracle` module docs: `|engine - oracle| <= 1e-5 + 1e-8 x
//! max(|engine|, |oracle|)`. Nothing is tolerated away.
//!
//! Before the gates, each oracle is checked against its type's official
//! testbed: every case in the oracle's scope must reproduce the expected
//! results within the conformance tolerance.

use std::collections::BTreeMap;
use std::str::FromStr;

use rust_decimal::Decimal;

use actus_conformance::cases::{self, ActusTestCase};
use actus_conformance::sibling_corpus::{self, SiblingCase};
use actus_conformance::sibling_oracle::{
    self, CreditEventObservation, Observations, ObservedEvent, SiblingEvent,
};
use actus_conformance::{corpus, engine_registry, oracle};
use actus_engine::StateProvider;
use actus_model::{ContractType, EventType};

const ABSOLUTE_TOLERANCE: &str = "0.00001";
const RELATIVE_TOLERANCE: &str = "0.00000001";

/// The pinned hash of each slice
/// (`sibling_corpus::generate(type, CORPUS_SEED, SIBLING_CASES)`).
fn pinned_hash(contract_type: ContractType) -> u64 {
    match contract_type {
        ContractType::Csh => 0xBEBD_1F17_7EDD_22F1,
        ContractType::Stk => 0x90EF_2337_B0AC_BEE0,
        ContractType::Swppv => 0xD090_9750_7EFE_1EAF,
        ContractType::Swaps => 0xB2CE_839E_A7EC_EA14,
        ContractType::Com => 0x2199_8536_DB9E_86F5,
        ContractType::Optns => 0xB394_19BC_28DB_542F,
        ContractType::Futur => 0xB738_3FEB_259F_D514,
        ContractType::Fxout => 0xCA8C_0BF6_D81F_4C1A,
        ContractType::Lax => 0x6236_8260_7136_1402,
        ContractType::Clm => 0xA3A9_55FA_81DA_AD82,
        ContractType::Ump => 0xD948_024B_969E_DB34,
        ContractType::Ceg => 0x1246_26B4_C37E_1689,
        ContractType::Cec => 0xE930_AFE8_B46D_B9D3,
        _ => 0x809C_150D_386E_DB78,
    }
}

/// The engine's view of the observations.
fn provider_for(observations: &Observations) -> StateProvider {
    let mut provider = StateProvider::new();
    for (code, series) in &observations.series {
        for (time, value) in series {
            provider = provider
                .with_rate(code, *time, *value)
                .with_index(code, *time, *value);
        }
    }
    for event in &observations.events {
        provider = provider.with_observed_event(
            actus_engine::ObservedEvent::new(event.time, event.event_type).with_payoff(event.value),
        );
    }
    if let Some(horizon) = observations.horizon {
        provider = provider.with_analysis_horizon(horizon);
    }
    for event in &observations.credit_events {
        provider = provider.with_observed_credit_event(actus_engine::ObservedCreditEvent {
            time: event.time,
            contract_id: Some(event.contract_id.clone()),
            performance: Some(event.performance),
        });
    }
    provider
}

fn within(engine: Decimal, oracle: Decimal) -> bool {
    let bound = Decimal::from_str(ABSOLUTE_TOLERANCE).expect("absolute")
        + Decimal::from_str(RELATIVE_TOLERANCE).expect("relative") * engine.abs().max(oracle.abs());
    (engine - oracle).abs() <= bound
}

/// Generates, hash-checks and compares one slice; returns the compared
/// event counts by type.
fn gate(contract_type: ContractType) -> BTreeMap<EventType, usize> {
    let cases = sibling_corpus::generate(
        contract_type,
        corpus::CORPUS_SEED,
        sibling_corpus::SIBLING_CASES,
    );
    assert_eq!(cases.len(), sibling_corpus::SIBLING_CASES);
    let registry = engine_registry();
    let mut counts = BTreeMap::new();
    let mut failures = Vec::new();
    for case in &cases {
        match compare(&registry, case) {
            Ok(events) => {
                for event in events {
                    *counts.entry(event.event_type).or_insert(0usize) += 1;
                }
            }
            Err(failure) => failures.push(failure),
        }
    }
    assert!(
        failures.is_empty(),
        "{contract_type}: {} of {} cases disagree:\n{}",
        failures.len(),
        cases.len(),
        failures
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_eq!(
        sibling_corpus::hash(&cases),
        pinned_hash(contract_type),
        "{contract_type}: the pinned slice changed; review and re-pin"
    );
    counts
}

fn compare(
    registry: &actus_engine::EngineRegistry,
    case: &SiblingCase,
) -> Result<Vec<SiblingEvent>, String> {
    let engine = registry
        .evaluate(&case.terms, &provider_for(&case.observations))
        .map_err(|e| format!("{}: engine evaluation failed: {e}", case.id))?;
    let expected = sibling_oracle::evaluate(&case.terms, &case.observations)
        .map_err(|e| format!("{}: oracle evaluation failed: {e}", case.id))?;
    let engine_stream: Vec<_> = engine.iter().map(|e| (e.event_type, e.time)).collect();
    let oracle_stream: Vec<_> = expected.iter().map(|e| (e.event_type, e.time)).collect();
    if engine_stream != oracle_stream {
        let split = engine_stream
            .iter()
            .zip(&oracle_stream)
            .position(|(engine, oracle)| engine != oracle)
            .unwrap_or(engine_stream.len().min(oracle_stream.len()));
        let window = |stream: &[(EventType, chrono::NaiveDateTime)]| {
            stream[split.saturating_sub(2)..stream.len().min(split + 3)].to_vec()
        };
        return Err(format!(
            "{}: event streams differ at {split}: engine {:?} vs oracle {:?}",
            case.id,
            window(&engine_stream),
            window(&oracle_stream)
        ));
    }
    for (index, (engine, oracle_event)) in engine.iter().zip(&expected).enumerate() {
        let mut problems = Vec::new();
        for (name, engine_value, oracle_value) in [
            (
                "payoff",
                engine.payoff,
                oracle::money_to_decimal(oracle_event.payoff),
            ),
            (
                "notional",
                engine.state.notional_principal,
                oracle::money_to_decimal(oracle_event.notional),
            ),
            (
                "rate",
                engine.state.nominal_interest_rate,
                oracle::rate_to_decimal(oracle_event.rate),
            ),
            (
                "accrued",
                engine.state.accrued_interest,
                oracle::money_to_decimal(oracle_event.accrued),
            ),
        ] {
            if !within(engine_value, oracle_value) {
                problems.push(format!(
                    "{name}: engine {engine_value}, oracle {oracle_value}"
                ));
            }
        }
        if !problems.is_empty() {
            return Err(format!(
                "{}: event[{index}] {} at {}: {}",
                case.id,
                engine.event_type,
                engine.time,
                problems.join("; ")
            ));
        }
    }
    Ok(expected)
}

/// The observations of a testbed case.
fn observations_of(case: &ActusTestCase) -> Observations {
    Observations {
        series: case
            .data_observed
            .iter()
            .map(|(code, observation)| {
                (
                    code.clone(),
                    observation
                        .data
                        .iter()
                        .map(|point| (point.timestamp, point.value))
                        .collect(),
                )
            })
            .collect(),
        events: case
            .events_observed
            .iter()
            .map(|event| ObservedEvent {
                time: event.time,
                event_type: event.event_type,
                value: event.value,
            })
            .collect(),
        horizon: case.horizon(),
        credit_events: case
            .events_observed
            .iter()
            .filter(|event| event.event_type == EventType::CreditEvent)
            .filter_map(|event| {
                Some(CreditEventObservation {
                    time: event.time,
                    contract_id: event.contract_id.clone()?,
                    performance: event.states.as_ref()?.contract_performance?,
                })
            })
            .collect(),
    }
}

/// The oracle against the official testbed of `name`: every case must
/// reproduce the expected results within the conformance tolerance (one
/// cent absolute, 1e-9 relative).
fn testbed_check(name: &str) -> usize {
    let testbed = cases::testbed(name).expect("vendored testbed");
    let tolerance = |a: Decimal, b: Decimal| {
        (a - b).abs() <= Decimal::new(1, 2).max(Decimal::new(1, 9) * a.abs().max(b.abs()))
    };
    let mut checked = 0;
    let mut failures = Vec::new();
    for case in testbed.load().expect("testbed loads") {
        // guarantee14 expects a truncated amount (vendor README known quirk
        // 11, SI-010).
        if case.identifier == "guarantee14" {
            continue;
        }
        checked += 1;
        let observations = observations_of(&case);
        let mut events = match sibling_oracle::evaluate(&case.terms, &observations) {
            Ok(events) => events,
            Err(e) => {
                failures.push(format!("{}: {e}", case.identifier));
                continue;
            }
        };
        if let Some(horizon) = observations.horizon {
            // The CLM testbed reports the settlement of an in-window
            // notice beyond the horizon (`cases::evaluate_case`, clm07).
            let settlements: Vec<_> = events
                .iter()
                .filter(|event| {
                    case.terms.contract_type == ContractType::Clm
                        && event.event_type == EventType::Settlement
                })
                .map(|event| event.time)
                .collect();
            events.retain(|event| event.time <= horizon || settlements.contains(&event.time));
        }
        if events.len() != case.results.len() {
            failures.push(format!(
                "{}: {} events, expected {}: {:?}",
                case.identifier,
                events.len(),
                case.results.len(),
                events
                    .iter()
                    .map(|e| (e.event_type, e.time))
                    .collect::<Vec<_>>()
            ));
            continue;
        }
        for (index, (event, expected)) in events.iter().zip(&case.results).enumerate() {
            let mut ok = event.event_type == expected.event_type
                && event.time == expected.event_date
                && tolerance(oracle::money_to_decimal(event.payoff), expected.payoff)
                && tolerance(
                    oracle::money_to_decimal(event.notional),
                    expected.notional_principal,
                );
            if let Some(rate) = expected.nominal_interest_rate {
                ok &= tolerance(oracle::rate_to_decimal(event.rate), rate);
            }
            if let Some(accrued) = expected.accrued_interest {
                ok &= tolerance(oracle::money_to_decimal(event.accrued), accrued);
            }
            if !ok {
                failures.push(format!(
                    "{}: event[{index}]: oracle {event:?}, expected {expected:?}",
                    case.identifier
                ));
                break;
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{name}: the oracle misses its testbed:\n{}",
        failures.join("\n")
    );
    checked
}

#[test]
fn csh_oracle_reproduces_the_official_testbed() {
    assert_eq!(testbed_check("csh"), 4);
}

#[test]
fn stk_oracle_reproduces_the_official_testbed() {
    assert_eq!(testbed_check("stk"), 10);
}

#[test]
fn swppv_oracle_reproduces_the_official_testbed() {
    assert_eq!(testbed_check("swppv"), 14);
}

#[test]
fn swaps_oracle_reproduces_the_official_testbed() {
    assert_eq!(testbed_check("swaps"), 11);
}

#[test]
fn csh_corpus_agrees_with_the_sibling_oracle() {
    let counts = gate(ContractType::Csh);
    assert!(counts[&EventType::Monitoring] > 500, "{counts:?}");
}

#[test]
fn stk_corpus_agrees_with_the_sibling_oracle() {
    let counts = gate(ContractType::Stk);
    for (event_type, floor) in [
        (EventType::Purchase, 100),
        (EventType::Termination, 100),
        (EventType::DividendPayment, 2_000),
    ] {
        assert!(
            counts.get(&event_type).copied().unwrap_or(0) > floor,
            "{counts:?}"
        );
    }
}

#[test]
fn swppv_corpus_agrees_with_the_sibling_oracle() {
    let counts = gate(ContractType::Swppv);
    for (event_type, floor) in [
        (EventType::InitialExchange, 250),
        (EventType::InterestPaymentFixedLeg, 1_000),
        (EventType::InterestPaymentFloatingLeg, 1_000),
        (EventType::InterestPayment, 1_000),
        (EventType::RateResetVariable, 1_000),
        (EventType::Purchase, 50),
        (EventType::Termination, 50),
        (EventType::Maturity, 250),
    ] {
        assert!(
            counts.get(&event_type).copied().unwrap_or(0) > floor,
            "{event_type}: {counts:?}"
        );
    }
}

#[test]
fn swaps_corpus_agrees_with_the_sibling_oracle() {
    let counts = gate(ContractType::Swaps);
    for (event_type, floor) in [
        (EventType::InitialExchange, 300),
        (EventType::InterestPayment, 3_000),
        (EventType::PrincipalRedemption, 1_000),
        (EventType::RateResetVariable, 500),
        (EventType::Purchase, 30),
        (EventType::Termination, 30),
        (EventType::Maturity, 300),
    ] {
        assert!(
            counts.get(&event_type).copied().unwrap_or(0) > floor,
            "{event_type}: {counts:?}"
        );
    }
}

#[test]
fn com_oracle_reproduces_the_official_testbed() {
    assert_eq!(testbed_check("com"), 4);
}

#[test]
fn optns_oracle_reproduces_the_official_testbed() {
    assert_eq!(testbed_check("optns"), 23);
}

#[test]
fn futur_oracle_reproduces_the_official_testbed() {
    assert_eq!(testbed_check("futur"), 14);
}

#[test]
fn fxout_oracle_reproduces_the_official_testbed() {
    assert_eq!(testbed_check("fxout"), 12);
}

#[test]
fn capfl_oracle_reproduces_the_official_testbed() {
    assert_eq!(testbed_check("capfl"), 4);
}

#[test]
fn lax_oracle_reproduces_the_official_testbed() {
    assert_eq!(testbed_check("lax"), 18);
}

#[test]
fn lax_corpus_agrees_with_the_sibling_oracle() {
    let counts = gate(ContractType::Lax);
    for (event_type, floor) in [
        (EventType::PrincipalRedemption, 2_500),
        (EventType::PrincipalIncrease, 400),
        (EventType::InterestPayment, 7_000),
        (EventType::RateResetVariable, 1_200),
        (EventType::RateResetFixed, 1_000),
        (EventType::Termination, 30),
        (EventType::Maturity, 300),
    ] {
        assert!(
            counts.get(&event_type).copied().unwrap_or(0) > floor,
            "{event_type}: {counts:?}"
        );
    }
}

#[test]
fn clm_oracle_reproduces_the_official_testbed() {
    assert_eq!(testbed_check("clm"), 15);
}

#[test]
fn clm_corpus_agrees_with_the_sibling_oracle() {
    let counts = gate(ContractType::Clm);
    for (event_type, floor) in [
        (EventType::InitialExchange, 200),
        (EventType::InterestCapitalization, 4_000),
        (EventType::RateResetVariable, 1_500),
        (EventType::RateResetFixed, 25),
        (EventType::InterestPayment, 300),
        (EventType::Maturity, 150),
        (EventType::Exercise, 150),
        (EventType::Settlement, 150),
        (EventType::Monitoring, 60),
    ] {
        assert!(
            counts.get(&event_type).copied().unwrap_or(0) > floor,
            "{event_type}: {counts:?}"
        );
    }
}

#[test]
fn ceg_oracle_reproduces_the_official_testbed() {
    assert_eq!(testbed_check("ceg"), 13);
}

#[test]
fn cec_oracle_reproduces_the_official_testbed() {
    assert_eq!(testbed_check("cec"), 15);
}

#[test]
fn ceg_corpus_agrees_with_the_sibling_oracle() {
    let counts = gate(ContractType::Ceg);
    for (event_type, floor) in [
        (EventType::Purchase, 200),
        (EventType::FeePayment, 3000),
        (EventType::Exercise, 200),
        (EventType::Settlement, 200),
        (EventType::Maturity, 100),
    ] {
        assert!(
            counts.get(&event_type).copied().unwrap_or(0) > floor,
            "{event_type}: {counts:?}"
        );
    }
}

#[test]
fn cec_corpus_agrees_with_the_sibling_oracle() {
    let counts = gate(ContractType::Cec);
    for (event_type, floor) in [
        (EventType::Exercise, 200),
        (EventType::Settlement, 200),
        (EventType::Maturity, 120),
    ] {
        assert!(
            counts.get(&event_type).copied().unwrap_or(0) > floor,
            "{event_type}: {counts:?}"
        );
    }
}

#[test]
fn ump_oracle_reproduces_the_official_testbed() {
    assert_eq!(testbed_check("ump"), 9);
}

#[test]
fn ump_corpus_agrees_with_the_sibling_oracle() {
    let counts = gate(ContractType::Ump);
    for (event_type, floor) in [
        (EventType::InitialExchange, 200),
        (EventType::PrincipalRedemption, 200),
        (EventType::PrincipalIncrease, 200),
        (EventType::InterestPayment, 200),
        (EventType::InterestCapitalization, 15000),
        (EventType::RateResetVariable, 8000),
        (EventType::RateResetFixed, 25),
        (EventType::Monitoring, 200),
        (EventType::Termination, 150),
    ] {
        assert!(
            counts.get(&event_type).copied().unwrap_or(0) > floor,
            "{event_type}: {counts:?}"
        );
    }
}

#[test]
fn com_corpus_agrees_with_the_sibling_oracle() {
    let counts = gate(ContractType::Com);
    for (event_type, floor) in [(EventType::Purchase, 150), (EventType::Termination, 100)] {
        assert!(
            counts.get(&event_type).copied().unwrap_or(0) > floor,
            "{event_type}: {counts:?}"
        );
    }
}

#[test]
fn optns_corpus_agrees_with_the_sibling_oracle() {
    let counts = gate(ContractType::Optns);
    for (event_type, floor) in [
        (EventType::Purchase, 200),
        (EventType::Maturity, 250),
        (EventType::Exercise, 250),
        (EventType::Settlement, 300),
        (EventType::Termination, 30),
    ] {
        assert!(
            counts.get(&event_type).copied().unwrap_or(0) > floor,
            "{event_type}: {counts:?}"
        );
    }
}

#[test]
fn futur_corpus_agrees_with_the_sibling_oracle() {
    let counts = gate(ContractType::Futur);
    for (event_type, floor) in [
        (EventType::Purchase, 200),
        (EventType::Maturity, 250),
        (EventType::Exercise, 250),
        (EventType::Settlement, 250),
        (EventType::Termination, 30),
    ] {
        assert!(
            counts.get(&event_type).copied().unwrap_or(0) > floor,
            "{event_type}: {counts:?}"
        );
    }
}

#[test]
fn fxout_corpus_agrees_with_the_sibling_oracle() {
    let counts = gate(ContractType::Fxout);
    for (event_type, floor) in [
        (EventType::Purchase, 100),
        (EventType::Maturity, 150),
        (EventType::Settlement, 120),
        (EventType::Termination, 30),
    ] {
        assert!(
            counts.get(&event_type).copied().unwrap_or(0) > floor,
            "{event_type}: {counts:?}"
        );
    }
}

#[test]
fn capfl_corpus_agrees_with_the_sibling_oracle() {
    let counts = gate(ContractType::Capfl);
    assert!(
        counts
            .get(&EventType::InterestPayment)
            .copied()
            .unwrap_or(0)
            > 3_000,
        "{counts:?}"
    );
}
