//! Deterministic randomized contract corpus for differential testing.
//!
//! Generates valid, randomized [`ContractTerms`] for the fixed-income family
//! (PAM, LAM, NAM, ANN) plus the risk factor observation series a floating
//! rate contract needs, from a single `u64` seed. Generation is fully
//! in-memory and deterministic (splitmix64, no external RNG dependency): the
//! same seed always produces the same case list, which the gates pin as a
//! hash so accidental corpus drift is caught.
//!
//! - [`generate`]: the 2048-case base corpus, 512 per type, over fixed and
//!   floating rates, capitalization, both roles, both end-of-month
//!   conventions, the `NC`/`MF` calendars with every shift convention, the
//!   `A365`/`A360`/`30E360` day counts, both last stubs, `PDIED` and a
//!   carried `IPAC`.
//! - [`generate_feature`]: one slice of [`FEATURE_CASES`] cases per
//!   [`Feature`], each on its own seeded stream and pinned by its own hash, so
//!   the base corpus and its hash never change when a slice is added.
//!
//! Exclusions (zero-coupon terms, `fixingDays`, scheduled optionality, `AD`
//! and `CE`, maturity inference and the ANN amortization date) and the shapes
//! chosen to keep the comparison exact are listed in
//! `docs/differential-testing.md`; the spec readings they touch are SI-012,
//! SI-026, SI-028 and SI-029 in `docs/spec-interpretations.md`.

use std::fmt;

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use rust_decimal::Decimal;

use actus_model::enums::{FeeBasis, PenaltyType, PrepaymentEffect};
use actus_model::{
    BusinessDayConvention, Calendar, ContractRole, ContractTerms, ContractType, Cycle, CyclePeriod,
    CycleStub, DayCountConvention, EndOfMonthConvention, InterestCalculationBase, ScalingEffect,
};

/// Seed of the pinned regression corpus (mnemonic spelling of "ACTUS" within
/// the hex alphabet).
pub const CORPUS_SEED: u64 = 0xAC705;

/// Total number of cases the differential gate generates; case `i % 4 == 0`
/// is a PAM case, so this yields 512 PAM cases for the v1 oracle gate.
pub const DIFFERENTIAL_CASES: usize = 2048;

/// One generated corpus case: contract terms plus the observed risk factor
/// series (empty for fixed rate terms).
#[derive(Debug, Clone)]
pub struct CorpusCase {
    /// Stable case identifier, e.g. `corpus-0007-pam`.
    pub id: String,
    /// Generated contract terms.
    pub terms: ContractTerms,
    /// Observed rate series for the terms' `marketObjectCodeOfRateReset`
    /// (ascending by observation time; empty when the rate is fixed).
    pub risk_factors: Vec<(NaiveDateTime, Decimal)>,
    /// Observed scaling index series for the terms'
    /// `marketObjectCodeOfScalingIndex` (ascending; empty outside the
    /// scaling slice).
    pub scaling_index: Vec<(NaiveDateTime, Decimal)>,
    /// Observed principal prepayments `O^ev(CID, PP, t)`: time and unsigned
    /// amount (ascending; empty outside the prepayment slice).
    pub prepayments: Vec<(NaiveDateTime, Decimal)>,
}

/// FNV-1a 64 hash over the serialized corpus (id, terms, risk factors).
///
/// The pinned value in the `corpus_is_byte_stable_for_the_pinned_seed`
/// test makes any change to generation logic or corpus composition visible
/// in review.
#[must_use]
pub fn corpus_hash(cases: &[CorpusCase]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for case in cases {
        feed(&mut hash, case.id.as_bytes());
        feed(&mut hash, &[0x00]);
        feed(
            &mut hash,
            serde_json::to_vec(&case.terms)
                .expect("terms serialize")
                .as_slice(),
        );
        feed(&mut hash, &[0x01]);
        for (time, value) in &case.risk_factors {
            feed(&mut hash, time.to_string().as_bytes());
            feed(&mut hash, &[0x02]);
            feed(
                &mut hash,
                serde_json::to_vec(value)
                    .expect("decimal serializes")
                    .as_slice(),
            );
        }
        // The feature slices' observations; absent from the 2048-case
        // corpus, whose pinned hash therefore stays unchanged.
        for (marker, series) in [(0x04u8, &case.scaling_index), (0x05u8, &case.prepayments)] {
            if series.is_empty() {
                continue;
            }
            feed(&mut hash, &[marker]);
            for (time, value) in series {
                feed(&mut hash, time.to_string().as_bytes());
                feed(&mut hash, &[0x02]);
                feed(
                    &mut hash,
                    serde_json::to_vec(value)
                        .expect("decimal serializes")
                        .as_slice(),
                );
            }
        }
        feed(&mut hash, &[0x03]);
    }
    hash
}

pub(crate) fn feed(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// Generates `count` deterministic corpus cases from `seed`.
///
/// Case kinds cycle PAM, LAM, NAM, ANN; every generator consumes the shared
/// splitmix64 stream in a fixed order, so the output is a pure function of
/// `(seed, count)`.
#[must_use]
pub fn generate(seed: u64, count: usize) -> Vec<CorpusCase> {
    let mut rng = SplitMix64::new(seed);
    let mut cases = Vec::with_capacity(count);
    for index in 0..count {
        let contract_type = match index % 4 {
            0 => ContractType::Pam,
            1 => ContractType::Lam,
            2 => ContractType::Nam,
            _ => ContractType::Ann,
        };
        let (terms, risk_factors) = match contract_type {
            ContractType::Pam => build_pam(&mut rng),
            ContractType::Lam => build_amortizing(&mut rng, ContractType::Lam),
            ContractType::Nam => build_amortizing(&mut rng, ContractType::Nam),
            _ => build_amortizing(&mut rng, ContractType::Ann),
        };
        cases.push(CorpusCase {
            id: format!("corpus-{index:04}-{}", ContractTypeName(contract_type)),
            terms,
            risk_factors,
            scaling_index: Vec::new(),
            prepayments: Vec::new(),
        });
    }
    cases
}

/// Number of cases in each feature slice of the differential corpus
/// ([`generate_feature`]); the applicable contract types cycle, so a
/// four-type feature carries 96 cases per type and the three-type
/// interest calculation base slice 128.
pub const FEATURE_CASES: usize = 384;

/// A feature slice of the differential corpus: the v1 exclusions closed in
/// v0.3, each generated as its own pinned slice so the 2048-case corpus of
/// [`generate`] stays byte-identical.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Feature {
    /// `SC` scaling: `SCEF` (`I00`, `0N0`, `IN0`, and `000` on a fifth),
    /// `SCANX`/`SCCL` monthly to half-yearly, `SCMO`, `SCCDD` near 100,
    /// carried `SCNT`/`SCIP` on 40 percent each, and an index random walk
    /// on the 30-day observation grid (PAM, LAM, NAM, ANN; SI-016).
    Scaling,
    /// Observed prepayments `PP`: one to three of 5 to 30 percent of the
    /// notional (120 percent on one in twenty, to exercise the cap), with
    /// `PPEF` `N`/`A`/`M`/absent and the penalties `PY` of type
    /// `N`/`A`/`R`/`I`/absent with `PYRT`. The rate differential penalty
    /// observes the rate series, which a fixed rate case then carries
    /// without a reset cycle (PAM, LAM, NAM, ANN; SI-012 to SI-014).
    Prepayment,
    /// Purchase `PRD`/`PPRD` alone, termination `TD`/`PTD` alone, or both,
    /// at a random day or (30 percent) on an interest schedule date (PAM,
    /// LAM, NAM, ANN; SI-001, SI-025).
    PurchaseTermination,
    /// Progressed contracts: the status date inside the contract life
    /// (`IED` < `SD`), with a carried `IPAC` on half the cases (PAM, LAM,
    /// NAM, ANN; SI-018).
    Progressed,
    /// The `AA`, `30E360ISDA` and `28E336` day count conventions (PAM, LAM,
    /// NAM, ANN; SI-019).
    DayCount,
    /// The `NT`, `NTIED` and `NTL` interest calculation bases, with `IPCBA`
    /// on three quarters of the non-`NT` cases and the `NTL`
    /// `IPCBANX`/`IPCBCL` fixing cycle; LAM, NAM and ANN only, PAM has no
    /// base (SI-020).
    InterestCalculationBase,
    /// Fees: `FEB` `N`/`A`/absent with `FER` (zero on one case in sixteen),
    /// the `FP` schedule as `FECL` alone, `FEANX` with `FECL`, `FEANX`
    /// alone or neither, a carried `FEAC` on 30 percent, mixed with
    /// progressed, purchased or terminated and (amortizers) `IPCB` cases
    /// (PAM, LAM, NAM, ANN; SI-021).
    Fees,
    /// Default anchors: `IPANX`, `PRANX`, `RRANX`, `SCANX` and `IPCBANX`
    /// each omitted on two thirds of the cases that set the cycle, and at
    /// least one per case (read as `IED + cycle`), and anchors at or past
    /// maturity on a third (SI-038), mixed with scaling, `NTL` bases and progressed
    /// contracts on a quarter each (PAM, LAM, NAM, ANN; SI-037).
    DefaultAnchors,
}

impl Feature {
    /// Every feature slice, in gate order.
    pub const ALL: [Feature; 8] = [
        Feature::Scaling,
        Feature::Prepayment,
        Feature::PurchaseTermination,
        Feature::Progressed,
        Feature::DayCount,
        Feature::InterestCalculationBase,
        Feature::Fees,
        Feature::DefaultAnchors,
    ];

    /// The contract types the slice cycles through.
    #[must_use]
    pub fn contract_types(self) -> &'static [ContractType] {
        match self {
            Feature::InterestCalculationBase => {
                &[ContractType::Lam, ContractType::Nam, ContractType::Ann]
            }
            _ => &[
                ContractType::Pam,
                ContractType::Lam,
                ContractType::Nam,
                ContractType::Ann,
            ],
        }
    }

    /// The short slice name used in case identifiers.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Feature::Scaling => "sc",
            Feature::Prepayment => "pp",
            Feature::PurchaseTermination => "prd-td",
            Feature::Progressed => "progressed",
            Feature::DayCount => "dcc",
            Feature::InterestCalculationBase => "ipcb",
            Feature::Fees => "fp",
            Feature::DefaultAnchors => "anchors",
        }
    }

    /// The per-feature salt mixed into the seed, so the slices draw
    /// independent streams from one corpus seed.
    fn salt(self) -> u64 {
        match self {
            Feature::Scaling => 0x5C,
            Feature::Prepayment => 0x99,
            Feature::PurchaseTermination => 0x9D,
            Feature::Progressed => 0x16ED,
            Feature::DayCount => 0xDCC,
            Feature::InterestCalculationBase => 0x1CB,
            Feature::Fees => 0xFEE,
            Feature::DefaultAnchors => 0xA4C,
        }
    }
}

/// Market object code of the corpus scaling index series.
const SCALING_INDEX_CODE: &str = "CORPUS-INDEX-RF";
/// Market object code of the corpus rate series.
const RATE_CODE: &str = "CORPUS-RATE-RF";

/// Generates `count` deterministic cases of one feature slice from `seed`.
///
/// Each case starts from the regular PAM/LAM/NAM/ANN generator (the same
/// builders as [`generate`], on the slice's own stream) and then receives
/// the feature's attributes and observations. The output is a pure function
/// of `(feature, seed, count)`; [`generate`] is not affected.
#[must_use]
pub fn generate_feature(feature: Feature, seed: u64, count: usize) -> Vec<CorpusCase> {
    let mut rng = SplitMix64::new(seed ^ feature.salt().wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let types = feature.contract_types();
    let mut cases = Vec::with_capacity(count);
    for index in 0..count {
        let contract_type = types[index % types.len()];
        let (terms, risk_factors) = match contract_type {
            ContractType::Pam => build_pam(&mut rng),
            other => build_amortizing(&mut rng, other),
        };
        let mut case = CorpusCase {
            id: format!(
                "corpus-{}-{index:04}-{}",
                feature.name(),
                ContractTypeName(contract_type)
            ),
            terms,
            risk_factors,
            scaling_index: Vec::new(),
            prepayments: Vec::new(),
        };
        match feature {
            Feature::Scaling => scaling_block(&mut rng, &mut case),
            Feature::Prepayment => prepayment_block(&mut rng, &mut case),
            Feature::PurchaseTermination => purchase_termination_block(&mut rng, &mut case),
            Feature::Progressed => progressed_block(&mut rng, &mut case),
            Feature::DayCount => {
                case.terms.day_count_convention = Some(*rng.pick(&[
                    DayCountConvention::Aa,
                    DayCountConvention::ThirtyE360Isda,
                    DayCountConvention::TwentyEightE336,
                ]));
            }
            Feature::InterestCalculationBase => calculation_base_block(&mut rng, &mut case),
            Feature::Fees => fee_block(&mut rng, &mut case),
            Feature::DefaultAnchors => default_anchor_block(&mut rng, &mut case),
        }
        cases.push(case);
    }
    cases
}

fn dates_of(case: &CorpusCase) -> (NaiveDateTime, NaiveDateTime) {
    (
        case.terms.initial_exchange_date.expect("ied set"),
        case.terms.maturity_date.expect("maturity set"),
    )
}

fn whole_days(from: NaiveDateTime, to: NaiveDateTime) -> u64 {
    u64::try_from((to - from).num_days()).unwrap_or(0)
}

/// A random midnight strictly between `from` and `to` (at least `margin`
/// days inside either end).
pub(crate) fn day_between(
    rng: &mut SplitMix64,
    from: NaiveDateTime,
    to: NaiveDateTime,
    margin: u64,
) -> NaiveDateTime {
    let span = whole_days(from, to);
    let offset = if span > 2 * margin {
        rng.range(margin, span - margin)
    } else {
        span / 2
    };
    add_days(from, offset as i64)
}

/// Scaling: a scaling effect (mostly scaling), an index cycle anchored one
/// to three months after the initial exchange, `SCCDD` near 100, optional
/// carried `SCNT`/`SCIP` multipliers, and an index random walk on the
/// 30-day observation grid.
fn scaling_block(rng: &mut SplitMix64, case: &mut CorpusCase) {
    let (ied, maturity) = dates_of(case);
    let terms = &mut case.terms;
    terms.scaling_effect = Some(*rng.pick(&[
        ScalingEffect::Interest,
        ScalingEffect::Notional,
        ScalingEffect::InterestAndNotional,
        ScalingEffect::InterestAndNotional,
        ScalingEffect::NoScaling,
    ]));
    let (length, period) = *rng.pick(&[
        (1u32, CyclePeriod::Month),
        (3u32, CyclePeriod::Month),
        (6u32, CyclePeriod::Month),
    ]);
    let stub = rng.below(2) as u8;
    let mut anchor = add_months(ied, rng.range(1, 3) as u32);
    if anchor >= maturity {
        anchor = ied;
    }
    terms.cycle_anchor_date_of_scaling_index = Some(anchor);
    terms.cycle_of_scaling_index = Some(cycle_of(length, period, stub));
    terms.market_object_code_of_scaling_index = Some(SCALING_INDEX_CODE.to_string());
    terms.scaling_index_at_contract_deal_date = Some(Decimal::new(rng.range(900, 1100) as i64, 1));
    if rng.below(100) < 40 {
        terms.notional_scaling_multiplier = Some(rng.decimal(9_000, 11_000, 4));
    }
    if rng.below(100) < 40 {
        terms.interest_scaling_multiplier = Some(rng.decimal(9_000, 11_000, 4));
    }
    let mut level: i64 = rng.range(950, 1050) as i64;
    let mut at = add_days(ied, -7);
    let horizon = add_days(maturity, 7);
    while at <= horizon {
        case.scaling_index.push((at, Decimal::new(level, 1)));
        level += rng.range(0, 40) as i64 - 15;
        at = add_days(at, 30);
    }
}

/// Prepayments: a prepayment effect (`N`, `A`, `M` or absent), a penalty
/// type (`N`, `A`, `R`, `I` or absent) with its rate, and one to three
/// observed prepayments strictly inside the contract life (occasionally
/// exceeding the outstanding notional). The rate differential penalty
/// observes the rate market object, so `I` cases carry a rate series.
fn prepayment_block(rng: &mut SplitMix64, case: &mut CorpusCase) {
    let (ied, maturity) = dates_of(case);
    let notional = case.terms.notional_principal.expect("notional set");
    let terms = &mut case.terms;
    terms.prepayment_effect = *rng.pick(&[
        None,
        Some(PrepaymentEffect::NoPrepayment),
        Some(PrepaymentEffect::ReducesRedemptionAmount),
        Some(PrepaymentEffect::ReducesRedemptionAmount),
        Some(PrepaymentEffect::ReducesMaturity),
    ]);
    terms.penalty_type = *rng.pick(&[
        None,
        Some(PenaltyType::NoPenalty),
        Some(PenaltyType::FixedPenalty),
        Some(PenaltyType::RelativePenalty),
        Some(PenaltyType::InterestRateDifferential),
    ]);
    match terms.penalty_type {
        Some(PenaltyType::FixedPenalty) => {
            terms.penalty_rate = Some(Decimal::new(rng.range(1_000, 50_000) as i64, 2));
        }
        Some(PenaltyType::RelativePenalty) => {
            terms.penalty_rate = Some(rng.decimal(50, 500, 4));
        }
        Some(PenaltyType::InterestRateDifferential)
            if terms.market_object_code_of_rate_reset.is_none() =>
        {
            terms.market_object_code_of_rate_reset = Some(RATE_CODE.to_string());
            case.risk_factors = observation_series(rng, ied, maturity);
        }
        _ => {}
    }
    let observations = rng.range(1, 3);
    let mut times: Vec<NaiveDateTime> = (0..observations)
        .map(|_| day_between(rng, ied, maturity, 1))
        .collect();
    times.sort();
    times.dedup();
    for time in times {
        let share = if rng.below(100) < 5 {
            Decimal::new(12, 1)
        } else {
            rng.decimal(500, 3_000, 4)
        };
        case.prepayments
            .push((time, (notional * share).round_dp(2)));
    }
}

/// Purchase and termination: `PRD` alone, `TD` alone, or both (`PRD`
/// first), at a random day or exactly on an interest schedule date, with
/// prices within five percent of the notional.
fn purchase_termination_block(rng: &mut SplitMix64, case: &mut CorpusCase) {
    let (ied, maturity) = dates_of(case);
    let notional = case.terms.notional_principal.expect("notional set");
    let anchor = case
        .terms
        .cycle_anchor_date_of_interest_payment
        .unwrap_or(ied);
    let terms = &mut case.terms;
    let shape = rng.below(3);
    let pick_date = |rng: &mut SplitMix64, from: NaiveDateTime| {
        if rng.below(100) < 30 {
            let rolled = add_months(anchor, rng.range(1, 6) as u32);
            if rolled > from && rolled < maturity {
                return rolled;
            }
        }
        day_between(rng, from, maturity, 1)
    };
    let price = |rng: &mut SplitMix64| (notional * rng.decimal(9_500, 10_500, 4)).round_dp(2);
    if shape != 1 {
        let prd = pick_date(rng, ied);
        terms.purchase_date = Some(prd);
        terms.price_at_purchase_date = Some(price(rng));
    }
    if shape != 0 {
        let from = terms.purchase_date.unwrap_or(ied);
        let td = pick_date(rng, from);
        terms.termination_date = Some(td);
        terms.price_at_termination_date = Some(price(rng));
    }
}

/// Progressed contracts: the status date moves into the contract life
/// (after the initial exchange, before maturity); the terms then describe
/// the contract as at the status date, so on roughly half the cases the
/// accrued interest is carried.
fn progressed_block(rng: &mut SplitMix64, case: &mut CorpusCase) {
    let (ied, maturity) = dates_of(case);
    let status_date = day_between(rng, ied, maturity, 20);
    let notional = case.terms.notional_principal.expect("notional set");
    let rate = case.terms.nominal_interest_rate.expect("rate set");
    let terms = &mut case.terms;
    terms.status_date = Some(status_date);
    terms.accrued_interest = if rng.flip() {
        Some((notional * rate * Decimal::new(rng.range(0, 1_000) as i64, 4)).round_dp(6))
    } else {
        None
    };
}

/// Fees: a basis (`N` or `A`, absent on a fifth, which reads as `N`), a
/// rate of 0.1 to 2 percent (`N`) or an amount of 1 to 50 (`A`), zero on
/// one case in sixteen, and a schedule shape: `FECL` alone (anchored at
/// `IED + FECL`), `FEANX` with `FECL`, `FEANX` alone (paid there and at
/// maturity) or neither (no `FP`; the accrual is paid at `MD`). A carried
/// `FEAC` on 30 percent; a quarter of the cases are progressed (the
/// status date inside the contract life) and one in eight is purchased or
/// terminated, so the `Feac` initialisation and the `PRD`/`TD` rows are
/// exercised too; a quarter of the amortizers draw an interest calculation
/// base, so the fee accrues on `Nt` while the interest accrues on `Ipcb`.
fn fee_block(rng: &mut SplitMix64, case: &mut CorpusCase) {
    if rng.below(100) < 25 {
        progressed_block(rng, case);
    }
    if rng.below(8) == 0 {
        purchase_termination_block(rng, case);
    }
    if case.terms.contract_type != ContractType::Pam && rng.below(4) == 0 {
        calculation_base_block(rng, case);
    }
    let (ied, maturity) = dates_of(case);
    let terms = &mut case.terms;
    terms.fee_basis = *rng.pick(&[
        None,
        Some(FeeBasis::NominalValue),
        Some(FeeBasis::NominalValue),
        Some(FeeBasis::AbsoluteValue),
        Some(FeeBasis::AbsoluteValue),
    ]);
    let rate = if rng.below(16) == 0 {
        Decimal::ZERO
    } else if terms.fee_basis == Some(FeeBasis::AbsoluteValue) {
        Decimal::new(rng.range(100, 5_000) as i64, 2)
    } else {
        rng.decimal(10, 200, 4)
    };
    terms.fee_rate = Some(rate);
    let shape = rng.below(20);
    let cycle = {
        let (length, period) = *rng.pick(&[
            (1u32, CyclePeriod::Month),
            (3u32, CyclePeriod::Month),
            (6u32, CyclePeriod::Month),
            (1u32, CyclePeriod::Year),
        ]);
        cycle_of(length, period, rng.below(2) as u8)
    };
    let mut anchor = add_months(ied, rng.range(1, 6) as u32);
    if anchor >= maturity {
        anchor = day_between(rng, ied, maturity, 1);
    }
    match shape {
        0..=6 => terms.cycle_of_fee = Some(cycle),
        7..=15 => {
            terms.cycle_anchor_date_of_fee = Some(anchor);
            terms.cycle_of_fee = Some(cycle);
        }
        16..=17 => terms.cycle_anchor_date_of_fee = Some(anchor),
        _ => {}
    }
    if rng.below(100) < 30 {
        terms.fee_accrued = Some(Decimal::new(rng.range(0, 500) as i64, 2));
    }
}

/// Default anchors: a scaling block, (amortizers) an interest calculation
/// base block and a progressed status date on a quarter of the cases each,
/// then every cycle anchor whose cycle is set is omitted on two thirds,
/// when its default `IED + cycle` precedes maturity (at least one such
/// anchor per case). `IPANX` is kept when
/// `IPCED` was placed off the `IED` grid, so the capitalization end stays
/// an exact roll of the interest cycle.
fn default_anchor_block(rng: &mut SplitMix64, case: &mut CorpusCase) {
    if rng.below(4) == 0 {
        scaling_block(rng, case);
    }
    if case.terms.contract_type != ContractType::Pam && rng.below(4) == 0 {
        calculation_base_block(rng, case);
    }
    if rng.below(4) == 0 {
        progressed_block(rng, case);
    }
    let (ied, maturity) = dates_of(case);
    let terms = &mut case.terms;
    let keep_interest_anchor = terms.capitalization_end_date.is_some()
        && terms.cycle_anchor_date_of_interest_payment != Some(ied);
    let fits = |cycle: Option<Cycle>| {
        cycle.is_some_and(|cycle| {
            add_months(ied, months_of(cycle.period(), cycle.length())) < maturity
        })
    };
    let mut eligible: Vec<&mut Option<NaiveDateTime>> = Vec::new();
    if !keep_interest_anchor && fits(terms.cycle_of_interest_payment) {
        eligible.push(&mut terms.cycle_anchor_date_of_interest_payment);
    }
    if fits(terms.cycle_of_principal_redemption) {
        eligible.push(&mut terms.cycle_anchor_date_of_principal_redemption);
    }
    if fits(terms.cycle_of_rate_reset) {
        eligible.push(&mut terms.cycle_anchor_date_of_rate_reset);
    }
    if fits(terms.cycle_of_scaling_index) {
        eligible.push(&mut terms.cycle_anchor_date_of_scaling_index);
    }
    if fits(terms.cycle_of_interest_calculation_base) {
        eligible.push(&mut terms.cycle_anchor_date_of_interest_calculation_base);
    }
    let mut omitted = 0;
    for anchor in eligible.iter_mut() {
        if rng.below(3) != 0 {
            **anchor = None;
            omitted += 1;
        }
    }
    if omitted == 0 && !eligible.is_empty() {
        let index = rng.below(eligible.len() as u64) as usize;
        *eligible[index] = None;
    }
    late_anchor(rng, case);
}

/// Anchors at or past maturity on a third of the default-anchor cases: an
/// explicit anchor of a set cycle at `MD` plus 0 to 120 days, or (without
/// `IPCED`) a five-year interest cycle whose default `IED + IPCL` falls
/// past `MD`. Both read as the single schedule element `MD` (SI-038).
fn late_anchor(rng: &mut SplitMix64, case: &mut CorpusCase) {
    let (ied, maturity) = dates_of(case);
    let terms = &mut case.terms;
    match rng.below(6) {
        0 if terms.capitalization_end_date.is_none() => {
            terms.cycle_of_interest_payment = Some(cycle_of(5, CyclePeriod::Year, 1));
            terms.cycle_anchor_date_of_interest_payment = None;
            debug_assert!(add_months(ied, 60) > maturity);
        }
        1 => {
            let late = add_days(maturity, rng.range(0, 120) as i64);
            let mut candidates: Vec<&mut Option<NaiveDateTime>> = Vec::new();
            if terms.capitalization_end_date.is_none() && terms.cycle_of_interest_payment.is_some()
            {
                candidates.push(&mut terms.cycle_anchor_date_of_interest_payment);
            }
            if terms.cycle_of_principal_redemption.is_some() {
                candidates.push(&mut terms.cycle_anchor_date_of_principal_redemption);
            }
            if terms.cycle_of_rate_reset.is_some() {
                candidates.push(&mut terms.cycle_anchor_date_of_rate_reset);
            }
            if terms.cycle_of_scaling_index.is_some() {
                candidates.push(&mut terms.cycle_anchor_date_of_scaling_index);
            }
            if terms.cycle_of_interest_calculation_base.is_some() {
                candidates.push(&mut terms.cycle_anchor_date_of_interest_calculation_base);
            }
            if !candidates.is_empty() {
                let index = rng.below(candidates.len() as u64) as usize;
                *candidates[index] = Some(late);
            }
        }
        _ => {}
    }
}

/// Interest calculation base: `NT`, `NTIED` or `NTL`, the base amount
/// `IPCBA` on most non-`NT` cases (80 to 100 percent of the notional), and
/// for `NTL` the re-fixing cycle anchored one to six months after the
/// initial exchange.
fn calculation_base_block(rng: &mut SplitMix64, case: &mut CorpusCase) {
    let (ied, maturity) = dates_of(case);
    let notional = case.terms.notional_principal.expect("notional set");
    let terms = &mut case.terms;
    let base = *rng.pick(&[
        InterestCalculationBase::Nt,
        InterestCalculationBase::Ntied,
        InterestCalculationBase::Ntl,
        InterestCalculationBase::Ntl,
    ]);
    terms.interest_calculation_base = Some(base);
    if base != InterestCalculationBase::Nt && rng.below(100) < 75 {
        terms.interest_calculation_base_amount =
            Some((notional * rng.decimal(8_000, 10_000, 4)).round_dp(2));
    }
    if base == InterestCalculationBase::Ntl {
        let (length, period) = *rng.pick(&[
            (3u32, CyclePeriod::Month),
            (6u32, CyclePeriod::Month),
            (1u32, CyclePeriod::Year),
        ]);
        let stub = rng.below(2) as u8;
        let mut anchor = add_months(ied, rng.range(1, 6) as u32);
        if anchor >= maturity {
            anchor = ied;
        }
        terms.cycle_anchor_date_of_interest_calculation_base = Some(anchor);
        terms.cycle_of_interest_calculation_base = Some(cycle_of(length, period, stub));
    }
}

/// `fmt::Display` adapter for contract type names inside case identifiers.
struct ContractTypeName(ContractType);

impl fmt::Display for ContractTypeName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            ContractType::Pam => f.write_str("pam"),
            ContractType::Lam => f.write_str("lam"),
            ContractType::Nam => f.write_str("nam"),
            ContractType::Ann => f.write_str("ann"),
            other => write!(f, "{other}"),
        }
    }
}

/// splitmix64 pseudo-random stream (Steele, Lea, Flood 2014); the corpus
/// RNG of record — small, dependency-free and fully deterministic.
pub(crate) struct SplitMix64(u64);

impl SplitMix64 {
    pub(crate) fn new(seed: u64) -> SplitMix64 {
        SplitMix64(seed)
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub(crate) fn below(&mut self, bound: u64) -> u64 {
        self.next_u64() % bound
    }

    pub(crate) fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi - lo + 1)
    }

    pub(crate) fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        let index = self.below(items.len() as u64) as usize;
        &items[index]
    }

    pub(crate) fn flip(&mut self) -> bool {
        self.below(2) == 1
    }

    pub(crate) fn decimal(&mut self, mantissa_lo: i64, mantissa_hi: i64, scale: u32) -> Decimal {
        Decimal::new(
            self.range(mantissa_lo as u64, mantissa_hi as u64) as i64,
            scale,
        )
    }
}

pub(crate) fn midnight(year: i32, month: u32, day: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(year, month, day)
        .expect("corpus dates are representable")
        .and_hms_opt(0, 0, 0)
        .expect("midnight is representable")
}

pub(crate) fn add_days(t: NaiveDateTime, days: i64) -> NaiveDateTime {
    t + Duration::days(days)
}

/// Calendar month addition from the anchor (day clamped to the target month
/// length); used for anchor placement only, never for schedule rolls.
pub(crate) fn add_months(t: NaiveDateTime, months: u32) -> NaiveDateTime {
    let total = i64::from(t.year()) * 12 + i64::from(t.month() - 1) + i64::from(months);
    let year = total.div_euclid(12);
    let month = (total.rem_euclid(12) as u32) + 1;
    let day = t.day().min(days_in_month(year, month));
    midnight(year as i32, month, day)
}

pub(crate) fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        _ => 28,
    }
}

fn is_leap(year: i64) -> bool {
    let year = year as i32;
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn months_of(period: CyclePeriod, length: u32) -> u32 {
    match period {
        CyclePeriod::Year => length * 12,
        CyclePeriod::Month => length,
        CyclePeriod::Week => length * 7 / 4,
        CyclePeriod::Day => length,
    }
}

pub(crate) fn cycle_of(length: u32, period: CyclePeriod, stub_digit: u8) -> Cycle {
    let stub = if stub_digit == 0 {
        CycleStub::Long
    } else {
        CycleStub::Short
    };
    Cycle::new(length, period, stub, stub_digit).expect("corpus cycles are well formed")
}

/// Builds one randomized PAM case (techspec section "PAM: Principal At
/// Maturity" attribute set, within the documented corpus exclusions).
fn build_pam(rng: &mut SplitMix64) -> (ContractTerms, Vec<(NaiveDateTime, Decimal)>) {
    let ied = add_days(midnight(2030, 1, 1), rng.range(0, 1400) as i64);
    let status_date = add_days(ied, -(rng.range(15, 24) as i64));
    let maturity = add_months(ied, rng.range(8, 46) as u32);
    build_pam_dated(rng, status_date, ied, maturity)
}

/// [`build_pam`] on given dates (the SWAPS legs share their parent's).
pub(crate) fn build_pam_dated(
    rng: &mut SplitMix64,
    status_date: NaiveDateTime,
    ied: NaiveDateTime,
    maturity: NaiveDateTime,
) -> (ContractTerms, Vec<(NaiveDateTime, Decimal)>) {
    let mut terms = base_terms(rng, ContractType::Pam, status_date, ied, maturity);
    interest_schedule_block(rng, &mut terms, ied, maturity);
    premium_discount_block(rng, &mut terms);
    rate_reset_assignment(rng, &mut terms, ied, maturity)
}

/// Builds the `IPANX`/`IPCL`/`IPCED` block of a PAM case.
///
/// Without capitalization the anchor sits on the initial exchange date or a
/// few days before it (exercising the `Y(IPANX, IED)` accrued interest of
/// the IED state transition) and always after the status date, so no
/// schedule point precedes the analysis window. With capitalization the
/// anchor's day of month is forced to 28 or below (and off February 28/29)
/// so that `IPCED` is an exact unclamped roll of the interest cycle under
/// both readings of the techspec anchor rule.
fn interest_schedule_block(
    rng: &mut SplitMix64,
    terms: &mut ContractTerms,
    ied: NaiveDateTime,
    maturity: NaiveDateTime,
) {
    let capitalizing = rng.below(100) < 30;
    let (length, period) = if capitalizing {
        *rng.pick(&[(1u32, CyclePeriod::Month), (3u32, CyclePeriod::Month)])
    } else {
        *rng.pick(&[
            (1u32, CyclePeriod::Month),
            (3u32, CyclePeriod::Month),
            (6u32, CyclePeriod::Month),
            (1u32, CyclePeriod::Year),
        ])
    };
    let stub = rng.below(2) as u8;
    terms.cycle_of_interest_payment = Some(cycle_of(length, period, stub));

    let mut anchor = if capitalizing {
        let day = ied.day().min(28);
        let safe_day = if ied.month() == 2 && day >= 28 {
            27
        } else {
            day
        };
        midnight(ied.year(), ied.month(), safe_day)
    } else if rng.flip() {
        ied
    } else {
        add_days(ied, -(rng.range(1, 10) as i64))
    };
    if capitalizing && anchor >= maturity {
        anchor = ied;
    }
    terms.cycle_anchor_date_of_interest_payment = Some(anchor);

    if capitalizing {
        let cycle_months = months_of(period, length);
        for rolls in [2u32, 3] {
            let capitalization_end = add_months(anchor, rolls * cycle_months);
            if capitalization_end < maturity {
                terms.capitalization_end_date = Some(capitalization_end);
                break;
            }
        }
    }

    if (capitalization_is_active(terms) || anchor >= ied) && rng.below(100) < 15 {
        let notional = terms.notional_principal.expect("notional set");
        let rate = terms.nominal_interest_rate.expect("rate set");
        terms.accrued_interest =
            Some((notional * rate * Decimal::new(rng.range(0, 1_000) as i64, 7)).round_dp(6));
    }
}

/// Whether the terms activate the IPCI series (`IPCED` strictly before
/// maturity, matching the engine's activation condition).
fn capitalization_is_active(terms: &ContractTerms) -> bool {
    match (terms.capitalization_end_date, terms.maturity_date) {
        (Some(ipced), Some(md)) => ipced < md,
        _ => false,
    }
}

/// Adds a `PDIED` premium or discount on roughly 40 percent of the cases.
fn premium_discount_block(rng: &mut SplitMix64, terms: &mut ContractTerms) {
    if rng.below(100) < 40 {
        let notional = terms.notional_principal.expect("notional set");
        let fraction = Decimal::new(rng.range(100, 500) as i64, 4);
        let signed = if rng.flip() { fraction } else { -fraction };
        terms.premium_discount_at_ied = Some((notional * signed).round_dp(2));
    }
}

/// Assigns the floating rate `RR` block and observation series, or leaves
/// the terms fixed rate with an empty series.
fn rate_reset_assignment(
    rng: &mut SplitMix64,
    terms: &mut ContractTerms,
    ied: NaiveDateTime,
    maturity: NaiveDateTime,
) -> (ContractTerms, Vec<(NaiveDateTime, Decimal)>) {
    if !rng.flip() {
        return (terms.clone(), Vec::new());
    }
    let (length, period) = *rng.pick(&[
        (3u32, CyclePeriod::Month),
        (6u32, CyclePeriod::Month),
        (1u32, CyclePeriod::Year),
    ]);
    let stub = rng.below(2) as u8;
    let cycle = cycle_of(length, period, stub);
    let offset = (rng.below(2) as u32) * months_of(period, length);
    let mut anchor = add_months(ied, offset);
    if anchor >= maturity {
        anchor = ied;
    }
    terms.cycle_anchor_date_of_rate_reset = Some(anchor);
    terms.cycle_of_rate_reset = Some(cycle);
    terms.market_object_code_of_rate_reset = Some("CORPUS-RATE-RF".to_string());
    if rng.flip() {
        terms.rate_multiplier =
            Some(*rng.pick(&[Decimal::new(75, 2), Decimal::ONE, Decimal::new(125, 2)]));
    }
    if rng.flip() {
        terms.rate_spread =
            Some(*rng.pick(&[Decimal::new(5, 4), Decimal::new(1, 2), Decimal::new(125, 4)]));
    }
    if rng.below(100) < 34 {
        terms.next_reset_rate = Some(rng.decimal(100, 2_000, 4));
    }
    let observations = observation_series(rng, ied, maturity);
    (terms.clone(), observations)
}

/// The observed rate series of a floating case: a 30-day grid starting a
/// week before the initial exchange date and ending a week after maturity,
/// so every shift-adjusted reset calculation time (a preceding shift can
/// move an event before the initial exchange date) finds an observation at
/// or before itself under the step-function lookup.
pub(crate) fn observation_series(
    rng: &mut SplitMix64,
    ied: NaiveDateTime,
    maturity: NaiveDateTime,
) -> Vec<(NaiveDateTime, Decimal)> {
    let mut series = Vec::new();
    let mut at = add_days(ied, -7);
    let horizon = add_days(maturity, 7);
    while at <= horizon {
        let basis_points = 300 + rng.range(0, 900);
        series.push((at, Decimal::new(basis_points as i64, 4)));
        at = add_days(at, 30);
    }
    series
}

/// Shared attribute block of every corpus case: dates, role, notional,
/// rate, day count, conventions and currency.
fn base_terms(
    rng: &mut SplitMix64,
    contract_type: ContractType,
    status_date: NaiveDateTime,
    ied: NaiveDateTime,
    maturity: NaiveDateTime,
) -> ContractTerms {
    let mut terms = ContractTerms::new(contract_type);
    terms.contract_role = Some(*rng.pick(&[ContractRole::Rpa, ContractRole::Rpl]));
    terms.status_date = Some(status_date);
    terms.contract_deal_date = Some(add_days(status_date, -2));
    terms.initial_exchange_date = Some(ied);
    terms.maturity_date = Some(maturity);
    terms.notional_principal = Some(Decimal::new(rng.range(1_000, 2_000_000) as i64, 0));
    terms.nominal_interest_rate = Some(rng.decimal(50, 2_000, 4));
    terms.day_count_convention = Some(*rng.pick(&[
        DayCountConvention::A365,
        DayCountConvention::A360,
        DayCountConvention::ThirtyE360,
    ]));
    if rng.flip() {
        terms.end_of_month_convention = Some(EndOfMonthConvention::Eom);
    } else {
        terms.end_of_month_convention = Some(EndOfMonthConvention::Sd);
    }
    if rng.flip() {
        terms.calendar = Some(Calendar::Nc);
        terms.business_day_convention = Some(BusinessDayConvention::Nos);
    } else {
        terms.calendar = Some(Calendar::Mf);
        terms.business_day_convention = Some(*rng.pick(&[
            BusinessDayConvention::Nos,
            BusinessDayConvention::Scf,
            BusinessDayConvention::Scmf,
            BusinessDayConvention::Csf,
            BusinessDayConvention::Csmf,
            BusinessDayConvention::Scp,
            BusinessDayConvention::Scmp,
        ]));
    }
    terms.currency = Some("USD".to_string());
    terms
}

/// Builds one randomized LAM, NAM or ANN case.
///
/// Attribute shape mirrors the amortizing testbeds: a principal redemption
/// schedule (`PRANX`/`PRCL`/`PRNXT`) with the interest cycle anchored on the
/// redemption anchor; NAM adds capitalization until `IPCED` (negative
/// amortization). These cases feed later oracle waves — the v1 differential
/// gate covers PAM.
fn build_amortizing(
    rng: &mut SplitMix64,
    contract_type: ContractType,
) -> (ContractTerms, Vec<(NaiveDateTime, Decimal)>) {
    let ied = add_days(midnight(2030, 1, 1), rng.range(0, 1400) as i64);
    let status_date = add_days(ied, -(rng.range(5, 20) as i64));
    let maturity = add_months(ied, rng.range(10, 36) as u32);
    build_amortizing_dated(rng, contract_type, status_date, ied, maturity)
}

/// [`build_amortizing`] on given dates (the SWAPS legs share their
/// parent's).
pub(crate) fn build_amortizing_dated(
    rng: &mut SplitMix64,
    contract_type: ContractType,
    status_date: NaiveDateTime,
    ied: NaiveDateTime,
    maturity: NaiveDateTime,
) -> (ContractTerms, Vec<(NaiveDateTime, Decimal)>) {
    let mut terms = base_terms(rng, contract_type, status_date, ied, maturity);

    let (length, period) = *rng.pick(&[(1u32, CyclePeriod::Month), (3u32, CyclePeriod::Month)]);
    let stub = rng.below(2) as u8;
    let redemption_cycle = cycle_of(length, period, stub);
    let redemption_anchor = add_months(ied, rng.range(1, 3) as u32);
    terms.cycle_anchor_date_of_principal_redemption = Some(redemption_anchor);
    terms.cycle_of_principal_redemption = Some(redemption_cycle);
    terms.cycle_anchor_date_of_interest_payment = Some(redemption_anchor);
    terms.cycle_of_interest_payment = Some(redemption_cycle);

    let total_months = (i64::from(maturity.year()) * 12 + i64::from(maturity.month()))
        - (i64::from(ied.year()) * 12 + i64::from(ied.month()));
    let notional = terms.notional_principal.expect("notional set");
    match contract_type {
        ContractType::Lam => {
            let periods = (total_months / i64::from(months_of(period, length))).max(1);
            terms.next_principal_redemption_payment =
                Some((notional / Decimal::from(periods)).round_dp(2));
        }
        ContractType::Nam => {
            let rate = terms.nominal_interest_rate.expect("rate set");
            let monthly_interest = notional * rate / Decimal::from(12);
            terms.next_principal_redemption_payment =
                Some((monthly_interest / Decimal::from(2)).round_dp(2));
            let capitalization_end = add_months(redemption_anchor, 2 * months_of(period, length));
            if capitalization_end < maturity {
                terms.capitalization_end_date = Some(capitalization_end);
            }
        }
        _ => {
            if rng.below(100) < 40 {
                terms.next_principal_redemption_payment =
                    Some((notional * Decimal::new(25, 3)).round_dp(2));
            }
        }
    }

    if !rng.flip() {
        return (terms, Vec::new());
    }
    let (anchor, cycle, market_object_code, multiplier, spread, next_reset) =
        rate_reset_attributes(rng, ied, maturity);
    terms.cycle_anchor_date_of_rate_reset = Some(anchor);
    terms.cycle_of_rate_reset = Some(cycle);
    terms.market_object_code_of_rate_reset = Some(market_object_code);
    if let Some(multiplier) = multiplier {
        terms.rate_multiplier = Some(multiplier);
    }
    if let Some(spread) = spread {
        terms.rate_spread = Some(spread);
    }
    if let Some(next_reset) = next_reset {
        terms.next_reset_rate = Some(next_reset);
    }
    let observations = observation_series(rng, ied, maturity);
    (terms, observations)
}

/// Builds the `RR` attributes of a floating rate case.
///
/// The anchor precedes maturity; `RRNXT` appears on roughly a third of the
/// floating cases so both `RR` and `RRF` events occur. Observations sit on a
/// 30-day grid from the initial exchange date through maturity; the engine's
/// [`actus_engine::StateProvider`] and the oracle's own lookup both read them
/// as step functions, so a value at or before every reset calculation time is
/// guaranteed.
fn rate_reset_attributes(
    rng: &mut SplitMix64,
    ied: NaiveDateTime,
    maturity: NaiveDateTime,
) -> (
    NaiveDateTime,
    Cycle,
    String,
    Option<Decimal>,
    Option<Decimal>,
    Option<Decimal>,
) {
    let (length, period) = *rng.pick(&[
        (3u32, CyclePeriod::Month),
        (6u32, CyclePeriod::Month),
        (1u32, CyclePeriod::Year),
    ]);
    let stub = rng.below(2) as u8;
    let cycle = cycle_of(length, period, stub);
    let offset = (rng.below(2) as u32) * months_of(period, length);
    let mut anchor = add_months(ied, offset);
    if anchor >= maturity {
        anchor = ied;
    }
    let multiplier = if rng.flip() {
        None
    } else {
        Some(*rng.pick(&[Decimal::new(75, 2), Decimal::ONE, Decimal::new(125, 2)]))
    };
    let spread = if rng.flip() {
        None
    } else {
        Some(*rng.pick(&[Decimal::new(5, 4), Decimal::new(1, 2), Decimal::new(125, 4)]))
    };
    let next_reset = if rng.below(100) < 34 {
        Some(rng.decimal(100, 2_000, 4))
    } else {
        None
    };
    (
        anchor,
        cycle,
        "CORPUS-RATE-RF".to_string(),
        multiplier,
        spread,
        next_reset,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    fn pinned_corpus() -> Vec<CorpusCase> {
        generate(CORPUS_SEED, DIFFERENTIAL_CASES)
    }

    fn provider_for(case: &CorpusCase) -> actus_engine::StateProvider {
        let mut provider = actus_engine::StateProvider::new();
        if let Some(code) = case.terms.market_object_code_of_rate_reset.as_deref() {
            for (time, value) in &case.risk_factors {
                provider = provider.with_rate(code, *time, *value);
            }
        }
        provider
    }

    #[test]
    fn corpus_is_byte_stable_for_the_pinned_seed() {
        let cases = pinned_corpus();
        assert_eq!(cases.len(), DIFFERENTIAL_CASES);
        assert_eq!(
            corpus_hash(&cases),
            0xA641_CA64_A549_7978,
            "corpus drift detected: regenerate the pinned hash only after reviewing the change"
        );
    }

    #[test]
    fn corpus_mixes_the_four_contract_types_and_unique_ids() {
        let cases = pinned_corpus();
        let mut counts: BTreeMap<ContractType, usize> = BTreeMap::new();
        let mut ids = BTreeSet::new();
        for case in &cases {
            *counts.entry(case.terms.contract_type).or_insert(0) += 1;
            assert!(ids.insert(case.id.clone()), "duplicate id {}", case.id);
        }
        assert_eq!(counts[&ContractType::Pam], 512);
        assert_eq!(counts[&ContractType::Lam], 512);
        assert_eq!(counts[&ContractType::Nam], 512);
        assert_eq!(counts[&ContractType::Ann], 512);
    }

    #[test]
    fn ann_slice_mixes_constant_and_derived_payments() {
        let with_attribute = pinned_corpus()
            .into_iter()
            .filter(|c| c.terms.contract_type == ContractType::Ann)
            .filter(|c| c.terms.next_principal_redemption_payment.is_some())
            .count();
        assert!(
            (150..=400).contains(&with_attribute),
            "ANN PRNXT attribute coverage: {with_attribute}"
        );
    }

    #[test]
    fn corpus_dates_are_sensible_and_terms_carry_the_documented_mix() {
        let cases = pinned_corpus();
        let mut floating = 0;
        let mut capitalizing = 0;
        let mut fixed_reset = 0;
        let mut premium_discount = 0;
        let mut eom = 0;
        let mut shifted_calendar = 0;
        let mut day_counts = BTreeSet::new();
        let mut roles = BTreeSet::new();
        for case in &cases {
            let terms = &case.terms;
            let ied = terms.initial_exchange_date.expect("ied set");
            let maturity = terms.maturity_date.expect("maturity set");
            assert!(maturity > ied, "case {} maturity after ied", case.id);
            assert!(ied > terms.status_date.expect("status date set"));
            if terms.market_object_code_of_rate_reset.is_some() {
                floating += 1;
                assert!(
                    !case.risk_factors.is_empty(),
                    "floating case needs observations"
                );
                assert!(
                    case.risk_factors.windows(2).all(|w| w[0].0 < w[1].0),
                    "observation series ascending"
                );
            } else {
                assert!(case.risk_factors.is_empty());
            }
            if capitalization_is_active(terms) {
                capitalizing += 1;
            }
            if terms.next_reset_rate.is_some() {
                fixed_reset += 1;
            }
            if terms.premium_discount_at_ied.is_some() {
                premium_discount += 1;
            }
            if terms.end_of_month_convention == Some(EndOfMonthConvention::Eom) {
                eom += 1;
            }
            if terms.business_day_convention != Some(BusinessDayConvention::Nos) {
                assert_eq!(terms.calendar, Some(Calendar::Mf));
                shifted_calendar += 1;
            }
            day_counts.insert(terms.day_count_convention.expect("dcc set"));
            roles.insert(terms.contract_role.expect("role set"));
        }
        assert_eq!(day_counts.len(), 3);
        assert_eq!(roles.len(), 2);
        assert!(floating > 700, "floating coverage: {floating}");
        assert!(
            capitalizing > 150,
            "capitalization coverage: {capitalizing}"
        );
        assert!(fixed_reset > 100, "RRF coverage: {fixed_reset}");
        assert!(premium_discount > 100, "PDIED coverage: {premium_discount}");
        assert!(eom > 300, "EOM coverage: {eom}");
        assert!(
            shifted_calendar > 300,
            "business day shift coverage: {shifted_calendar}"
        );
    }

    #[test]
    fn feature_slices_are_deterministic_and_carry_their_feature() {
        for feature in Feature::ALL {
            let cases = generate_feature(feature, CORPUS_SEED, FEATURE_CASES);
            assert_eq!(
                corpus_hash(&cases),
                corpus_hash(&generate_feature(feature, CORPUS_SEED, FEATURE_CASES)),
                "{feature:?} is a pure function of the seed"
            );
            let mut ids = BTreeSet::new();
            let mut types = BTreeSet::new();
            let mut omitting = 0usize;
            for case in &cases {
                assert!(ids.insert(case.id.clone()), "duplicate id {}", case.id);
                types.insert(case.terms.contract_type);
                let terms = &case.terms;
                let ied = terms.initial_exchange_date.expect("ied set");
                let maturity = terms.maturity_date.expect("maturity set");
                match feature {
                    Feature::Scaling => {
                        assert!(terms.scaling_effect.is_some());
                        assert!(!case.scaling_index.is_empty());
                    }
                    Feature::Prepayment => {
                        assert!(!case.prepayments.is_empty());
                        assert!(case
                            .prepayments
                            .iter()
                            .all(|(time, _)| *time > ied && *time < maturity));
                    }
                    Feature::PurchaseTermination => {
                        assert!(terms.purchase_date.is_some() || terms.termination_date.is_some());
                        if let (Some(prd), Some(td)) = (terms.purchase_date, terms.termination_date)
                        {
                            assert!(prd <= td, "{}", case.id);
                        }
                    }
                    Feature::Progressed => {
                        let status_date = terms.status_date.expect("status date set");
                        assert!(ied < status_date && status_date < maturity, "{}", case.id);
                    }
                    Feature::DayCount => assert!(matches!(
                        terms.day_count_convention,
                        Some(
                            DayCountConvention::Aa
                                | DayCountConvention::ThirtyE360Isda
                                | DayCountConvention::TwentyEightE336
                        )
                    )),
                    Feature::InterestCalculationBase => {
                        assert!(terms.interest_calculation_base.is_some());
                    }
                    Feature::Fees => assert!(terms.fee_rate.is_some()),
                    Feature::DefaultAnchors => {
                        let omits = [
                            (
                                terms.cycle_of_interest_payment,
                                terms.cycle_anchor_date_of_interest_payment,
                            ),
                            (
                                terms.cycle_of_principal_redemption,
                                terms.cycle_anchor_date_of_principal_redemption,
                            ),
                            (
                                terms.cycle_of_rate_reset,
                                terms.cycle_anchor_date_of_rate_reset,
                            ),
                            (
                                terms.cycle_of_scaling_index,
                                terms.cycle_anchor_date_of_scaling_index,
                            ),
                            (
                                terms.cycle_of_interest_calculation_base,
                                terms.cycle_anchor_date_of_interest_calculation_base,
                            ),
                        ]
                        .iter()
                        .any(|(cycle, anchor)| cycle.is_some() && anchor.is_none());
                        omitting += usize::from(omits);
                    }
                }
            }
            assert_eq!(
                types,
                feature.contract_types().iter().copied().collect(),
                "{feature:?} cycles its contract types"
            );
            if feature == Feature::DefaultAnchors {
                // Every case whose default precedes maturity omits an anchor.
                assert!(
                    omitting >= FEATURE_CASES * 9 / 10,
                    "{omitting} cases omit an anchor"
                );
            }
        }
        // The slices leave the 2048-case corpus untouched: no observation
        // series of the slices appears there.
        assert!(pinned_corpus()
            .iter()
            .all(|case| case.scaling_index.is_empty() && case.prepayments.is_empty()));
    }

    #[test]
    fn pam_corpus_evaluates_through_the_engine_without_error() {
        let registry = crate::engine_registry();
        for case in pinned_corpus()
            .into_iter()
            .filter(|c| c.terms.contract_type == ContractType::Pam)
        {
            let provider = provider_for(&case);
            registry
                .evaluate(&case.terms, &provider)
                .unwrap_or_else(|e| panic!("case {} failed to evaluate: {e}", case.id));
        }
    }

    #[test]
    fn amortizing_corpus_evaluates_through_the_engine_without_error() {
        let registry = crate::engine_registry();
        for case in pinned_corpus()
            .into_iter()
            .filter(|c| c.terms.contract_type != ContractType::Pam)
        {
            let provider = provider_for(&case);
            registry
                .evaluate(&case.terms, &provider)
                .unwrap_or_else(|e| panic!("case {} failed to evaluate: {e}", case.id));
        }
    }
}
