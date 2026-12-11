//! Deterministic corpus slices for the sibling oracles
//! ([`crate::sibling_oracle`]): [`SIBLING_CASES`] cases per covered type,
//! each slice on its own splitmix64 stream (the corpus seed mixed with a
//! per-type salt) and pinned by its own hash in
//! `tests/differential_siblings.rs`. The fixed-income corpus of
//! [`crate::corpus`] and its pinned hashes are unaffected.
//!
//! ## Coverage
//!
//! - CSH: every dictionary contract role and an unset one; zero to six
//!   observed analysis dates around the status date — before it, on it,
//!   after it, at `23:59:59`, repeated — and occasionally an observed event
//!   of another type, which the CSH schedule ignores.
//! - STK: every dictionary contract role and an unset one; the quantity
//!   absent or up to 1000 units; a purchase (`PRD`/`PPRD`, sometimes at
//!   `23:59:59`) and a termination (`TD`/`PTD`) alone, paired or absent;
//!   the dividend schedule with month and year cycles (both stubs, `EOM`
//!   and `SD` on month-end anchors) or the anchor alone, the `NC` and `MF`
//!   calendars with every business day convention; the dividend per unit
//!   from `marketObjectCodeOfDividends`, the techspec `CID-DV` series, the
//!   fixed `DVNP`, or nothing; the analysis horizon on or off the cycle.
//! - SWPPV: the roles `RF`, `PF`, `RFL`, `PFL` and unset; `DS` `D`, `S` and
//!   unset; the six day counts, both end-of-month conventions, every
//!   business day convention on the `MF` calendar; the interest schedule
//!   anchored at `IED`, after it or absent (`IED + IPCL`), with month and
//!   year cycles and both stubs; floating resets with and without a cycle,
//!   with `RRMLT`/`RRSP`, or none; a purchase and a termination, a third of
//!   them on an interest date.
//! - SWAPS: PAM, LAM, NAM and ANN legs from the fixed-income builders on
//!   shared dates, fixed or floating each (the second leg on its own rate
//!   series); the roles `RFL`, `PFL` and unset; `DS` `D`, `S` and unset; a
//!   parent purchase or termination, a third of them on a first-leg
//!   interest date.
//!
//! ## Exclusions
//!
//! The scope limits of each oracle: STK carries no `initialExchangeDate`
//! and no observed termination price; SWPPV is never progressed, always
//! carries `IPNR2`, `IPCL` and, when floating, `RRANX`, and an anchor-alone
//! reset sits on a business day (a single schedule time is not shifted);
//! the SWAPS legs stay inside the fixed-income corpus shapes (no
//! `amortizationDate`).

use chrono::{Datelike, Duration, NaiveDateTime};
use rust_decimal::Decimal;

use actus_model::{
    BusinessDayConvention, Calendar, ContractReference, ContractReferenceRole, ContractRole,
    ContractTerms, ContractType, CyclePeriod, DayCountConvention, DeliverySettlement,
    EndOfMonthConvention, EventType,
};

use crate::corpus::{
    add_days, add_months, build_amortizing_dated, build_pam_dated, cycle_of, day_between,
    days_in_month, feed, midnight, observation_series, SplitMix64,
};
use crate::sibling_oracle::{Observations, ObservedEvent};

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
                _ => build_swaps(&mut rng, &id),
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
