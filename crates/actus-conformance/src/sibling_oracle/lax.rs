//! LAX oracle (techspec sections "Array Schedule" and "LAX: Exotic Linear
//! Amortizer", with the SI-006, SI-046 and SI-047 readings).
//!
//! - Array schedule `S~(s, c, T)`: segment `i` is `S(s_i, c_i, s_{i+1} -
//!   c_i)`, the last `S(s_m, c_m, T)`; a cycle array of another length
//!   than the anchors repeats its first cycle (techspec `PR` row), and
//!   without a cycle array each anchor is one element. The schedule ends
//!   at `T`; elements are business-day shifted except `T` itself.
//! - `PR`/`PI`: the principal elements before `Md`, `DEC` segments
//!   redeeming `min(ARPRNXT_i, |Nt|)`, `INC` segments drawing `ARPRNXT_i`
//!   (`pof = -sgn Prnxt`, `Nt += sgn Prnxt`). The `PRF` row only loads
//!   `ARPRNXT_i` into `Prnxt`; it is not reported (SI-006, testbed).
//! - `Md` is `MD`, else the first principal element at which the notional
//!   reaches zero (states table `Md` row).
//! - `IP`: the array interest schedule to `Md`, else the principal elements
//!   and `Md` (SI-006). `RR`/`RRF`: the array rate schedule without its
//!   end, `V` segments resetting to `O(RRMO) RRMLT + ARRATE_i` within the
//!   period and life bounds, `F` segments to `ARRATE_i`.
//! - `IED`, `IP`, `TD` and `MD` follow PAM/LAM with `Ipcb = Nt`.
//!
//! Scope: `t0 < IED`; `ARPRNXT` given; no fees, scaling, prepayments,
//! `PRD`, scalar `IP`/`RR` schedules or `IPCB` other than `NT`.

use chrono::{Datelike, Duration, Months, NaiveDateTime};

use actus_model::enums::{ArrayFixVar, ArrayIncDec, InterestCalculationBase};
use actus_model::{
    BusinessDayConvention, Calendar, ContractTerms, ContractType, Cycle, CyclePeriod,
    EndOfMonthConvention, EventType,
};

use super::{normalized, role_sign, status_date, Observations, SiblingEvent};
use crate::oracle::{
    calculation_time, checked_add, checked_div, checked_mul, checked_sub, interest, money_of,
    rate_of, roll, schedule_series, sequence_rank, shift, year_fraction, RATE_ONE,
};

/// One array schedule: anchors and the cycle of each anchor's segment.
struct Array {
    anchors: Vec<NaiveDateTime>,
    cycles: Option<Vec<Cycle>>,
}

impl Array {
    fn of(anchors: Option<&Vec<NaiveDateTime>>, cycles: Option<&Vec<Cycle>>) -> Option<Array> {
        let anchors: Vec<NaiveDateTime> = anchors?.iter().copied().map(normalized).collect();
        if anchors.is_empty() {
            return None;
        }
        let cycles = cycles.filter(|cycles| !cycles.is_empty()).map(|cycles| {
            if cycles.len() == anchors.len() {
                cycles.clone()
            } else {
                vec![cycles[0]; anchors.len()]
            }
        });
        Some(Array { anchors, cycles })
    }

    /// The unshifted elements of `S~(s, c, end)` with their segment.
    fn elements(
        &self,
        end: NaiveDateTime,
        eomc: EndOfMonthConvention,
    ) -> Vec<(NaiveDateTime, usize)> {
        let mut elements = Vec::new();
        let last = self.anchors.len() - 1;
        for (i, anchor) in self.anchors.iter().copied().enumerate() {
            let Some(cycles) = &self.cycles else {
                if anchor <= end {
                    elements.push((anchor, i));
                }
                continue;
            };
            let termination = if i < last {
                back(self.anchors[i + 1], &cycles[i], eomc)
            } else {
                end
            };
            if termination <= anchor {
                // A segment shorter than its cycle is its anchor alone.
                if anchor <= end {
                    elements.push((anchor, i));
                }
                continue;
            }
            for (t, _) in schedule_series(
                anchor,
                &cycles[i],
                termination,
                eomc,
                BusinessDayConvention::Nos,
                Calendar::Nc,
            ) {
                elements.push((t, i));
            }
        }
        elements
    }
}

/// `t - c`: the segment end `s_{i+1} - c_i` of the array schedule. The
/// end-of-month convention applies as in a roll: under `EOM` a month end
/// of a month shorter than 31 days steps back to a month end.
fn back(t: NaiveDateTime, cycle: &Cycle, eomc: EndOfMonthConvention) -> NaiveDateTime {
    let n = cycle.length();
    let month_end = |d: NaiveDateTime| (d + Duration::days(1)).day() == 1;
    let months = |m: u32| {
        let stepped = t.checked_sub_months(Months::new(m)).unwrap_or(t);
        if eomc == EndOfMonthConvention::Eom && month_end(t) && t.day() < 31 {
            // The last day of the stepped-to month.
            let first = stepped.with_day(1).unwrap_or(stepped);
            first.checked_add_months(Months::new(1)).unwrap_or(first) - Duration::days(1)
        } else {
            stepped
        }
    };
    match cycle.period() {
        CyclePeriod::Day => t - Duration::days(i64::from(n)),
        CyclePeriod::Week => t - Duration::weeks(i64::from(n)),
        CyclePeriod::Month => months(n),
        CyclePeriod::Year => months(n * 12),
    }
}

/// The element of a per-segment array attribute: one value for every
/// segment, or one per segment.
fn per_segment<T: Copy>(values: &[T], segments: usize, name: &str) -> Result<Vec<T>, String> {
    match values.len() {
        1 => Ok(vec![values[0]; segments]),
        n if n == segments => Ok(values.to_vec()),
        n => Err(format!("{name} has {n} elements for {segments} segments")),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ied,
    Pr,
    Pi,
    Ip,
    Rr,
    Rrf,
    Td,
    Md,
}

impl Kind {
    fn event_type(self) -> EventType {
        match self {
            Kind::Ied => EventType::InitialExchange,
            Kind::Pr => EventType::PrincipalRedemption,
            Kind::Pi => EventType::PrincipalIncrease,
            Kind::Ip => EventType::InterestPayment,
            Kind::Rr => EventType::RateResetVariable,
            Kind::Rrf => EventType::RateResetFixed,
            Kind::Td => EventType::Termination,
            Kind::Md => EventType::Maturity,
        }
    }
}

struct Slot {
    kind: Kind,
    calc: NaiveDateTime,
    emit: NaiveDateTime,
    segment: usize,
}

/// Evaluates a LAX contract.
///
/// # Errors
/// When the terms are not LAX or fall outside the oracle scope.
#[allow(clippy::too_many_lines)]
pub fn evaluate(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    if terms.contract_type != ContractType::Lax {
        return Err(format!("LAX oracle given {}", terms.contract_type));
    }
    if terms.fee_rate.is_some()
        || terms.purchase_date.is_some()
        || terms.accrued_interest.is_some()
        || terms.cycle_anchor_date_of_interest_payment.is_some()
        || terms.cycle_anchor_date_of_rate_reset.is_some()
        || terms.cycle_anchor_date_of_scaling_index.is_some()
        || terms
            .interest_calculation_base
            .is_some_and(|base| base != InterestCalculationBase::Nt)
    {
        return Err("LAX oracle scope excludes fees, PRD, IPAC, scalar schedules, IPCB".into());
    }
    let t0 = status_date(terms)?;
    let ied = normalized(terms.initial_exchange_date.ok_or("IED required")?);
    if t0 >= ied {
        return Err("LAX oracle scope requires t0 < IED".into());
    }
    let sgn = role_sign(terms.contract_role);
    let nt = money_of(
        terms
            .notional_principal
            .ok_or("notionalPrincipal required")?,
    )?;
    let dcc = terms
        .day_count_convention
        .ok_or("dayCountConvention required")?;
    let eomc = terms
        .end_of_month_convention
        .unwrap_or(EndOfMonthConvention::Sd);
    let bdc = terms
        .business_day_convention
        .unwrap_or(BusinessDayConvention::Nos);
    let calendar = terms.calendar.unwrap_or(Calendar::Nc);

    let principal = Array::of(
        terms
            .array_cycle_anchor_date_of_principal_redemption
            .as_ref(),
        terms.array_cycle_of_principal_redemption.as_ref(),
    )
    .ok_or("arrayCycleAnchorDateOfPrincipalRedemption required")?;
    let segments = principal.anchors.len();
    let payments = per_segment(
        &terms
            .array_next_principal_redemption_payment
            .as_ref()
            .ok_or("arrayNextPrincipalRedemptionPayment required")?
            .iter()
            .map(|payment| money_of(*payment))
            .collect::<Result<Vec<_>, _>>()?,
        segments,
        "arrayNextPrincipalRedemptionPayment",
    )?;
    let increases = per_segment(
        &terms
            .array_increase_decrease
            .clone()
            .unwrap_or_else(|| vec![ArrayIncDec::Dec]),
        segments,
        "arrayIncreaseDecrease",
    )?
    .into_iter()
    .map(|direction| direction == ArrayIncDec::Inc)
    .collect::<Vec<_>>();

    let maturity = match terms.maturity_date {
        Some(md) => normalized(md),
        None => infer_maturity(&principal, &payments, &increases, nt, eomc)?,
    };
    let emitted = |t: NaiveDateTime| {
        if t == maturity {
            t
        } else {
            shift(t, bdc, calendar)
        }
    };

    let mut slots = vec![
        Slot {
            kind: Kind::Ied,
            calc: ied,
            emit: ied,
            segment: 0,
        },
        Slot {
            kind: Kind::Md,
            calc: maturity,
            emit: maturity,
            segment: 0,
        },
    ];
    if let Some(td) = terms.termination_date {
        let td = normalized(td);
        slots.push(Slot {
            kind: Kind::Td,
            calc: td,
            emit: td,
            segment: 0,
        });
    }
    let principal_elements = principal.elements(maturity, eomc);
    for (t, segment) in &principal_elements {
        let emit = emitted(*t);
        let calc = calculation_time(bdc, *t, emit);
        if calc >= maturity {
            continue;
        }
        let kind = if increases[*segment] {
            Kind::Pi
        } else {
            Kind::Pr
        };
        slots.push(Slot {
            kind,
            calc,
            emit,
            segment: *segment,
        });
    }
    if terms.nominal_interest_rate.is_some() {
        let interest_dates: Vec<NaiveDateTime> = match Array::of(
            terms.array_cycle_anchor_date_of_interest_payment.as_ref(),
            terms.array_cycle_of_interest_payment.as_ref(),
        ) {
            Some(array) => array
                .elements(maturity, eomc)
                .into_iter()
                .map(|(t, _)| t)
                .collect(),
            None => {
                let mut dates: Vec<NaiveDateTime> =
                    principal_elements.iter().map(|(t, _)| *t).collect();
                if !dates.contains(&maturity) {
                    dates.push(maturity);
                }
                dates
            }
        };
        for t in interest_dates {
            let emit = emitted(t);
            let calc = calculation_time(bdc, t, emit);
            if calc <= maturity {
                slots.push(Slot {
                    kind: Kind::Ip,
                    calc,
                    emit,
                    segment: 0,
                });
            }
        }
        if let Some(array) = Array::of(
            terms.array_cycle_anchor_date_of_rate_reset.as_ref(),
            terms.array_cycle_of_rate_reset.as_ref(),
        ) {
            let resets = array.anchors.len();
            let fixed_variable = per_segment(
                terms
                    .array_fixed_variable
                    .as_ref()
                    .ok_or("arrayFixedVariable required")?,
                resets,
                "arrayFixedVariable",
            )?;
            let mut elements = array.elements(maturity, eomc);
            if elements.last().is_some_and(|(t, _)| *t == maturity) {
                elements.pop();
            }
            for (t, segment) in elements {
                let emit = emitted(t);
                let calc = calculation_time(bdc, t, emit);
                if calc > maturity {
                    continue;
                }
                let kind = match fixed_variable[segment] {
                    ArrayFixVar::Variable => Kind::Rr,
                    ArrayFixVar::Fixed => Kind::Rrf,
                };
                slots.push(Slot {
                    kind,
                    calc,
                    emit,
                    segment,
                });
            }
        }
    }
    slots.sort_by_key(|slot| (slot.calc, sequence_rank(slot.kind.event_type())));

    let rates = match &terms.array_rate {
        Some(rates) => per_segment(
            &rates
                .iter()
                .map(|rate| rate_of(*rate))
                .collect::<Result<Vec<_>, _>>()?,
            terms
                .array_cycle_anchor_date_of_rate_reset
                .as_ref()
                .map_or(1, Vec::len),
            "arrayRate",
        )?,
        None => Vec::new(),
    };
    let bounded = |value: Option<rust_decimal::Decimal>| value.map(rate_of).transpose();
    let (period_floor, period_cap) = (bounded(terms.period_floor)?, bounded(terms.period_cap)?);
    let (life_floor, life_cap) = (bounded(terms.life_floor)?, bounded(terms.life_cap)?);
    let multiplier = rate_of(terms.rate_multiplier.unwrap_or(rust_decimal::Decimal::ONE))?;

    let mut notional = 0i128;
    let mut rate = 0i128;
    let mut accrued = 0i128;
    let mut status = t0;
    let mut events = Vec::new();
    for slot in slots {
        let accrual = interest(year_fraction(status, slot.calc, dcc)?, rate, notional)?;
        let payoff = match slot.kind {
            Kind::Ied => {
                let premium = money_of(terms.premium_discount_at_ied.unwrap_or_default())?;
                notional = sgn * nt;
                rate = rate_of(terms.nominal_interest_rate.unwrap_or_default())?;
                accrued = 0;
                -sgn * checked_add(nt, premium)?
            }
            Kind::Pr => {
                accrued = checked_add(accrued, accrual)?;
                let redemption = payments[slot.segment].min(notional.abs());
                notional = checked_sub(notional, sgn * redemption)?;
                sgn * redemption
            }
            Kind::Pi => {
                accrued = checked_add(accrued, accrual)?;
                let drawn = payments[slot.segment];
                notional = checked_add(notional, sgn * drawn)?;
                -sgn * drawn
            }
            Kind::Ip => {
                let payoff = checked_add(accrued, accrual)?;
                accrued = 0;
                payoff
            }
            Kind::Rr => {
                accrued = checked_add(accrued, accrual)?;
                let code = terms
                    .market_object_code_of_rate_reset
                    .as_deref()
                    .ok_or("marketObjectCodeOfRateReset required")?;
                let observed = rate_of(
                    observations
                        .observe(code, slot.calc)
                        .ok_or_else(|| format!("{code} not observed at {}", slot.calc))?,
                )?;
                let spread = *rates.get(slot.segment).ok_or("arrayRate required")?;
                let target = checked_add(
                    checked_div(checked_mul(observed, multiplier)?, RATE_ONE)?,
                    spread,
                )?;
                let mut delta = checked_sub(target, rate)?;
                if let Some(floor) = period_floor {
                    delta = delta.max(floor);
                }
                if let Some(cap) = period_cap {
                    delta = delta.min(cap);
                }
                rate = checked_add(rate, delta)?;
                if let Some(floor) = life_floor {
                    rate = rate.max(floor);
                }
                if let Some(cap) = life_cap {
                    rate = rate.min(cap);
                }
                0
            }
            Kind::Rrf => {
                accrued = checked_add(accrued, accrual)?;
                rate = *rates.get(slot.segment).ok_or("arrayRate required")?;
                0
            }
            Kind::Td => {
                accrued = checked_add(accrued, accrual)?;
                let price = money_of(
                    terms
                        .price_at_termination_date
                        .ok_or("priceAtTerminationDate required")?,
                )?;
                let payoff = sgn * checked_add(price, accrued)?;
                notional = 0;
                accrued = 0;
                payoff
            }
            Kind::Md => {
                let payoff = checked_add(notional, accrued)?;
                notional = 0;
                accrued = 0;
                payoff
            }
        };
        status = slot.calc;
        if terms
            .termination_date
            .is_some_and(|td| slot.emit > normalized(td))
        {
            continue;
        }
        events.push(SiblingEvent {
            event_type: slot.kind.event_type(),
            time: slot.emit,
            payoff,
            notional,
            rate,
            accrued,
        });
    }
    events.sort_by_key(|event| (event.time, sequence_rank(event.event_type)));
    Ok(events)
}

/// The LAX states table `Md` row: the first principal element at which
/// `N(t)`, grown by the `INC` and reduced by the `DEC` elements, reaches
/// zero. The last segment rolls its cycle as far as needed.
fn infer_maturity(
    principal: &Array,
    payments: &[i128],
    increases: &[bool],
    nt: i128,
    eomc: EndOfMonthConvention,
) -> Result<NaiveDateTime, String> {
    let last = principal.anchors.len() - 1;
    let last_anchor = principal.anchors[last];
    let mut remaining = nt;
    let mut step = |segment: usize| -> Result<bool, String> {
        remaining = if increases[segment] {
            checked_add(remaining, payments[segment])?
        } else {
            checked_sub(remaining, payments[segment])?
        };
        Ok(remaining <= 0)
    };
    for (t, segment) in principal.elements(last_anchor, eomc) {
        if segment < last && step(segment)? {
            return Ok(t);
        }
    }
    let cycle = principal.cycles.as_ref().map(|cycles| cycles[last]);
    let mut index = 0u64;
    loop {
        let t = match &cycle {
            Some(cycle) if index > 0 => roll(last_anchor, index, cycle, eomc),
            _ => last_anchor,
        };
        if step(last)? {
            return Ok(t);
        }
        if cycle.is_none() || index > 10_000 {
            return Err("the array principal schedule never redeems the notional".into());
        }
        index += 1;
    }
}
