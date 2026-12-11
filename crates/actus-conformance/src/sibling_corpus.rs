//! Deterministic corpus slices for the sibling oracles
//! ([`crate::sibling_oracle`]): [`SIBLING_CASES`] cases per covered type,
//! each slice on its own splitmix64 stream (the corpus seed mixed with a
//! per-type salt) and pinned by its own hash in
//! `tests/differential_siblings.rs`. The fixed-income corpus of
//! [`crate::corpus`] and its pinned hashes are unaffected.
//!
//! Each builder draws the roles, conventions and main features of its type
//! within its oracle's scope; `docs/differential-testing.md` ("Sibling
//! oracles") lists the coverage and the exclusions per type.

use chrono::{Datelike, Duration, NaiveDateTime};
use rust_decimal::Decimal;

use actus_model::enums::{
    ArrayFixVar, ArrayIncDec, ContractPerformance, ContractReferenceType, CreditEventType,
    FeeBasis, GuaranteedExposure, InterestCalculationBase, OptionExerciseType, OptionType,
};
use actus_model::ReferenceObject;
use actus_model::{
    BusinessDayConvention, Calendar, ContractReference, ContractReferenceRole, ContractRole,
    ContractTerms, ContractType, Cycle, CyclePeriod, DayCountConvention, DeliverySettlement,
    EndOfMonthConvention, EventType,
};

use crate::corpus::{
    add_days, add_months, build_amortizing_dated, build_pam_dated, cycle_of, day_between,
    days_in_month, feed, midnight, observation_series, SplitMix64,
};
use crate::sibling_oracle::{CreditEventObservation, Observations, ObservedEvent};

/// Cases per sibling slice.
pub const SIBLING_CASES: usize = 384;

/// One sibling corpus case: terms plus the observations.
#[derive(Debug, Clone)]
pub struct SiblingCase {
    /// Stable case identifier, e.g. `sibling-stk-0007`.
    pub id: String,
    /// Generated contract terms.
    pub terms: ContractTerms,
    /// Observed series, events and horizon.
    pub observations: Observations,
}

/// The rate series code of the second SWAPS leg.
const SECOND_RATE_CODE: &str = "CORPUS-RATE-RF-2";
/// The dividend series code of `marketObjectCodeOfDividends`.
const DIVIDEND_CODE: &str = "CORPUS-DV";
/// The rate series code of the swap's own resets.
const SWAP_RATE_CODE: &str = "CORPUS-SWAP-RF";

const ALL_ROLES: [Option<ContractRole>; 14] = [
    Some(ContractRole::Rpa),
    Some(ContractRole::Rpl),
    Some(ContractRole::Rfl),
    Some(ContractRole::Pfl),
    Some(ContractRole::Rf),
    Some(ContractRole::Pf),
    Some(ContractRole::Buy),
    Some(ContractRole::Sel),
    Some(ContractRole::Col),
    Some(ContractRole::Cno),
    Some(ContractRole::Udl),
    Some(ContractRole::Udlp),
    Some(ContractRole::Udlm),
    None,
];

const CONVENTIONS: [BusinessDayConvention; 8] = [
    BusinessDayConvention::Nos,
    BusinessDayConvention::Scf,
    BusinessDayConvention::Scmf,
    BusinessDayConvention::Csf,
    BusinessDayConvention::Csmf,
    BusinessDayConvention::Scp,
    BusinessDayConvention::Scmp,
    BusinessDayConvention::Csp,
];

/// Generates `count` deterministic cases of the `contract_type` slice.
///
/// # Panics
/// For a type no sibling oracle covers.
#[must_use]
pub fn generate(contract_type: ContractType, seed: u64, count: usize) -> Vec<SiblingCase> {
    let (salt, name): (u64, &str) = match contract_type {
        ContractType::Csh => (0xC5, "csh"),
        ContractType::Stk => (0x57C, "stk"),
        ContractType::Swppv => (0x5BB, "swppv"),
        ContractType::Swaps => (0x5BA, "swaps"),
        ContractType::Com => (0xC03, "com"),
        ContractType::Optns => (0x0B7, "optns"),
        ContractType::Futur => (0xF07, "futur"),
        ContractType::Fxout => (0xF0, "fxout"),
        ContractType::Capfl => (0xCAF, "capfl"),
        ContractType::Lax => (0x1A8, "lax"),
        ContractType::Clm => (0xC1, "clm"),
        ContractType::Ump => (0x0A9, "ump"),
        ContractType::Ceg => (0xCE6, "ceg"),
        ContractType::Cec => (0xCEC, "cec"),
        other => panic!("no sibling corpus for {other}"),
    };
    let mut rng = SplitMix64::new(seed ^ salt.wrapping_mul(0xD1B5_4A32_D192_ED03));
    (0..count)
        .map(|index| {
            let id = format!("sibling-{name}-{index:04}");
            let (terms, observations) = match contract_type {
                ContractType::Csh => build_csh(&mut rng, &id),
                ContractType::Stk => build_stk(&mut rng, &id),
                ContractType::Swppv => build_swppv(&mut rng, &id),
                ContractType::Swaps => build_swaps(&mut rng, &id),
                ContractType::Com => build_com(&mut rng, &id),
                ContractType::Optns => build_exercised(&mut rng, &id, ContractType::Optns),
                ContractType::Futur => build_exercised(&mut rng, &id, ContractType::Futur),
                ContractType::Fxout => build_fxout(&mut rng, &id),
                ContractType::Lax => build_lax(&mut rng, &id),
                ContractType::Clm => build_clm(&mut rng, &id),
                ContractType::Ump => build_ump(&mut rng, &id),
                ContractType::Ceg => build_ceg(&mut rng, &id),
                ContractType::Cec => build_cec(&mut rng, &id),
                _ => build_capfl(&mut rng, &id),
            };
            SiblingCase {
                id,
                terms,
                observations,
            }
        })
        .collect()
}

/// FNV-1a 64 over the serialized slice (ids, terms, series, events,
/// horizons), pinned per type by the gate.
#[must_use]
pub fn hash(cases: &[SiblingCase]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for case in cases {
        feed(&mut hash, case.id.as_bytes());
        feed(
            &mut hash,
            &serde_json::to_vec(&case.terms).expect("terms serialize"),
        );
        for (code, series) in &case.observations.series {
            feed(&mut hash, code.as_bytes());
            for (time, value) in series {
                feed(&mut hash, format!("{time}={value}").as_bytes());
            }
        }
        for event in &case.observations.events {
            feed(
                &mut hash,
                format!("{}/{}/{}", event.time, event.event_type, event.value).as_bytes(),
            );
        }
        if let Some(horizon) = case.observations.horizon {
            feed(&mut hash, horizon.to_string().as_bytes());
        }
        for event in &case.observations.credit_events {
            feed(
                &mut hash,
                format!("{}/{}/{}", event.time, event.contract_id, event.performance).as_bytes(),
            );
        }
        feed(&mut hash, &[0xFF]);
    }
    hash
}

fn start_date(rng: &mut SplitMix64) -> NaiveDateTime {
    add_days(midnight(2030, 1, 1), rng.range(0, 1400) as i64)
}

fn end_of_day(t: NaiveDateTime) -> NaiveDateTime {
    t + Duration::seconds(86_399)
}

/// A month-end anchor in a month of at most 30 days on a fifth of the
/// draws (the end-of-month convention's trigger), else `t`.
fn maybe_month_end(rng: &mut SplitMix64, t: NaiveDateTime) -> NaiveDateTime {
    if rng.below(5) != 0 {
        return t;
    }
    let mut month = midnight(t.year(), t.month(), 1);
    while days_in_month(i64::from(month.year()), month.month()) == 31 {
        month = add_months(month, 1);
    }
    let day = days_in_month(i64::from(month.year()), month.month());
    midnight(month.year(), month.month(), day)
}

/// The next Monday-to-Friday day at or after `t`.
fn business_day(t: NaiveDateTime) -> NaiveDateTime {
    let mut day = t;
    while day.weekday().number_from_monday() > 5 {
        day = add_days(day, 1);
    }
    day
}

fn conventions(rng: &mut SplitMix64, terms: &mut ContractTerms) {
    terms.end_of_month_convention = Some(if rng.flip() {
        EndOfMonthConvention::Eom
    } else {
        EndOfMonthConvention::Sd
    });
    if rng.below(4) == 0 {
        terms.calendar = Some(Calendar::Nc);
        terms.business_day_convention = Some(BusinessDayConvention::Nos);
    } else {
        terms.calendar = Some(Calendar::Mf);
        terms.business_day_convention = Some(*rng.pick(&CONVENTIONS));
    }
}

fn price(rng: &mut SplitMix64, lo: i64, hi: i64) -> Decimal {
    rng.decimal(lo, hi, 2)
}

/// A swap price between -500 and 500 currency units.
fn signed_price(rng: &mut SplitMix64) -> Decimal {
    rng.decimal(0, 100_000, 2) - Decimal::from(500)
}

/// CSH: a role, a notional and observed analysis dates.
fn build_csh(rng: &mut SplitMix64, id: &str) -> (ContractTerms, Observations) {
    let status_date = start_date(rng);
    let mut terms = ContractTerms::new(ContractType::Csh);
    terms.contract_id = Some(id.to_string());
    terms.contract_role = *rng.pick(&ALL_ROLES);
    terms.status_date = Some(status_date);
    terms.currency = Some("USD".to_string());
    terms.notional_principal = Some(price(rng, 100, 200_000_000));
    let mut events = Vec::new();
    for _ in 0..rng.range(0, 6) {
        let time = match rng.below(10) {
            0 => status_date,
            1 => add_days(status_date, -(rng.range(1, 30) as i64)),
            2 => end_of_day(add_days(status_date, rng.range(0, 400) as i64)),
            3 => events
                .last()
                .map_or(status_date, |event: &ObservedEvent| event.time),
            _ => add_days(status_date, rng.range(1, 400) as i64),
        };
        events.push(ObservedEvent {
            time,
            event_type: EventType::Monitoring,
            value: Decimal::ZERO,
        });
    }
    if rng.below(10) == 0 {
        events.push(ObservedEvent {
            time: add_days(status_date, rng.range(1, 400) as i64),
            event_type: EventType::PrincipalPrepayment,
            value: price(rng, 100, 10_000),
        });
    }
    let observations = Observations {
        events,
        ..Observations::default()
    };
    (terms, observations)
}

/// STK: a role, a quantity, purchase and termination, dividends.
fn build_stk(rng: &mut SplitMix64, id: &str) -> (ContractTerms, Observations) {
    let status_date = start_date(rng);
    let mut terms = ContractTerms::new(ContractType::Stk);
    terms.contract_id = Some(id.to_string());
    terms.contract_role = *rng.pick(&ALL_ROLES);
    terms.status_date = Some(status_date);
    terms.contract_deal_date = Some(add_days(status_date, -2));
    terms.currency = Some("USD".to_string());
    terms.notional_principal = Some(Decimal::from(1000));
    conventions(rng, &mut terms);
    if rng.below(10) < 6 {
        terms.quantity = Some(rng.decimal(1, 100_000, 2));
    }
    let shape = rng.below(4);
    let mut purchase = None;
    if shape != 1 && shape != 3 {
        let prd = add_days(status_date, rng.range(1, 60) as i64);
        purchase = Some(prd);
        terms.purchase_date = Some(if rng.below(5) == 0 {
            end_of_day(prd)
        } else {
            prd
        });
        terms.price_at_purchase_date = Some(price(rng, 1_000, 500_000));
    }
    let horizon = add_months(status_date, rng.range(12, 60) as u32);
    if shape == 1 || shape == 2 {
        let from = purchase.unwrap_or(status_date);
        terms.termination_date = Some(add_days(from, rng.range(30, 1500) as i64));
        terms.price_at_termination_date = Some(price(rng, 1_000, 500_000));
    }
    let mut observations = Observations::default();
    if rng.below(10) < 8 {
        let offset = rng.range(5, 200) as i64;
        let anchor = maybe_month_end(rng, add_days(status_date, offset));
        terms.cycle_anchor_date_of_dividend = Some(anchor);
        let (length, period) = *rng.pick(&[
            (1u32, CyclePeriod::Month),
            (3, CyclePeriod::Month),
            (4, CyclePeriod::Month),
            (6, CyclePeriod::Month),
            (1, CyclePeriod::Year),
        ]);
        if rng.below(7) != 0 {
            terms.cycle_of_dividend = Some(cycle_of(length, period, rng.below(2) as u8));
        }
        // The horizon on a cycle roll on a third of the open cases.
        observations.horizon = Some(if rng.below(3) == 0 {
            let step = match period {
                CyclePeriod::Year => 12 * length,
                _ => length,
            };
            add_months(anchor, step * rng.range(2, 12) as u32)
        } else {
            horizon
        });
        let grid = |rng: &mut SplitMix64| {
            let mut series = Vec::new();
            let mut at = add_days(status_date, -10);
            let end = add_days(add_months(status_date, 72), 10);
            while at <= end {
                series.push((at, rng.decimal(10, 500, 2)));
                at = add_days(at, rng.range(7, 45) as i64);
            }
            series
        };
        match rng.below(20) {
            0..=7 => {
                terms.market_object_code_of_dividends = Some(DIVIDEND_CODE.to_string());
                observations
                    .series
                    .insert(DIVIDEND_CODE.to_string(), grid(rng));
                if rng.below(4) == 0 {
                    terms.next_dividend_payment_amount = Some(rng.decimal(10, 500, 2));
                }
            }
            8..=12 => {
                observations.series.insert(format!("{id}-DV"), grid(rng));
            }
            13..=16 => {
                terms.next_dividend_payment_amount = Some(rng.decimal(10, 500, 2));
            }
            _ => {}
        }
    } else {
        observations.horizon = Some(horizon);
    }
    (terms, observations)
}

/// SWPPV: the swap's own terms.
fn build_swppv(rng: &mut SplitMix64, id: &str) -> (ContractTerms, Observations) {
    let ied = start_date(rng);
    let status_date = add_days(ied, -(rng.range(5, 20) as i64));
    let maturity = add_months(ied, rng.range(6, 48) as u32);
    let mut terms = ContractTerms::new(ContractType::Swppv);
    terms.contract_id = Some(id.to_string());
    terms.contract_role = *rng.pick(&[
        Some(ContractRole::Rf),
        Some(ContractRole::Pf),
        Some(ContractRole::Rfl),
        Some(ContractRole::Pfl),
        None,
    ]);
    terms.status_date = Some(status_date);
    terms.contract_deal_date = Some(add_days(status_date, -2));
    terms.initial_exchange_date = Some(ied);
    terms.maturity_date = Some(maturity);
    terms.currency = Some("USD".to_string());
    terms.notional_principal = Some(Decimal::from(rng.range(1_000, 50_000_000)));
    terms.nominal_interest_rate = Some(rng.decimal(50, 1_000, 4));
    terms.nominal_interest_rate2 = Some(rng.decimal(50, 1_000, 4));
    terms.day_count_convention = Some(*rng.pick(&[
        DayCountConvention::A365,
        DayCountConvention::A360,
        DayCountConvention::ThirtyE360,
        DayCountConvention::Aa,
        DayCountConvention::ThirtyE360Isda,
        DayCountConvention::TwentyEightE336,
    ]));
    conventions(rng, &mut terms);
    terms.delivery_settlement = *rng.pick(&[
        Some(DeliverySettlement::D),
        Some(DeliverySettlement::D),
        Some(DeliverySettlement::S),
        None,
    ]);
    let (length, period) = *rng.pick(&[
        (1u32, CyclePeriod::Month),
        (3, CyclePeriod::Month),
        (6, CyclePeriod::Month),
        (1, CyclePeriod::Year),
    ]);
    let interest_cycle = cycle_of(length, period, rng.below(2) as u8);
    terms.cycle_of_interest_payment = Some(interest_cycle);
    let interest_anchor = match rng.below(5) {
        0 => None,
        1 | 2 => Some(ied),
        _ => {
            let offset = rng.range(10, 100) as i64;
            Some(maybe_month_end(rng, add_days(ied, offset))).filter(|anchor| *anchor < maturity)
        }
    };
    terms.cycle_anchor_date_of_interest_payment = interest_anchor;

    let mut observations = Observations::default();
    if rng.below(4) != 0 {
        let anchor = match rng.below(3) {
            0 => ied,
            _ => add_months(ied, rng.range(1, 6) as u32),
        };
        let anchor = if anchor >= maturity { ied } else { anchor };
        if rng.below(7) == 0 {
            // An anchor alone, on a business day (a single schedule time
            // is not shifted).
            terms.cycle_anchor_date_of_rate_reset = Some(business_day(anchor));
        } else {
            terms.cycle_anchor_date_of_rate_reset = Some(anchor);
            let (length, period) = *rng.pick(&[
                (1u32, CyclePeriod::Month),
                (3, CyclePeriod::Month),
                (6, CyclePeriod::Month),
                (1, CyclePeriod::Year),
            ]);
            terms.cycle_of_rate_reset = Some(cycle_of(length, period, rng.below(2) as u8));
        }
        terms.market_object_code_of_rate_reset = Some(SWAP_RATE_CODE.to_string());
        if rng.flip() {
            terms.rate_multiplier =
                Some(*rng.pick(&[Decimal::new(75, 2), Decimal::ONE, Decimal::new(125, 2)]));
        }
        if rng.flip() {
            terms.rate_spread =
                Some(*rng.pick(&[Decimal::new(5, 4), Decimal::new(1, 2), Decimal::new(-25, 4)]));
        }
        observations.series.insert(
            SWAP_RATE_CODE.to_string(),
            observation_series(rng, ied, maturity),
        );
    }
    // A purchase and/or a termination, a third of them on an interest date.
    let interest_dates = |rng: &mut SplitMix64| {
        let anchor = interest_anchor.unwrap_or(ied);
        let step = match period {
            CyclePeriod::Year => 12 * length,
            _ => length,
        };
        add_months(anchor, step * rng.range(1, 4) as u32)
    };
    let mut from = ied;
    if rng.below(4) == 0 {
        let prd = if rng.below(3) == 0 {
            interest_dates(rng)
        } else {
            day_between(rng, ied, maturity, 1)
        };
        if prd > ied && prd < maturity {
            from = prd;
            terms.purchase_date = Some(if rng.below(4) == 0 {
                end_of_day(add_days(prd, -1))
            } else {
                prd
            });
            terms.price_at_purchase_date = Some(signed_price(rng));
        }
    }
    if rng.below(5) == 0 {
        let td = if rng.below(3) == 0 {
            interest_dates(rng)
        } else {
            day_between(rng, from, maturity, 1)
        };
        if td > from && td < maturity {
            terms.termination_date = Some(td);
            terms.price_at_termination_date = Some(signed_price(rng));
        }
    }
    (terms, observations)
}

/// SWAPS: two fixed-income legs on shared dates and the parent terms.
fn build_swaps(rng: &mut SplitMix64, id: &str) -> (ContractTerms, Observations) {
    let ied = start_date(rng);
    let status_date = add_days(ied, -(rng.range(5, 20) as i64));
    let maturity = add_months(ied, rng.range(10, 36) as u32);
    let mut observations = Observations::default();
    let mut legs = Vec::new();
    for (position, role) in [
        ContractReferenceRole::FirstLeg,
        ContractReferenceRole::SecondLeg,
    ]
    .into_iter()
    .enumerate()
    {
        let leg_type = *rng.pick(&[
            ContractType::Pam,
            ContractType::Pam,
            ContractType::Pam,
            ContractType::Lam,
            ContractType::Nam,
            ContractType::Ann,
        ]);
        let (mut leg, series) = match leg_type {
            ContractType::Pam => build_pam_dated(rng, status_date, ied, maturity),
            other => build_amortizing_dated(rng, other, status_date, ied, maturity),
        };
        leg.contract_id = Some(format!("{id}-leg{}", position + 1));
        // An ANN leg without a maturity ends at its amortization date
        // (swaps04 to swaps08).
        if leg_type == ContractType::Ann && rng.below(3) == 0 {
            leg.amortization_date = leg.maturity_date.take();
        }
        if let Some(code) = leg.market_object_code_of_rate_reset.clone() {
            let code = if position == 0 {
                code
            } else {
                SECOND_RATE_CODE.to_string()
            };
            leg.market_object_code_of_rate_reset = Some(code.clone());
            observations.series.insert(code, series);
        }
        legs.push(ContractReference::contract(leg, role));
    }
    let first_anchor = legs[0]
        .embedded_contract()
        .and_then(|leg| leg.cycle_anchor_date_of_interest_payment)
        .unwrap_or(ied);
    let mut terms = ContractTerms::new(ContractType::Swaps);
    terms.contract_id = Some(id.to_string());
    terms.contract_role = *rng.pick(&[Some(ContractRole::Rfl), Some(ContractRole::Pfl), None]);
    terms.status_date = Some(status_date);
    terms.contract_deal_date = Some(add_days(status_date, -2));
    terms.currency = Some("USD".to_string());
    terms.delivery_settlement = *rng.pick(&[
        Some(DeliverySettlement::D),
        Some(DeliverySettlement::S),
        Some(DeliverySettlement::S),
        None,
    ]);
    let on_schedule = |rng: &mut SplitMix64| add_months(first_anchor, rng.range(1, 6) as u32);
    let mut from = ied;
    if rng.below(5) == 0 {
        let prd = if rng.below(3) == 0 {
            on_schedule(rng)
        } else {
            day_between(rng, ied, maturity, 1)
        };
        if prd > ied && prd < maturity {
            from = prd;
            terms.purchase_date = Some(prd);
            terms.price_at_purchase_date = Some(signed_price(rng));
        }
    }
    if rng.below(5) == 0 {
        let td = if rng.below(3) == 0 {
            on_schedule(rng)
        } else {
            day_between(rng, from, maturity, 1)
        };
        if td > from && td < maturity {
            terms.termination_date = Some(td);
            terms.price_at_termination_date = Some(signed_price(rng));
        }
    }
    terms.contract_structure = Some(legs);
    (terms, observations)
}

/// COM: a role, a quantity, purchase and termination; dividend attributes
/// and a unit that the COM schedule ignores.
fn build_com(rng: &mut SplitMix64, id: &str) -> (ContractTerms, Observations) {
    let status_date = start_date(rng);
    let mut terms = ContractTerms::new(ContractType::Com);
    terms.contract_id = Some(id.to_string());
    terms.contract_role = *rng.pick(&ALL_ROLES);
    terms.status_date = Some(status_date);
    terms.contract_deal_date = Some(add_days(status_date, -2));
    terms.currency = Some("USD".to_string());
    conventions(rng, &mut terms);
    if rng.below(10) < 7 {
        terms.quantity = Some(rng.decimal(1, 100_000, 2));
    }
    if rng.flip() {
        terms.unit = Some((*rng.pick(&["BRL", "BSH", "GLN", "TON"])).to_string());
    }
    // Purchase only, termination only, both, or neither.
    let shape = rng.below(7);
    let mut from = status_date;
    if shape < 5 && shape != 1 {
        // Sometimes at or before the status date (not reported).
        let prd = match rng.below(8) {
            0 => status_date,
            1 => add_days(status_date, -(rng.range(1, 30) as i64)),
            _ => add_days(status_date, rng.range(1, 90) as i64),
        };
        from = from.max(prd);
        terms.purchase_date = Some(if rng.below(5) == 0 {
            end_of_day(prd)
        } else {
            prd
        });
        terms.price_at_purchase_date = Some(price(rng, 1_000, 500_000));
    }
    if (1..=3).contains(&shape) {
        let td = if rng.below(10) == 0 {
            add_days(status_date, -(rng.range(0, 30) as i64))
        } else {
            add_days(from, rng.range(1, 1500) as i64)
        };
        terms.termination_date = Some(if rng.below(5) == 0 {
            end_of_day(td)
        } else {
            td
        });
        terms.price_at_termination_date = Some(price(rng, 1_000, 500_000));
        if rng.below(4) == 0 {
            terms.market_value_observed = Some(price(rng, 1_000, 500_000));
        }
    }
    if rng.below(5) == 0 {
        terms.cycle_anchor_date_of_dividend = Some(add_days(status_date, rng.range(1, 60) as i64));
        terms.cycle_of_dividend = Some(cycle_of(3, CyclePeriod::Month, 1));
        terms.next_dividend_payment_amount = Some(rng.decimal(10, 500, 2));
    }
    (terms, Observations::default())
}

/// The underlying series code of OPTNS and FUTUR.
const UNDERLYING_CODE: &str = "CORPUS-UDL";

/// A settlement period: none, days (with and without a stub suffix),
/// weeks, months, or a zero month period.
fn settlement_period(rng: &mut SplitMix64) -> Option<String> {
    match rng.below(12) {
        0 => None,
        1..=3 => Some("P0D".to_string()),
        4..=6 => Some(format!("P{}D", rng.range(1, 10))),
        7 => Some(format!("P{}DL0", rng.range(1, 5))),
        8 => Some(format!("P{}W", rng.range(1, 3))),
        9 | 10 => Some(format!("P{}M", rng.range(1, 3))),
        _ => Some("P0M".to_string()),
    }
}

/// OPTNS or FUTUR: a European cash-settled position on an observed
/// underlying, bought, held to maturity or terminated, or already
/// exercised at the status date.
fn build_exercised(
    rng: &mut SplitMix64,
    id: &str,
    contract_type: ContractType,
) -> (ContractTerms, Observations) {
    let start = start_date(rng);
    let offset = rng.range(30, 700) as i64;
    let maturity = maybe_month_end(rng, add_days(start, offset));
    let mut terms = ContractTerms::new(contract_type);
    terms.contract_id = Some(id.to_string());
    terms.contract_role = *rng.pick(&ALL_ROLES);
    terms.contract_deal_date = Some(add_days(start, -2));
    terms.currency = Some("USD".to_string());
    terms.maturity_date = Some(if rng.below(8) == 0 {
        end_of_day(add_days(maturity, -1))
    } else {
        maturity
    });
    conventions(rng, &mut terms);
    terms.settlement_period = settlement_period(rng);
    terms.delivery_settlement = *rng.pick(&[Some(DeliverySettlement::S), None]);
    if rng.below(5) == 0 {
        terms.market_object_code = Some(UNDERLYING_CODE.to_string());
    } else {
        terms.contract_structure = Some(vec![ContractReference {
            object: Some(ReferenceObject::MarketObjectCode(
                UNDERLYING_CODE.to_string(),
            )),
            reference_type: Some(ContractReferenceType::MarketObjectIdentifier),
            reference_role: Some(ContractReferenceRole::Underlying),
        }]);
    }
    if contract_type == ContractType::Optns {
        terms.option_exercise_type = *rng.pick(&[Some(OptionExerciseType::European), None]);
        let option_type = *rng.pick(&[OptionType::Call, OptionType::Put, OptionType::CallPut]);
        terms.option_type = Some(option_type);
        terms.option_strike1 = Some(price(rng, 5_000, 25_000));
        if option_type == OptionType::CallPut {
            terms.option_strike2 = Some(price(rng, 5_000, 25_000));
        }
    } else {
        terms.futures_price = Some(price(rng, 5_000, 25_000));
    }
    let mut status_date = start;
    match rng.below(20) {
        // Exercised at or before the status date: the settlement pends.
        0..=2 => {
            let exercise = add_days(maturity, -(rng.range(0, 10) as i64));
            terms.exercise_date = Some(exercise);
            terms.exercise_amount = Some(price(rng, 0, 10_000));
            status_date = add_days(exercise, rng.range(0, 5) as i64);
        }
        // An exercise date ahead, observed when it comes.
        3 | 4 => {
            terms.exercise_date = Some(add_days(start, rng.range(1, 30) as i64).min(maturity));
        }
        _ => {}
    }
    terms.status_date = Some(status_date);
    if rng.below(10) < 7 {
        let prd = add_days(start, rng.range(1, 20) as i64);
        terms.purchase_date = Some(if rng.below(5) == 0 {
            end_of_day(prd)
        } else {
            prd
        });
        terms.price_at_purchase_date = Some(price(rng, 100, 3_000));
    }
    if status_date == start && rng.below(5) == 0 {
        let from = terms.purchase_date.unwrap_or(start);
        let td = day_between(rng, add_days(from, 1), maturity, 1);
        if td > from && td < maturity {
            terms.termination_date = Some(td);
            terms.price_at_termination_date = Some(price(rng, 100, 3_000));
        }
    }
    let mut series = Vec::new();
    let mut at = add_days(start, -10);
    while at <= add_days(maturity, 10) {
        series.push((at, price(rng, 2_000, 30_000)));
        at = add_days(at, rng.range(1, 20) as i64);
    }
    let mut observations = Observations::default();
    observations
        .series
        .insert(UNDERLYING_CODE.to_string(), series);
    (terms, observations)
}

/// FXOUT: delivered or cash-settled exchange of two notionals, bought or
/// terminated early, sometimes evaluated between maturity and settlement.
fn build_fxout(rng: &mut SplitMix64, id: &str) -> (ContractTerms, Observations) {
    let start = start_date(rng);
    let offset = rng.range(30, 800) as i64;
    let maturity = maybe_month_end(rng, add_days(start, offset));
    let currency2 = *rng.pick(&["EUR", "GBP", "JPY", "CHF"]);
    let mut terms = ContractTerms::new(ContractType::Fxout);
    terms.contract_id = Some(id.to_string());
    terms.contract_role = *rng.pick(&ALL_ROLES);
    terms.contract_deal_date = Some(add_days(start, -2));
    terms.currency = Some("USD".to_string());
    terms.currency2 = Some(currency2.to_string());
    terms.maturity_date = Some(if rng.below(6) == 0 {
        end_of_day(add_days(maturity, -1))
    } else {
        maturity
    });
    terms.notional_principal = Some(price(rng, 100_000, 1_000_000_000));
    terms.notional_principal2 = Some(price(rng, 100_000, 1_000_000_000));
    conventions(rng, &mut terms);
    terms.delivery_settlement = *rng.pick(&[
        Some(DeliverySettlement::D),
        Some(DeliverySettlement::S),
        Some(DeliverySettlement::S),
        None,
    ]);
    if terms.delivery_settlement == Some(DeliverySettlement::S) {
        terms.settlement_period = settlement_period(rng);
    }
    let mut status_date = start;
    if rng.below(10) == 0 {
        status_date = maturity;
    } else {
        let mut from = start;
        if rng.below(10) < 4 {
            let prd = add_days(start, rng.range(1, 25) as i64);
            from = prd;
            terms.purchase_date = Some(prd);
            terms.price_at_purchase_date = Some(signed_price(rng));
        }
        if rng.below(5) == 0 {
            let td = day_between(rng, add_days(from, 1), maturity, 1);
            if td > from && td < maturity {
                terms.termination_date = Some(if rng.below(4) == 0 {
                    end_of_day(add_days(td, -1))
                } else {
                    td
                });
                terms.price_at_termination_date = Some(signed_price(rng));
            }
        }
    }
    terms.status_date = Some(status_date);
    let mut series = Vec::new();
    let mut at = add_days(start, -5);
    while at <= add_days(maturity, 5) {
        series.push((at, rng.decimal(5_000, 20_000, 4)));
        at = add_days(at, rng.range(1, 30) as i64);
    }
    if rng.flip() {
        series.retain(|(time, _)| *time != maturity);
        series.push((maturity, rng.decimal(5_000, 20_000, 4)));
        series.sort_by_key(|(time, _)| *time);
    }
    let mut observations = Observations::default();
    observations
        .series
        .insert(format!("{currency2}/USD"), series);
    (terms, observations)
}

/// CAPFL: a PAM, LAM, NAM or ANN underlying from the fixed-income builders
/// with a cap, a floor or both, sometimes carrying strikes of its own.
fn build_capfl(rng: &mut SplitMix64, id: &str) -> (ContractTerms, Observations) {
    let ied = start_date(rng);
    let status_date = add_days(ied, -(rng.range(5, 20) as i64));
    let maturity = add_months(ied, rng.range(10, 48) as u32);
    let underlying_type = *rng.pick(&[
        ContractType::Pam,
        ContractType::Pam,
        ContractType::Lam,
        ContractType::Nam,
        ContractType::Ann,
    ]);
    let (mut underlying, series) = match underlying_type {
        ContractType::Pam => build_pam_dated(rng, status_date, ied, maturity),
        other => build_amortizing_dated(rng, other, status_date, ied, maturity),
    };
    underlying.contract_id = Some(format!("{id}-udl"));
    let mut observations = Observations::default();
    if let Some(code) = underlying.market_object_code_of_rate_reset.clone() {
        observations.series.insert(code, series);
    }
    let mut terms = ContractTerms::new(ContractType::Capfl);
    terms.contract_id = Some(id.to_string());
    terms.contract_role = *rng.pick(&ALL_ROLES);
    terms.status_date = Some(status_date);
    terms.contract_deal_date = Some(add_days(status_date, -2));
    terms.currency = Some("USD".to_string());
    let floor = Decimal::new(200 + rng.range(0, 500) as i64, 4);
    let cap = floor + Decimal::new(50 + rng.range(0, 500) as i64, 4);
    match rng.below(3) {
        0 => terms.life_cap = Some(cap),
        1 => terms.life_floor = Some(floor),
        _ => {
            terms.life_cap = Some(cap);
            terms.life_floor = Some(floor);
        }
    }
    if rng.below(4) == 0 {
        underlying.life_cap = Some(cap + Decimal::new(100, 4));
        underlying.life_floor = Some(floor - Decimal::new(100, 4));
    }
    terms.contract_structure = Some(vec![ContractReference::contract(
        underlying,
        ContractReferenceRole::Underlying,
    )]);
    (terms, observations)
}

/// The rate series code of the LAX `V` segments.
const LAX_RATE_CODE: &str = "CORPUS-LAX-RF";

/// A LAX array cycle: monthly to yearly, sometimes weekly, short or long
/// last stub.
fn lax_cycle(rng: &mut SplitMix64) -> Cycle {
    let (length, period) = *rng.pick(&[
        (1, CyclePeriod::Month),
        (2, CyclePeriod::Month),
        (3, CyclePeriod::Month),
        (6, CyclePeriod::Month),
        (1, CyclePeriod::Year),
        (2, CyclePeriod::Week),
    ]);
    cycle_of(length, period, if rng.below(4) == 0 { 0 } else { 1 })
}

/// `t + k x c` for anchor placement (days of month stay at most 28).
fn lax_advance(t: NaiveDateTime, cycle: &Cycle, k: u32) -> NaiveDateTime {
    match cycle.period() {
        CyclePeriod::Day => add_days(t, i64::from(cycle.length() * k)),
        CyclePeriod::Week => add_days(t, i64::from(7 * cycle.length() * k)),
        CyclePeriod::Month => add_months(t, cycle.length() * k),
        CyclePeriod::Year => add_months(t, 12 * cycle.length() * k),
    }
}

/// A day of month at most 28, so segment ends `s_{i+1} - c` stay on the
/// cycle grid.
fn early_day(t: NaiveDateTime) -> NaiveDateTime {
    if t.day() > 28 {
        midnight(t.year(), t.month(), 28)
    } else {
        t
    }
}

/// An array schedule from `start`: anchors, the cycle array as given in the
/// terms (`None`: anchors only), and the effective cycle per segment.
fn lax_array(
    rng: &mut SplitMix64,
    start: NaiveDateTime,
    segments: usize,
    elements: (u32, u32),
) -> (Vec<NaiveDateTime>, Option<Vec<Cycle>>) {
    let mut anchors = vec![early_day(start)];
    let mode = rng.below(10);
    if mode == 0 {
        for _ in 1..segments {
            let next = add_days(*anchors.last().expect("anchor"), rng.range(20, 400) as i64);
            anchors.push(early_day(next));
        }
        return (anchors, None);
    }
    let given: Vec<Cycle> = (0..segments).map(|_| lax_cycle(rng)).collect();
    // The techspec repeats the first cycle when the cycle array's length
    // differs from the anchors'.
    let (given, effective) = match mode {
        1 => (vec![given[0]], vec![given[0]; segments]),
        2 if segments >= 3 => (given[..segments - 1].to_vec(), vec![given[0]; segments]),
        _ => (given.clone(), given),
    };
    for cycle in effective.iter().take(segments - 1) {
        let k = rng.range(u64::from(elements.0), u64::from(elements.1)) as u32;
        let mut next = lax_advance(*anchors.last().expect("anchor"), cycle, k);
        if rng.below(7) == 0 {
            next = add_days(next, rng.range(1, 20) as i64);
        }
        anchors.push(early_day(next));
    }
    (anchors, Some(given))
}

/// LAX: array principal schedules with `INC` and `DEC` segments, array or
/// derived interest schedules, array rate resets with `F` and `V`
/// segments, given or inferred maturity, `TD`.
#[allow(clippy::too_many_lines)]
fn build_lax(rng: &mut SplitMix64, id: &str) -> (ContractTerms, Observations) {
    let ied = start_date(rng);
    let status_date = add_days(ied, -(rng.range(1, 30) as i64));
    let mut terms = ContractTerms::new(ContractType::Lax);
    terms.contract_id = Some(id.to_string());
    terms.contract_role = *rng.pick(&ALL_ROLES);
    terms.status_date = Some(status_date);
    terms.contract_deal_date = Some(add_days(status_date, -2));
    terms.currency = Some("USD".to_string());
    terms.initial_exchange_date = Some(ied);
    let notional = price(rng, 100_000, 100_000_000);
    terms.notional_principal = Some(notional);
    terms.nominal_interest_rate = Some(rng.decimal(0, 1000, 4));
    terms.day_count_convention = Some(*rng.pick(&[
        DayCountConvention::A360,
        DayCountConvention::A365,
        DayCountConvention::Aa,
        DayCountConvention::ThirtyE360,
    ]));
    conventions(rng, &mut terms);
    if rng.below(5) == 0 {
        terms.premium_discount_at_ied = Some(rng.decimal(0, 1_000_000, 2) - Decimal::from(5000));
    }
    if rng.below(4) == 0 {
        terms.interest_calculation_base = Some(InterestCalculationBase::Nt);
    }

    let segments = rng.range(1, 4) as usize;
    let first = add_days(ied, rng.range(15, 200) as i64);
    let (anchors, cycles) = lax_array(rng, first, segments, (1, 8));
    let last = segments - 1;
    let infer = rng.flip();
    let increases: Vec<bool> = (0..segments)
        .map(|i| i < last && rng.below(3) == 0)
        .collect();
    let payments: Vec<Decimal> = increases
        .iter()
        .enumerate()
        .map(|(i, increase)| {
            let percent = if *increase {
                rng.range(1, 5)
            } else if i == last {
                rng.range(3, 30)
            } else {
                rng.range(1, 20)
            };
            let payment = (notional * Decimal::new(percent as i64, 2)).round_dp(2);
            if i == last && infer && cycles.is_none() {
                notional * Decimal::from(10)
            } else {
                payment
            }
        })
        .collect();
    terms.array_cycle_anchor_date_of_principal_redemption = Some(anchors.clone());
    terms.array_cycle_of_principal_redemption = cycles.clone();
    terms.array_next_principal_redemption_payment = Some(if segments == 1 && rng.flip() {
        vec![payments[0]]
    } else {
        payments
    });
    if rng.below(10) != 0 || increases.iter().any(|increase| *increase) {
        terms.array_increase_decrease = Some(
            increases
                .iter()
                .map(|increase| {
                    if *increase {
                        ArrayIncDec::Inc
                    } else {
                        ArrayIncDec::Dec
                    }
                })
                .collect(),
        );
    }
    let last_anchor = anchors[last];
    let horizon = add_days(last_anchor, 3_650);
    if !infer {
        let maturity = match &cycles {
            Some(given) => {
                let cycle = given.get(last).unwrap_or(&given[0]);
                let mut md = lax_advance(last_anchor, cycle, rng.range(1, 12) as u32);
                if rng.below(4) == 0 {
                    md = add_days(md, rng.range(1, 25) as i64);
                }
                md
            }
            None => add_days(last_anchor, rng.range(30, 400) as i64),
        };
        terms.maturity_date = Some(maturity);
    }

    match rng.below(10) {
        0..=2 => {}
        3 | 4 => {
            terms.array_cycle_anchor_date_of_interest_payment = Some(anchors.clone());
            terms.array_cycle_of_interest_payment = cycles.clone();
        }
        _ => {
            let start = add_days(ied, rng.range(15, 120) as i64);
            let count = rng.range(1, 3) as usize;
            let (ip_anchors, ip_cycles) = lax_array(rng, start, count, (1, 12));
            terms.array_cycle_anchor_date_of_interest_payment = Some(ip_anchors);
            terms.array_cycle_of_interest_payment = ip_cycles;
        }
    }

    let mut observations = Observations::default();
    if rng.below(10) < 4 {
        let start = add_days(ied, rng.range(30, 300) as i64);
        let count = rng.range(1, 3) as usize;
        let (rr_anchors, rr_cycles) = lax_array(rng, start, count, (1, 6));
        let kinds: Vec<ArrayFixVar> = (0..count)
            .map(|_| {
                if rng.flip() {
                    ArrayFixVar::Variable
                } else {
                    ArrayFixVar::Fixed
                }
            })
            .collect();
        let rates = kinds
            .iter()
            .map(|kind| match kind {
                ArrayFixVar::Fixed => rng.decimal(0, 1000, 4),
                ArrayFixVar::Variable => rng.decimal(0, 400, 4) - Decimal::new(100, 4),
            })
            .collect();
        if kinds.contains(&ArrayFixVar::Variable) {
            terms.market_object_code_of_rate_reset = Some(LAX_RATE_CODE.to_string());
            observations.series.insert(
                LAX_RATE_CODE.to_string(),
                observation_series(rng, ied, horizon),
            );
            if rng.below(4) == 0 {
                terms.rate_multiplier = Some(rng.decimal(5_000, 15_000, 4));
            }
            if rng.below(5) == 0 {
                terms.period_floor = Some(Decimal::new(-100, 4));
                terms.period_cap = Some(Decimal::new(100, 4));
            }
            if rng.below(5) == 0 {
                terms.life_floor = Some(Decimal::new(100, 4));
                terms.life_cap = Some(Decimal::new(900, 4));
            }
        }
        terms.array_cycle_anchor_date_of_rate_reset = Some(rr_anchors);
        terms.array_cycle_of_rate_reset = rr_cycles;
        terms.array_rate = Some(rates);
        terms.array_fixed_variable = Some(kinds);
    }
    if rng.below(10) == 0 {
        terms.termination_date = Some(add_days(ied, rng.range(10, 300) as i64));
        terms.price_at_termination_date = Some(price(rng, 0, 100_000_000));
    }
    (terms, observations)
}

/// The rate series code of the CLM resets.
const CLM_RATE_CODE: &str = "CORPUS-CLM-RF";

/// A CLM interest or reset cycle: days to quarters, both stubs.
fn clm_cycle(rng: &mut SplitMix64) -> Cycle {
    let (length, period) = *rng.pick(&[
        (1, CyclePeriod::Week),
        (2, CyclePeriod::Week),
        (10, CyclePeriod::Day),
        (15, CyclePeriod::Day),
        (1, CyclePeriod::Month),
        (3, CyclePeriod::Month),
    ]);
    cycle_of(length, period, if rng.below(4) == 0 { 0 } else { 1 })
}

/// CLM: a maturity or an observed exercise notice with its notice period,
/// capitalization cycles, resets (fixed first reset, bounds), progressed
/// contracts with carried accruals, observed analysis dates.
#[allow(clippy::too_many_lines)]
fn build_clm(rng: &mut SplitMix64, id: &str) -> (ContractTerms, Observations) {
    let ied = start_date(rng);
    let mut terms = ContractTerms::new(ContractType::Clm);
    terms.contract_id = Some(id.to_string());
    terms.contract_role = *rng.pick(&ALL_ROLES);
    terms.currency = Some("USD".to_string());
    terms.initial_exchange_date = Some(ied);
    terms.notional_principal = Some(price(rng, 100_000, 100_000_000));
    terms.nominal_interest_rate = Some(rng.decimal(0, 1500, 4));
    terms.day_count_convention = Some(*rng.pick(&[
        DayCountConvention::A360,
        DayCountConvention::A365,
        DayCountConvention::Aa,
        DayCountConvention::ThirtyE360,
    ]));
    conventions(rng, &mut terms);
    let terminal = add_days(ied, rng.range(30, 500) as i64);
    let progressed = rng.below(10) < 3;
    let status_date = if progressed {
        add_days(
            ied,
            rng.range(0, (terminal - ied).num_days() as u64 - 5) as i64,
        )
    } else {
        add_days(ied, -(rng.range(1, 20) as i64))
    };
    terms.status_date = Some(status_date);
    terms.contract_deal_date = Some(add_days(status_date.min(ied), -2));
    if progressed && rng.flip() {
        terms.accrued_interest = Some(price(rng, 0, 1_000_000));
    }
    let mut observations = Observations::default();
    terms.x_day_notice = Some(match rng.below(5) {
        0 => "P0D".to_string(),
        1 => format!("P{}D", rng.range(1, 45)),
        2 => format!("P{}W", rng.range(1, 6)),
        _ => format!("P{}M", rng.range(1, 3)),
    });
    if rng.flip() {
        terms.maturity_date = Some(terminal);
    } else {
        observations.events.push(ObservedEvent {
            time: terminal,
            event_type: EventType::Exercise,
            value: Decimal::ZERO,
        });
    }
    if rng.below(20) != 0 {
        terms.cycle_of_interest_payment = Some(clm_cycle(rng));
        if rng.flip() {
            terms.cycle_anchor_date_of_interest_payment =
                Some(add_days(ied, rng.range(1, 60) as i64));
        }
    }
    if rng.flip() {
        if rng.below(10) < 7 {
            terms.cycle_anchor_date_of_rate_reset = Some(add_days(ied, rng.range(1, 90) as i64));
        }
        if terms.cycle_anchor_date_of_rate_reset.is_none() || rng.below(10) < 8 {
            terms.cycle_of_rate_reset = Some(clm_cycle(rng));
        }
        terms.market_object_code_of_rate_reset = Some(CLM_RATE_CODE.to_string());
        observations.series.insert(
            CLM_RATE_CODE.to_string(),
            observation_series(rng, ied, add_days(terminal, 120)),
        );
        if rng.below(4) == 0 {
            terms.rate_multiplier = Some(rng.decimal(5_000, 15_000, 4));
        }
        if rng.below(4) == 0 {
            terms.rate_spread = Some(rng.decimal(0, 200, 4));
        }
        if rng.below(5) == 0 {
            terms.period_floor = Some(Decimal::new(-50, 4));
            terms.period_cap = Some(Decimal::new(50, 4));
        }
        if rng.below(5) == 0 {
            terms.life_floor = Some(Decimal::new(200, 4));
            terms.life_cap = Some(Decimal::new(800, 4));
        }
        if rng.below(6) == 0 {
            terms.next_reset_rate = Some(rng.decimal(0, 1000, 4));
        }
    }
    if rng.below(6) == 0 {
        for _ in 0..rng.range(1, 2) {
            observations.events.push(ObservedEvent {
                time: add_days(ied, rng.range(0, (terminal - ied).num_days() as u64) as i64),
                event_type: EventType::Monitoring,
                value: Decimal::ZERO,
            });
        }
    }
    (terms, observations)
}

/// The rate series code of the UMP resets.
const UMP_RATE_CODE: &str = "CORPUS-UMP-RF";

/// UMP: capitalization and reset series to the termination date or the
/// horizon, observed redemptions, increases, interest payments and analysis
/// dates, progressed contracts.
#[allow(clippy::too_many_lines)]
fn build_ump(rng: &mut SplitMix64, id: &str) -> (ContractTerms, Observations) {
    let start = start_date(rng);
    let ied = maybe_month_end(rng, start);
    let mut terms = ContractTerms::new(ContractType::Ump);
    terms.contract_id = Some(id.to_string());
    terms.contract_role = *rng.pick(&ALL_ROLES);
    terms.currency = Some("USD".to_string());
    terms.initial_exchange_date = Some(ied);
    let notional = price(rng, 100_000, 100_000_000);
    terms.notional_principal = Some(notional);
    terms.nominal_interest_rate = Some(rng.decimal(0, 1500, 4) - Decimal::new(300, 4));
    terms.day_count_convention = Some(*rng.pick(&[
        DayCountConvention::A360,
        DayCountConvention::A365,
        DayCountConvention::Aa,
        DayCountConvention::ThirtyE360,
    ]));
    terms.end_of_month_convention = Some(if rng.flip() {
        EndOfMonthConvention::Eom
    } else {
        EndOfMonthConvention::Sd
    });
    let end = add_days(ied, rng.range(90, 1500) as i64);
    let progressed = rng.below(10) < 3;
    let status_date = if progressed {
        add_days(ied, rng.range(0, 60) as i64)
    } else {
        add_days(ied, -(rng.range(1, 20) as i64))
    };
    terms.status_date = Some(status_date);
    terms.contract_deal_date = Some(add_days(status_date.min(ied), -2));
    if rng.flip() {
        terms.accrued_interest = Some(price(rng, 0, 1_000_000));
    }
    let mut observations = Observations::default();
    if rng.flip() {
        terms.termination_date = Some(end);
        terms.price_at_termination_date = Some(price(rng, 0, 100_000_000));
        if rng.below(4) == 0 {
            observations.horizon = Some(add_days(end, -(rng.range(1, 60) as i64)));
        }
    } else {
        observations.horizon = Some(end);
    }
    if rng.below(10) != 0 {
        terms.cycle_of_interest_payment = Some(clm_cycle(rng));
        if rng.flip() {
            let anchor = add_days(ied, rng.range(1, 90) as i64);
            terms.cycle_anchor_date_of_interest_payment = Some(maybe_month_end(rng, anchor));
        }
    }
    if rng.flip() {
        terms.cycle_of_rate_reset = Some(clm_cycle(rng));
        if rng.flip() {
            terms.cycle_anchor_date_of_rate_reset = Some(add_days(ied, rng.range(1, 120) as i64));
        }
        terms.market_object_code_of_rate_reset = Some(UMP_RATE_CODE.to_string());
        observations.series.insert(
            UMP_RATE_CODE.to_string(),
            observation_series(rng, ied, add_days(end, 30)),
        );
        if rng.below(4) == 0 {
            terms.rate_multiplier = Some(rng.decimal(5_000, 15_000, 4));
        }
        if rng.below(4) == 0 {
            terms.rate_spread = Some(rng.decimal(0, 200, 4));
        }
        if rng.below(5) == 0 {
            terms.period_floor = Some(Decimal::new(-50, 4));
            terms.period_cap = Some(Decimal::new(50, 4));
        }
        if rng.below(5) == 0 {
            terms.life_floor = Some(Decimal::new(100, 4));
            terms.life_cap = Some(Decimal::new(900, 4));
        }
        if rng.below(5) == 0 {
            terms.next_reset_rate = Some(rng.decimal(0, 1000, 4));
        }
    }
    if rng.below(4) != 0 {
        terms.next_principal_redemption_payment =
            Some((notional * Decimal::new(rng.range(5, 40) as i64, 2)).round_dp(2));
    }
    let span = (end - ied).num_days() as u64 + 30;
    for _ in 0..rng.range(0, 6) {
        let time = add_days(ied, rng.range(0, span) as i64);
        let (event_type, value) = match rng.below(4) {
            0 => (EventType::PrincipalRedemption, Decimal::ZERO),
            1 => (EventType::PrincipalIncrease, price(rng, 100, 10_000_000)),
            2 => (EventType::InterestPayment, Decimal::ZERO),
            _ => (EventType::Monitoring, Decimal::ZERO),
        };
        observations.events.push(ObservedEvent {
            time,
            event_type,
            value,
        });
    }
    (terms, observations)
}

/// The covered contracts of a credit enhancement: one or two PAM, LAM,
/// NAM or ANN contracts from the fixed-income builders sharing the parent
/// status date, each with its own rate series code and, for `MV`, a market
/// value series. `NI` children keep their dates unshifted.
fn covered_children(
    rng: &mut SplitMix64,
    id: &str,
    status_date: NaiveDateTime,
    unshifted: bool,
    observations: &mut Observations,
) -> Vec<ContractTerms> {
    let count = if rng.flip() { 1 } else { 2 };
    (0..count)
        .map(|index| {
            let ied = add_days(status_date, rng.range(1, 20) as i64);
            let maturity = add_months(ied, rng.range(10, 36) as u32);
            let child_type = *rng.pick(&[
                ContractType::Pam,
                ContractType::Pam,
                ContractType::Lam,
                ContractType::Nam,
                ContractType::Ann,
            ]);
            let (mut child, series) = match child_type {
                ContractType::Pam => build_pam_dated(rng, status_date, ied, maturity),
                other => build_amortizing_dated(rng, other, status_date, ied, maturity),
            };
            child.contract_id = Some(format!("{id}-c{index}"));
            if let Some(code) = child.market_object_code_of_rate_reset.as_mut() {
                code.push_str(&format!("-{index}"));
                observations.series.insert(code.clone(), series);
            }
            if unshifted {
                child.calendar = Some(Calendar::Nc);
                child.business_day_convention = Some(BusinessDayConvention::Nos);
            }
            let code = format!("{id}-mv{index}");
            let values = (0..rng.range(1, 4))
                .map(|k| {
                    let t = add_days(status_date, (k * 200) as i64);
                    (t, price(rng, 100_000, 50_000_000))
                })
                .collect();
            observations.series.insert(code.clone(), values);
            child.market_object_code = Some(code);
            child
        })
        .collect()
}

/// The credit events of a credit enhancement: up to three, on a covered
/// contract or another one, in the covered performance or another one,
/// between the status date and two months past `end`.
fn credit_events(
    rng: &mut SplitMix64,
    ids: &[String],
    status_date: NaiveDateTime,
    end: NaiveDateTime,
    covered: CreditEventType,
    observations: &mut Observations,
) {
    let span = (end - status_date).num_days() as u64 + 60;
    for _ in 0..rng.range(0, 4) {
        let time = add_days(status_date, rng.range(1, span) as i64);
        let contract_id = if rng.below(4) == 0 {
            "another-contract".to_string()
        } else {
            rng.pick(ids).clone()
        };
        let performance = if rng.below(3) == 0 {
            *rng.pick(&[
                ContractPerformance::Delayed,
                ContractPerformance::Delinquent,
                ContractPerformance::Default,
            ])
        } else {
            match covered {
                CreditEventType::Delayed => ContractPerformance::Delayed,
                CreditEventType::Delinquent => ContractPerformance::Delinquent,
                CreditEventType::Default => ContractPerformance::Default,
            }
        };
        observations.credit_events.push(CreditEventObservation {
            time,
            contract_id,
            performance,
        });
    }
}

/// The terms shared by CEG and CEC: role, coverage, credit event type,
/// exposure basis, settlement period and conventions.
fn enhancement_terms(
    rng: &mut SplitMix64,
    contract_type: ContractType,
    id: &str,
    status_date: NaiveDateTime,
) -> ContractTerms {
    let mut terms = ContractTerms::new(contract_type);
    terms.contract_id = Some(id.to_string());
    terms.contract_role = Some(*rng.pick(&[ContractRole::Buy, ContractRole::Sel]));
    terms.currency = Some("USD".to_string());
    terms.status_date = Some(status_date);
    terms.contract_deal_date = Some(add_days(status_date, -2));
    if rng.below(3) != 0 {
        terms.coverage_of_credit_enhancement = Some(rng.decimal(3_000, 10_000, 4));
    }
    terms.credit_event_type_covered = Some(*rng.pick(&[
        CreditEventType::Default,
        CreditEventType::Default,
        CreditEventType::Delinquent,
        CreditEventType::Delayed,
    ]));
    terms.guaranteed_exposure = Some(*rng.pick(&[
        GuaranteedExposure::NominalValue,
        GuaranteedExposure::NominalValuePlusInterest,
        GuaranteedExposure::MarketValue,
    ]));
    if rng.below(5) != 0 {
        terms.settlement_period =
            Some((*rng.pick(&["P0D", "P5D", "P2W", "P1M", "P5DL0"])).to_string());
    }
    conventions(rng, &mut terms);
    terms
}

/// CEG: identifier references with a notional, or embedded covered
/// contracts with every exposure basis; purchase, fees, credit events.
fn build_ceg(rng: &mut SplitMix64, id: &str) -> (ContractTerms, Observations) {
    let status_date = start_date(rng);
    let mut terms = enhancement_terms(rng, ContractType::Ceg, id, status_date);
    let mut observations = Observations::default();
    let unshifted = terms.guaranteed_exposure == Some(GuaranteedExposure::NominalValuePlusInterest);
    let (references, ids, end) = if rng.below(5) == 0 {
        let ids: Vec<String> = (0..rng.range(1, 3))
            .map(|k| format!("{id}-ref{k}"))
            .collect();
        let references = ids
            .iter()
            .map(|cid| ContractReference {
                object: Some(ReferenceObject::ContractIdentifier(cid.clone())),
                reference_type: Some(ContractReferenceType::ContractIdentifier),
                reference_role: Some(ContractReferenceRole::CoveredContract),
            })
            .collect::<Vec<_>>();
        terms.notional_principal = Some(price(rng, 100_000, 50_000_000));
        let md = add_months(status_date, rng.range(6, 36) as u32);
        terms.maturity_date = Some(md);
        (references, ids, md)
    } else {
        let children = covered_children(rng, id, status_date, unshifted, &mut observations);
        let ids = children
            .iter()
            .filter_map(|c| c.contract_id.clone())
            .collect::<Vec<_>>();
        let end = children
            .iter()
            .filter_map(|c| c.maturity_date)
            .max()
            .unwrap_or(status_date);
        if rng.below(4) == 0 {
            terms.notional_principal = Some(price(rng, 100_000, 50_000_000));
        }
        if rng.below(3) == 0 {
            terms.maturity_date = Some(add_days(end, -(rng.range(0, 200) as i64)));
        }
        let references = children
            .into_iter()
            .map(|c| ContractReference::contract(c, ContractReferenceRole::CoveredContract))
            .collect();
        (references, ids, end)
    };
    terms.contract_structure = Some(references);
    if rng.below(3) != 0 {
        terms.purchase_date = Some(add_days(status_date, rng.range(0, 30) as i64));
        terms.price_at_purchase_date = Some(price(rng, 0, 100_000));
    }
    if rng.below(4) != 0 {
        terms.day_count_convention = Some(*rng.pick(&[
            DayCountConvention::A360,
            DayCountConvention::A365,
            DayCountConvention::Aa,
            DayCountConvention::ThirtyE360,
        ]));
        let (length, period) = *rng.pick(&[
            (1, CyclePeriod::Month),
            (3, CyclePeriod::Month),
            (6, CyclePeriod::Month),
            (2, CyclePeriod::Week),
        ]);
        terms.cycle_of_fee = Some(cycle_of(length, period, (rng.below(2)) as u8));
        if rng.flip() {
            terms.fee_basis = Some(FeeBasis::AbsoluteValue);
            terms.fee_rate = Some(price(rng, 100, 20_000));
        } else {
            if rng.flip() {
                terms.fee_basis = Some(FeeBasis::NominalValue);
            }
            terms.fee_rate = Some(rng.decimal(10, 200, 4));
        }
        // The anchor never precedes the purchase, which would re-aggregate
        // the notional between two fee dates.
        if terms.purchase_date.is_none() || rng.flip() {
            let start = terms.purchase_date.unwrap_or(status_date);
            terms.cycle_anchor_date_of_fee = Some(add_days(start, rng.range(1, 60) as i64));
        }
    }
    let covered = terms
        .credit_event_type_covered
        .unwrap_or(CreditEventType::Default);
    credit_events(rng, &ids, status_date, end, covered, &mut observations);
    (terms, observations)
}

/// CEC: embedded covered contracts with every exposure basis, one or two
/// collateral positions with their value series, credit events.
fn build_cec(rng: &mut SplitMix64, id: &str) -> (ContractTerms, Observations) {
    let status_date = start_date(rng);
    let mut terms = enhancement_terms(rng, ContractType::Cec, id, status_date);
    let mut observations = Observations::default();
    let unshifted = terms.guaranteed_exposure == Some(GuaranteedExposure::NominalValuePlusInterest);
    let mut children = covered_children(rng, id, status_date, unshifted, &mut observations);
    for child in &mut children {
        child.contract_role = Some(ContractRole::Rpa);
    }
    let ids = children
        .iter()
        .filter_map(|c| c.contract_id.clone())
        .collect::<Vec<_>>();
    let end = children
        .iter()
        .filter_map(|c| c.maturity_date)
        .max()
        .unwrap_or(status_date);
    if rng.below(3) == 0 {
        terms.maturity_date = Some(add_days(end, -(rng.range(0, 200) as i64)));
    }
    let mut references: Vec<ContractReference> = children
        .into_iter()
        .map(|c| ContractReference::contract(c, ContractReferenceRole::CoveredContract))
        .collect();
    for index in 0..rng.range(1, 3) {
        let code = format!("{id}-col{index}");
        let values = (0..rng.range(1, 4))
            .map(|k| {
                let t = add_days(status_date, (k * 150) as i64);
                (t, price(rng, 10_000, 40_000_000))
            })
            .collect();
        observations.series.insert(code.clone(), values);
        let mut collateral = ContractTerms::new(ContractType::Com);
        collateral.contract_id = Some(format!("{id}-com{index}"));
        collateral.contract_role = Some(ContractRole::Rpa);
        collateral.currency = Some("USD".to_string());
        collateral.status_date = Some(status_date);
        collateral.quantity = Some(Decimal::ONE);
        collateral.market_object_code = Some(code);
        references.push(ContractReference::contract(
            collateral,
            ContractReferenceRole::CoveringContract,
        ));
    }
    terms.contract_structure = Some(references);
    let covered = terms
        .credit_event_type_covered
        .unwrap_or(CreditEventType::Default);
    credit_events(rng, &ids, status_date, end, covered, &mut observations);
    (terms, observations)
}
