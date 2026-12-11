//! CLM oracle (techspec section "CLM: Call Money", with the SI-023 and
//! SI-034 readings).
//!
//! - Terminal date `T`: `MD`, else the observed exercise notice `XD`
//!   (states table `Md` row), the call then settling at `XD + XDN`.
//! - `IPCI`: `S(IPANX, IPCL, T)` without `T` (the anchor defaults to `IED`,
//!   testbed clm12), each capitalizing `Ipac + Y Ipnr Nt` into `Nt`.
//! - `RR`/`RRF`: "Same as PAM": `S(RRANX, RRCL, T)` without `T` (anchor
//!   `IED`, the anchor alone without a cycle), the first reset after `t0`
//!   fixed at `RRNXT` when set; a reset observes the unshifted roll date.
//! - Terminal pair with `MD`: `IP` paying `Ipac + Y Ipnr Nt`, then `MD`
//!   repaying `Nt`, both calculated on the shifted and emitted on the raw
//!   maturity (SI-023). On a call: `XD` freezes the accrual, the final `IP`
//!   pays it and `STD` repays `Nt` at the settlement date; nothing accrues
//!   across the notice window, and `XD` reports the frozen `Ipac` only when
//!   it settles the same day (SI-034).
//! - Observed `AD` from `IED` to the notice accrue nothing into payoffs.
//! - Only events after `t0` and from `IED` on exist (SI-048); a progressed
//!   contract starts from `sgn NT`, `IPNR` and `sgn IPAC` at `t0` (SI-034).
//! - `IED` is a single date: never shifted (SI-048).
//!
//! Scope: no fees, no `PRD`/`TD`, a terminal date given or observed.

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{
    BusinessDayConvention, Calendar, ContractTerms, ContractType, EndOfMonthConvention, EventType,
};

use super::{add_period, normalized, role_sign, status_date, Observations, SiblingEvent};
use crate::oracle::{
    calculation_time, checked_add, checked_div, checked_mul, checked_sub, interest, money_of,
    rate_of, schedule_series, shift, year_fraction, RATE_ONE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ied,
    Ipci,
    Rr { observed_at: NaiveDateTime },
    Rrf,
    Ad,
    Ip,
    Md,
    Xd,
    Std,
}

impl Kind {
    fn event_type(self) -> EventType {
        match self {
            Kind::Ied => EventType::InitialExchange,
            Kind::Ipci => EventType::InterestCapitalization,
            Kind::Rr { .. } => EventType::RateResetVariable,
            Kind::Rrf => EventType::RateResetFixed,
            Kind::Ad => EventType::Monitoring,
            Kind::Ip => EventType::InterestPayment,
            Kind::Md => EventType::Maturity,
            Kind::Xd => EventType::Exercise,
            Kind::Std => EventType::Settlement,
        }
    }

    /// The same-time rank: the dictionary sequence, with the notice `XD`
    /// just before the final `IP` (SI-034).
    fn rank(self) -> u16 {
        match self {
            Kind::Xd => 2 * u16::from(EventType::InterestPayment.priority()) - 1,
            other => 2 * u16::from(other.event_type().priority()),
        }
    }
}

struct Slot {
    kind: Kind,
    calc: NaiveDateTime,
    emit: NaiveDateTime,
}

/// Evaluates a CLM contract.
///
/// # Errors
/// When the terms are not CLM or fall outside the oracle scope.
#[allow(clippy::too_many_lines)]
pub fn evaluate(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    if terms.contract_type != ContractType::Clm {
        return Err(format!("CLM oracle given {}", terms.contract_type));
    }
    if terms.fee_rate.is_some() || terms.purchase_date.is_some() || terms.termination_date.is_some()
    {
        return Err("CLM oracle scope excludes fees, PRD and TD".into());
    }
    let t0 = status_date(terms)?;
    let ied = normalized(terms.initial_exchange_date.ok_or("IED required")?);
    let progressed = ied <= t0;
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

    let maturity = terms.maturity_date.map(normalized);
    let (terminal, settlement) = match maturity {
        Some(md) => (md, md),
        None => {
            let notice = observations
                .events
                .iter()
                .filter(|event| event.event_type == EventType::Exercise)
                .map(|event| normalized(event.time))
                .min()
                .ok_or("CLM oracle scope needs MD or an observed XD")?;
            let xdn = terms.x_day_notice.as_deref().ok_or("xDayNotice required")?;
            (notice, add_period(terms, notice, xdn)?)
        }
    };

    let mut slots = Vec::new();
    if !progressed {
        slots.push(Slot {
            kind: Kind::Ied,
            calc: ied,
            emit: ied,
        });
    }
    if let Some(cycle) = terms.cycle_of_interest_payment {
        let anchor = terms
            .cycle_anchor_date_of_interest_payment
            .map_or(ied, normalized);
        for (t, emit) in schedule_series(anchor, &cycle, terminal, eomc, bdc, calendar) {
            let calc = calculation_time(bdc, t, emit);
            if t < terminal && calc < terminal {
                slots.push(Slot {
                    kind: Kind::Ipci,
                    calc,
                    emit,
                });
            }
        }
    }
    let reset_anchor = terms.cycle_anchor_date_of_rate_reset.map(normalized);
    let resets: Vec<(NaiveDateTime, NaiveDateTime, NaiveDateTime)> =
        match (reset_anchor, terms.cycle_of_rate_reset) {
            (anchor, Some(cycle)) => {
                let mut series =
                    schedule_series(anchor.unwrap_or(ied), &cycle, terminal, eomc, bdc, calendar);
                if series.last().is_some_and(|(_, emit)| *emit == terminal) {
                    series.pop();
                }
                series
                    .into_iter()
                    .map(|(t, emit)| (t, calculation_time(bdc, t, emit), emit))
                    .collect()
            }
            (Some(anchor), None) => vec![(anchor, anchor, anchor)],
            (None, None) => Vec::new(),
        };
    let mut fixed_pending = terms.next_reset_rate.is_some();
    for (t, calc, emit) in resets {
        if calc >= terminal {
            continue;
        }
        let kind = if fixed_pending && calc > t0 {
            fixed_pending = false;
            Kind::Rrf
        } else {
            Kind::Rr { observed_at: t }
        };
        slots.push(Slot { kind, calc, emit });
    }
    for event in &observations.events {
        let time = normalized(event.time);
        if event.event_type == EventType::Monitoring && time >= ied && time <= terminal {
            slots.push(Slot {
                kind: Kind::Ad,
                calc: time,
                emit: time,
            });
        }
    }
    match maturity {
        Some(md) => {
            let calc = calculation_time(bdc, md, shift(md, bdc, calendar));
            for kind in [Kind::Ip, Kind::Md] {
                slots.push(Slot {
                    kind,
                    calc,
                    emit: md,
                });
            }
        }
        None => {
            slots.push(Slot {
                kind: Kind::Xd,
                calc: terminal,
                emit: terminal,
            });
            for kind in [Kind::Ip, Kind::Std] {
                slots.push(Slot {
                    kind,
                    calc: settlement,
                    emit: settlement,
                });
            }
        }
    }
    slots.sort_by_key(|slot| (slot.calc, slot.kind.rank()));

    let rate_term = |value: Option<Decimal>| value.map(rate_of).transpose();
    let (period_floor, period_cap) = (rate_term(terms.period_floor)?, rate_term(terms.period_cap)?);
    let (life_floor, life_cap) = (rate_term(terms.life_floor)?, rate_term(terms.life_cap)?);
    let multiplier = rate_of(terms.rate_multiplier.unwrap_or(Decimal::ONE))?;
    let spread = rate_of(terms.rate_spread.unwrap_or_default())?;

    let (mut notional, mut rate, mut accrued) = if progressed {
        (
            sgn * nt,
            rate_of(terms.nominal_interest_rate.unwrap_or_default())?,
            sgn * money_of(terms.accrued_interest.unwrap_or_default())?,
        )
    } else {
        (0, 0, 0)
    };
    let mut status = t0;
    let mut frozen = 0i128;
    let mut events = Vec::new();
    for slot in slots {
        if slot.emit <= t0 || slot.emit < ied {
            continue;
        }
        let accrual = if matches!(slot.kind, Kind::Ip | Kind::Std) && maturity.is_none() {
            // Nothing accrues across the notice window (SI-034).
            0
        } else {
            interest(year_fraction(status, slot.calc, dcc)?, rate, notional)?
        };
        let payoff = match slot.kind {
            Kind::Ied => {
                notional = sgn * nt;
                rate = rate_of(terms.nominal_interest_rate.unwrap_or_default())?;
                accrued = 0;
                -sgn * nt
            }
            Kind::Ipci => {
                notional = checked_add(notional, checked_add(accrued, accrual)?)?;
                accrued = 0;
                0
            }
            Kind::Rr { observed_at } => {
                accrued = checked_add(accrued, accrual)?;
                let code = terms
                    .market_object_code_of_rate_reset
                    .as_deref()
                    .ok_or("marketObjectCodeOfRateReset required")?;
                let observed = rate_of(
                    observations
                        .observe(code, observed_at)
                        .ok_or_else(|| format!("{code} not observed at {observed_at}"))?,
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
            Kind::Ad => {
                accrued = checked_add(accrued, accrual)?;
                0
            }
            Kind::Xd => {
                frozen = checked_add(accrued, accrual)?;
                accrued = if settlement == terminal { frozen } else { 0 };
                0
            }
            Kind::Ip => {
                let payoff = if maturity.is_some() {
                    checked_add(accrued, accrual)?
                } else {
                    frozen
                };
                accrued = 0;
                payoff
            }
            Kind::Md | Kind::Std => {
                let payoff = notional;
                notional = 0;
                accrued = 0;
                payoff
            }
        };
        status = slot.calc;
        events.push(SiblingEvent {
            event_type: slot.kind.event_type(),
            time: slot.emit,
            payoff,
            notional,
            rate,
            accrued,
        });
    }
    events.sort_by_key(|event| {
        let rank = match event.event_type {
            EventType::Exercise => Kind::Xd.rank(),
            other => 2 * u16::from(other.priority()),
        };
        (event.time, rank)
    });
    Ok(events)
}
