//! UMP oracle (techspec section "UMP: Undefined Maturity Profile", with
//! the SI-010, SI-012 and SI-037 readings).
//!
//! - `Md = tmax`: the scheduled series end at the termination date, else
//!   the analysis horizon, else ten years after `t0` (SI-010); they keep
//!   the rolls strictly before that end, with no stub correction against
//!   an end that is no contractual maturity.
//! - `IPCI`: `S(s, IPCL, Md)` with `s = IPANX`, else `IED + IPCL`
//!   (SI-037), capitalizing `Ipac + Y Ipnr Nt` into `Nt`.
//! - `RR`/`RRF`: "Same as PAM" on the same window, anchored at `RRANX`,
//!   else `IED + RRCL`; the first reset after `t0` is fixed at `RRNXT`
//!   when set.
//! - Observed events (techspec `t^PR = O^ev(CID, i, t0)`, `i in {PR,
//!   PI}`): a `PR` redeems the constant `PRNXT`, capped at `|Nt|`, paying
//!   `sgn PRNXT` (SI-010); a `PI` draws `f(e)`, paying `-sgn f(e)`; an `IP`
//!   pays `Ipac + Y Ipnr Nt`; an `AD` accrues (SI-012).
//! - `IED` pays `-sgn NT` and sets `Ipac = sgn IPAC`; `TD` pays
//!   `sgn (PTD + Ipac + Y Ipnr Nt)` and zeroes the states.
//! - Only events after `t0` and `IED` exist, and none after `TD`.
//!
//! Scope: no business day shifts, fees, scaling, prepayments or credit
//! events.

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{
    BusinessDayConvention, ContractTerms, ContractType, Cycle, EndOfMonthConvention, EventType,
};

use super::{normalized, role_sign, status_date, Observations, SiblingEvent};
use crate::oracle::{
    checked_add, checked_div, checked_mul, checked_sub, interest, money_of, rate_of, roll,
    sequence_rank, year_fraction, RATE_ONE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ied,
    Ipci,
    Rr,
    Rrf,
    Pr,
    Pi(i128),
    Ip,
    Ad,
    Td,
}

impl Kind {
    fn event_type(self) -> EventType {
        match self {
            Kind::Ied => EventType::InitialExchange,
            Kind::Ipci => EventType::InterestCapitalization,
            Kind::Rr => EventType::RateResetVariable,
            Kind::Rrf => EventType::RateResetFixed,
            Kind::Pr => EventType::PrincipalRedemption,
            Kind::Pi(_) => EventType::PrincipalIncrease,
            Kind::Ip => EventType::InterestPayment,
            Kind::Ad => EventType::Monitoring,
            Kind::Td => EventType::Termination,
        }
    }
}

/// The anchor followed by the rolls strictly before `end`.
fn rolls(
    anchor: NaiveDateTime,
    cycle: &Cycle,
    end: NaiveDateTime,
    eomc: EndOfMonthConvention,
) -> Vec<NaiveDateTime> {
    let mut times = Vec::new();
    let mut t = anchor;
    let mut index = 0;
    while t < end {
        times.push(t);
        index += 1;
        t = roll(anchor, index, cycle, eomc);
    }
    times
}

/// Evaluates a UMP contract.
///
/// # Errors
/// When the terms are not UMP or fall outside the oracle scope.
#[allow(clippy::too_many_lines)]
pub fn evaluate(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    if terms.contract_type != ContractType::Ump {
        return Err(format!("UMP oracle given {}", terms.contract_type));
    }
    if terms.fee_rate.is_some()
        || terms
            .business_day_convention
            .is_some_and(|bdc| bdc != BusinessDayConvention::Nos)
        || terms.contract_performance.is_some()
    {
        return Err("UMP oracle scope excludes fees, shifts and performance".into());
    }
    let t0 = status_date(terms)?;
    let ied = normalized(terms.initial_exchange_date.ok_or("IED required")?);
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
    let termination = terms.termination_date.map(normalized);
    let end = termination.or(observations.horizon).unwrap_or_else(|| {
        t0.checked_add_months(chrono::Months::new(120))
            .unwrap_or(t0)
    });
    let after_start = |t: NaiveDateTime| t > t0 && t > ied;

    let mut slots: Vec<(NaiveDateTime, Kind)> = Vec::new();
    if ied > t0 {
        slots.push((ied, Kind::Ied));
    }
    for event in &observations.events {
        let time = normalized(event.time);
        let kind = match event.event_type {
            EventType::PrincipalRedemption => Kind::Pr,
            EventType::PrincipalIncrease => Kind::Pi(money_of(event.value.abs())?),
            EventType::InterestPayment => Kind::Ip,
            EventType::Monitoring => Kind::Ad,
            _ => continue,
        };
        if after_start(time) && termination.is_none_or(|td| time <= td) {
            slots.push((time, kind));
        }
    }
    if let Some(td) = termination {
        if after_start(td) {
            slots.push((td, Kind::Td));
        }
    }
    let mut fixed_pending = terms.next_reset_rate.is_some();
    for (cycle, anchor, kind) in [
        (
            terms.cycle_of_interest_payment,
            terms.cycle_anchor_date_of_interest_payment,
            Kind::Ipci,
        ),
        (
            terms.cycle_of_rate_reset,
            terms.cycle_anchor_date_of_rate_reset,
            Kind::Rr,
        ),
    ] {
        let Some(cycle) = cycle else { continue };
        let anchor = anchor.map_or_else(|| roll(ied, 1, &cycle, eomc), normalized);
        for t in rolls(anchor, &cycle, end, eomc) {
            if !after_start(t) {
                continue;
            }
            let kind = if kind == Kind::Rr && fixed_pending {
                fixed_pending = false;
                Kind::Rrf
            } else {
                kind
            };
            slots.push((t, kind));
        }
    }
    slots.sort_by_key(|(t, kind)| (*t, sequence_rank(kind.event_type())));

    let rate_term = |value: Option<Decimal>| value.map(rate_of).transpose();
    let (period_floor, period_cap) = (rate_term(terms.period_floor)?, rate_term(terms.period_cap)?);
    let (life_floor, life_cap) = (rate_term(terms.life_floor)?, rate_term(terms.life_cap)?);
    let multiplier = rate_of(terms.rate_multiplier.unwrap_or(Decimal::ONE))?;
    let spread = rate_of(terms.rate_spread.unwrap_or_default())?;
    let prnxt = money_of(terms.next_principal_redemption_payment.unwrap_or_default())?;

    let mut notional = sgn * nt;
    let mut rate = rate_of(terms.nominal_interest_rate.unwrap_or_default())?;
    let mut accrued = sgn * money_of(terms.accrued_interest.unwrap_or_default())?;
    let mut status = t0;
    let mut events = Vec::new();
    for (t, kind) in slots {
        let accrual = interest(year_fraction(status, t, dcc)?, rate, notional)?;
        let payoff = match kind {
            Kind::Ied => {
                notional = sgn * nt;
                accrued = sgn * money_of(terms.accrued_interest.unwrap_or_default())?;
                -sgn * nt
            }
            Kind::Ipci => {
                notional = checked_add(notional, checked_add(accrued, accrual)?)?;
                accrued = 0;
                0
            }
            Kind::Rr => {
                accrued = checked_add(accrued, accrual)?;
                let code = terms
                    .market_object_code_of_rate_reset
                    .as_deref()
                    .ok_or("marketObjectCodeOfRateReset required")?;
                let observed = rate_of(
                    observations
                        .observe(code, t)
                        .ok_or_else(|| format!("{code} not observed at {t}"))?,
                )?;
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
                rate = rate_of(terms.next_reset_rate.ok_or("nextResetRate required")?)?;
                0
            }
            Kind::Pr => {
                accrued = checked_add(accrued, accrual)?;
                let redeemed = sgn * prnxt.min(notional.abs());
                notional = checked_sub(notional, redeemed)?;
                redeemed
            }
            Kind::Pi(drawn) => {
                accrued = checked_add(accrued, accrual)?;
                notional = checked_add(notional, sgn * drawn)?;
                -sgn * drawn
            }
            Kind::Ip => {
                let payoff = checked_add(accrued, accrual)?;
                accrued = 0;
                payoff
            }
            Kind::Ad => {
                accrued = checked_add(accrued, accrual)?;
                0
            }
            Kind::Td => {
                let price = money_of(
                    terms
                        .price_at_termination_date
                        .ok_or("priceAtTerminationDate required")?,
                )?;
                let payoff = sgn * checked_add(price, checked_add(accrued, accrual)?)?;
                notional = 0;
                accrued = 0;
                payoff
            }
        };
        status = t;
        events.push(SiblingEvent {
            event_type: kind.event_type(),
            time: t,
            payoff,
            notional,
            rate,
            accrued,
        });
    }
    Ok(events)
}
