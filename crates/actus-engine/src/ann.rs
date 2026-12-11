//! ANN: Annuity (ACTUS techspec section "ANN: Annuity").
//!
//! An ANN contract pays a constant total periodic amount: every `PR` event
//! redeems the principal as the residual `PRNXT - IPAC` of the period
//! payment (the NAM payoff, techspec `pof/stf PR NAM`) while the same-date
//! `IP` event pays the interest portion out of the same amount. When the
//! `PRNXT` attribute is absent the annuity amount is derived from the
//! contract itself (the techspec states table leaves the `Prnxt(t0)` formula
//! as a `todo`; the closed form below is reverse-engineered from the
//! official testbed and validated on all 20 PRNXT-less fixtures). The
//! annuity is recalculated by the principal fixing events `PRF` that the
//! reference schedules one day before the first redemption and after every
//! rate reset, so variable-rate contracts re-dimension their payment at
//! each `RR` (ann15, ann16, ann24, ann25).
//!
//! The amortization date attribute `AD` bounds the annuity: the payment
//! stream is dimensioned to fully amortize the notional at `AD`, while the
//! contract events are cut at maturity `MD` — with both attributes present
//! and `MD < AD` the contract matures early paying the remaining notional
//! as a balloon (ann12). With `MD` absent, `AD` is the maturity.
//!
//! Conventions implemented here, resolved against the official testbed:
//!
//! - The annuity amount at a recalculation time `s` (techspec `A(s, T, n, a,
//!   r)` section "Annuity Amount Function", with the accrued-interest term
//!   resolved to zero because the interest portion is paid separately by the
//!   same-date `IP` event):
//!   `PRNXT = NT(s) / sum_i Q(u_i)^-1`, where the payment times `u_1..u_m`
//!   are the remaining PR schedule elements after `s` (the schedule
//!   `S(PRANX, PRCL, T*)` with `T* = AD` when present, else `MD`),
//!   `Q(u_i) = prod_{j<i} (1 + r x Y(u_j, u_{j+1}))` accumulates the
//!   per-period simple-interest growth, and the chain starts one full cycle
//!   before `u_1` (floored at `IED`), so the first payment is discounted by
//!   exactly one period of growth (ann01: 434.866594118346; ann09: the
//!   zero-length first period leaves the leading weight at 1,
//!   400.071084163282). The rate is the one in effect at `s` — after the
//!   same-date `RR`/`RRF` — applied flat to all remaining periods: future
//!   resets are not anticipated (the ann15 fixing at 2013-02-28 fixes
//!   472.772962 at 8% although the April reset is already scheduled).
//! - Maturity inference (techspec ANN states table `Md`, "Same as NAM"):
//!   with `MD` and `AD` absent, `n = ceil(NT / PRNXT)` redemption periods
//!   amortize the notional and maturity is the shifted `n`-th element of
//!   the redemption schedule (ann11: 2013-09-01, ann28: 2013-09-02, the
//!   `SCF` shift of the Saturday roll). The element count form is shared
//!   with LAM; the NAM net-redemption count is indistinguishable on the
//!   fixtures but the shifted emission date requires the redemption
//!   schedule's own times.
//! - The `PRF` schedule exists only when `PRNXT` is absent: one fixing one
//!   day before the first redemption emission (ann23: 2013-01-31) plus one
//!   at every rate reset date, evaluated after the reset (ann15). A fixing
//!   before `IED` mutates the state but is not reported (ann09: the
//!   2012-12-31 fixing); it resolves `PRNXT` from the attribute notional
//!   and rate because the exchange has not happened yet. A fixing before
//!   `PRD` is suppressed by the purchase window like any earlier event
//!   (ann18). `PRF` pays zero and accrues interest like any other event.
//! - Same-timestamp ordering places the fixing after the rate reset (see
//!   [`crate::event::sequence_rank`]), so the recalculated payment uses the
//!   rate the reset has just set.
//! - The `PR` payoff/state transition, `IED`, `IP`, `IPCI`, `IPCB`, `RR`,
//!   `RRF`, `SC` (SI-016), `FP` (SI-021), `PRD`, `TD` and `MD` rows follow
//!   the NAM/LAM machinery; the `PR` row is extracted to
//!   [`crate::common::apply_principal_redemption`].
//!   Schedule elements at maturity belong to `MD` and are not emitted
//!   separately (`PR`, `RR`); the `IP` series keeps its maturity element
//!   and pays the final accrual before `MD` (ann01, ann14).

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
use crate::event::{sequence_rank, ContractEvent};
use crate::fixed_income::{
    self, interest_calculation_base_schedule, interest_schedule, principal_redemption_schedule,
    rate_reset_schedule, scaling_index_schedule, Conventions, Observation, ObservedKind, RateReset,
    ScheduledEvent, Timing,
};
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::schedule::{cycle_step, generate_schedule, shift_business_day};
use crate::state::{ContractState, ContractStatus};
use crate::EngineError;

/// Implementation of the ANN contract type.
#[derive(Debug, Clone, Copy, Default)]
pub struct AnnEngine;

/// Schedule entry of the ANN skeleton: one event slot with its calculation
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
        self.kind.rank()
    }

    fn emit(&self) -> NaiveDateTime {
        self.emit
    }

    fn calc(&self) -> NaiveDateTime {
        self.calc
    }

    fn observed(observation: Observation, time: NaiveDateTime) -> Slot {
        let kind = Kind::from_observation(observation);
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

/// ANN event kinds, mapped onto the dictionary event types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    InitialExchange,
    FeePayment,
    PrincipalRedemption,
    PrincipalFixing,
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
    CreditEvent,
    Maturity,
}

impl ObservedKind for Kind {
    const MONITORING: Kind = Kind::Monitoring;
    const PENALTY_PAYMENT: Kind = Kind::PenaltyPayment;
    const CREDIT_EVENT: Kind = Kind::CreditEvent;

    fn principal_prepayment(amount: Decimal) -> Kind {
        Kind::PrincipalPrepayment(amount)
    }
}

impl Kind {
    /// The dictionary event type of the slot.
    fn event_type(self) -> EventType {
        match self {
            Kind::InitialExchange => EventType::InitialExchange,
            Kind::FeePayment => EventType::FeePayment,
            Kind::PrincipalRedemption => EventType::PrincipalRedemption,
            Kind::PrincipalFixing => EventType::PrincipalPaymentAmountFixing,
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
            Kind::CreditEvent => EventType::CreditEvent,
            Kind::Maturity => EventType::Maturity,
        }
    }

    /// The effective dictionary event sequence number driving same-timestamp
    /// order.
    fn rank(self) -> u8 {
        sequence_rank(self.event_type())
    }
}

/// Maps a shared rate reset element onto this engine's event kind.
fn rate_reset_kind(reset: RateReset) -> Kind {
    match reset {
        RateReset::Fixed => Kind::RateResetFixed,
        RateReset::Variable => Kind::RateReset,
    }
}

impl ContractEngine for AnnEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Ann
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
            risk,
            terms,
            fixed_income::Fees::new(&ctx.conventions(), ctx.ied, ctx.sgn, terms)?,
            || progressed_initial(&ctx, terms),
            || initial_state(&ctx, terms),
            |state, slot| ctx.apply(state, slot, terms, risk),
        )
    }
}

/// Resolved attributes and conventions of one ANN evaluation.
struct Context {
    t0: NaiveDateTime,
    ied: NaiveDateTime,
    maturity: NaiveDateTime,
    dcc: DayCountConvention,
    eomc: EndOfMonthConvention,
    bdc: BusinessDayConvention,
    cal: Calendar,
    sgn: Decimal,
    next_principal_redemption: Option<Decimal>,
    base_tracks_notional: bool,
    redemption_times: Vec<NaiveDateTime>,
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

    /// Resolves the attributes every ANN evaluation depends on, including
    /// the maturity (attribute, amortization date, or inferred from the
    /// redemption schedule) and the annuity schedule the payment stream is
    /// dimensioned over (techspec ANN states table, `Prnxt`).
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
            None => match terms.amortization_date {
                Some(amortization_date) if amortization_date > ied => amortization_date,
                _ => inferred_maturity(terms, notional, pranx, prcl, bdc, cal, eomc)?,
            },
        };
        let amortization_end = match terms.amortization_date {
            Some(amortization_date) if amortization_date > ied => amortization_date,
            _ => maturity,
        };
        let redemption_times = generate_schedule(
            pranx,
            prcl,
            amortization_end,
            eomc,
            BusinessDayConvention::Nos,
            cal,
        )?;
        if redemption_times.is_empty() {
            return Err(EngineError::InvalidTransition(
                "principal redemption schedule is empty".to_string(),
            ));
        }
        let next_principal_redemption = terms.next_principal_redemption_payment;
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
            redemption_times,
        })
    }

    /// Builds the ANN event skeleton in deterministic (calculation time,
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
        let first_redemption = self.principal_redemption_slots(terms, &mut slots)?;
        let rate_resets = if terms.nominal_interest_rate.is_some() {
            self.interest_slots(terms, &mut slots)?;
            self.rate_reset_slots(terms, &mut slots)?
        } else {
            Vec::new()
        };
        self.principal_fixing_slots(terms, first_redemption, &rate_resets, &mut slots)?;
        self.interest_calculation_base_slots(terms, &mut slots)?;
        // The `SC` series (techspec ANN schedule row SC, "Same as PAM";
        // SI-016).
        for timing in scaling_index_schedule(&self.conventions(), terms)? {
            slots.push(Slot::timed(Kind::ScalingIndexFixing, timing));
        }
        // The `FP` series (techspec PAM schedule row FP, SI-021).
        for timing in fixed_income::fee_schedule(&self.conventions(), self.ied, terms)? {
            slots.push(Slot::timed(Kind::FeePayment, timing));
        }
        slots.sort_by_key(|slot| (slot.calc, slot.kind.rank()));
        Ok(slots)
    }

    /// The `PR` principal redemption series (techspec ANN schedule row PR,
    /// "Same as LAM"): `S(PRANX, PRCL, MD)` without the maturity element,
    /// which the maturity event supersedes. Returns the emission time of the
    /// first redemption for the initial fixing placement.
    fn principal_redemption_slots(
        &self,
        terms: &ContractTerms,
        slots: &mut Vec<Slot>,
    ) -> Result<Option<NaiveDateTime>, EngineError> {
        let schedule = principal_redemption_schedule(&self.conventions(), terms)?;
        let first = schedule.first().map(|timing| timing.emit);
        for timing in schedule {
            slots.push(Slot::timed(Kind::PrincipalRedemption, timing));
        }
        Ok(first)
    }

    /// The `IPCI` and `IP` series (techspec ANN schedule rows IPCI and IP).
    ///
    /// Both series unroll from the interest cycle anchor `IPANX`; the `IPCI`
    /// series runs to the capitalization end date `IPCED` (the capitalization
    /// end always belongs to the schedule, even when it precedes the
    /// interest anchor: ann14 capitalizes at `IPCED` alone), and the `IP`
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

    /// The `RR`/`RRF` rate reset series (techspec ANN schedule row RR,
    /// "Same as PAM").
    ///
    /// The series unrolls from `RRANX` to maturity without the maturity
    /// element; with `RRNXT` set, the first schedule point after the status
    /// date becomes a fixed reset `RRF` applying `RRNXT` instead of a market
    /// observation (ann16). Returns the reset slots for the fixing series.
    fn rate_reset_slots(
        &self,
        terms: &ContractTerms,
        slots: &mut Vec<Slot>,
    ) -> Result<Vec<Slot>, EngineError> {
        let resets: Vec<Slot> = rate_reset_schedule(&self.conventions(), terms)?
            .into_iter()
            .map(|(reset, timing)| Slot::timed(rate_reset_kind(reset), timing))
            .collect();
        slots.extend_from_slice(&resets);
        Ok(resets)
    }

    /// The `PRF` principal fixing series, present only when the `PRNXT`
    /// attribute is absent: one fixing one day before the first redemption
    /// emission and one fixing at every rate reset (evaluated after the
    /// reset by the sequence rank, ann15).
    fn principal_fixing_slots(
        &self,
        terms: &ContractTerms,
        first_redemption: Option<NaiveDateTime>,
        rate_resets: &[Slot],
        slots: &mut Vec<Slot>,
    ) -> Result<(), EngineError> {
        if terms.next_principal_redemption_payment.is_some() {
            return Ok(());
        }
        if let Some(first) = first_redemption {
            let fixing = first
                .checked_sub_signed(chrono::Duration::days(1))
                .ok_or_else(|| {
                    EngineError::InvalidSchedule(format!(
                        "no principal fixing date before the first redemption {first}"
                    ))
                })?;
            slots.push(Slot {
                kind: Kind::PrincipalFixing,
                calc: fixing,
                emit: fixing,
            });
        }
        for reset in rate_resets {
            slots.push(Slot {
                kind: Kind::PrincipalFixing,
                calc: reset.calc,
                emit: reset.emit,
            });
        }
        Ok(())
    }

    /// The `IPCB` interest calculation base fixing series (techspec ANN
    /// schedule row IPCB, "Same as LAM"): defined only for `IPCB = NTL`,
    /// unrolled from `IPCBANX` to maturity without the maturity element.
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

    /// Recalculates the next principal redemption payment (techspec ANN
    /// functions table, `Prnxt(t+) = A(...)` rows).
    ///
    /// Before the initial exchange the attribute notional and accrued are
    /// used without the accrual growth (the annuity is fixed from the
    /// attribute values while the contract has not started yet, ann09);
    /// afterwards the live signed state drives the formula and the accrued
    /// interest is grown to the next redemption time. The result is
    /// role-signed.
    fn recalculate_annuity(
        &self,
        state: &ContractState,
        terms: &ContractTerms,
        at: NaiveDateTime,
    ) -> Result<Decimal, EngineError> {
        if at < self.ied {
            let notional = terms
                .notional_principal
                .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?;
            let accrued = terms.accrued_interest.unwrap_or(Decimal::ZERO);
            let rate = terms.nominal_interest_rate.unwrap_or(Decimal::ZERO);
            let amount = self.annuity_payment(notional, accrued, rate, at, false)?;
            (ck(self.sgn) * amount).get()
        } else {
            let amount = self.annuity_payment(
                state.notional_principal,
                state.accrued_interest,
                state.nominal_interest_rate,
                at,
                true,
            )?;
            (ck(self.sgn) * amount).get()
        }
    }

    /// The annuity payment dimensioned over the remaining redemption
    /// schedule (techspec "Annuity Amount Function" `A(s, T, n, a, r)`,
    /// implemented as the reference `AnnuityUtils.annuityPayment`).
    ///
    /// The remaining schedule carries the raw (unshifted) redemption times
    /// strictly after the fixing time `at`, maturity element included. With
    /// `grow_accrued` the accrued interest is first grown to the next
    /// redemption time at the live rate. The payment is the scale
    /// `|NT + Ipac|` divided by the annuity weight sum
    /// `1 + Σ_{k=1..m-1} 1/G_k` over the payment-period growth factors
    /// `G_k = Π_{j=1..k}(1 + rate x Y(t_{j-1}, t_j))`. The inputs are the
    /// signed state (or attribute) values, the result is unsigned.
    fn annuity_payment(
        &self,
        notional: Decimal,
        accrued: Decimal,
        rate: Decimal,
        at: NaiveDateTime,
        grow_accrued: bool,
    ) -> Result<Decimal, EngineError> {
        let times: Vec<NaiveDateTime> = self
            .redemption_times
            .iter()
            .copied()
            .filter(|time| *time > at)
            .collect();
        let next = times
            .first()
            .copied()
            .ok_or(EngineError::InvalidTransition(
                "annuity recalculation has no remaining redemption payments".to_string(),
            ))?;
        let grown = if grow_accrued {
            let yf = day_count_fraction(at, next, self.dcc)?;
            (ck(notional) * rate * yf).get()?
        } else {
            Decimal::ZERO
        };
        let scale = (ck(notional) + accrued + grown).get()?.abs();
        let mut weights = ck(Decimal::ONE);
        let mut growth = ck(Decimal::ONE);
        for pair in times.windows(2) {
            let yf = day_count_fraction(pair[0], pair[1], self.dcc)?;
            growth = growth * (ck(Decimal::ONE) + ck(rate) * yf);
            weights = weights + ck(Decimal::ONE) / growth;
        }
        (ck(scale) / weights).get()
    }

    /// Applies the state transition and payoff function of one slot
    /// (techspec ANN functions table) and returns the payoff. Every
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
                if let Some(prnxt) = self.next_principal_redemption {
                    state.next_principal_redemption_payment = (ck(self.sgn) * prnxt).get()?;
                }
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
            Kind::PrincipalFixing => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                state.next_principal_redemption_payment =
                    self.recalculate_annuity(state, terms, slot.calc)?;
                Decimal::ZERO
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
            Kind::FeePayment => fixed_income::apply_fee_payment(state, accrual, self.sgn, terms)?,
            Kind::ScalingIndexFixing => {
                fixed_income::apply_scaling_index_fixing(state, accrual, slot.calc, terms, risk)?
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
            Kind::Monitoring | Kind::CreditEvent => fixed_income::apply_analysis(state, accrual)?,
            Kind::PenaltyPayment => {
                fixed_income::apply_penalty(state, accrual, yf, self.sgn, terms, risk, slot.calc)?
            }
            Kind::PrincipalPrepayment(amount) => {
                let payoff = fixed_income::apply_prepayment(
                    state,
                    accrual,
                    amount,
                    self.sgn,
                    self.base_tracks_notional,
                )?;
                // `prepaymentEffect = A` (SI-014): the annuity is dimensioned
                // anew over the remaining schedule, as at a `PRF` fixing.
                if fixed_income::reduces_redemption(terms)
                    && self.redemption_times.iter().any(|time| *time > slot.calc)
                {
                    state.next_principal_redemption_payment =
                        self.recalculate_annuity(state, terms, slot.calc)?;
                }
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

/// The annuity amount dimensioned to fully redeem `notional` over the
/// remaining payment times (techspec section "Annuity Amount Function",
/// resolved against the official testbed).
///
/// Each period grows the outstanding balance by the simple-interest factor
/// `1 + r x Y(t_{i-1}, t_i)`; the annuity is the amount whose discounted
/// value under the same growth factors repays exactly `notional`, including
/// the residual payment at the schedule end:
///
/// ```text
/// A = NT / sum_i 1/Q(u_i),  Q(u_i) = prod_{j<=i} (1 + r x Y(u_{j-1}, u_j))
/// ```
///
/// with `u_0 = start` one full cycle before the first remaining payment.
/// A zero-length first period (start equal to the first payment) leaves the
/// leading weight at exactly 1 (ann09).
///
/// Public so the property suite can test the pure function against the
/// closed-form equal-period annuity
/// `A = NT x i / (1 - (1 + i)^-m)` with `i = r x Y` per period.
pub fn annuity_amount(
    notional: Decimal,
    rate: Decimal,
    start: NaiveDateTime,
    payments: &[NaiveDateTime],
    dcc: DayCountConvention,
) -> Result<Decimal, EngineError> {
    let mut growth = ck(Decimal::ONE);
    let mut weights = ck(Decimal::ZERO);
    let mut previous = start;
    for payment in payments {
        let yf = day_count_fraction(previous, *payment, dcc)?;
        growth = growth * (ck(Decimal::ONE) + ck(rate) * yf);
        weights = weights + ck(Decimal::ONE) / growth;
        previous = *payment;
    }
    let weights = weights.get()?;
    if weights == Decimal::ZERO {
        return Err(EngineError::InvalidTransition(
            "annuity payment schedule carries no discount weights".to_string(),
        ));
    }
    (ck(notional) / weights).get()
}

/// The maturity inferred from the redemption schedule when the `MD` and `AD`
/// attributes are absent (techspec ANN states table, `Md`).
///
/// `n = ceil(NT / PRNXT)` redemption periods amortize the notional and the
/// maturity is the `n`-th element of the redemption schedule under the
/// business day convention (ann11: 2013-09-01; ann28: the `SCF` shift of
/// the Saturday roll to 2013-09-02).
fn inferred_maturity(
    terms: &ContractTerms,
    notional: Decimal,
    pranx: NaiveDateTime,
    prcl: &actus_model::Cycle,
    bdc: BusinessDayConvention,
    cal: Calendar,
    eomc: EndOfMonthConvention,
) -> Result<NaiveDateTime, EngineError> {
    let prnxt = terms
        .next_principal_redemption_payment
        .ok_or(EngineError::MissingAttribute(
            "nextPrincipalRedemptionPayment",
        ))?;
    let redemptions = redemption_count(notional, prnxt).ok_or(EngineError::InvalidTransition(
        "notional principal is not redeemable by the next principal redemption payment".to_string(),
    ))?;
    let steps = redemptions.saturating_sub(1);
    let unshifted = if steps == 0 {
        pranx
    } else {
        cycle_step(pranx, steps, prcl, eomc)?
    };
    Ok(shift_business_day(unshifted, bdc, cal))
}

/// Builds the pre-initial-exchange-date state (techspec ANN states table,
/// `Ipcb` row: `t0 < IED` yields a zeroed calculation base): the annuity
/// amount (role signed) and scaling multipliers are resolved from the terms
/// or the annuity formula, the monetary and rate states stay zero until
/// `IED`.
fn initial_state(ctx: &Context, terms: &ContractTerms) -> Result<ContractState, EngineError> {
    let mut state = ContractState::initial(terms);
    state.next_principal_redemption_payment = initial_annuity(ctx, terms)?;
    let (interest_scaling, notional_scaling) = term_scaling_multipliers(terms);
    state.interest_scaling_multiplier = interest_scaling;
    state.notional_scaling_multiplier = notional_scaling;
    Ok(state)
}

/// Builds the states-at-t0 of a progressed contract whose `IED` precedes the
/// status date (techspec ANN states table): the notional, rate, annuity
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
    state.next_principal_redemption_payment = initial_annuity(ctx, terms)?;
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

/// The role-signed annuity amount at `t0` (techspec ANN states table,
/// `Prnxt`): the `PRNXT` attribute when present, otherwise the annuity
/// formula over the redemption schedule remaining at the status date with
/// the attribute notional, accrued interest and rate, without the accrual
/// growth (the attribute-value convention of the pre-initial-exchange
/// fixing).
///
/// A schedule error of the formula leaves the amount at zero (the
/// pre-existing behaviour); an arithmetic failure is reported.
fn initial_annuity(ctx: &Context, terms: &ContractTerms) -> Result<Decimal, EngineError> {
    if let Some(prnxt) = ctx.next_principal_redemption {
        return (ck(ctx.sgn) * prnxt).get();
    }
    let notional = terms.notional_principal.unwrap_or(Decimal::ZERO);
    let accrued = terms.accrued_interest.unwrap_or(Decimal::ZERO);
    let rate = terms.nominal_interest_rate.unwrap_or(Decimal::ZERO);
    match ctx.annuity_payment(notional, accrued, rate, ctx.t0, false) {
        Ok(amount) => (ck(ctx.sgn) * amount).get(),
        Err(error @ EngineError::Arithmetic(_)) => Err(error),
        Err(_) => Ok(Decimal::ZERO),
    }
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
        let tolerance = dec!(0.000000001);
        assert!(
            (actual - expected).abs() < tolerance,
            "actual {actual} vs expected {expected}"
        );
    }

    fn ann15_terms() -> ContractTerms {
        terms(json!({
            "contractType": "ANN",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-03-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "amortizationDate": "2014-01-01T00:00:00",
            "cycleAnchorDateOfRateReset": "2013-04-01T00:00:00",
            "cycleOfRateReset": "P3ML1",
            "rateSpread": "0.1",
            "marketObjectCodeOfRateReset": "USD.SWP",
            "dayCountConvention": "A365"
        }))
    }

    fn ann15_risk() -> StateProvider {
        StateProvider::new()
            .with_rate(
                "USD.SWP",
                t("2013-04-01T00:00:00"),
                dec!(0.010567901234567901),
            )
            .with_rate(
                "USD.SWP",
                t("2013-07-01T00:00:00"),
                dec!(0.011679012345679012),
            )
            .with_rate(
                "USD.SWP",
                t("2013-10-01T00:00:00"),
                dec!(0.012790123456790127),
            )
    }

    #[test]
    fn annuity_amount_matches_the_hand_computed_ann01_payment() {
        let amount = annuity_amount(
            dec!(5000),
            dec!(0.08),
            t("2013-01-01T00:00:00"),
            &[
                t("2013-02-01T00:00:00"),
                t("2013-03-01T00:00:00"),
                t("2013-04-01T00:00:00"),
                t("2013-05-01T00:00:00"),
                t("2013-06-01T00:00:00"),
                t("2013-07-01T00:00:00"),
                t("2013-08-01T00:00:00"),
                t("2013-09-01T00:00:00"),
                t("2013-10-01T00:00:00"),
                t("2013-11-01T00:00:00"),
                t("2013-12-01T00:00:00"),
                t("2014-01-01T00:00:00"),
            ],
            DayCountConvention::A365,
        )
        .expect("annuity");
        assert_close(amount, dec!(434.866594118346));
    }

    #[test]
    fn zero_length_first_period_leaves_the_leading_weight_at_one() {
        let amount = annuity_amount(
            dec!(5000),
            dec!(0.08),
            t("2013-01-01T00:00:00"),
            &[
                t("2013-01-01T00:00:00"),
                t("2013-02-01T00:00:00"),
                t("2013-03-01T00:00:00"),
                t("2013-04-01T00:00:00"),
                t("2013-05-01T00:00:00"),
                t("2013-06-01T00:00:00"),
                t("2013-07-01T00:00:00"),
                t("2013-08-01T00:00:00"),
                t("2013-09-01T00:00:00"),
                t("2013-10-01T00:00:00"),
                t("2013-11-01T00:00:00"),
                t("2013-12-01T00:00:00"),
                t("2014-01-01T00:00:00"),
            ],
            DayCountConvention::A365,
        )
        .expect("annuity");
        assert_close(amount, dec!(400.071084163282));
    }

    #[test]
    fn fixing_before_first_redemption_sets_the_annuity_from_the_terms() {
        let events = AnnEngine
            .evaluate(&ann15_terms(), &ann15_risk())
            .expect("events");
        let fixing = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalPaymentAmountFixing)
            .expect("initial PRF");
        assert_eq!(fixing.time, t("2013-02-28T00:00:00"));
        assert_eq!(fixing.payoff, Decimal::ZERO);
        assert_close(fixing.state.accrued_interest, dec!(29.58904109589041));
        assert_close(
            fixing.state.next_principal_redemption_payment,
            dec!(472.772962074754183),
        );
        let redemption = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalRedemption)
            .expect("first PR");
        assert_eq!(redemption.time, t("2013-03-01T00:00:00"));
        assert_close(redemption.payoff, dec!(442.08803056790487));
        assert_close(redemption.state.accrued_interest, dec!(30.684931506849313));
    }

    #[test]
    fn rate_reset_redimensions_the_annuity_from_the_reset_rate() {
        let events = AnnEngine
            .evaluate(&ann15_terms(), &ann15_risk())
            .expect("events");
        let reset = events
            .iter()
            .find(|e| e.event_type == EventType::RateResetVariable)
            .expect("first RR");
        assert_eq!(reset.time, t("2013-04-01T00:00:00"));
        assert_close(reset.state.nominal_interest_rate, dec!(0.1105679012345679));
        let fixing = events
            .iter()
            .filter(|e| e.event_type == EventType::PrincipalPaymentAmountFixing)
            .nth(1)
            .expect("PRF after the first RR");
        assert_eq!(fixing.time, t("2013-04-01T00:00:00"));
        assert_close(
            fixing.state.next_principal_redemption_payment,
            dec!(478.73903628688925),
        );
        let redemption = events
            .iter()
            .filter(|e| e.event_type == EventType::PrincipalRedemption)
            .nth(2)
            .expect("PR after the recalculation");
        assert_eq!(redemption.time, t("2013-05-01T00:00:00"));
        assert_close(redemption.payoff, dec!(441.3327838664801));
    }

    #[test]
    fn amortization_date_bounds_the_annuity_while_maturity_cuts_the_events() {
        let terms = terms(json!({
            "contractType": "ANN",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-11-15T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-02-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML1",
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML1",
            "amortizationDate": "2014-01-01T00:00:00",
            "dayCountConvention": "A365"
        }));
        let events = AnnEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let redemptions: Vec<&ContractEvent> = events
            .iter()
            .filter(|e| e.event_type == EventType::PrincipalRedemption)
            .collect();
        assert_eq!(redemptions.len(), 10);
        assert_eq!(
            redemptions.last().expect("last PR").time,
            t("2013-11-01T00:00:00")
        );
        assert_close(
            redemptions[0].state.next_principal_redemption_payment,
            dec!(434.866594118346),
        );
        let maturity = events.last().expect("balloon maturity");
        assert_eq!(maturity.event_type, EventType::Maturity);
        assert_eq!(maturity.time, t("2013-11-15T00:00:00"));
        assert_close(maturity.payoff, dec!(861.136153461425));
    }

    #[test]
    fn fixing_before_the_initial_exchange_fixes_from_the_attributes() {
        let terms = terms(json!({
            "contractType": "ANN",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-01-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "cycleAnchorDateOfInterestPayment": "2013-01-01T00:00:00",
            "cycleOfInterestPayment": "P1ML1",
            "amortizationDate": "2014-01-01T00:00:00",
            "dayCountConvention": "A365"
        }));
        let events = AnnEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        assert!(!events
            .iter()
            .any(|e| e.event_type == EventType::PrincipalPaymentAmountFixing));
        let redemption = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalRedemption)
            .expect("PR at IED");
        assert_eq!(redemption.time, t("2013-01-01T00:00:00"));
        assert_close(redemption.payoff, dec!(400.071084163282));
    }

    #[test]
    fn fixing_pays_zero_and_accrues_interest() {
        let terms = terms(json!({
            "contractType": "ANN",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2012-12-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "accruedInterest": "0",
            "cycleAnchorDateOfPrincipalRedemption": "2013-02-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "cycleAnchorDateOfInterestPayment": "2013-01-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "amortizationDate": "2014-01-01T00:00:00",
            "dayCountConvention": "A365"
        }));
        let events = AnnEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let fixing = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalPaymentAmountFixing)
            .expect("PRF");
        assert_eq!(fixing.time, t("2013-01-31T00:00:00"));
        assert_eq!(fixing.payoff, Decimal::ZERO);
        assert_eq!(fixing.state.notional_principal, dec!(5000));
        assert_close(fixing.state.accrued_interest, dec!(32.8767123287));
        assert_close(
            fixing.state.next_principal_redemption_payment,
            dec!(434.866594118346),
        );
    }

    #[test]
    fn maturity_is_inferred_and_shifted_to_a_business_day() {
        let terms = terms(json!({
            "contractType": "ANN",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-02-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "nextPrincipalRedemptionPayment": "700",
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "dayCountConvention": "30E360",
            "calendar": "MF",
            "businessDayConvention": "SCF",
            "endOfMonthConvention": "EOM"
        }));
        let events = AnnEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let redemptions: Vec<&ContractEvent> = events
            .iter()
            .filter(|e| e.event_type == EventType::PrincipalRedemption)
            .collect();
        assert_eq!(redemptions.len(), 7);
        let maturity = events.last().expect("maturity");
        assert_eq!(maturity.event_type, EventType::Maturity);
        assert_eq!(maturity.time, t("2013-09-02T00:00:00"));
        assert_close(maturity.payoff, dec!(239.2687482002));
        let interest = events
            .iter()
            .rev()
            .find(|e| e.event_type == EventType::InterestPayment)
            .expect("final IP");
        assert_eq!(interest.time, t("2013-09-02T00:00:00"));
        assert_close(interest.payoff, dec!(1.6482958209));
    }

    #[test]
    fn role_mirror_flips_the_annuity_and_redemptions() {
        let terms = terms(json!({
            "contractType": "ANN",
            "contractRole": "RPL",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "notionalPrincipal": "5000",
            "nominalInterestRate": "0.08",
            "cycleAnchorDateOfPrincipalRedemption": "2013-02-01T00:00:00",
            "cycleOfPrincipalRedemption": "P1ML0",
            "cycleAnchorDateOfInterestPayment": "2013-02-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "amortizationDate": "2014-01-01T00:00:00",
            "dayCountConvention": "A365"
        }));
        let events = AnnEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        let ied = events.first().expect("IED");
        assert_eq!(ied.payoff, Decimal::from(5000));
        assert_eq!(ied.state.notional_principal, Decimal::from(-5000));
        let fixing = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalPaymentAmountFixing)
            .expect("PRF");
        assert_close(
            fixing.state.next_principal_redemption_payment,
            dec!(-434.866594118346),
        );
        let redemption = events
            .iter()
            .find(|e| e.event_type == EventType::PrincipalRedemption)
            .expect("first PR");
        assert_close(redemption.payoff, dec!(-400.8939913786));
    }
}
