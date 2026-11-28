//! Differential gate: the pinned randomized fixed-income corpus (PAM, LAM,
//! NAM, ANN — 512 cases each, 2048 in total), evaluated by the engine and by
//! the independent in-Rust oracle, compared event by event. A second gate
//! replays the floating cases with rate reset caps and floors (#43, SI-011).
//!
//! Event types and times must match exactly; payoffs and the `NT`/`IPNR`/
//! `IPAC`/`PRNXT` states must agree within the tolerance derived from the
//! oracle's fixed point regime (see `actus_conformance::oracle` module docs:
//! `|engine - oracle| <= 1e-5 + 1e-8 x max(|engine|, |oracle|)`). Any
//! mismatch panics with the case id, the event index and both values.
//! Nothing is tolerated away: the gate carries no divergence list. Three
//! discrepancies the corpus exposed have been resolved rather than
//! tolerated: intermediate `IPCI` transitions calculated on the unshifted
//! schedule date under `SC*` conventions (against `docs/actus.md` section
//! 3.4), which also broke the `IP`/`IPCI` schedule deduplication, and a
//! shifted `IPCI` double-count of the accrued interest — both fixed as
//! engine defects — and the emission of schedule elements whose preceding
//! business day shift moved them before the initial exchange date, which
//! the ANN implementation suppressed per the ann09 reading while PAM, LAM
//! and NAM reported them; the engine now suppresses them uniformly, with
//! the official testbeds still green. The one remaining shape the corpus
//! exercises that no official fixture pins (NAM capitalization dates
//! landing on redemption dates) is a documented spec ambiguity both sides
//! resolve through the fixture-pinned replacement machinery; see the
//! oracle module docs.

use std::str::FromStr;

use chrono::NaiveDateTime;

use rust_decimal::Decimal;

use actus_conformance::{corpus, engine_registry, oracle};
use actus_model::{ContractType, EventType};

const ABSOLUTE_TOLERANCE: &str = "0.00001";
const RELATIVE_TOLERANCE: &str = "0.00000001";

#[test]
fn pam_corpus_agrees_with_the_independent_oracle() {
    compare_slice(ContractType::Pam, oracle::evaluate_pam, ContractType::Pam);
}

#[test]
fn lam_corpus_agrees_with_the_independent_oracle() {
    compare_slice(ContractType::Lam, oracle::evaluate_lam, ContractType::Lam);
}

#[test]
fn nam_corpus_agrees_with_the_independent_oracle() {
    compare_slice(ContractType::Nam, oracle::evaluate_nam, ContractType::Nam);
}

/// LAX without array attributes is a LAM: the LAM slice, evaluated by the
/// LAX engine, must agree with the LAM oracle.
#[test]
fn lam_corpus_evaluated_as_lax_agrees_with_the_lam_oracle() {
    compare_slice(ContractType::Lam, oracle::evaluate_lam, ContractType::Lax);
}

#[test]
fn ann_corpus_agrees_with_the_independent_oracle() {
    compare_slice(ContractType::Ann, oracle::evaluate_ann, ContractType::Ann);
}

/// The oracle entry-point shape shared by the per-contract-type evaluators.
type OracleEvaluate = fn(
    &actus_model::ContractTerms,
    &[(NaiveDateTime, Decimal)],
) -> Result<Vec<oracle::OracleEvent>, String>;

/// Compares one contract-type slice of the pinned corpus: engine events
/// against oracle events, strictly, for every case. The four slices jointly
/// gate all 2048 corpus cases. The engine evaluates each case re-typed as
/// `engine_type` (the slice's own type except for the LAX gate).
fn compare_slice(
    contract_type: ContractType,
    oracle_evaluate: OracleEvaluate,
    engine_type: ContractType,
) {
    let cases = corpus::generate(corpus::CORPUS_SEED, corpus::DIFFERENTIAL_CASES);
    let slice: Vec<corpus::CorpusCase> = cases
        .into_iter()
        .filter(|case| case.terms.contract_type == contract_type)
        .collect();
    assert_eq!(
        slice.len(),
        512,
        "the pinned corpus carries 512 {contract_type} cases"
    );
    let compared_events = compare_cases(&slice, oracle_evaluate, engine_type);
    assert!(
        compared_events > 5_000,
        "{contract_type}: compared {compared_events} events"
    );
}

/// Evaluates every case by the engine (re-typed as `engine_type`) and by
/// the oracle and compares the streams strictly; returns the number of
/// compared events.
fn compare_cases(
    slice: &[corpus::CorpusCase],
    oracle_evaluate: OracleEvaluate,
    engine_type: ContractType,
) -> usize {
    let registry = engine_registry();
    let mut compared_events = 0;
    for case in slice {
        let mut provider = actus_engine::StateProvider::new();
        if let Some(code) = case.terms.market_object_code_of_rate_reset.as_deref() {
            for (time, value) in &case.risk_factors {
                provider = provider.with_rate(code, *time, *value);
            }
        }
        let mut engine_terms = case.terms.clone();
        engine_terms.contract_type = engine_type;
        let engine_events = registry
            .evaluate(&engine_terms, &provider)
            .unwrap_or_else(|e| panic!("{}: engine evaluation failed: {e}", case.id));
        let oracle_events = oracle_evaluate(&case.terms, &case.risk_factors)
            .unwrap_or_else(|e| panic!("{}: oracle evaluation failed: {e}", case.id));
        if engine_events.len() != oracle_events.len() {
            let engine_types: Vec<(EventType, chrono::NaiveDateTime)> = engine_events
                .iter()
                .map(|event| (event.event_type, event.time))
                .collect();
            let oracle_types: Vec<(EventType, chrono::NaiveDateTime)> = oracle_events
                .iter()
                .map(|event| (event.event_type, event.time))
                .collect();
            let first_split = engine_types
                .iter()
                .zip(oracle_types.iter())
                .position(|(engine, oracle)| engine != oracle);
            panic!(
                "{}: engine and oracle disagree: event count: engine {}, oracle {}; \
                 first stream split at {first_split:?}: engine {engine_types:?} vs oracle {oracle_types:?}",
                case.id,
                engine_events.len(),
                oracle_events.len()
            );
        }

        for (index, engine) in engine_events.iter().enumerate() {
            let expected = &oracle_events[index];
            let mut failures: Vec<String> = Vec::new();
            if engine.event_type != expected.event_type {
                failures.push(format!(
                    "type: engine {}, oracle {}",
                    engine.event_type, expected.event_type
                ));
            }
            if engine.time != expected.time {
                failures.push(format!(
                    "time: engine {}, oracle {}",
                    engine.time, expected.time
                ));
            }
            compare_field(
                &mut failures,
                "payoff",
                engine.payoff,
                oracle::money_to_decimal(expected.payoff),
            );
            compare_field(
                &mut failures,
                "notional",
                engine.state.notional_principal,
                oracle::money_to_decimal(expected.notional),
            );
            compare_field(
                &mut failures,
                "rate",
                engine.state.nominal_interest_rate,
                oracle::rate_to_decimal(expected.rate),
            );
            compare_field(
                &mut failures,
                "accrued",
                engine.state.accrued_interest,
                oracle::money_to_decimal(expected.accrued),
            );
            compare_field(
                &mut failures,
                "nextPrincipalRedemption",
                engine.state.next_principal_redemption_payment,
                oracle::money_to_decimal(expected.next_principal_redemption),
            );
            if !failures.is_empty() {
                panic!(
                    "{}: engine and oracle disagree at event[{index}]: {}",
                    case.id,
                    failures.join("; ")
                );
            }
        }
        compared_events += engine_events.len();
    }
    compared_events
}

/// Compares one numeric field against the derived tolerance.
fn compare_field(failures: &mut Vec<String>, name: &str, engine: Decimal, oracle: Decimal) {
    let difference = (engine - oracle).abs();
    let magnitude = engine.abs().max(oracle.abs());
    let bound = Decimal::from_str(ABSOLUTE_TOLERANCE).expect("absolute tolerance")
        + Decimal::from_str(RELATIVE_TOLERANCE).expect("relative tolerance") * magnitude;
    if difference > bound {
        failures.push(format!(
            "{name}: engine {engine}, oracle {oracle} (diff {difference} > bound {bound})"
        ));
    }
}

/// The rate reset bound combinations of the bounded gate (#43, SI-011),
/// cycled over the floating cases: life band only, period band only, both,
/// and the two caps alone. Corpus observations span 3 % to 12 % (times
/// `RRMLT` 0.75 to 1.25, plus `RRSP` up to 1.25 %) against initial rates of
/// 0.5 % to 20 %, so every combination binds on a large share of resets.
fn apply_bounds(index: usize, terms: &mut actus_model::ContractTerms) {
    let life_cap = Decimal::new(8, 2);
    let life_floor = Decimal::new(4, 2);
    let period_cap = Decimal::new(1, 2);
    let period_floor = Decimal::new(-1, 2);
    match index % 4 {
        0 => {
            terms.life_cap = Some(life_cap);
            terms.life_floor = Some(life_floor);
        }
        1 => {
            terms.period_cap = Some(period_cap);
            terms.period_floor = Some(period_floor);
        }
        2 => {
            terms.life_cap = Some(life_cap);
            terms.life_floor = Some(life_floor);
            terms.period_cap = Some(period_cap);
            terms.period_floor = Some(period_floor);
        }
        _ => {
            terms.life_cap = Some(life_cap);
            terms.period_cap = Some(period_cap);
        }
    }
}

/// The floating cases of one slice with [`apply_bounds`] applied, and how
/// many of them the bounds change (engine evaluation, bounded against
/// unbounded), so the gate proves the bounds bind rather than idle.
fn bounded_slice(contract_type: ContractType) -> (Vec<corpus::CorpusCase>, usize) {
    let registry = engine_registry();
    let cases = corpus::generate(corpus::CORPUS_SEED, corpus::DIFFERENTIAL_CASES);
    let mut bounded = Vec::new();
    let mut changed = 0;
    for case in cases.into_iter().filter(|case| {
        case.terms.contract_type == contract_type
            && case.terms.market_object_code_of_rate_reset.is_some()
    }) {
        let mut provider = actus_engine::StateProvider::new();
        if let Some(code) = case.terms.market_object_code_of_rate_reset.as_deref() {
            for (time, value) in &case.risk_factors {
                provider = provider.with_rate(code, *time, *value);
            }
        }
        let mut capped = case.clone();
        apply_bounds(bounded.len(), &mut capped.terms);
        let before = registry.evaluate(&case.terms, &provider).expect("engine");
        let after = registry.evaluate(&capped.terms, &provider).expect("engine");
        if before != after {
            changed += 1;
        }
        bounded.push(capped);
    }
    (bounded, changed)
}

/// Rate reset bounds (#43): the floating corpus cases replayed with life
/// and period caps and floors agree with the oracle's independent `RR`
/// transition, and the bounds change most of them.
fn compare_bounded(
    contract_type: ContractType,
    oracle_evaluate: OracleEvaluate,
    engine_type: ContractType,
) {
    let (slice, changed) = bounded_slice(contract_type);
    assert!(
        slice.len() > 100,
        "{contract_type}: {} floating cases",
        slice.len()
    );
    assert!(
        changed * 2 > slice.len(),
        "{contract_type}: the bounds changed only {changed} of {} cases",
        slice.len()
    );
    let compared_events = compare_cases(&slice, oracle_evaluate, engine_type);
    assert!(
        compared_events > 1_000,
        "{contract_type}: compared {compared_events} events"
    );
}

#[test]
fn bounded_pam_resets_agree_with_the_independent_oracle() {
    compare_bounded(ContractType::Pam, oracle::evaluate_pam, ContractType::Pam);
}

#[test]
fn bounded_lam_resets_agree_with_the_independent_oracle() {
    compare_bounded(ContractType::Lam, oracle::evaluate_lam, ContractType::Lam);
}

#[test]
fn bounded_lam_resets_evaluated_as_lax_agree_with_the_lam_oracle() {
    compare_bounded(ContractType::Lam, oracle::evaluate_lam, ContractType::Lax);
}

#[test]
fn bounded_nam_resets_agree_with_the_independent_oracle() {
    compare_bounded(ContractType::Nam, oracle::evaluate_nam, ContractType::Nam);
}

#[test]
fn bounded_ann_resets_agree_with_the_independent_oracle() {
    compare_bounded(ContractType::Ann, oracle::evaluate_ann, ContractType::Ann);
}
