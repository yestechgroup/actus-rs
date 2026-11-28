//! NAM: Negative Amortizer (ACTUS techspec section "NAM: Negative
//! Amortizer").
//!
//! A NAM contract pays a constant total periodic amount: every `PR` event
//! redeems the principal as the residual `PRNXT - IPAC` of the period
//! payment (so the same-date `IP` event pays the interest portion out of the
//! same amount), and when the period interest exceeds the payment the
//! redemption turns negative and the notional grows (true negative
//! amortization, nam17). Interest accrues on the interest calculation base
//! amount `IPCB` exactly as in LAM; the `IPCI` capitalization series runs
//! while `IPCED` is in the future and folds the accrued interest into the
//! notional (nam19, nam22), after which the contract amortizes like a LAM.
//! The event schedule covers `IED`, the `PR` redemption series, the `IP`
//! interest series (with the `IPCI` series replacing it up to `IPCED`), the
//! optional `IPCB` base re-fixing series (`IPCB = NTL` only), the `RR`/`RRF`
//! rate reset series, the purchase/termination pair `PRD`/`TD` and `MD`.
//!
//! Conventions implemented here, resolved against the official testbed:
//!
//! - The `PR` payoff and state transition (techspec NAM functions table, PR
//!   row) with the contract role mirror: the reference implementation treats
//!   an `RPL` contract as the role-signed mirror of the `RPA` economics
//!   (nam02, nam04), so with the states carrying the role sign
//!   (`Prnxt = sgn PRNXT`, `Ipac` accrued on the signed base `Ipcb =
//!   sgn NT`) the payoff is `Nsc x (Prnxt - Ipac(t+))` and the notional
//!   reduces by the payoff, `Nt(t+) = Nt(t-) - (Prnxt - Ipac(t+))`. The
//!   redemption is never capped at the remaining notional and `Prnxt` is
//!   never recalculated: nam17 pays negative redemptions while the notional
//!   grows, and nam19/nam22 keep `PRNXT + IPAC` constant at the terms amount
//!   across the capitalization.
//! - Maturity inference (techspec NAM states table, `Md`): when the `MD`
//!   attribute is absent, `n = ceil(NT / (PRNXT - NT x Y(t-, t-+PRCL) x
//!   IPNR))` redemption periods amortize the notional and maturity is the
//!   `n`-th element of the redemption schedule (the anchor itself counts as
//!   the first), i.e. the anchor rolled `n - 1` times (nam15: 2013-12-01,
//!   nam19: 2014-08-01). The year fraction uses the contract day count
//!   convention and the terms rate; the denominator is the net principal
//!   portion of the first period payment.
//! - The `IPCI` capitalization STF is LAM's: `NT += IPAC`, `IPAC` resets and
//!   the `NT` base semantics re-fixes `Ipcb` to the capitalized notional
//!   (nam19 capitalizes 236.46 accrued since `IED` into `NT = 5236.46`).
//!   Contrary to the summary in the wave handover, `PRNXT` is not
//!   recalculated from the new notional: the testbed keeps the terms amount
//!   as the total periodic payment.
//! - The initial accrued interest at `IED` is the role-signed terms value
//!   (`sgn x IPAC_attrs`, nam04 initializes `Ipac = -200` for `RPL` with
//!   `IPAC_attrs = 200`); the pre-accrual fallback from an interest anchor
//!   before `IED` accrues on the signed notional.
//! - Rate resets follow the PAM machinery: with `RRNXT` set the first
//!   redemption-cycle rate point after the status date becomes a fixed reset
//!   `RRF` applying `RRNXT` (nam13), the remaining points observe the market
//!   object with multiplier and spread. Schedule elements at maturity belong
//!   to `MD` and are not emitted separately (`PR`, `RR`, `IPCB`); the `IP`
//!   series keeps its maturity element and pays the final accrual before
//!   `MD` (nam14, nam19, nam22).

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{
    BusinessDayConvention, Calendar, ContractTerms, ContractType, DayCountConvention,
    EndOfMonthConvention, EventType,
};

use crate::common::{
    apply_principal_redemption, base_is_nt, base_tracks_notional, initial_base_amount,
    redemption_count, reset_rate, role_sign, term_scaling_multipliers,
};
use crate::daycount::{day_count_fraction, normalize_timestamp};
use crate::engine::ContractEngine;
use crate::event::ContractEvent;
use crate::fixed_income::{
    self, interest_calculation_base_schedule, interest_schedule, principal_redemption_schedule,
    rate_reset_schedule, Conventions, Observation, RateReset, ScheduledEvent, Timing,
};
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::schedule::cycle_step;
use crate::state::{ContractState, ContractStatus};
use crate::EngineError;

/// Implementation of the NAM contract type.
#[derive(Debug, Clone, Copy, Default)]
pub struct NamEngine;

/// Schedule entry of the NAM skeleton: one event slot with its calculation
/// time (accrual anchor input) and its emission time (event time).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slot {
    kind: Kind,
    calc: NaiveDateTime,
    emit: NaiveDateTime,
}

impl ScheduledEvent for Slot {
    fn event_type(&self) -> EventType {
        self.kind.event_type()
    }

    fn sequence(&self) -> u8 {
        self.kind.priority()
    }

    fn emit(&self) -> NaiveDateTime {
        self.emit
    }

    fn calc(&self) -> NaiveDateTime {
        self.calc
    }

    fn observed(observation: Observation, time: NaiveDateTime) -> Slot {
        let kind = match observation {
            Observation::Analysis => Kind::Monitoring,
            Observation::Prepayment(amount) => Kind::PrincipalPrepayment(amount),
            Observation::Penalty => Kind::PenaltyPayment,
        };
        Slot {
            kind,
            calc: time,
            emit: time,
        }
    }
}

impl Slot {
    /// A slot of `kind` at the calculation and emission times of `timing`.
    fn timed(kind: Kind, timing: Timing) -> Slot {
        Slot {
            kind,
            calc: timing.calc,
            emit: timing.emit,
        }
    }
}

/// NAM event kinds, mapped onto the dictionary event types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    InitialExchange,
    PrincipalRedemption,
    InterestPayment,
    InterestCapitalization,
    InterestCalculationBaseFixing,
    RateReset,
    RateResetFixed,
    Purchase,
    Termination,
    Monitoring,
    PrincipalPrepayment(Decimal),
    PenaltyPayment,
    Maturity,
}

impl Kind {
    /// The dictionary event type of the slot.
    fn event_type(self) -> EventType {
        match self {
            Kind::InitialExchange => EventType::InitialExchange,
            Kind::PrincipalRedemption => EventType::PrincipalRedemption,
            Kind::InterestPayment => EventType::InterestPayment,
            Kind::InterestCapitalization => EventType::InterestCapitalization,
            Kind::InterestCalculationBaseFixing => EventType::InterestCalculationBaseFixing,
            Kind::RateReset => EventType::RateResetVariable,
            Kind::RateResetFixed => EventType::RateResetFixed,
            Kind::Purchase => EventType::Purchase,
            Kind::Termination => EventType::Termination,
            Kind::Monitoring => EventType::Monitoring,
            Kind::PrincipalPrepayment(_) => EventType::PrincipalPrepayment,
            Kind::PenaltyPayment => EventType::PenalytPayment,
            Kind::Maturity => EventType::Maturity,
        }
    }

    /// The dictionary event sequence number driving same-timestamp order.
    fn priority(self) -> u8 {
        self.event_type().priority()
    }
}

/// Maps a shared rate reset element onto this engine's event kind.
fn rate_reset_kind(reset: RateReset) -> Kind {
    match reset {
        RateReset::Fixed => Kind::RateResetFixed,
        RateReset::Variable => Kind::RateReset,
    }
}

impl ContractEngine for NamEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Nam
    }

    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let ctx = Context::new(terms)?;
        fixed_income::evaluate_schedule(
            ctx.ied,
            ctx.t0,
            ctx.schedule(terms)?,
            &risk.observed_events(),
            terms,
            || progressed_initial(&ctx, terms),
            || initial_state(&ctx, terms),
            |state, slot| ctx.apply(state, slot, terms, risk),
        )
    }
}

/// Resolved attributes and conventions of one NAM evaluation.
struct Context {
    t0: NaiveDateTime,
    ied: NaiveDateTime,
    maturity: NaiveDateTime,
    dcc: DayCountConvention,
    eomc: EndOfMonthConvention,
    bdc: BusinessDayConvention,
    cal: Calendar,
    sgn: Decimal,
    next_principal_redemption: Decimal,
    base_tracks_notional: bool,
}

impl Context {
    /// The schedule conventions shared with [`crate::fixed_income`].
    fn conventions(&self) -> Conventions {
        Conventions {
            t0: self.t0,
            maturity: self.maturity,
            dcc: self.dcc,
            eomc: self.eomc,
            bdc: self.bdc,
            cal: self.cal,
        }
    }

    /// Resolves the attributes every NAM evaluation depends on, including
    /// the maturity inference from the net redemption schedule and the
    /// required next principal redemption payment (techspec NAM states
    /// table, `Prnxt`).
    fn new(terms: &ContractTerms) -> Result<Context, EngineError> {
        let ied = terms
            .initial_exchange_date
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute("initialExchangeDate"))?;
        let notional = terms
            .notional_principal
            .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?;
        let dcc = terms
            .day_count_convention
            .ok_or(EngineError::MissingAttribute("dayCountConvention"))?;
        let eomc = terms
            .end_of_month_convention
            .unwrap_or(EndOfMonthConvention::Sd);
        let bdc = terms
            .business_day_convention
            .unwrap_or(BusinessDayConvention::Nos);
        let cal = terms.calendar.unwrap_or(Calendar::Nc);
        let pranx = terms
            .cycle_anchor_date_of_principal_redemption
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute(
                "cycleAnchorDateOfPrincipalRedemption",
            ))?;
        let prcl = terms
            .cycle_of_principal_redemption
            .as_ref()
            .ok_or(EngineError::MissingAttribute("cycleOfPrincipalRedemption"))?;
        let next_principal_redemption =
            terms
                .next_principal_redemption_payment
                .ok_or(EngineError::MissingAttribute(
                    "nextPrincipalRedemptionPayment",
                ))?;
        let maturity = match terms.maturity_date.map(normalize_timestamp) {
            Some(maturity) => maturity,
            None => inferred_maturity(terms, notional, pranx, prcl, ied, dcc, eomc)?,
        };
        Ok(Context {
            t0: ContractState::initial(terms).status_date,
            ied,
            maturity,
            dcc,
            eomc,
            bdc,
            cal,
            sgn: role_sign(terms),
            next_principal_redemption,
            base_tracks_notional: base_tracks_notional(terms),
        })
    }

    /// Builds the NAM event skeleton in deterministic (calculation time,
    /// dictionary sequence) order.
    fn schedule(&self, terms: &ContractTerms) -> Result<Vec<Slot>, EngineError> {
        let mut slots = vec![
            Slot {
                kind: Kind::InitialExchange,
                calc: self.ied,
                emit: self.ied,
            },
            Slot {
                kind: Kind::Maturity,
                calc: self.maturity,
                emit: self.maturity,
            },
        ];
        if let Some(prd) = terms.purchase_date {
            slots.push(Slot {
                kind: Kind::Purchase,
                calc: prd,
                emit: prd,
            });
        }
        if let Some(td) = terms.termination_date {
            slots.push(Slot {
                kind: Kind::Termination,
                calc: td,
                emit: td,
            });
        }
        self.principal_redemption_slots(terms, &mut slots)?;
        if terms.nominal_interest_rate.is_some() {
            self.interest_slots(terms, &mut slots)?;
            self.rate_reset_slots(terms, &mut slots)?;
        }
        self.interest_calculation_base_slots(terms, &mut slots)?;
        slots.sort_by_key(|slot| (slot.calc, slot.kind.priority()));
        Ok(slots)
    }

    /// The `PR` principal redemption series (techspec NAM schedule row PR):
    /// `S(PRANX, PRCL, MD)` without the maturity element, which the
    /// maturity event supersedes.
    fn principal_redemption_slots(
        &self,
        terms: &ContractTerms,
        slots: &mut Vec<Slot>,
    ) -> Result<(), EngineError> {
        for timing in principal_redemption_schedule(&self.conventions(), terms)? {
            slots.push(Slot::timed(Kind::PrincipalRedemption, timing));
        }
        Ok(())
    }

    /// The `IPCI` and `IP` series (techspec NAM schedule rows IPCI and IP).
    ///
    /// Both series unroll from the interest cycle anchor `IPANX`; the `IPCI`
    /// series runs to the capitalization end date `IPCED` (the capitalization
    /// end always belongs to the schedule, even when it precedes the
    /// interest anchor: nam19 capitalizes at `IPCED` alone), and the `IP`
    /// series runs to maturity with the capitalization dates removed, so
    /// capitalization replaces interest payment while `IPCED` is in the
    /// future. The removal deduplicates on the unshifted schedule dates:
    /// under `SC*` conventions the emission dates of the two series diverge
    /// independently, so only the unshifted dates identify the shared
    /// schedule points.
    fn interest_slots(
        &self,
        terms: &ContractTerms,
        slots: &mut Vec<Slot>,
    ) -> Result<(), EngineError> {
        let schedule = interest_schedule(&self.conventions(), terms)?;
        for timing in schedule.capitalization {
            slots.push(Slot::timed(Kind::InterestCapitalization, timing));
        }
        for timing in schedule.payment {
            slots.push(Slot::timed(Kind::InterestPayment, timing));
        }
        Ok(())
    }

    /// The `RR`/`RRF` rate reset series (techspec NAM schedule row RR).
    ///
    /// The series unrolls from `RRANX` to maturity without the maturity
    /// element; with `RRNXT` set, the first schedule point after the status
    /// date becomes a fixed reset `RRF` applying `RRNXT` instead of a market
    /// observation (nam13).
    fn rate_reset_slots(
        &self,
        terms: &ContractTerms,
        slots: &mut Vec<Slot>,
    ) -> Result<(), EngineError> {
        for (reset, timing) in rate_reset_schedule(&self.conventions(), terms)? {
            slots.push(Slot::timed(rate_reset_kind(reset), timing));
        }
        Ok(())
    }

    /// The `IPCB` interest calculation base fixing series (techspec NAM
    /// schedule row IPCB): defined only for `IPCB = NTL`, unrolled from
    /// `IPCBANX` to maturity without the maturity element.
    fn interest_calculation_base_slots(
        &self,
        terms: &ContractTerms,
        slots: &mut Vec<Slot>,
    ) -> Result<(), EngineError> {
        for timing in interest_calculation_base_schedule(&self.conventions(), terms)? {
            slots.push(Slot::timed(Kind::InterestCalculationBaseFixing, timing));
        }
        Ok(())
    }

    /// Applies the state transition and payoff function of one slot
    /// (techspec NAM functions table) and returns the payoff. Every
    /// transition first accrues `Y x IPNR x IPCB` into `IPAC`.
    fn apply(
        &self,
        state: &mut ContractState,
        slot: Slot,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Decimal, EngineError> {
        let yf = day_count_fraction(state.status_date, slot.calc, self.dcc)?;
        let accrual =
            (ck(yf) * state.nominal_interest_rate * state.interest_calculation_base_amount)
                .get()?;
        let payoff = match slot.kind {
            Kind::InitialExchange => {
                let notional = terms
                    .notional_principal
                    .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?;
                let premium = terms.premium_discount_at_ied.unwrap_or(Decimal::ZERO);
                state.notional_principal = (ck(self.sgn) * notional).get()?;
                state.nominal_interest_rate = terms.nominal_interest_rate.unwrap_or(Decimal::ZERO);
                state.accrued_interest =
                    fixed_income::initial_accrued(terms, state, slot.calc, self.dcc, self.sgn)?;
                state.next_principal_redemption_payment =
                    (ck(self.sgn) * self.next_principal_redemption).get()?;
                let (interest_scaling, notional_scaling) = term_scaling_multipliers(terms);
                state.interest_scaling_multiplier = interest_scaling;
                state.notional_scaling_multiplier = notional_scaling;
                state.interest_calculation_base_amount =
                    initial_base_amount(terms, notional, self.sgn)?;
                (ck(self.sgn) * -(ck(notional) + premium)).get()?
            }
            Kind::PrincipalRedemption => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                apply_principal_redemption(state, self.base_tracks_notional)?
            }
            Kind::InterestPayment => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                let payoff =
                    (ck(state.interest_scaling_multiplier) * state.accrued_interest).get()?;
                state.accrued_interest = Decimal::ZERO;
                state.last_interest_payment_date = Some(slot.calc);
                payoff
            }
            Kind::InterestCapitalization => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                state.notional_principal =
                    (ck(state.notional_principal) + state.accrued_interest).get()?;
                state.accrued_interest = Decimal::ZERO;
                if base_is_nt(terms) {
                    state.interest_calculation_base_amount = state.notional_principal;
                }
                Decimal::ZERO
            }
            Kind::InterestCalculationBaseFixing => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                state.interest_calculation_base_amount = state.notional_principal;
                Decimal::ZERO
            }
            Kind::RateReset => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                let code = terms
                    .market_object_code_of_rate_reset
                    .as_deref()
                    .ok_or(EngineError::MissingAttribute("marketObjectCodeOfRateReset"))?;
                let observed =
                    risk.rate(code, slot.calc)
                        .ok_or(EngineError::RiskFactorMissing {
                            code: code.to_string(),
                            at: slot.calc.to_string(),
                        })?;
                state.nominal_interest_rate = reset_rate(
                    terms,
                    state.nominal_interest_rate,
                    observed,
                    terms.rate_spread.unwrap_or(Decimal::ZERO),
                )?;
                Decimal::ZERO
            }
            Kind::RateResetFixed => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                state.nominal_interest_rate = terms
                    .next_reset_rate
                    .ok_or(EngineError::MissingAttribute("nextResetRate"))?;
                Decimal::ZERO
            }
            Kind::Purchase => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                let price = terms
                    .price_at_purchase_date
                    .ok_or(EngineError::MissingAttribute("priceAtPurchaseDate"))?;
                (ck(self.sgn) * -(ck(price) + state.accrued_interest)).get()?
            }
            Kind::Termination => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                let price = terms
                    .price_at_termination_date
                    .ok_or(EngineError::MissingAttribute("priceAtTerminationDate"))?;
                let payoff = (ck(self.sgn) * (ck(price) + state.accrued_interest)).get()?;
                state.notional_principal = Decimal::ZERO;
                state.accrued_interest = Decimal::ZERO;
                state.fee_accrued = Decimal::ZERO;
                state.interest_calculation_base_amount = Decimal::ZERO;
                state.contract_status = ContractStatus::Terminated;
                payoff
            }
            Kind::Monitoring => fixed_income::apply_analysis(state, accrual)?,
            Kind::PenaltyPayment => {
                fixed_income::apply_penalty(state, accrual, yf, self.sgn, terms, risk, slot.calc)?
            }
            Kind::PrincipalPrepayment(amount) => {
                let before = state.notional_principal;
                let payoff = fixed_income::apply_prepayment(
                    state,
                    accrual,
                    amount,
                    self.sgn,
                    self.base_tracks_notional,
                )?;
                fixed_income::rescale_redemption(state, before, terms)?;
                payoff
            }
            Kind::Maturity => {
                let payoff = (ck(state.notional_scaling_multiplier) * state.notional_principal
                    + ck(state.interest_scaling_multiplier) * state.accrued_interest
                    + state.fee_accrued)
                    .get()?;
                state.notional_principal = Decimal::ZERO;
                state.accrued_interest = Decimal::ZERO;
                state.fee_accrued = Decimal::ZERO;
                state.interest_calculation_base_amount = Decimal::ZERO;
                state.contract_status = ContractStatus::Matured;
                payoff
            }
        };
        state.status_date = slot.calc;
        Ok(payoff)
    }
}

/// The maturity inferred from the net redemption schedule when the `MD`
/// attribute is absent (techspec NAM states table, `Md`).
///
/// The anchor of the redemption schedule (`t-`) rolled `n - 1` times by the
/// redemption cycle, with `n = ceil(NT / (PRNXT - NT x Y(t-, t-+PRCL) x
/// IPNR))`: the denominator is the net principal portion of one period
/// payment, i.e. the payment minus one period of interest on the notional.
/// The anchor fallback chain uses `PRANX` when at or after the status date
/// and the first redemption roll after `IED` otherwise.
fn inferred_maturity(
    terms: &ContractTerms,
    notional: Decimal,
    pranx: NaiveDateTime,
    prcl: &actus_model::Cycle,
    ied: NaiveDateTime,
    dcc: DayCountConvention,
    eomc: EndOfMonthConvention,
) -> Result<NaiveDateTime, EngineError> {
    let prnxt = terms
        .next_principal_redemption_payment
        .ok_or(EngineError::MissingAttribute(
            "nextPrincipalRedemptionPayment",
        ))?;
    let t0 = ContractState::initial(terms).status_date;
    let t_minus = if pranx >= t0 {
        pranx
    } else {
        normalize_timestamp(cycle_step(ied, 1, prcl, eomc)?)
    };
    let period_end = normalize_timestamp(cycle_step(t_minus, 1, prcl, eomc)?);
    let yf = day_count_fraction(t_minus, period_end, dcc)?;
    let period_interest =
        (ck(notional) * yf * terms.nominal_interest_rate.unwrap_or(Decimal::ZERO)).get()?;
    let net_redemption = (ck(prnxt) - period_interest).get()?;
    if net_redemption <= Decimal::ZERO {
        return Err(EngineError::InvalidTransition(
            "notional principal is not redeemable: the period interest exhausts the payment"
                .to_string(),
        ));
    }
    let redemptions =
        redemption_count(notional, net_redemption).ok_or(EngineError::InvalidTransition(
            "notional principal is not redeemable by the net redemption amount".to_string(),
        ))?;
    let steps = redemptions.saturating_sub(1);
    Ok(normalize_timestamp(cycle_step(pranx, steps, prcl, eomc)?))
}

/// Builds the pre-initial-exchange-date state (techspec NAM states table,
/// `Ipcb` row: `t0 < IED` yields a zeroed calculation base): the redemption
/// amount (role signed) and scaling multipliers are already resolved from
/// the terms, the monetary and rate states stay zero until `IED`.
fn initial_state(ctx: &Context, terms: &ContractTerms) -> Result<ContractState, EngineError> {
    let mut state = ContractState::initial(terms);
    state.next_principal_redemption_payment =
        (ck(ctx.sgn) * ctx.next_principal_redemption).get()?;
    let (interest_scaling, notional_scaling) = term_scaling_multipliers(terms);
    state.interest_scaling_multiplier = interest_scaling;
    state.notional_scaling_multiplier = notional_scaling;
    Ok(state)
}

/// Builds the states-at-t0 of a progressed contract whose `IED` precedes the
/// status date (techspec NAM states table): the notional, rate, redemption
/// amount and calculation base are live, the scaling multipliers come from
/// the terms, and the accrued interest accrues from the last interest
/// schedule point before the status date or is taken from the terms when
/// carried.
fn progressed_initial(ctx: &Context, terms: &ContractTerms) -> Result<ContractState, EngineError> {
    let mut state = ContractState::initial(terms);
    let notional = terms
        .notional_principal
        .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?;
    state.notional_principal = (ck(ctx.sgn) * notional).get()?;
    state.nominal_interest_rate = terms.nominal_interest_rate.unwrap_or(Decimal::ZERO);
    state.next_principal_redemption_payment =
        (ck(ctx.sgn) * ctx.next_principal_redemption).get()?;
    let (interest_scaling, notional_scaling) = term_scaling_multipliers(terms);
    state.interest_scaling_multiplier = interest_scaling;
    state.notional_scaling_multiplier = notional_scaling;
    state.interest_calculation_base_amount = initial_base_amount(terms, notional, ctx.sgn)?;
    state.accrued_interest = match terms.nominal_interest_rate {
        None => Decimal::ZERO,
        Some(_) => match terms.accrued_interest {
            Some(accrued) => (ck(ctx.sgn) * accrued).get()?,
            None => fixed_income::progressed_accrued(
                &ctx.conventions(),
                terms,
                state.interest_calculation_base_amount,
            )?
            .unwrap_or(Decimal::ZERO),
        },
    };
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::StateProvider;
    use chrono::NaiveDateTime;
    use rust_decimal_macros::dec;
    use serde_json::json;

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    fn assert_close(actual: Decimal, expected: Decimal) {
        let tolerance = dec!(0.0000000001);
        assert!(
            (actual - expected).abs() < tolerance,
            "actual {actual} vs expected {expected}"
        );
    }

    fn nam19_risk() -> StateProvider {
        StateProvider::new()
            .with_rate(
                "LIBOR_USD",
                t("2013-04-01T00:00:00"),
                dec!(0.0105679012345679),
            )
            .with_rate(
                "LIBOR_USD",
                t("2013-07-01T00:00:00"),
                dec!(0.0116790123456790),
            )
            .with_rate(
                "LIBOR_USD",
                t("2013-10-01T00:00:00"),
                dec!(0.0127901234567901),
            )
            .with_rate(
                "LIBOR_USD",
                t("2014-01-01T00:00:00"),
                dec!(0.0139012345679012),
            )
            .with_rate(
                "LIBOR_USD",
                t("2014-04-01T00:00:00"),
                dec!(0.0150123456790123),
            )
            .with_rate(
                "LIBOR_USD",
                t("2014-07-01T00:00:00"),
                dec!(0.0161234567901234),
            )
            .with_rate(
                "LIBOR_USD",
                t("2014-10-01T00:00:00"),
                dec!(0.0172345679012345),
            )
    }

    #[test]
    fn principal_redemption_pays_the_net_principal_portion() {
        let terms = terms(json!({
            "contractType": "NAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-12-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-02-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "nextPrincipalRedemptionPayment": "500",
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT"
        }));
        let events = NamEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let pr = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalRedemption)
            .expect("first PR");
        assert_eq!(pr.time, t("2013-02-01T00:00:00"));
        assert_close(pr.payoff, dec!(466.0273972602740));
        assert_close(pr.state.notional_principal, dec!(4533.9726027397260));
        assert_close(pr.state.accrued_interest, dec!(33.9726027397260));
        assert_eq!(
            pr.state.next_principal_redemption_payment,
            Decimal::from(500)
        );
        let ip = events
            .iter()
            .find(|e| e.event_type == EventType::InterestPayment)
            .expect("first IP");
        assert_close(ip.payoff, dec!(33.9726027397260));
        assert_eq!(ip.state.accrued_interest, Decimal::ZERO);
    }

    #[test]
    fn payment_shortfall_amortizes_negatively() {
        let terms = terms(json!({
            "contractType": "NAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2016-01-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-02-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "nextPrincipalRedemptionPayment": "40",
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT",
            "cycleAnchorDateOfRateReset": "2014-04-01T00:00:00",
            "cycleOfRateReset": "P3ML1",
            "rateSpread": "0.12",
            "marketObjectCodeOfRateReset": "LIBOR_USD"
        }));
        let risk = StateProvider::new()
            .with_rate(
                "LIBOR_USD",
                t("2014-04-01T00:00:00"),
                dec!(0.0150123456790123),
            )
            .with_rate(
                "LIBOR_USD",
                t("2014-07-01T00:00:00"),
                dec!(0.0161234567901234),
            )
            .with_rate(
                "LIBOR_USD",
                t("2014-10-01T00:00:00"),
                dec!(0.0172345679012345),
            )
            .with_rate(
                "LIBOR_USD",
                t("2015-01-01T00:00:00"),
                dec!(0.0183456790123456),
            )
            .with_rate(
                "LIBOR_USD",
                t("2015-04-01T00:00:00"),
                dec!(0.0194567901234568),
            )
            .with_rate(
                "LIBOR_USD",
                t("2015-07-01T00:00:00"),
                dec!(0.0205679012345678),
            )
            .with_rate(
                "LIBOR_USD",
                t("2015-10-01T00:00:00"),
                dec!(0.0216790123456790),
            );
        let events = NamEngine.evaluate(&terms, &risk).expect("events");
        let pr = events
            .iter()
            .rev()
            .find(|e| e.event_type == EventType::PrincipalRedemption)
            .expect("last PR");
        assert_eq!(pr.time, t("2015-12-01T00:00:00"));
        assert_close(pr.payoff, dec!(-21.0037048092));
        assert_close(pr.state.notional_principal, dec!(5259.6888816489));
    }

    #[test]
    fn capitalization_folds_accrued_interest_into_the_notional() {
        let terms = terms(json!({
            "contractType": "NAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-10-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML1",
            "nextPrincipalRedemptionPayment": "500",
            "cycleAnchorDateOfInterestPayment": "2013-10-01T00:00:00",
            "cycleOfInterestPayment": "P1ML1",
            "capitalizationEndDate": "2013-07-01T00:00:00",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT",
            "cycleAnchorDateOfRateReset": "2013-04-01T00:00:00",
            "cycleOfRateReset": "P3ML1",
            "rateSpread": "0.10",
            "marketObjectCodeOfRateReset": "LIBOR_USD"
        }));
        let events = NamEngine.evaluate(&terms, &nam19_risk()).expect("events");
        let ipcis: Vec<&ContractEvent> = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestCapitalization)
            .collect();
        assert_eq!(ipcis.len(), 1);
        assert_eq!(ipcis[0].time, t("2013-07-01T00:00:00"));
        assert_close(ipcis[0].state.notional_principal, dec!(5236.4613563335));
        assert_eq!(ipcis[0].state.accrued_interest, Decimal::ZERO);
        let pr = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalRedemption)
            .expect("first PR after capitalization");
        assert_eq!(pr.time, t("2013-10-01T00:00:00"));
        assert_close(pr.state.accrued_interest, dec!(147.402357771153));
        assert_close(pr.payoff, dec!(352.597642228847));
        assert_eq!(
            pr.state.next_principal_redemption_payment,
            Decimal::from(500)
        );
    }

    #[test]
    fn capitalization_end_replaces_interest_until_ipced() {
        let terms = terms(json!({
            "contractType": "NAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2014-09-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-10-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "nextPrincipalRedemptionPayment": "500",
            "cycleAnchorDateOfInterestPayment": "2013-09-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "capitalizationEndDate": "2013-09-01T00:00:00",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT",
            "cycleAnchorDateOfRateReset": "2013-04-01T00:00:00",
            "cycleOfRateReset": "P3ML1",
            "rateSpread": "0.10",
            "marketObjectCodeOfRateReset": "LIBOR_USD"
        }));
        let events = NamEngine.evaluate(&terms, &nam19_risk()).expect("events");
        assert_eq!(
            events
                .iter()
                .find(|e| e.event_type == EventType::InterestCapitalization)
                .expect("IPCI")
                .time,
            t("2013-09-01T00:00:00")
        );
        assert!(!events
            .iter()
            .any(|e| e.event_type == EventType::InterestPayment
                && e.time == t("2013-09-01T00:00:00")));
        let first_ip = events
            .iter()
            .find(|e| e.event_type == EventType::InterestPayment)
            .expect("first IP after capitalization");
        assert_eq!(first_ip.time, t("2013-10-01T00:00:00"));
        let ipcis: Vec<NaiveDateTime> = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestCapitalization)
            .map(|e| e.time)
            .collect();
        assert_eq!(ipcis.len(), 1);
    }

    #[test]
    fn maturity_is_inferred_from_the_net_redemption_schedule() {
        let terms = terms(json!({
            "contractType": "NAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-10-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML1",
            "nextPrincipalRedemptionPayment": "500",
            "cycleAnchorDateOfInterestPayment": "2013-10-01T00:00:00",
            "cycleOfInterestPayment": "P1ML1",
            "capitalizationEndDate": "2013-07-01T00:00:00",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT",
            "cycleAnchorDateOfRateReset": "2013-04-01T00:00:00",
            "cycleOfRateReset": "P3ML1",
            "rateSpread": "0.10",
            "marketObjectCodeOfRateReset": "LIBOR_USD"
        }));
        let events = NamEngine.evaluate(&terms, &nam19_risk()).expect("events");
        let maturity = events.last().expect("maturity");
        assert_eq!(maturity.event_type, EventType::Maturity);
        assert_eq!(maturity.time, t("2014-08-01T00:00:00"));
        let ip = events
            .iter()
            .rev()
            .find(|e| e.event_type == EventType::InterestPayment)
            .expect("final IP");
        assert_eq!(ip.time, t("2014-08-01T00:00:00"));
        assert_close(ip.payoff, dec!(6.326348387518158));
        assert_close(maturity.payoff, dec!(641.4522304807997));
    }

    #[test]
    fn maturity_inference_uses_the_period_interest_on_the_notional() {
        let terms = terms(json!({
            "contractType": "NAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-02-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "nextPrincipalRedemptionPayment": "500",
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NTL",
            "interestCalculationBaseAmount": "5000",
            "cycleAnchorDateOfInterestCalculationBase": "2013-05-01T00:00:00",
            "cycleOfInterestCalculationBase": "P2ML1",
            "cycleAnchorDateOfRateReset": "2013-04-01T00:00:00",
            "cycleOfRateReset": "P3ML1",
            "rateSpread": "0.10",
            "marketObjectCodeOfRateReset": "LIBOR_USD"
        }));
        let events = NamEngine.evaluate(&terms, &nam19_risk()).expect("events");
        let maturity = events.last().expect("maturity");
        assert_eq!(maturity.event_type, EventType::Maturity);
        assert_eq!(maturity.time, t("2013-12-01T00:00:00"));
        assert_close(maturity.payoff, dec!(267.276508843091));
    }

    #[test]
    fn role_long_mirror_flips_initial_accrued_and_redemptions() {
        let terms = terms(json!({
            "contractType": "NAM",
            "contractRole": "RPL",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2016-01-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "accruedInterest": "200",
            "cycleAnchorDateOfPrincipalRedemption": "2013-04-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "nextPrincipalRedemptionPayment": "500",
            "cycleAnchorDateOfInterestPayment": "2013-04-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT",
            "terminationDate": "2013-12-15T00:00:00",
            "priceAtTerminationDate": "1800",
            "cycleAnchorDateOfRateReset": "2013-04-01T00:00:00",
            "cycleOfRateReset": "P3ML1",
            "rateSpread": "0.10",
            "marketObjectCodeOfRateReset": "LIBOR_USD"
        }));
        let risk = StateProvider::new()
            .with_rate("LIBOR_USD", t("2013-04-01T00:00:00"), Decimal::ZERO)
            .with_rate(
                "LIBOR_USD",
                t("2013-07-01T00:00:00"),
                dec!(0.0116790123456790),
            )
            .with_rate(
                "LIBOR_USD",
                t("2013-10-01T00:00:00"),
                dec!(0.0127901234567901),
            );
        let events = NamEngine.evaluate(&terms, &risk).expect("events");
        let ied = events.first().expect("IED");
        assert_eq!(ied.payoff, Decimal::from(5000));
        assert_eq!(ied.state.notional_principal, Decimal::from(-5000));
        assert_eq!(ied.state.accrued_interest, Decimal::from(-200));
        let pr = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalRedemption)
            .expect("first PR");
        assert_close(pr.payoff, dec!(-201.369863013699));
        assert_close(pr.state.notional_principal, dec!(-4798.630136986301));
        let td = events.last().expect("termination");
        assert_eq!(td.event_type, EventType::Termination);
        assert_close(td.payoff, dec!(-1795.575842425654));
        assert_eq!(td.state.notional_principal, Decimal::ZERO);
    }

    #[test]
    fn next_reset_rate_becomes_a_fixed_reset_before_market_resets() {
        let terms = terms(json!({
            "contractType": "NAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-12-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-02-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "nextPrincipalRedemptionPayment": "500",
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT",
            "cycleAnchorDateOfRateReset": "2013-04-01T00:00:00",
            "cycleOfRateReset": "P3ML1",
            "nextResetRate": "0.06",
            "rateSpread": "0.10",
            "marketObjectCodeOfRateReset": "LIBOR_USD"
        }));
        let risk = StateProvider::new()
            .with_rate(
                "LIBOR_USD",
                t("2013-04-01T00:00:00"),
                dec!(0.0105679012345679),
            )
            .with_rate(
                "LIBOR_USD",
                t("2013-07-01T00:00:00"),
                dec!(0.011654320987605),
            )
            .with_rate(
                "LIBOR_USD",
                t("2013-10-01T00:00:00"),
                dec!(0.012765432098765),
            );
        let events = NamEngine.evaluate(&terms, &risk).expect("events");
        let fixed = events
            .iter()
            .find(|e| e.event_type == EventType::RateResetFixed)
            .expect("RRF");
        assert_eq!(fixed.time, t("2013-04-01T00:00:00"));
        assert_eq!(fixed.state.nominal_interest_rate, dec!(0.06));
        let variable = events
            .iter()
            .find(|e| e.event_type == EventType::RateResetVariable)
            .expect("first RR");
        assert_eq!(variable.time, t("2013-07-01T00:00:00"));
        assert_close(
            variable.state.nominal_interest_rate,
            dec!(0.111654320987605),
        );
    }
}
