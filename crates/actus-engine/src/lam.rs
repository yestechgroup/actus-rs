//! LAM: Linear Amortizer (ACTUS techspec section "LAM: Linear Amortizer").
//!
//! A LAM contract redeems its notional through a schedule of principal
//! redemption events `S(PRANX, PRCL, MD)`, each paying the next principal
//! redemption payment `PRNXT` (scaled by `Nsc`) and reducing `NT`, while
//! interest accrues on the interest calculation base amount `IPCB` and is
//! paid periodically. The event schedule covers `IED`, the `PR` redemption
//! series, the `IP` interest series (with the `IPCI` capitalization series
//! while `IPCED` is in the future), the optional `IPCB` base re-fixing
//! series (`IPCB = NTL` only), the `RR`/`RRF` rate reset series, the `SC`
//! scaling series, the purchase/termination pair `PRD`/`TD` and `MD`.
//!
//! Conventions implemented here, resolved against the official testbed:
//!
//! - Maturity inference (techspec LAM states table, `Md`): when the `MD`
//!   attribute is absent, maturity is the `ceil(NT / PRNXT)`-th element of
//!   the redemption schedule, i.e. the date the notional is fully redeemed
//!   (lam01, lam05); conversely a missing `PRNXT` defaults to `NT` divided
//!   by the number of redemption schedule elements including the maturity
//!   element (lam27, lam29 to lam31). The techspec's year-fraction count
//!   formula diverges from the reference implementation here; the fixtures
//!   follow the schedule element count.
//! - The `IPCB` base semantics: `NT` and `NTIED` re-fix the base amount to
//!   the current notional at every `PR` (and `IED`/`IPCI` for `NT`); `NTL`
//!   keeps the terms `IPCBA` value and re-fixes it to the notional only at
//!   the `IPCB` schedule points (lam16, lam17). The techspec `PR` row
//!   re-fixes only for `NT`, which contradicts the reference behaviour
//!   observed in lam18 (`NTIED` tracking the notional).
//! - Every state transition accrues `Y x IPNR x IPCB` into `IPAC` first
//!   (the techspec `PR` row omits the accrual line, but the reference
//!   carries it: the `PR` post-state in lam01 holds the period accrual that
//!   the same-timestamp `IP` then pays, dictionary sequence `PR` before
//!   `IP`). The redemption amount cannot exceed the remaining notional: the
//!   next redemption payment is capped at `|NT|` after each `PR` (lam25 pays
//!   a zero redemption once the notional is fully redeemed, while lam26
//!   keeps paying the unscaled `PRNXT` with a scaled payoff while notional
//!   remains).
//! - `PRD` suppresses emission of the same-timestamp events that precede it
//!   in the dictionary sequence while they still mutate the state (lam02:
//!   the `PR`/`IP` at the purchase date applied, `NT` post-purchase reflects
//!   the redemption, only `PRD` is reported), and keeps the accrued interest
//!   in `IPAC` after paying it into the price (lam18, lam21).
//! - `SC` re-fixes the scaling multipliers to `index(t) / SCCDD` per the
//!   scaling effect direction (lam25, lam26). The techspec `SC` row spells
//!   the update `(obs - SCIED) / SCIED`, which with the reference
//!   initialisation `Nsc(t0) = Isc(t0) = 1` is the same ratio relative to
//!   the deal-date index; the fixtures implement the ratio form.
//! - Rate resets follow the PAM machinery: the first redemption-cycle rate
//!   point after the status date becomes a fixed reset `RRF` applying
//!   `RRNXT` (lam14, the first testbed exercise of that path), the remaining
//!   points observe the market object with multiplier and spread. Schedule
//!   elements at maturity belong to `MD` and are not emitted separately
//!   (`PR`, `RR`, `SC`, `IPCB`).
//! - Events emitted before the initial exchange date mutate the state but
//!   are not reported (the ann09 reading; a preceding business day shift can
//!   place the emission of an anchor-date schedule element before the
//!   initial exchange while the calculation stays on the schedule date).

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{
    BusinessDayConvention, Calendar, ContractTerms, ContractType, DayCountConvention,
    EndOfMonthConvention, EventType,
};

use crate::common::{
    base_is_nt, base_tracks_notional, initial_base_amount, redemption_count, reset_rate, role_sign,
    stub_series, term_scaling_multipliers,
};
use crate::daycount::{day_count_fraction, normalize_timestamp};
use crate::engine::ContractEngine;
use crate::event::ContractEvent;
use crate::fixed_income::{
    self, interest_calculation_base_schedule, interest_schedule, principal_redemption_schedule,
    rate_reset_schedule, scales_interest, scales_notional, scaling_index_schedule, Conventions,
    Observation, RateReset, ScheduledEvent, Timing,
};
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::schedule::cycle_step;
use crate::state::{ContractState, ContractStatus};
use crate::EngineError;

/// Implementation of the LAM contract type.
#[derive(Debug, Clone, Copy, Default)]
pub struct LamEngine;

/// Schedule entry of the LAM skeleton: one event slot with its calculation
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

/// LAM event kinds, mapped onto the dictionary event types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    InitialExchange,
    PrincipalRedemption,
    InterestPayment,
    InterestCapitalization,
    InterestCalculationBaseFixing,
    RateReset,
    RateResetFixed,
    ScalingIndexFixing,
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
            Kind::ScalingIndexFixing => EventType::ScalingIndexFixing,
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

impl ContractEngine for LamEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Lam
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

/// Resolved attributes and conventions of one LAM evaluation.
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

    /// Resolves the attributes every LAM evaluation depends on, including
    /// the maturity inference and the default redemption amount.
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
        let maturity = match terms.maturity_date.map(normalize_timestamp) {
            Some(maturity) => maturity,
            None => {
                let prnxt = terms.next_principal_redemption_payment.ok_or(
                    EngineError::MissingAttribute("nextPrincipalRedemptionPayment"),
                )?;
                let redemptions = redemption_count(notional, prnxt)
                    .ok_or(EngineError::InvalidTransition(
                    "notional principal is not redeemable by the next principal redemption payment"
                        .to_string(),
                ))?;
                let steps = redemptions.saturating_sub(1);
                normalize_timestamp(cycle_step(pranx, steps, prcl, eomc)?)
            }
        };
        let next_principal_redemption = match terms.next_principal_redemption_payment {
            Some(prnxt) => prnxt,
            None => {
                let elements = stub_series(pranx, prcl, maturity, eomc, bdc, cal)?.len();
                if elements == 0 {
                    return Err(EngineError::InvalidTransition(
                        "principal redemption schedule is empty".to_string(),
                    ));
                }
                (ck(notional) / Decimal::from(elements as u64)).get()?
            }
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

    /// Builds the LAM event skeleton in deterministic (calculation time,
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
        self.scaling_index_slots(terms, &mut slots)?;
        self.interest_calculation_base_slots(terms, &mut slots)?;
        slots.sort_by_key(|slot| (slot.calc, slot.kind.priority()));
        Ok(slots)
    }

    /// The `PR` principal redemption series (techspec LAM schedule row PR):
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

    /// The `IPCI` and `IP` series (techspec LAM schedule rows IPCI and IP).
    ///
    /// Both series unroll from the interest cycle anchor `IPANX`; the `IPCI`
    /// series runs to the capitalization end date `IPCED` (the capitalization
    /// end always belongs to the schedule), and the `IP` series runs to
    /// maturity with the capitalization dates removed, so capitalization
    /// replaces interest payment while `IPCED` is in the future (lam24). The
    /// removal deduplicates on the unshifted schedule dates: under `SC*`
    /// conventions the emission dates of the two series diverge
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

    /// The `RR`/`RRF` rate reset series (techspec LAM schedule row RR).
    ///
    /// The series unrolls from `RRANX` to maturity without the maturity
    /// element; with `RRNXT` set, the first schedule point after the status
    /// date becomes a fixed reset `RRF` applying `RRNXT` instead of a market
    /// observation (lam14).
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

    /// The `SC` scaling index series (techspec LAM schedule row SC):
    /// `S(SCANX, SCCL, MD)` without the maturity element.
    fn scaling_index_slots(
        &self,
        terms: &ContractTerms,
        slots: &mut Vec<Slot>,
    ) -> Result<(), EngineError> {
        for timing in scaling_index_schedule(&self.conventions(), terms)? {
            slots.push(Slot::timed(Kind::ScalingIndexFixing, timing));
        }
        Ok(())
    }

    /// The `IPCB` interest calculation base fixing series (techspec LAM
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
    /// (techspec LAM functions table) and returns the payoff. Every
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
                state.next_principal_redemption_payment = self.next_principal_redemption;
                let (interest_scaling, notional_scaling) = term_scaling_multipliers(terms);
                state.interest_scaling_multiplier = interest_scaling;
                state.notional_scaling_multiplier = notional_scaling;
                state.interest_calculation_base_amount =
                    initial_base_amount(terms, notional, self.sgn)?;
                (ck(self.sgn) * -(ck(notional) + premium)).get()?
            }
            Kind::PrincipalRedemption => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                // A carried `PRNXT` can exceed what is outstanding (terms
                // re-issued after a partial prepayment, issue #8): the
                // redemption is capped at the remaining notional, as in
                // LAX, NAM and ANN.
                let redemption = state
                    .next_principal_redemption_payment
                    .min(state.notional_principal.abs());
                state.notional_principal =
                    (ck(state.notional_principal) - ck(self.sgn) * redemption).get()?;
                if self.base_tracks_notional {
                    state.interest_calculation_base_amount = state.notional_principal;
                }
                state.next_principal_redemption_payment =
                    redemption.min(state.notional_principal.abs());
                (ck(self.sgn) * state.notional_scaling_multiplier * redemption).get()?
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
            Kind::ScalingIndexFixing => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                let code = terms.market_object_code_of_scaling_index.as_deref().ok_or(
                    EngineError::MissingAttribute("marketObjectCodeOfScalingIndex"),
                )?;
                let observed =
                    risk.index(code, slot.calc)
                        .ok_or(EngineError::RiskFactorMissing {
                            code: code.to_string(),
                            at: slot.calc.to_string(),
                        })?;
                let deal_date_index = terms.scaling_index_at_contract_deal_date.ok_or(
                    EngineError::MissingAttribute("scalingIndexAtContractDealDate"),
                )?;
                let factor = (ck(observed) / deal_date_index).get()?;
                if scales_notional(terms.scaling_effect) {
                    state.notional_scaling_multiplier = factor;
                }
                if scales_interest(terms.scaling_effect) {
                    state.interest_scaling_multiplier = factor;
                }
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

/// Builds the pre-initial-exchange-date state (techspec LAM states table,
/// `Ipcb` row: `t0 < IED` yields a zeroed calculation base): the redemption
/// amount and scaling multipliers are already resolved from the terms, the
/// monetary and rate states stay zero until `IED`.
fn initial_state(ctx: &Context, terms: &ContractTerms) -> Result<ContractState, EngineError> {
    let mut state = ContractState::initial(terms);
    state.next_principal_redemption_payment = ctx.next_principal_redemption;
    let (interest_scaling, notional_scaling) = term_scaling_multipliers(terms);
    state.interest_scaling_multiplier = interest_scaling;
    state.notional_scaling_multiplier = notional_scaling;
    Ok(state)
}

/// Builds the states-at-t0 of a progressed contract whose `IED` precedes the
/// status date (techspec LAM states table): the notional, rate, redemption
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
    state.next_principal_redemption_payment = ctx.next_principal_redemption;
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

    #[test]
    fn principal_redemption_pays_prnxt_and_carries_the_period_accrual() {
        let terms = terms(json!({
            "contractType": "LAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-11-01T00:00:00",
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
        let events = LamEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let pr = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalRedemption)
            .expect("first PR");
        assert_eq!(pr.time, t("2013-02-01T00:00:00"));
        assert_eq!(pr.payoff, Decimal::from(500));
        assert_eq!(pr.state.notional_principal, Decimal::from(4500));
        assert_close(pr.state.accrued_interest, dec!(33.972602739726));
        let ip = events
            .iter()
            .find(|e| e.event_type == EventType::InterestPayment)
            .expect("first IP");
        assert_eq!(ip.time, t("2013-02-01T00:00:00"));
        assert_close(ip.payoff, dec!(33.972602739726));
        assert_eq!(ip.state.accrued_interest, Decimal::ZERO);
    }

    #[test]
    fn maturity_is_inferred_from_the_redemption_schedule() {
        let terms = terms(json!({
            "contractType": "LAM",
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
            "interestCalculationBase": "NT"
        }));
        let events = LamEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let maturity = events.last().expect("maturity");
        assert_eq!(maturity.event_type, EventType::Maturity);
        assert_eq!(maturity.time, t("2013-11-01T00:00:00"));
        assert_eq!(maturity.payoff, Decimal::from(500));
        assert_eq!(maturity.state.notional_principal, Decimal::ZERO);
    }

    #[test]
    fn missing_prnxt_defaults_to_notional_over_schedule_elements() {
        let terms = terms(json!({
            "contractType": "LAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-11-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-02-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT"
        }));
        let events = LamEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let pr = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalRedemption)
            .expect("first PR");
        assert_eq!(pr.payoff, Decimal::from(500));
        assert_eq!(
            pr.state.next_principal_redemption_payment,
            Decimal::from(500)
        );
    }

    #[test]
    fn scaling_fixing_rescales_redemption_and_interest_payoffs() {
        let terms = terms(json!({
            "contractType": "LAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-08-01T00:00:00",
            "notionalPrincipal": "1000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-06-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "nextPrincipalRedemptionPayment": "100",
            "cycleAnchorDateOfInterestPayment": "2013-06-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT",
            "scalingEffect": "INO",
            "marketObjectCodeOfScalingIndex": "USA.CPI",
            "scalingIndexAtContractDealDate": "100",
            "cycleAnchorDateOfScalingIndex": "2013-05-01T00:00:00",
            "cycleOfScalingIndex": "P2ML1"
        }));
        let observed =
            StateProvider::new().with_index("USA.CPI", t("2013-05-01T00:00:00"), dec!(300));
        let events = LamEngine.evaluate(&terms, &observed).expect("events");
        let sc = events
            .iter()
            .find(|e| e.event_type == EventType::ScalingIndexFixing)
            .expect("first SC");
        assert_eq!(sc.time, t("2013-05-01T00:00:00"));
        assert_eq!(sc.payoff, Decimal::ZERO);
        assert_eq!(sc.state.notional_scaling_multiplier, Decimal::from(3));
        assert_eq!(sc.state.interest_scaling_multiplier, Decimal::from(3));
        let pr = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalRedemption)
            .expect("first PR");
        assert_eq!(pr.time, t("2013-06-01T00:00:00"));
        assert_eq!(pr.payoff, Decimal::from(300));
        assert_eq!(pr.state.notional_principal, Decimal::from(900));
        let ip = events
            .iter()
            .find(|e| e.event_type == EventType::InterestPayment)
            .expect("first IP");
        assert_close(ip.payoff, dec!(99.2876712328767123287671233));
    }

    #[test]
    fn ntl_base_stays_fixed_until_the_ipcb_schedule_refixes_it() {
        let terms = terms(json!({
            "contractType": "LAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-09-15T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-02-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML1",
            "nextPrincipalRedemptionPayment": "500",
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML1",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NTL",
            "interestCalculationBaseAmount": "6000",
            "cycleAnchorDateOfInterestCalculationBase": "2013-05-01T00:00:00",
            "cycleOfInterestCalculationBase": "P2ML1"
        }));
        let events = LamEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let first_pr = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalRedemption)
            .expect("first PR");
        assert_close(first_pr.state.accrued_interest, dec!(40.7671232876712));
        let ipcb = events
            .iter()
            .find(|e| e.event_type == EventType::InterestCalculationBaseFixing)
            .expect("first IPCB");
        assert_eq!(ipcb.time, t("2013-05-01T00:00:00"));
        assert_eq!(ipcb.payoff, Decimal::ZERO);
        assert_eq!(
            ipcb.state.interest_calculation_base_amount,
            Decimal::from(3000)
        );
        let refixed_pr = events
            .iter()
            .filter(|e| e.event_type == EventType::PrincipalRedemption)
            .nth(4)
            .expect("PR at 2013-06-01");
        assert_eq!(refixed_pr.time, t("2013-06-01T00:00:00"));
        assert_close(refixed_pr.state.accrued_interest, dec!(20.383561643835616));
    }

    #[test]
    fn ntied_base_tracks_the_notional_at_principal_redemptions() {
        let terms = terms(json!({
            "contractType": "LAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-11-15T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-02-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "nextPrincipalRedemptionPayment": "500",
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NTIED",
            "interestCalculationBaseAmount": "5000"
        }));
        let events = LamEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let second_pr = events
            .iter()
            .filter(|e| e.event_type == EventType::PrincipalRedemption)
            .nth(1)
            .expect("PR at 2013-03-01");
        assert_eq!(second_pr.time, t("2013-03-01T00:00:00"));
        assert_close(second_pr.state.accrued_interest, dec!(27.6164383561644));
    }

    #[test]
    fn next_reset_rate_becomes_a_fixed_reset_before_market_resets() {
        let terms = terms(json!({
            "contractType": "LAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-11-01T00:00:00",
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
            "rateMultiplier": "1",
            "rateSpread": "0.1",
            "marketObjectCodeOfRateReset": "USD.SWP"
        }));
        let observed = StateProvider::new()
            .with_rate("USD.SWP", t("2013-07-01T00:00:00"), dec!(0.000892839506173))
            .with_rate("USD.SWP", t("2013-10-01T00:00:00"), dec!(0.000981234567901));
        let events = LamEngine.evaluate(&terms, &observed).expect("events");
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
            dec!(0.100892839506173),
        );
    }

    #[test]
    fn purchase_applies_but_suppresses_the_preceding_same_day_events() {
        let terms = terms(json!({
            "contractType": "LAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-11-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.1",
            "cycleAnchorDateOfPrincipalRedemption": "2013-02-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML1",
            "nextPrincipalRedemptionPayment": "500",
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML1",
            "purchaseDate": "2013-06-01T00:00:00",
            "priceAtPurchaseDate": "-5100",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT"
        }));
        let events = LamEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let prd = events.first().expect("purchase");
        assert_eq!(prd.event_type, EventType::Purchase);
        assert_eq!(prd.time, t("2013-06-01T00:00:00"));
        assert_eq!(prd.payoff, Decimal::from(5100));
        assert_eq!(prd.state.notional_principal, Decimal::from(2500));
        assert_eq!(prd.state.accrued_interest, Decimal::ZERO);
        assert!(!events.iter().any(|e| {
            (e.event_type == EventType::PrincipalRedemption
                || e.event_type == EventType::InterestPayment)
                && e.time == t("2013-06-01T00:00:00")
        }));
    }

    #[test]
    fn real_position_long_flips_the_notional_and_payoffs() {
        let terms = terms(json!({
            "contractType": "LAM",
            "contractRole": "RPL",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-11-01T00:00:00",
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
        let events = LamEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let ied = events.first().expect("IED");
        assert_eq!(ied.payoff, Decimal::from(5000));
        assert_eq!(ied.state.notional_principal, Decimal::from(-5000));
        let pr = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalRedemption)
            .expect("first PR");
        assert_eq!(pr.payoff, Decimal::from(-500));
        assert_eq!(pr.state.notional_principal, Decimal::from(-4500));
        let maturity = events.last().expect("MD");
        assert_eq!(maturity.payoff, Decimal::from(-500));
    }

    /// #27: the carried `accruedInterest` attribute is unsigned; the state is
    /// role-signed (as the official nam04 fixture pins for NAM).
    #[test]
    fn carried_accrued_interest_takes_the_role_sign() {
        let terms = terms(json!({
            "contractType": "LAM",
            "contractRole": "RPL",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2014-01-01T00:00:00",
            "notionalPrincipal": "1000",
            "nominalInterestRate": "0.05",
            "accruedInterest": "10",
            "cycleAnchorDateOfPrincipalRedemption": "2013-04-01T00:00:00",
            "cycleOfPrincipalRedemption": "P3ML0",
            "nextPrincipalRedemptionPayment": "250",
            "cycleAnchorDateOfInterestPayment": "2013-04-01T00:00:00",
            "cycleOfInterestPayment": "P3ML0",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT"
        }));
        let events = LamEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let ied = events
            .iter()
            .find(|e| e.event_type == EventType::InitialExchange)
            .expect("IED");
        // RPL: the unsigned attribute 10 becomes the liability-side state -10.
        assert_eq!(ied.state.accrued_interest, dec!(-10));
        let ip = events
            .iter()
            .find(|e| e.event_type == EventType::InterestPayment)
            .expect("first IP");
        assert_eq!(ip.time, t("2013-04-01T00:00:00"));
        // Carried -10 plus 90 days of 5% on the signed notional -1000.
        assert_close(
            ip.payoff,
            dec!(-10) + dec!(90) / dec!(365) * dec!(0.05) * dec!(-1000),
        );
    }

    /// A LAM re-issued mid-life (`statusDate` after `IED`, every cycle
    /// anchor left at its original date): the naive progression workflow.
    fn progressed_lam(extra: serde_json::Value) -> ContractTerms {
        let mut raw = json!({
            "contractType": "LAM",
            "contractRole": "RPA",
            "statusDate": "2013-06-15T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-11-01T00:00:00",
            "notionalPrincipal": "3000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-02-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "nextPrincipalRedemptionPayment": "500",
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "dayCountConvention": "A365",
            "interestCalculationBase": "NT"
        });
        if let (Some(base), Some(extra)) = (raw.as_object_mut(), extra.as_object()) {
            base.extend(extra.clone());
        }
        terms(raw)
    }

    #[test]
    fn progressed_terms_skip_schedule_slots_before_the_status_date() {
        let terms = progressed_lam(json!({}));
        let events = LamEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let first = events.first().expect("first event");
        assert!(first.time > t("2013-06-15T00:00:00"));
        let pr = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalRedemption)
            .expect("first PR");
        assert_eq!(pr.time, t("2013-07-01T00:00:00"));
        assert_eq!(pr.payoff, Decimal::from(500));
        assert_eq!(pr.state.notional_principal, Decimal::from(2500));
        // The accrual since the last interest payment (2013-06-01), on the
        // carried notional.
        let ip = events
            .iter()
            .find(|e| e.event_type == EventType::InterestPayment)
            .expect("first IP");
        assert_close(ip.payoff, dec!(30) / dec!(365) * dec!(0.08) * dec!(3000));
        let maturity = events.last().expect("maturity");
        assert_eq!(maturity.event_type, EventType::Maturity);
        assert_eq!(maturity.time, t("2013-11-01T00:00:00"));
        assert_eq!(maturity.state.notional_principal, Decimal::ZERO);
    }

    #[test]
    fn principal_redemption_never_exceeds_the_remaining_notional() {
        // A partial prepayment re-issued with the pre-prepayment PRNXT
        // carried verbatim: 700 outstanding against a PRNXT of 1000.
        let terms = progressed_lam(json!({
            "notionalPrincipal": "700",
            "nextPrincipalRedemptionPayment": "1000"
        }));
        let events = LamEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let prs: Vec<_> = events
            .iter()
            .filter(|e| e.event_type == EventType::PrincipalRedemption)
            .collect();
        let first = prs.first().expect("first PR");
        assert_eq!(first.payoff, Decimal::from(700));
        assert_eq!(first.state.notional_principal, Decimal::ZERO);
        for pr in &prs[1..] {
            assert_eq!(pr.payoff, Decimal::ZERO);
            assert_eq!(pr.state.notional_principal, Decimal::ZERO);
        }
        let maturity = events.last().expect("maturity");
        assert_eq!(maturity.state.notional_principal, Decimal::ZERO);
        for event in &events {
            assert!(event.state.notional_principal >= Decimal::ZERO);
        }
    }
}
