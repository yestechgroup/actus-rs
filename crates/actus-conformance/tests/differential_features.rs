//! Differential gates for the corpus feature slices: one pinned,
//! hash-locked corpus slice per feature, evaluated by the
//! engine and by the independent oracle and compared event by event.
//!
//! | Gate | Slice | Types | Cases |
//! |---|---|---|---|
//! | scaling | `SC` (`SCEF`, `SCANX`/`SCCL`, `SCMO`, `SCCDD`, `SCNT`/`SCIP`) | PAM, LAM, NAM, ANN | 384 |
//! | prepayment | observed `PP`, `PY` (`PPEF`, `PYTP`, `PYRT`) | PAM, LAM, NAM, ANN | 384 |
//! | purchase/termination | `PRD`/`PPRD`, `TD`/`PTD` | PAM, LAM, NAM, ANN | 384 |
//! | progressed | `IED` < `SD` | PAM, LAM, NAM, ANN | 384 |
//! | day counts | `AA`, `30E360ISDA`, `28E336` | PAM, LAM, NAM, ANN | 384 |
//! | interest calculation base | `NT`, `NTIED`, `NTL` (`IPCBA`, `IPCBANX`/`IPCBCL`) | LAM, NAM, ANN | 384 |
//! | fees | `FP`, `Feac` (`FER`, `FEB`, `FEANX`/`FECL`, `FEAC`) | PAM, LAM, NAM, ANN | 384 |
//! | default anchors | `IPANX`, `PRANX`, `RRANX`, `SCANX`, `IPCBANX` omitted or past `MD` | PAM, LAM, NAM, ANN | 384 |
//!
//! The comparison is the one of `tests/differential.rs` (event types and
//! times exactly; payoffs and states within `1e-5 + 1e-8 x magnitude`, see
//! `docs/differential-testing.md`), extended to the scaling multipliers
//! `NSC`/`ISC`, the accrued fee `FEAC` and, for the amortizers, the
//! interest calculation base `IPCB`. Each gate also proves that its feature
//! is exercised: the slice must report the feature's events (or, for the day
//! counts, progressed contracts and default anchors, carry the feature on
//! enough cases).

use std::collections::BTreeMap;
use std::str::FromStr;

use rust_decimal::Decimal;

use actus_conformance::corpus::{self, CorpusCase, Feature};
use actus_conformance::{engine_registry, oracle};
use actus_engine::{ObservedEvent, StateProvider};
use actus_model::{ContractType, EventType};

const ABSOLUTE_TOLERANCE: &str = "0.00001";
const RELATIVE_TOLERANCE: &str = "0.00000001";

/// The pinned corpus hash of each feature slice
/// (`generate_feature(feature, CORPUS_SEED, FEATURE_CASES)`).
fn pinned_hash(feature: Feature) -> u64 {
    match feature {
        Feature::Scaling => 0x156E_ECBF_66A8_4EA6,
        Feature::Prepayment => 0x1335_6AD8_46E7_9365,
        Feature::PurchaseTermination => 0x942D_AF71_711D_30E5,
        Feature::Progressed => 0x3C65_D4B0_922E_00E3,
        Feature::DayCount => 0x8800_D776_37D8_DDFE,
        Feature::InterestCalculationBase => 0x2E4D_E869_7578_45C9,
        Feature::Fees => 0xD08D_997A_8D25_7459,
        Feature::DefaultAnchors => 0x1B99_975D_C40B_24D8,
    }
}

/// The engine's view of a case's observations.
fn provider_for(case: &CorpusCase) -> StateProvider {
    let mut provider = StateProvider::new();
    if let Some(code) = case.terms.market_object_code_of_rate_reset.as_deref() {
        for (time, value) in &case.risk_factors {
            provider = provider.with_rate(code, *time, *value);
        }
    }
    if let Some(code) = case.terms.market_object_code_of_scaling_index.as_deref() {
        for (time, value) in &case.scaling_index {
            provider = provider.with_index(code, *time, *value);
        }
    }
    for (time, amount) in &case.prepayments {
        provider = provider.with_observed_event(
            ObservedEvent::new(*time, EventType::PrincipalPrepayment).with_payoff(*amount),
        );
    }
    provider
}

/// Generates, hash-checks and compares one feature slice; returns the
/// reported event counts by type for the coverage assertions.
fn gate(feature: Feature) -> BTreeMap<EventType, usize> {
    let cases = corpus::generate_feature(feature, corpus::CORPUS_SEED, corpus::FEATURE_CASES);
    assert_eq!(cases.len(), corpus::FEATURE_CASES);
    let registry = engine_registry();
    let mut counts = BTreeMap::new();
    let mut types = BTreeMap::new();
    for case in &cases {
        *types.entry(case.terms.contract_type).or_insert(0usize) += 1;
        let engine_events = registry
            .evaluate(&case.terms, &provider_for(case))
            .unwrap_or_else(|e| panic!("{}: engine evaluation failed: {e}", case.id));
        let inputs = oracle::OracleInputs {
            rates: &case.risk_factors,
            scaling_index: &case.scaling_index,
            prepayments: &case.prepayments,
        };
        let oracle_events = oracle::evaluate(&case.terms, &inputs)
            .unwrap_or_else(|e| panic!("{}: oracle evaluation failed: {e}", case.id));
        let engine_stream: Vec<_> = engine_events
            .iter()
            .map(|event| (event.event_type, event.time))
            .collect();
        let oracle_stream: Vec<_> = oracle_events
            .iter()
            .map(|event| (event.event_type, event.time))
            .collect();
        if engine_stream != oracle_stream {
            let split = engine_stream
                .iter()
                .zip(oracle_stream.iter())
                .position(|(engine, oracle)| engine != oracle);
            panic!(
                "{}: event streams differ (first split at {split:?}): engine {engine_stream:?} vs oracle {oracle_stream:?}",
                case.id
            );
        }
        for (index, (engine, expected)) in engine_events.iter().zip(&oracle_events).enumerate() {
            let mut failures = Vec::new();
            let mut check = |name: &str, engine: Decimal, oracle: Decimal| {
                let difference = (engine - oracle).abs();
                let bound = Decimal::from_str(ABSOLUTE_TOLERANCE).expect("absolute")
                    + Decimal::from_str(RELATIVE_TOLERANCE).expect("relative")
                        * engine.abs().max(oracle.abs());
                if difference > bound {
                    failures.push(format!(
                        "{name}: engine {engine}, oracle {oracle} (diff {difference} > {bound})"
                    ));
                }
            };
            check(
                "payoff",
                engine.payoff,
                oracle::money_to_decimal(expected.payoff),
            );
            check(
                "notional",
                engine.state.notional_principal,
                oracle::money_to_decimal(expected.notional),
            );
            check(
                "rate",
                engine.state.nominal_interest_rate,
                oracle::rate_to_decimal(expected.rate),
            );
            check(
                "accrued",
                engine.state.accrued_interest,
                oracle::money_to_decimal(expected.accrued),
            );
            check(
                "nextPrincipalRedemption",
                engine.state.next_principal_redemption_payment,
                oracle::money_to_decimal(expected.next_principal_redemption),
            );
            check(
                "notionalScaling",
                engine.state.notional_scaling_multiplier,
                oracle::rate_to_decimal(expected.notional_scaling),
            );
            check(
                "interestScaling",
                engine.state.interest_scaling_multiplier,
                oracle::rate_to_decimal(expected.interest_scaling),
            );
            check(
                "feeAccrued",
                engine.state.fee_accrued,
                oracle::money_to_decimal(expected.fee_accrued),
            );
            if case.terms.contract_type != ContractType::Pam {
                check(
                    "interestCalculationBase",
                    engine.state.interest_calculation_base_amount,
                    oracle::money_to_decimal(expected.calculation_base),
                );
            }
            if !failures.is_empty() {
                panic!(
                    "{}: engine and oracle disagree at event[{index}] {} {}: {}",
                    case.id,
                    engine.event_type,
                    engine.time,
                    failures.join("; ")
                );
            }
            *counts.entry(engine.event_type).or_insert(0usize) += 1;
        }
    }
    assert_eq!(
        corpus::corpus_hash(&cases),
        pinned_hash(feature),
        "{feature:?} slice drift detected: re-pin the hash only after reviewing the change"
    );
    for contract_type in feature.contract_types() {
        assert!(
            types.get(contract_type).copied().unwrap_or(0) >= 96,
            "{feature:?}: too few {contract_type} cases: {types:?}"
        );
    }
    counts
}

fn at_least(counts: &BTreeMap<EventType, usize>, event_type: EventType, minimum: usize) {
    let seen = counts.get(&event_type).copied().unwrap_or(0);
    assert!(
        seen >= minimum,
        "{event_type}: only {seen} compared events (need {minimum}): {counts:?}"
    );
}

#[test]
fn scaling_slice_agrees_with_the_independent_oracle() {
    let counts = gate(Feature::Scaling);
    at_least(&counts, EventType::ScalingIndexFixing, 1_000);
}

#[test]
fn prepayment_slice_agrees_with_the_independent_oracle() {
    let counts = gate(Feature::Prepayment);
    at_least(&counts, EventType::PrincipalPrepayment, 300);
    at_least(&counts, EventType::PenalytPayment, 150);
}

#[test]
fn purchase_termination_slice_agrees_with_the_independent_oracle() {
    let counts = gate(Feature::PurchaseTermination);
    at_least(&counts, EventType::Purchase, 200);
    at_least(&counts, EventType::Termination, 200);
}

#[test]
fn progressed_slice_agrees_with_the_independent_oracle() {
    let counts = gate(Feature::Progressed);
    at_least(&counts, EventType::Maturity, corpus::FEATURE_CASES);
}

#[test]
fn day_count_slice_agrees_with_the_independent_oracle() {
    let counts = gate(Feature::DayCount);
    at_least(&counts, EventType::InterestPayment, 5_000);
}

#[test]
fn interest_calculation_base_slice_agrees_with_the_independent_oracle() {
    let counts = gate(Feature::InterestCalculationBase);
    at_least(&counts, EventType::InterestCalculationBaseFixing, 150);
}

#[test]
fn fee_slice_agrees_with_the_independent_oracle() {
    let counts = gate(Feature::Fees);
    at_least(&counts, EventType::FeePayment, 1_000);
}

#[test]
fn default_anchor_slice_agrees_with_the_independent_oracle() {
    let counts = gate(Feature::DefaultAnchors);
    at_least(&counts, EventType::InterestPayment, 3_500);
    at_least(&counts, EventType::PrincipalRedemption, 3_000);
    at_least(&counts, EventType::RateResetVariable, 300);
    let cases = corpus::generate_feature(
        Feature::DefaultAnchors,
        corpus::CORPUS_SEED,
        corpus::FEATURE_CASES,
    );
    let omitted = |anchor: fn(&CorpusCase) -> bool| cases.iter().filter(|c| anchor(c)).count();
    let interest = omitted(|c| {
        c.terms.cycle_of_interest_payment.is_some()
            && c.terms.cycle_anchor_date_of_interest_payment.is_none()
    });
    let redemption = omitted(|c| {
        c.terms.cycle_of_principal_redemption.is_some()
            && c.terms.cycle_anchor_date_of_principal_redemption.is_none()
    });
    let reset = omitted(|c| {
        c.terms.cycle_of_rate_reset.is_some() && c.terms.cycle_anchor_date_of_rate_reset.is_none()
    });
    let scaling = omitted(|c| {
        c.terms.cycle_of_scaling_index.is_some()
            && c.terms.cycle_anchor_date_of_scaling_index.is_none()
    });
    let base = omitted(|c| {
        c.terms.cycle_of_interest_calculation_base.is_some()
            && c.terms
                .cycle_anchor_date_of_interest_calculation_base
                .is_none()
    });
    // Progressed past the first default roll: `IED + IPCL < SD`.
    let progressed = omitted(|c| {
        c.terms.cycle_anchor_date_of_interest_payment.is_none()
            && c.terms.initial_exchange_date < c.terms.status_date
            && c.terms
                .initial_exchange_date
                .zip(c.terms.cycle_of_interest_payment)
                .is_some_and(|(ied, cycle)| {
                    cycle.period() == actus_model::CyclePeriod::Month
                        && ied + chrono::Duration::days(31 * i64::from(cycle.length()))
                            < c.terms.status_date.expect("status date")
                })
    });
    // An anchor (explicit or defaulted) at or past maturity (SI-038).
    let late = omitted(|c| {
        let maturity = c.terms.maturity_date.expect("maturity");
        let five_years = c.terms.cycle_of_interest_payment.is_some_and(|cycle| {
            cycle.period() == actus_model::CyclePeriod::Year && cycle.length() == 5
        });
        five_years && c.terms.cycle_anchor_date_of_interest_payment.is_none()
            || [
                c.terms.cycle_anchor_date_of_interest_payment,
                c.terms.cycle_anchor_date_of_principal_redemption,
                c.terms.cycle_anchor_date_of_rate_reset,
                c.terms.cycle_anchor_date_of_scaling_index,
                c.terms.cycle_anchor_date_of_interest_calculation_base,
            ]
            .iter()
            .flatten()
            .any(|anchor| *anchor >= maturity)
    });
    let found = [interest, redemption, reset, scaling, base, progressed, late];
    for (name, count, minimum) in [
        ("IPANX", interest, 180),
        ("PRANX", redemption, 180),
        ("RRANX", reset, 100),
        ("SCANX", scaling, 50),
        ("IPCBANX", base, 15),
        ("progressed", progressed, 25),
        ("past maturity", late, 90),
    ] {
        assert!(
            count >= minimum,
            "{name}: only {count} cases omit it: {found:?}"
        );
    }
}
