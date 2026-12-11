//! PAM: Principal At Maturity (ACTUS techspec section "PAM: Principal At
//! Maturity").
//!
//! A PAM contract exchanges a notional at `IED` and `MD` and pays periodic
//! interest on the constant notional. The event schedule covers `IED`, the
//! `IPCI` capitalization series while `IPCED` is in the future, the `IP`
//! interest series anchored at `IPANX`, the `RR` rate reset series anchored
//! at `RRANX`, the `SC` scaling index series anchored at `SCANX` (SI-016),
//! the `FP` fee series anchored at `FEANX` (SI-021), the
//! purchase/termination pair `PRD`/`TD` and `MD`.
//!
//! Conventions implemented here, resolved against the official testbed:
//!
//! - Contract role sign: `RPA` carries sign `+1`, `RPL` sign `-1`; the
//!   notional state `NT` is signed (`sgn x NT`), the `IED` payoff is
//!   `-sgn x (NT + PDIED)` and `IP` payoffs are `IPAC + Y x IPNR x NT`, so a
//!   lender (RPA) pays out principal and receives interest (testbed pam01,
//!   pam03).
//! - `CS*` business day conventions calculate payoffs and accrual anchors on
//!   the unshifted schedule and emit events at the shifted dates; `SC*`
//!   conventions shift first and calculate on the shifted dates (pam06 to
//!   pam11).
//! - Every state transition advances the accrual anchor `SD` to the event
//!   calculation time, so a same-timestamp `IP` before `RR` (dictionary event
//!   sequence) accrues with the pre-reset rate and the reset applies to the
//!   next accrual period (pam21 to pam24).
//! - `TD` zeroes `NT`/`IPAC` but keeps `IPNR`, and suppresses all events
//!   after it (pam12, pam20); the techspec's `TD` row resets `IPNR`, which
//!   the reference implementation does not do.
//! - When `PRD` is set, events before the purchase date are not observed
//!   (pam12, pam20); when `IED` lies before the status date the contract is
//!   evaluated progressed from `t0` with the states-at-t0 initialisation
//!   (pam13).

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{
    BusinessDayConvention, Calendar, ContractTerms, ContractType, DayCountConvention,
    EndOfMonthConvention, EventType,
};

use crate::common::{reset_rate, role_sign, term_scaling_multipliers};
use crate::daycount::{day_count_fraction, normalize_timestamp};
use crate::engine::ContractEngine;
use crate::event::ContractEvent;
use crate::fixed_income::{
    self, interest_schedule, rate_reset_schedule, scaling_index_schedule, Conventions, Observation,
    ObservedKind, RateReset, ScheduledEvent, Timing,
};
use crate::num::ck;
use crate::risk::RiskFactorProvider;
use crate::state::{ContractState, ContractStatus};
use crate::EngineError;

/// Implementation of the PAM contract type.
#[derive(Debug, Clone, Copy, Default)]
pub struct PamEngine;

/// Schedule entry of the PAM skeleton: one event slot with its calculation
/// time (accrual anchor input) and its emission time (event time; the two
/// diverge only under `CS*` business day conventions).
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

/// PAM event kinds, mapped onto the dictionary event types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    InitialExchange,
    FeePayment,
    InterestPayment,
    InterestCapitalization,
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
            Kind::InterestPayment => EventType::InterestPayment,
            Kind::InterestCapitalization => EventType::InterestCapitalization,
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

impl ContractEngine for PamEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Pam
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
            || Ok(initial_state(terms)),
            |state, slot| ctx.apply(state, slot, terms, risk),
        )
    }
}

/// Resolved attributes and conventions of one PAM evaluation.
struct Context {
    t0: NaiveDateTime,
    ied: NaiveDateTime,
    maturity: NaiveDateTime,
    dcc: DayCountConvention,
    eomc: EndOfMonthConvention,
    bdc: BusinessDayConvention,
    cal: Calendar,
    sgn: Decimal,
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

    /// Resolves the attributes every PAM evaluation depends on.
    fn new(terms: &ContractTerms) -> Result<Context, EngineError> {
        let ied = terms
            .initial_exchange_date
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute("initialExchangeDate"))?;
        let maturity = terms
            .maturity_date
            .ok_or(EngineError::MissingAttribute("maturityDate"))?;
        let dcc = terms
            .day_count_convention
            .ok_or(EngineError::MissingAttribute("dayCountConvention"))?;
        Ok(Context {
            t0: ContractState::initial(terms).status_date,
            ied,
            maturity,
            dcc,
            eomc: terms
                .end_of_month_convention
                .unwrap_or(EndOfMonthConvention::Sd),
            bdc: terms
                .business_day_convention
                .unwrap_or(BusinessDayConvention::Nos),
            cal: terms.calendar.unwrap_or(Calendar::Nc),
            sgn: role_sign(terms),
        })
    }

    /// Builds the PAM event skeleton in deterministic (calculation time,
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
        if terms.nominal_interest_rate.is_some() {
            self.interest_slots(terms, &mut slots)?;
            self.rate_reset_slots(terms, &mut slots)?;
        }
        // The `SC` series (techspec PAM schedule row SC, SI-016).
        for timing in scaling_index_schedule(&self.conventions(), terms)? {
            slots.push(Slot::timed(Kind::ScalingIndexFixing, timing));
        }
        // The `FP` series (techspec PAM schedule row FP, SI-021).
        for timing in fixed_income::fee_schedule(&self.conventions(), self.ied, terms)? {
            slots.push(Slot::timed(Kind::FeePayment, timing));
        }
        slots.sort_by_key(|slot| (slot.calc, slot.kind.priority()));
        Ok(slots)
    }

    /// The `IPCI` and `IP` series (techspec PAM schedule rows IPCI and IP).
    ///
    /// Both series unroll from the interest cycle anchor `IPANX`; the `IPCI`
    /// series runs to the capitalization end date `IPCED` (rolls strictly
    /// before it, `IPCED` itself appended unconditionally, pinned by lam22
    /// when `IPCED` precedes the anchor), and the `IP` series runs to
    /// maturity with the capitalization dates removed, so capitalization
    /// replaces interest payment while `IPCED` is in the future (testbed
    /// pam18, pam19). The removal deduplicates on the unshifted schedule
    /// dates: under `SC*` conventions the emission dates of the two series
    /// diverge independently (a rolled `IP` date shifts, the `IPCED` schedule
    /// end never shifts), so only the unshifted dates identify the shared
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

    /// The `RR` rate reset series (techspec PAM schedule row RR).
    ///
    /// The series unrolls from `RRANX` to maturity; the maturity element
    /// itself is not part of the series (a rate reset at maturity is
    /// meaningless and does not occur in the testbeds). With `RRNXT` set, the
    /// first schedule point after the status date becomes a fixed reset `RRF`
    /// applying `RRNXT` instead of a market observation.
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

    /// Applies the state transition and payoff function of one slot
    /// (techspec PAM functions table) and returns the payoff.
    fn apply(
        &self,
        state: &mut ContractState,
        slot: Slot,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Decimal, EngineError> {
        let yf = day_count_fraction(state.status_date, slot.calc, self.dcc)?;
        let accrual = (ck(yf) * state.nominal_interest_rate * state.notional_principal).get()?;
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
                (ck(self.sgn) * -(ck(notional) + premium)).get()?
            }
            Kind::InterestPayment => {
                let payoff = (state.interest_scaling_multiplier
                    * (ck(state.accrued_interest) + accrual))
                    .get()?;
                state.accrued_interest = Decimal::ZERO;
                payoff
            }
            Kind::InterestCapitalization => {
                state.notional_principal = (ck(state.notional_principal)
                    + (ck(state.accrued_interest) + accrual))
                    .get()?;
                state.accrued_interest = Decimal::ZERO;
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
                let price = terms
                    .price_at_purchase_date
                    .ok_or(EngineError::MissingAttribute("priceAtPurchaseDate"))?;
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                (ck(self.sgn) * -(ck(price) + state.accrued_interest)).get()?
            }
            Kind::Termination => {
                let price = terms
                    .price_at_termination_date
                    .ok_or(EngineError::MissingAttribute("priceAtTerminationDate"))?;
                let payoff =
                    (ck(self.sgn) * (ck(price) + state.accrued_interest + accrual)).get()?;
                state.notional_principal = Decimal::ZERO;
                state.accrued_interest = Decimal::ZERO;
                state.fee_accrued = Decimal::ZERO;
                state.contract_status = ContractStatus::Terminated;
                payoff
            }
            Kind::Monitoring | Kind::CreditEvent => fixed_income::apply_analysis(state, accrual)?,
            Kind::PenaltyPayment => {
                fixed_income::apply_penalty(state, accrual, yf, self.sgn, terms, risk, slot.calc)?
            }
            Kind::PrincipalPrepayment(amount) => {
                fixed_income::apply_prepayment(state, accrual, amount, self.sgn, false)?
            }
            Kind::Maturity => {
                let payoff = (ck(state.notional_scaling_multiplier) * state.notional_principal
                    + ck(state.interest_scaling_multiplier) * state.accrued_interest
                    + state.fee_accrued)
                    .get()?;
                state.notional_principal = Decimal::ZERO;
                state.accrued_interest = Decimal::ZERO;
                state.fee_accrued = Decimal::ZERO;
                state.contract_status = ContractStatus::Matured;
                payoff
            }
        };
        state.status_date = slot.calc;
        Ok(payoff)
    }
}

/// The pre-initial-exchange state: zeroed monetary states and the scaling
/// multipliers carried by the terms (`SCIP`/`SCNT`, default 1), as for the
/// other fixed-income types (SI-016).
fn initial_state(terms: &ContractTerms) -> ContractState {
    let mut state = ContractState::initial(terms);
    let (interest_scaling, notional_scaling) = term_scaling_multipliers(terms);
    state.interest_scaling_multiplier = interest_scaling;
    state.notional_scaling_multiplier = notional_scaling;
    state
}

/// Builds the states-at-t0 of a progressed contract whose `IED` precedes the
/// status date (techspec PAM states table): the notional and rate are live
/// (`sgn x NT`, `IPNR`), the scaling multipliers come from the terms, and
/// the accrued interest accrues from the last interest schedule point
/// before the status date, or is taken from the terms when carried.
fn progressed_initial(ctx: &Context, terms: &ContractTerms) -> Result<ContractState, EngineError> {
    let mut state = initial_state(terms);
    let notional = terms
        .notional_principal
        .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?;
    state.notional_principal = (ck(ctx.sgn) * notional).get()?;
    state.nominal_interest_rate = terms.nominal_interest_rate.unwrap_or(Decimal::ZERO);
    state.accrued_interest = match terms.nominal_interest_rate {
        None => Decimal::ZERO,
        Some(_) => match terms.accrued_interest {
            Some(accrued) => (ck(ctx.sgn) * accrued).get()?,
            None => {
                let accrual = fixed_income::progressed_accrued(
                    &ctx.conventions(),
                    terms,
                    state.notional_principal,
                )?;
                accrual.unwrap_or(Decimal::ZERO)
            }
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
    use std::str::FromStr;

    fn assert_close(actual: Decimal, expected: Decimal) {
        let tolerance = dec!(0.0000000001);
        assert!(
            (actual - expected).abs() < tolerance,
            "actual {actual} vs expected {expected}"
        );
    }

    fn terms(raw: serde_json::Value) -> ContractTerms {
        serde_json::from_value(raw).expect("terms")
    }

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").expect("timestamp")
    }

    fn risk() -> StateProvider {
        StateProvider::new()
    }

    #[test]
    fn ied_payoff_is_role_signed_and_notional_state_flips() {
        let rpa = terms(json!({
            "contractType": "PAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2014-01-01T00:00:00",
            "notionalPrincipal": "3000",
            "nominalInterestRate": "0.1",
            "dayCountConvention": "A365"
        }));
        let rpl = terms(json!({
            "contractType": "PAM",
            "contractRole": "RPL",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2014-01-01T00:00:00",
            "notionalPrincipal": "3000",
            "nominalInterestRate": "0.1",
            "dayCountConvention": "A365"
        }));

        let rpa_events = PamEngine.evaluate(&rpa, &risk()).expect("rpa");
        let ied = rpa_events
            .iter()
            .find(|e| e.event_type == EventType::InitialExchange)
            .expect("IED");
        assert_eq!(ied.payoff, Decimal::from(-3000));
        assert_eq!(ied.state.notional_principal, Decimal::from(3000));

        let rpl_events = PamEngine.evaluate(&rpl, &risk()).expect("rpl");
        let ied = rpl_events
            .iter()
            .find(|e| e.event_type == EventType::InitialExchange)
            .expect("IED");
        assert_eq!(ied.payoff, Decimal::from(3000));
        assert_eq!(ied.state.notional_principal, Decimal::from(-3000));
        let md = rpl_events.last().expect("MD");
        assert_eq!(md.payoff, Decimal::from(-3000));
    }

    #[test]
    fn premium_discount_shifts_the_ied_payoff() {
        let terms = terms(json!({
            "contractType": "PAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2014-01-01T00:00:00",
            "notionalPrincipal": "3000",
            "nominalInterestRate": "0.1",
            "premiumDiscountAtIED": "-200",
            "dayCountConvention": "A365"
        }));
        let events = PamEngine.evaluate(&terms, &risk()).expect("events");
        let ied = events
            .iter()
            .find(|e| e.event_type == EventType::InitialExchange)
            .expect("IED");
        assert_eq!(ied.payoff, Decimal::from(-2800));
    }

    #[test]
    fn rate_reset_applies_market_observation_multiplier_and_spread() {
        let terms = terms(json!({
            "contractType": "PAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-06-01T00:00:00",
            "notionalPrincipal": "3000",
            "nominalInterestRate": "0.1",
            "cycleAnchorDateOfInterestPayment": "2013-01-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "cycleAnchorDateOfRateReset": "2013-02-01T00:00:00",
            "cycleOfRateReset": "P3ML1",
            "marketObjectCodeOfRateReset": "USD_SWP",
            "rateMultiplier": "2.5",
            "rateSpread": "0.02",
            "dayCountConvention": "30E360"
        }));
        let observed = StateProvider::new().with_rate(
            "USD_SWP",
            t("2013-02-01T00:00:00"),
            Decimal::new(9827160493827161, 18),
        );
        let events = PamEngine.evaluate(&terms, &observed).expect("events");
        let reset = events
            .iter()
            .find(|e| e.event_type == EventType::RateResetVariable)
            .expect("RR");
        let expected_rate = Decimal::from_str("0.0445679012345679").expect("rate");
        assert!((reset.state.nominal_interest_rate - expected_rate).abs() < Decimal::new(1, 12));
    }

    #[test]
    fn purchase_suppresses_the_ied_and_termination_suppresses_the_maturity() {
        let terms = terms(json!({
            "contractType": "PAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2014-01-01T00:00:00",
            "notionalPrincipal": "3000",
            "nominalInterestRate": "0.1",
            "cycleAnchorDateOfInterestPayment": "2013-01-31T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "purchaseDate": "2013-01-30T00:00:00",
            "priceAtPurchaseDate": "1000",
            "terminationDate": "2013-10-17T00:00:00",
            "priceAtTerminationDate": "2900",
            "dayCountConvention": "A365"
        }));
        let events = PamEngine.evaluate(&terms, &risk()).expect("events");
        assert_eq!(
            events.first().expect("first").event_type,
            EventType::Purchase
        );
        assert_eq!(
            events.last().expect("last").event_type,
            EventType::Termination
        );
        assert!(!events
            .iter()
            .any(|e| e.event_type == EventType::InitialExchange
                || e.event_type == EventType::Maturity));
        let prd = events.first().expect("PRD");
        let expected_accrued = Decimal::from(29) / Decimal::from(365) * Decimal::from(300);
        assert!((prd.state.accrued_interest - expected_accrued).abs() < Decimal::new(1, 6));
    }

    #[test]
    fn progressed_contract_starts_from_the_status_date_state() {
        let terms = terms(json!({
            "contractType": "PAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2012-11-09T00:00:00",
            "maturityDate": "2014-01-01T00:00:00",
            "notionalPrincipal": "3000",
            "nominalInterestRate": "0.1",
            "cycleAnchorDateOfInterestPayment": "2013-01-09T00:00:00",
            "cycleOfInterestPayment": "P3ML0",
            "dayCountConvention": "AA"
        }));
        let events = PamEngine.evaluate(&terms, &risk()).expect("events");
        assert!(!events
            .iter()
            .any(|e| e.event_type == EventType::InitialExchange));
        let first = events.first().expect("first");
        assert_eq!(first.event_type, EventType::InterestPayment);
        assert_eq!(first.time, t("2013-01-09T00:00:00"));
        assert_eq!(first.state.notional_principal, Decimal::from(3000));
        let expected = (Decimal::from(2) / Decimal::from(366)
            + Decimal::from(8) / Decimal::from(365))
            * Decimal::from(300);
        assert!((first.payoff - expected).abs() < Decimal::new(1, 9));
    }

    #[test]
    fn end_of_day_maturity_calculates_on_the_raw_date_and_emits_midnight() {
        let terms = terms(json!({
            "contractType": "PAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-12-31T23:59:59",
            "notionalPrincipal": "3000",
            "nominalInterestRate": "0.1",
            "cycleAnchorDateOfInterestPayment": "2013-01-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "dayCountConvention": "A365"
        }));
        let events = PamEngine.evaluate(&terms, &risk()).expect("events");
        let ip = events
            .iter()
            .rev()
            .find(|e| e.event_type == EventType::InterestPayment)
            .expect("final IP");
        assert_eq!(ip.time, t("2014-01-01T00:00:00"));
        let expected = Decimal::from(61) / Decimal::from(365) * Decimal::from(300);
        assert!((ip.payoff - expected).abs() < Decimal::new(1, 6));
    }

    #[test]
    fn capitalization_series_replaces_interest_until_the_capitalization_end() {
        let terms = terms(json!({
            "contractType": "PAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2013-07-01T00:00:00",
            "notionalPrincipal": "3000",
            "nominalInterestRate": "0.1",
            "cycleAnchorDateOfInterestPayment": "2013-01-01T00:00:00",
            "cycleOfInterestPayment": "P1ML0",
            "capitalizationEndDate": "2013-03-01T00:00:00",
            "dayCountConvention": "A365"
        }));
        let events = PamEngine.evaluate(&terms, &risk()).expect("events");
        let ipcis: Vec<NaiveDateTime> = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestCapitalization)
            .map(|e| e.time)
            .collect();
        assert_eq!(
            ipcis,
            vec![
                t("2013-01-01T00:00:00"),
                t("2013-02-01T00:00:00"),
                t("2013-03-01T00:00:00")
            ]
        );
        let ips: Vec<NaiveDateTime> = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestPayment)
            .map(|e| e.time)
            .collect();
        assert_eq!(
            ips,
            vec![
                t("2013-04-01T00:00:00"),
                t("2013-05-01T00:00:00"),
                t("2013-06-01T00:00:00"),
                t("2013-07-01T00:00:00")
            ]
        );
    }

    /// #27: the carried `accruedInterest` attribute is unsigned; the state is
    /// role-signed (as the official nam04 fixture pins for NAM).
    #[test]
    fn carried_accrued_interest_takes_the_role_sign() {
        let terms = terms(json!({
            "contractType": "PAM",
            "contractRole": "RPL",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2014-01-01T00:00:00",
            "notionalPrincipal": "1000",
            "nominalInterestRate": "0.05",
            "accruedInterest": "10",
            "cycleAnchorDateOfInterestPayment": "2013-04-01T00:00:00",
            "cycleOfInterestPayment": "P3ML0",
            "dayCountConvention": "A365"
        }));
        let events = PamEngine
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

    /// #28: an IP due on the purchase date settles with the seller. It
    /// still changes the state (the accrued interest is paid out), but the
    /// buyer's schedule does not report it, as in the official lam02 fixture.
    #[test]
    fn interest_due_on_the_purchase_date_is_not_reported() {
        let terms = terms(json!({
            "contractType": "PAM",
            "contractRole": "RPA",
            "statusDate": "2012-12-30T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2014-01-01T00:00:00",
            "notionalPrincipal": "1000",
            "nominalInterestRate": "0.05",
            "cycleAnchorDateOfInterestPayment": "2013-04-01T00:00:00",
            "cycleOfInterestPayment": "P3ML0",
            "dayCountConvention": "A365",
            "purchaseDate": "2013-04-01T00:00:00",
            "priceAtPurchaseDate": "990"
        }));
        let events = PamEngine.evaluate(&terms, &risk()).expect("events");
        let first = &events[0];
        assert_eq!(first.event_type, EventType::Purchase);
        assert_eq!(first.time, t("2013-04-01T00:00:00"));
        // The IP at the purchase date already paid the accrual to the seller,
        // so the price carries no accrued interest.
        assert_eq!(first.payoff, dec!(-990));
        assert_eq!(first.state.accrued_interest, Decimal::ZERO);
        assert!(!events
            .iter()
            .any(|e| e.event_type == EventType::InterestPayment && e.time == first.time));
        // The buyer's first IP accrues from the purchase date (91 days).
        let ip = events
            .iter()
            .find(|e| e.event_type == EventType::InterestPayment)
            .expect("first IP after purchase");
        assert_eq!(ip.time, t("2013-07-01T00:00:00"));
        assert_close(ip.payoff, dec!(91) / dec!(365) * dec!(0.05) * dec!(1000));
    }

    #[test]
    fn progressed_terms_with_original_anchors_start_at_the_status_date() {
        // Re-issued mid-life with only `statusDate` moved (issue #7): the
        // quarterly IP points before the status date are history.
        let terms = terms(json!({
            "contractType": "PAM",
            "contractRole": "RPA",
            "statusDate": "2013-05-15T00:00:00",
            "initialExchangeDate": "2013-01-01T00:00:00",
            "maturityDate": "2014-01-01T00:00:00",
            "notionalPrincipal": "1000",
            "nominalInterestRate": "0.05",
            "cycleAnchorDateOfInterestPayment": "2013-04-01T00:00:00",
            "cycleOfInterestPayment": "P3ML0",
            "dayCountConvention": "A365"
        }));
        let events = PamEngine.evaluate(&terms, &risk()).expect("events");
        let ip = events.first().expect("first event");
        assert_eq!(ip.event_type, EventType::InterestPayment);
        assert_eq!(ip.time, t("2013-07-01T00:00:00"));
        assert_close(ip.payoff, dec!(91) / dec!(365) * dec!(0.05) * dec!(1000));
        assert_eq!(
            events.last().expect("maturity").event_type,
            EventType::Maturity
        );
    }
}
