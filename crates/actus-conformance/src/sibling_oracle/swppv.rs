//! SWPPV oracle (techspec section "SWPPV: Plain Vanilla Interest Rate
//! Swap", with the SI-009 readings), for the swap's own terms (no
//! `contractStructure`).
//!
//! - Role: `RF`/`RFL` and an unset role receive the fixed leg (`+1`),
//!   `PF`/`PFL` pay it (`-1`); other roles are no swap roles.
//! - States: `Nt = R x NT` from `IED`; the floating rate `Ipnr` starts at
//!   `IPNR2` at `IED` and is reset by `RR`; the leg accruals `Ipac1 = Y x
//!   IPNR x NT` and `Ipac2 = Y x Ipnr x NT` grow between events from `Sd`.
//!   The reported accrued interest is `R x Ipac1` (SI-009), the reported
//!   rate `Ipnr`.
//! - Interest schedule: `S(s, IPCL, MD)` with `s = IPANX`, else `IED +
//!   IPCL` (the techspec row; the element at `IED` itself carries no
//!   accrual and is not an event), section 3.1 stubs, business-day
//!   shifted, the maturity included. Under `DS = D` each date emits `IPFX`
//!   paying `R x Ipac1` and then `IPFL` paying `-R x Ipac2` (SI-005,
//!   SI-009: one role sign, not the techspec's `sgn` times a signed `Nt`);
//!   otherwise one net `IP` paying `R x (Ipac1 - Ipac2)` (SI-009 keeps an
//!   unset `DS` net).
//! - Rate resets: `S(s, RRCL, MD)` with `s = RRANX`, else `IED + RRCL`
//!   (SI-037), without its terminal maturity element, or `RRANX` alone; `Ipnr = RRMLT x O(RRMO, t)
//!   + RRSP` observed at the calculation time.
//! - Section 3.4: events emit on the shifted date and calculate (accrue,
//!   observe) on the shifted date under `SC*`, the unshifted one under
//!   `CS*`. The maturity and `IED` are never shifted.
//! - `MD` pays nothing, zeroes `Nt` and the accruals and keeps `Ipnr`
//!   (the testbed's matured state; the techspec `PR` row zeroes `Ipnr`).
//! - `PRD` pays `-R x PPRD` and reports the accrual up to the purchase;
//!   events before the purchase are applied but not reported, and so are
//!   the events at the purchase time that precede `PRD` in the sequence
//!   (SI-041, the loan family's purchase window).
//! - `TD` (before the maturity) pays the unsigned `PTD` (SI-009), zeroes
//!   `Nt` and the accruals, keeps `Ipnr` and ends the contract; no `MD`
//!   follows.
//!
//! Not covered: progressed contracts (`IED` at or before `t0`), a missing
//! `IPNR2` (the engine falls back to `RRNXT`, an observation or `IPNR`), a
//! missing `IPCL`, resets on the interest dates without a reset schedule,
//! and rate caps and floors.

use chrono::NaiveDateTime;

use actus_model::{
    BusinessDayConvention, Calendar, ContractRole, ContractTerms, ContractType, DeliverySettlement,
    EndOfMonthConvention, EventType,
};

use super::{normalized, status_date, Observations, SiblingEvent};
use crate::oracle::{
    calculation_time, checked_add, checked_div, checked_mul, checked_sub, interest, money_of,
    rate_of, roll, schedule_series, year_fraction, RATE_ONE,
};

/// One scheduled slot: kind, emission and calculation time, and the
/// construction order that breaks same-sequence ties (`IPFX` before
/// `IPFL`).
#[derive(Debug, Clone, Copy)]
struct Slot {
    event_type: EventType,
    emit: NaiveDateTime,
    calc: NaiveDateTime,
    order: usize,
}

/// Evaluates an SWPPV contract given by its own terms.
///
/// # Errors
/// When the terms are not SWPPV, fall outside the oracle scope, or a reset
/// finds no observation.
#[allow(clippy::too_many_lines)]
pub fn evaluate(
    terms: &ContractTerms,
    observations: &Observations,
) -> Result<Vec<SiblingEvent>, String> {
    if terms.contract_type != ContractType::Swppv {
        return Err(format!("SWPPV oracle given {}", terms.contract_type));
    }
    if terms.contract_structure.is_some() {
        return Err("SWPPV oracle scope excludes contractStructure legs".into());
    }
    let sgn: i128 = match terms.contract_role {
        Some(ContractRole::Rf | ContractRole::Rfl) | None => 1,
        Some(ContractRole::Pf | ContractRole::Pfl) => -1,
        Some(other) => return Err(format!("{other} is no SWPPV role")),
    };
    let t0 = status_date(terms)?;
    let ied = terms
        .initial_exchange_date
        .map(normalized)
        .ok_or("initialExchangeDate required")?;
    if ied <= t0 {
        return Err("SWPPV oracle scope excludes progressed contracts".into());
    }
    let maturity = terms
        .maturity_date
        .map(normalized)
        .ok_or("maturityDate required")?;
    let notional = money_of(
        terms
            .notional_principal
            .ok_or("notionalPrincipal required")?,
    )?;
    let fixed_rate = rate_of(
        terms
            .nominal_interest_rate
            .ok_or("nominalInterestRate required")?,
    )?;
    let initial_floating = rate_of(
        terms
            .nominal_interest_rate2
            .ok_or("SWPPV oracle scope requires nominalInterestRate2")?,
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
    let delivered = terms.delivery_settlement == Some(DeliverySettlement::D);

    let mut slots: Vec<Slot> = Vec::new();
    let mut push = |event_type, emit, calc| {
        let order = slots.len();
        slots.push(Slot {
            event_type,
            emit,
            calc,
            order,
        });
    };
    push(EventType::InitialExchange, ied, ied);

    let cycle = terms
        .cycle_of_interest_payment
        .ok_or("SWPPV oracle scope requires cycleOfInterestPayment")?;
    // `s = IPANX`, else `IED + IPCL` (SI-037).
    let anchor = terms
        .cycle_anchor_date_of_interest_payment
        .map(normalized)
        .unwrap_or_else(|| roll(ied, 1, &cycle, eomc));
    let mut last_calc = None;
    for (unshifted, emit) in schedule_series(anchor, &cycle, maturity, eomc, bdc, calendar) {
        let calc = calculation_time(bdc, unshifted, emit);
        if unshifted <= ied || last_calc == Some(calc) {
            continue;
        }
        last_calc = Some(calc);
        if delivered {
            push(EventType::InterestPaymentFixedLeg, emit, calc);
            push(EventType::InterestPaymentFloatingLeg, emit, calc);
        } else {
            push(EventType::InterestPayment, emit, calc);
        }
    }

    // `s = RRANX`, else `IED + RRCL` (SI-037).
    let reset_anchor = terms
        .cycle_anchor_date_of_rate_reset
        .map(normalized)
        .or_else(|| {
            terms
                .cycle_of_rate_reset
                .map(|cycle| roll(ied, 1, &cycle, eomc))
        });
    if let Some(anchor) = reset_anchor {
        let resets = match terms.cycle_of_rate_reset {
            Some(cycle) => {
                let mut series = schedule_series(anchor, &cycle, maturity, eomc, bdc, calendar);
                // The terminal element is the maturity itself.
                series.pop();
                series
            }
            None => vec![(anchor, anchor)],
        };
        for (unshifted, emit) in resets {
            if unshifted >= ied && unshifted < maturity {
                push(
                    EventType::RateResetVariable,
                    emit,
                    calculation_time(bdc, unshifted, emit),
                );
            }
        }
    }
    let purchase = terms.purchase_date.map(normalized);
    if let Some(prd) = purchase {
        push(EventType::Purchase, prd, prd);
    }
    match terms
        .termination_date
        .map(normalized)
        .filter(|td| *td < maturity)
    {
        Some(td) => {
            slots.retain(|slot| slot.emit <= td);
            let order = slots.len();
            slots.push(Slot {
                event_type: EventType::Termination,
                emit: td,
                calc: td,
                order,
            });
        }
        None => {
            let order = slots.len();
            slots.push(Slot {
                event_type: EventType::Maturity,
                emit: maturity,
                calc: maturity,
                order,
            });
        }
    }
    slots.sort_by_key(|slot| (slot.emit, slot.event_type.priority(), slot.order));

    let multiplier = rate_of(terms.rate_multiplier.unwrap_or(rust_decimal::Decimal::ONE))?;
    let spread = rate_of(terms.rate_spread.unwrap_or_default())?;
    let mut nt: i128 = 0;
    let mut floating = initial_floating;
    let mut fixed_accrued: i128 = 0;
    let mut floating_accrued: i128 = 0;
    let mut sd = ied;
    let mut events = Vec::new();
    for slot in slots {
        if slot.event_type != EventType::InitialExchange && slot.calc > sd {
            let year = year_fraction(sd, slot.calc, dcc)?;
            fixed_accrued = checked_add(fixed_accrued, interest(year, fixed_rate, notional)?)?;
            floating_accrued = checked_add(floating_accrued, interest(year, floating, notional)?)?;
            sd = slot.calc;
        }
        let payoff = match slot.event_type {
            EventType::InitialExchange => {
                nt = checked_mul(sgn, notional)?;
                floating = initial_floating;
                sd = slot.calc;
                0
            }
            EventType::InterestPaymentFixedLeg => {
                let payoff = checked_mul(sgn, fixed_accrued)?;
                fixed_accrued = 0;
                payoff
            }
            EventType::InterestPaymentFloatingLeg => {
                let payoff = checked_mul(-sgn, floating_accrued)?;
                floating_accrued = 0;
                payoff
            }
            EventType::InterestPayment => {
                let payoff = checked_mul(sgn, checked_sub(fixed_accrued, floating_accrued)?)?;
                fixed_accrued = 0;
                floating_accrued = 0;
                payoff
            }
            EventType::RateResetVariable => {
                let code = terms
                    .market_object_code_of_rate_reset
                    .as_deref()
                    .ok_or("marketObjectCodeOfRateReset required")?;
                let observed = observations
                    .observe(code, slot.calc)
                    .ok_or_else(|| format!("{code} not observed at {}", slot.calc))?;
                floating = checked_add(
                    checked_div(checked_mul(multiplier, rate_of(observed)?)?, RATE_ONE)?,
                    spread,
                )?;
                0
            }
            EventType::Purchase => {
                let price = terms
                    .price_at_purchase_date
                    .ok_or("priceAtPurchaseDate required")?;
                checked_mul(-sgn, money_of(price)?)?
            }
            EventType::Termination => {
                let price = terms
                    .price_at_termination_date
                    .ok_or("priceAtTerminationDate required")?;
                nt = 0;
                fixed_accrued = 0;
                floating_accrued = 0;
                money_of(price)?
            }
            _ => {
                // Maturity.
                nt = 0;
                fixed_accrued = 0;
                floating_accrued = 0;
                0
            }
        };
        let before_purchase = purchase.is_some_and(|prd| {
            slot.emit < prd
                || (slot.emit == prd && slot.event_type.priority() < EventType::Purchase.priority())
        });
        if slot.emit > t0 && !before_purchase {
            events.push(SiblingEvent {
                event_type: slot.event_type,
                time: slot.emit,
                payoff,
                notional: nt,
                rate: floating,
                accrued: checked_mul(sgn, fixed_accrued)?,
            });
        }
    }
    Ok(events)
}
