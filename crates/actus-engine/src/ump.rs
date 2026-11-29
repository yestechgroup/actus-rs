//! UMP: Undefined Maturity Profile (paper section 7.7 "UMP: Undefined
//! Maturity Profile"; dictionary applicability `UMP_*`).
//!
//! A contract without a scheduled maturity, driven by unscheduled events
//! observed through [`RiskFactorProvider::observed_events`] (paper section 5,
//! the `'ev'` observer `O_ev(CID, k, t)`): every observed principal
//! redemption (`PR`) repays part of the outstanding notional and every
//! observed principal increase (`PI`) draws more of it (techspec UMP
//! schedule `t^PR = O^ev(CID, i, t0)`, `i ∈ {PR, PI}`). The initial exchange at `IED` moves the notional (`-sgn x NT` payoff, no
//! premium — `premiumDiscountAtIED` is not applicable to UMP).
//!
//! Conventions implemented here, resolved against the paper and the sibling
//! engines:
//!
//! - An observed `PI` ([`EventType::PrincipalIncrease`]) is a principal
//!   increase, the token the LAX `INC` segments use (SI-005, SI-012): the
//!   period accrual folds into `IPAC`, the notional grows by the role-signed
//!   observed payoff and the payoff is its negation (a lender pays out the
//!   drawdown). Older releases read `PI` as an interest payment (#51).
//! - Observed analysis dates (`AD`) and principal prepayments (`PP`, unless
//!   `prepaymentEffect = N`) follow the PAM rows, through the same helpers as
//!   the fixed-income family (SI-012).
//! - An observed `PR` redeems the state `PRNXT` amount (the terms
//!   `nextPrincipalRedemptionPayment`, held constant across redemptions so a
//!   facility with recurring fixed repayments redeems at every observed
//!   event), capped at the outstanding notional magnitude like the shared
//!   `apply_principal_redemption` helper of the amortizer family; the period
//!   accrual folds into `IPAC` before the redemption. The `PR` payoff is
//!   role-signed (`sgn x NSC x PRNXT`): a lender (`RPA`) receives redemptions.
//! - An observed `IP` pays `ISC x (IPAC + Y x IPNR x NT)` (the PAM `IP` row)
//!   and resets `IPAC`, so interest leaves as cash instead of capitalizing.
//! - Scheduled interest (`IPANX`/`IPCL`) is capitalised: the techspec UMP
//!   interest schedule is `IPCI = S(IPANX, IPCL, Md)`, adding the accrual
//!   to the notional at a zero payoff (all eight UMP testbed cases with an
//!   interest cycle; SI-010). Rate resets (`RRANX`/`RRCL` observing `MOCRR`
//!   with multiplier and spread, PAM `RR` row) roll on the same window.
//! - The window ends strictly before the termination date, or without one
//!   strictly before the open schedule end
//!   ([`crate::common::open_schedule_end`]: the analysis horizon, the
//!   techspec's `Md = tmax`, else ten years past the status date). ump04
//!   reports `to` = 2018-01-01 and its last `IPCI` on 2017-01-01.
//! - Termination: when `terminationDate` is set, a terminal `TD` event pays
//!   `sgn x (PTD + IPAC + Y x IPNR x NT)` (the PAM `TD` row), zeroes the
//!   notional states and reports [`ContractStatus::Terminated`]. Without
//!   `TD` the stream ends after the last observed event with status
//!   [`ContractStatus::Active`] — a synthetic maturity would contradict the
//!   undefined-maturity semantics, so no terminal event exists in that case.
//! - Events at or before the status date `t0`, observed events at or before
//!   `IED` (nothing can accrue or redeem before the contract exists) and
//!   events after `TD` are not observed (the CLM analysis-window idiom).

use chrono::NaiveDateTime;
use rust_decimal::Decimal;

use actus_model::{
    ContractPerformance, ContractTerms, ContractType, DayCountConvention, EndOfMonthConvention,
    EventType,
};

use crate::common::{open_schedule_end, reset_rate, role_sign, rolls_before};
use crate::daycount::{day_count_fraction, normalize_timestamp};
use crate::engine::ContractEngine;
use crate::event::{sequence_rank, ContractEvent};
use crate::fixed_income::{self, Observation};
use crate::num::ck;
use crate::performance::{self, PerformanceChange};
use crate::risk::RiskFactorProvider;
use crate::state::{ContractState, ContractStatus};
use crate::EngineError;

/// Implementation of the UMP contract type.
#[derive(Debug, Clone, Copy, Default)]
pub struct UmpEngine;

/// UMP event kinds, mapped onto the dictionary event types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    InitialExchange,
    PrincipalRedemption,
    PrincipalIncrease(Decimal),
    PrincipalPrepayment(Decimal),
    InterestPayment,
    InterestCapitalization,
    RateReset,
    Monitoring,
    /// `CE`: a change of the contract performance (SI-015).
    CreditEvent(PerformanceChange),
    Termination,
}

impl Kind {
    /// The dictionary event type of the slot.
    fn event_type(self) -> EventType {
        match self {
            Kind::InitialExchange => EventType::InitialExchange,
            Kind::PrincipalRedemption => EventType::PrincipalRedemption,
            Kind::PrincipalIncrease(_) => EventType::PrincipalIncrease,
            Kind::PrincipalPrepayment(_) => EventType::PrincipalPrepayment,
            Kind::Monitoring => EventType::Monitoring,
            Kind::CreditEvent(_) => EventType::CreditEvent,
            Kind::InterestPayment => EventType::InterestPayment,
            Kind::InterestCapitalization => EventType::InterestCapitalization,
            Kind::RateReset => EventType::RateResetVariable,
            Kind::Termination => EventType::Termination,
        }
    }

    /// The effective same-timestamp sequence rank of the slot.
    fn priority(self) -> u8 {
        sequence_rank(self.event_type())
    }
}

/// One event slot of the UMP stream: the observed or scheduled kind and its
/// emission time (no business day convention is applied; UMP has no
/// schedule-driven shifting needs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slot {
    kind: Kind,
    time: NaiveDateTime,
}

impl ContractEngine for UmpEngine {
    fn contract_type(&self) -> ContractType {
        ContractType::Ump
    }

    fn evaluate(
        &self,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Vec<ContractEvent>, EngineError> {
        let notional = terms
            .notional_principal
            .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?;
        let ied = terms
            .initial_exchange_date
            .map(normalize_timestamp)
            .ok_or(EngineError::MissingAttribute("initialExchangeDate"))?;
        let dcc = terms
            .day_count_convention
            .ok_or(EngineError::MissingAttribute("dayCountConvention"))?;
        let t0 = ContractState::initial(terms).status_date;
        if performance::defaulted_at_start(terms) {
            return Ok(Vec::new());
        }
        let termination = terms.termination_date.map(normalize_timestamp);
        let sgn = role_sign(terms);
        let window_end = termination.unwrap_or_else(|| open_schedule_end(risk, t0));
        let ctx = Context {
            dcc,
            sgn,
            ied,
            t0,
            window_end,
        };

        let mut slots: Vec<Slot> = Vec::new();
        if ied > t0 {
            slots.push(Slot {
                kind: Kind::InitialExchange,
                time: ied,
            });
        }
        let mut observed: Vec<(NaiveDateTime, EventType)> = Vec::new();
        for event in risk.observed_events() {
            let time = normalize_timestamp(event.time);
            let kind = match (fixed_income::observation(&event, terms), event.event_type) {
                (Some(Observation::Analysis), _) => Kind::Monitoring,
                (Some(Observation::Prepayment(amount)), _) => Kind::PrincipalPrepayment(amount),
                (None, EventType::PrincipalRedemption) => Kind::PrincipalRedemption,
                (None, EventType::PrincipalIncrease) => Kind::PrincipalIncrease(event.payoff),
                (None, EventType::InterestPayment) => Kind::InterestPayment,
                _ => continue,
            };
            if time <= ied || time <= t0 {
                continue;
            }
            if termination.is_some_and(|td| time > td) {
                continue;
            }
            observed.push((time, kind.event_type()));
            // An analysis date keeps its observation time, so a `23:59:59`
            // date precedes the next day's events (SI-012).
            let time = if kind == Kind::Monitoring {
                event.time
            } else {
                time
            };
            slots.push(Slot { kind, time });
        }
        // Performance changes join like observed events; a `CE` keeps its
        // time as given, as an analysis date does.
        for change in performance::performance_changes(terms, risk, t0)? {
            let time = normalize_timestamp(change.time);
            if time <= ied || termination.is_some_and(|td| time > td) {
                continue;
            }
            slots.push(Slot {
                kind: Kind::CreditEvent(change),
                time: change.time,
            });
        }
        if let Some(td) = termination {
            if td > t0 && td > ied {
                slots.push(Slot {
                    kind: Kind::Termination,
                    time: td,
                });
            }
        }
        ctx.scheduled_slots(terms, &mut slots, &observed)?;
        slots.sort_by_key(|slot| (slot.time, slot.kind.priority()));

        let mut state = ContractState::initial(terms);
        state.notional_principal = (ck(sgn) * notional).get()?;
        state.nominal_interest_rate = terms.nominal_interest_rate.unwrap_or(Decimal::ZERO);
        // IPAC is unsigned; the state is role-signed like the notional.
        state.accrued_interest =
            (ck(sgn) * terms.accrued_interest.unwrap_or(Decimal::ZERO)).get()?;
        let mut events = Vec::new();
        for slot in slots {
            let payoff = ctx.apply(&mut state, slot, terms, risk)?;
            let defaulted = match slot.kind {
                Kind::CreditEvent(change) => {
                    performance::apply_performance(&mut state, &change);
                    change.performance == ContractPerformance::Default
                }
                _ => false,
            };
            events.push(ContractEvent {
                event_type: slot.kind.event_type(),
                time: slot.time,
                payoff,
                currency: terms.currency.clone(),
                state: state.clone(),
            });
            // A default is absorbing (SI-015).
            if defaulted {
                break;
            }
        }
        Ok(events)
    }
}

/// Resolved attributes and conventions of one UMP evaluation.
struct Context {
    dcc: DayCountConvention,
    sgn: Decimal,
    ied: NaiveDateTime,
    t0: NaiveDateTime,
    /// The exclusive end of the scheduled series: the termination date, else
    /// the open schedule end.
    window_end: NaiveDateTime,
}

impl Context {
    /// The scheduled `IPCI` and `RR` series (techspec UMP schedule):
    /// unrolled from `IPANX`/`RRANX ?? IED` by `IPCL`/`RRCL` while the rolled
    /// date stays strictly before the window end, observing `MOCRR` at the
    /// roll date. A schedule point shared with an observed event of the same
    /// type is dropped in favor of the observed one.
    fn scheduled_slots(
        &self,
        terms: &ContractTerms,
        slots: &mut Vec<Slot>,
        observed: &[(NaiveDateTime, EventType)],
    ) -> Result<(), EngineError> {
        let series = [
            (
                terms.cycle_of_interest_payment.as_ref(),
                terms
                    .cycle_anchor_date_of_interest_payment
                    .map(normalize_timestamp)
                    .unwrap_or(self.ied),
                EventType::InterestCapitalization,
                Kind::InterestCapitalization,
            ),
            (
                terms.cycle_of_rate_reset.as_ref(),
                terms
                    .cycle_anchor_date_of_rate_reset
                    .map(normalize_timestamp)
                    .unwrap_or(self.ied),
                EventType::RateResetVariable,
                Kind::RateReset,
            ),
        ];
        for (cycle, anchor, event_type, kind) in series {
            let Some(cycle) = cycle else {
                continue;
            };
            let end = self.window_end;
            for time in rolls_before(anchor, cycle, EndOfMonthConvention::Sd, end)? {
                if time <= self.ied || time <= self.t0 || time >= end {
                    continue;
                }
                if observed.contains(&(time, event_type)) {
                    continue;
                }
                slots.push(Slot { kind, time });
            }
        }
        Ok(())
    }

    /// Applies the state transition and payoff function of one slot and
    /// returns the role-signed payoff.
    fn apply(
        &self,
        state: &mut ContractState,
        slot: Slot,
        terms: &ContractTerms,
        risk: &dyn RiskFactorProvider,
    ) -> Result<Decimal, EngineError> {
        let y = day_count_fraction(state.status_date, slot.time, self.dcc)?;
        let accrual = (ck(y) * state.nominal_interest_rate * state.notional_principal).get()?;
        let payoff = match slot.kind {
            Kind::InitialExchange => {
                let notional = terms
                    .notional_principal
                    .ok_or(EngineError::MissingAttribute("notionalPrincipal"))?;
                state.notional_principal = (ck(self.sgn) * notional).get()?;
                state.nominal_interest_rate = terms.nominal_interest_rate.unwrap_or(Decimal::ZERO);
                state.accrued_interest =
                    (ck(self.sgn) * terms.accrued_interest.unwrap_or(Decimal::ZERO)).get()?;
                (-ck(self.sgn) * notional).get()?
            }
            Kind::PrincipalRedemption => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                let mut payoff = (ck(state.notional_scaling_multiplier)
                    * self.sgn
                    * state.next_principal_redemption_payment)
                    .get()?;
                if payoff.abs() > state.notional_principal.abs() {
                    payoff = state.notional_principal;
                }
                state.notional_principal = (ck(state.notional_principal) - payoff).get()?;
                payoff
            }
            Kind::PrincipalIncrease(amount) => {
                state.accrued_interest = (ck(state.accrued_interest) + accrual).get()?;
                let drawn = (ck(self.sgn) * amount.abs()).get()?;
                state.notional_principal = (ck(state.notional_principal) + drawn).get()?;
                (-ck(drawn)).get()?
            }
            Kind::PrincipalPrepayment(amount) => {
                fixed_income::apply_prepayment(state, accrual, amount, self.sgn, false)?
            }
            Kind::Monitoring | Kind::CreditEvent(_) => {
                fixed_income::apply_analysis(state, accrual)?
            }
            Kind::InterestPayment => {
                let payoff = (state.interest_scaling_multiplier
                    * (ck(state.accrued_interest) + accrual))
                    .get()?;
                state.accrued_interest = Decimal::ZERO;
                payoff
            }
            Kind::InterestCapitalization => {
                // PAM `IPCI` row: the accrual joins the notional.
                state.notional_principal =
                    (ck(state.notional_principal) + state.accrued_interest + accrual).get()?;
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
                    risk.rate(code, slot.time)
                        .ok_or(EngineError::RiskFactorMissing {
                            code: code.to_string(),
                            at: slot.time.to_string(),
                        })?;
                state.nominal_interest_rate = reset_rate(
                    terms,
                    state.nominal_interest_rate,
                    observed,
                    terms.rate_spread.unwrap_or(Decimal::ZERO),
                )?;
                Decimal::ZERO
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
        };
        state.status_date = slot.time;
        Ok(payoff)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::StateProvider;
    use crate::ObservedEvent;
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
        assert!(
            (actual - expected).abs() <= dec!(0.000000001),
            "expected {expected}, actual {actual}"
        );
    }

    fn base_terms() -> serde_json::Value {
        json!({
            "contractType": "UMP",
            "contractRole": "RPA",
            "statusDate": "2016-01-01T00:00:00",
            "initialExchangeDate": "2016-01-15T00:00:00",
            "notionalPrincipal": "1000",
            "nominalInterestRate": "0.12",
            "nextPrincipalRedemptionPayment": "400",
            "dayCountConvention": "A365",
            "currency": "CHF"
        })
    }

    /// A daily interest schedule over 60 years (more than 20,000 rolls) runs
    /// to the termination instead of stopping silently after 20,000 rolls.
    #[test]
    fn long_interest_schedules_are_not_truncated() {
        let mut raw = base_terms();
        raw["cycleAnchorDateOfInterestPayment"] = json!("2016-01-15T00:00:00");
        raw["cycleOfInterestPayment"] = json!("P1DL1");
        raw["terminationDate"] = json!("2076-01-15T00:00:00");
        raw["priceAtTerminationDate"] = json!("1000");
        let events = UmpEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("events");
        let last_ip = events
            .iter()
            .rfind(|e| e.event_type == EventType::InterestCapitalization)
            .expect("interest capitalizations");
        assert_eq!(last_ip.time, t("2076-01-14T00:00:00"));
    }

    /// A carried `accruedInterest` (`IPAC`) is an unsigned attribute; the
    /// state is role-signed like the notional (actus-core
    /// `UndefinedMaturityProfile` initial states: `roleSign x IPAC`, kept by
    /// `STF_IED_PAM`; the same rule as PAM/LAM/NAM, #27). The `RPL` mirror
    /// then negates every payoff and signed state of the `RPA` contract.

    #[test]
    fn carried_accrued_interest_is_role_signed() {
        let mut raw = base_terms();
        raw["accruedInterest"] = json!("10");
        raw["terminationDate"] = json!("2016-09-15T00:00:00");
        raw["priceAtTerminationDate"] = json!("1000");
        let risk = StateProvider::new()
            .with_observed_event(observed("2016-06-15T00:00:00", EventType::InterestPayment));
        let lender = UmpEngine.evaluate(&terms(raw.clone()), &risk).expect("RPA");
        raw["contractRole"] = json!("RPL");
        let borrower = UmpEngine.evaluate(&terms(raw), &risk).expect("RPL");

        assert_eq!(lender[0].event_type, EventType::InitialExchange);
        assert_eq!(lender[0].state.accrued_interest, dec!(10));
        assert_eq!(borrower[0].state.accrued_interest, dec!(-10));
        assert_eq!(lender.len(), borrower.len());
        for (a, b) in lender.iter().zip(&borrower) {
            assert_eq!(a.event_type, b.event_type);
            assert_eq!(b.state.notional_principal, -a.state.notional_principal);
            assert_eq!(b.state.accrued_interest, -a.state.accrued_interest);
            if a.event_type != EventType::Termination {
                // TD pays `sgn x (PTD + Ipac)` with a signed Ipac (techspec
                // PAM TD row), which is not a pure mirror.
                assert_eq!(b.payoff, -a.payoff, "{:?}", a.event_type);
            }
        }
    }

    fn observed(time: &str, event_type: EventType) -> ObservedEvent {
        ObservedEvent::new(t(time), event_type)
    }

    /// IED exchanges the notional, the observed PR redeems `PRNXT = 400`
    /// (1000 -> 600) while interest keeps accruing into `IPAC`, and the
    /// observed PI pays the accumulated accrual in cash.
    #[test]
    fn observed_redemption_and_interest_pay_follow_the_state_machinery() {
        let terms = terms(base_terms());
        let risk = StateProvider::new()
            .with_observed_event(observed(
                "2016-03-15T00:00:00",
                EventType::PrincipalRedemption,
            ))
            .with_observed_event(observed("2016-06-15T00:00:00", EventType::InterestPayment));
        let events = UmpEngine.evaluate(&terms, &risk).expect("events");
        let types: Vec<(EventType, NaiveDateTime)> =
            events.iter().map(|e| (e.event_type, e.time)).collect();
        assert_eq!(
            types,
            vec![
                (EventType::InitialExchange, t("2016-01-15T00:00:00")),
                (EventType::PrincipalRedemption, t("2016-03-15T00:00:00")),
                (EventType::InterestPayment, t("2016-06-15T00:00:00")),
            ]
        );
        assert_eq!(events[0].payoff, dec!(-1000));
        assert_eq!(events[0].state.notional_principal, dec!(1000));
        assert_eq!(events[1].payoff, dec!(400));
        assert_eq!(events[1].state.notional_principal, dec!(600));
        // 1000 x 0.12 x 60/365 (leap-year actual days Jan 15 -> Mar 15).
        assert_close(events[1].state.accrued_interest, dec!(19.726027397260274));
        // 19.726... + 600 x 0.12 x 92/365 (Mar 15 -> Jun 15).
        assert_close(events[2].payoff, dec!(37.873972602739726));
        assert_eq!(events[2].state.accrued_interest, Decimal::ZERO);
        assert_eq!(events[2].state.notional_principal, dec!(600));
        assert_eq!(events[2].state.contract_status, ContractStatus::Active);
    }

    /// A redemption exceeding the outstanding notional redeems only the
    /// remaining principal (the amortizer cap idiom).
    #[test]
    fn redemption_is_capped_at_the_outstanding_notional() {
        let terms = terms(base_terms());
        let risk = StateProvider::new()
            .with_observed_event(observed(
                "2016-03-15T00:00:00",
                EventType::PrincipalRedemption,
            ))
            .with_observed_event(observed(
                "2016-06-15T00:00:00",
                EventType::PrincipalRedemption,
            ))
            .with_observed_event(observed(
                "2016-09-15T00:00:00",
                EventType::PrincipalRedemption,
            ));
        let events = UmpEngine.evaluate(&terms, &risk).expect("events");
        assert_eq!(events[1].payoff, dec!(400));
        assert_eq!(events[1].state.notional_principal, dec!(600));
        assert_eq!(events[2].payoff, dec!(400));
        assert_eq!(events[2].state.notional_principal, dec!(200));
        assert_eq!(events[3].payoff, dec!(200));
        assert_eq!(events[3].state.notional_principal, Decimal::ZERO);
    }

    /// Without observed events the schedule is the IED alone and the
    /// contract stays active: an undefined maturity has no terminal event.
    #[test]
    fn without_observations_only_the_exchange_occurs() {
        let terms = terms(base_terms());
        let events = UmpEngine
            .evaluate(&terms, &StateProvider::new())
            .expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, EventType::InitialExchange);
        assert_eq!(events[0].time, t("2016-01-15T00:00:00"));
        assert_eq!(events[0].payoff, dec!(-1000));
        assert_eq!(events[0].state.notional_principal, dec!(1000));
        assert_eq!(events[0].state.contract_status, ContractStatus::Active);
    }

    /// A set termination date ends the stream with a `TD` paying the
    /// termination price plus the frozen accrual.
    #[test]
    fn termination_settles_the_termination_price_plus_accrual() {
        let mut raw = base_terms();
        raw["terminationDate"] = json!("2016-09-15T00:00:00");
        raw["priceAtTerminationDate"] = json!("500");
        let events = UmpEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("events");
        let types: Vec<EventType> = events.iter().map(|e| e.event_type).collect();
        assert_eq!(
            types,
            vec![EventType::InitialExchange, EventType::Termination]
        );
        // 500 + 1000 x 0.12 x 244/365 (Jan 15 -> Sep 15).
        assert_close(events[1].payoff, dec!(580.21917808219178));
        assert_eq!(events[1].state.notional_principal, Decimal::ZERO);
        assert_eq!(events[1].state.contract_status, ContractStatus::Terminated);
    }

    /// With `IPANX`/`IPCL` set the scheduled interest is capitalised (`IPCI`,
    /// techspec UMP schedule) up to the termination date; the terminal
    /// accrual runs on the grown notional from the last schedule point.
    #[test]
    fn scheduled_interest_runs_to_the_termination_date() {
        let mut raw = base_terms();
        raw["cycleAnchorDateOfInterestPayment"] = json!("2016-01-15T00:00:00");
        raw["cycleOfInterestPayment"] = json!("P1ML1");
        raw["terminationDate"] = json!("2016-03-15T00:00:00");
        raw["priceAtTerminationDate"] = json!("1000");
        let events = UmpEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("events");
        let types: Vec<(EventType, NaiveDateTime)> =
            events.iter().map(|e| (e.event_type, e.time)).collect();
        assert_eq!(
            types,
            vec![
                (EventType::InitialExchange, t("2016-01-15T00:00:00")),
                (EventType::InterestCapitalization, t("2016-02-15T00:00:00")),
                (EventType::Termination, t("2016-03-15T00:00:00")),
            ]
        );
        // The 1000 x 0.12 x 31/365 accrual joins the notional, no payoff.
        assert_eq!(events[1].payoff, Decimal::ZERO);
        let grown = dec!(1000) + dec!(1000) * dec!(0.12) * dec!(31) / dec!(365);
        assert_close(events[1].state.notional_principal, grown);
        // PTD 1000 + the grown notional x 0.12 x 29/365.
        assert_close(
            events[2].payoff,
            dec!(1000) + grown * dec!(0.12) * dec!(29) / dec!(365),
        );
    }

    /// Without a termination date the capitalisation schedule rolls strictly
    /// before the analysis horizon (ump04: `to` 2018-01-01, last `IPCI` on
    /// 2017-01-01), or ten years past the status date without one.
    #[test]
    fn open_schedules_roll_strictly_before_the_horizon() {
        let mut raw = base_terms();
        raw["cycleAnchorDateOfInterestPayment"] = json!("2017-01-15T00:00:00");
        raw["cycleOfInterestPayment"] = json!("P1YL1");
        let risk = StateProvider::new().with_analysis_horizon(t("2020-01-15T00:00:00"));
        let events = UmpEngine
            .evaluate(&terms(raw.clone()), &risk)
            .expect("events");
        let ipci: Vec<NaiveDateTime> = events
            .iter()
            .filter(|e| e.event_type == EventType::InterestCapitalization)
            .map(|e| e.time)
            .collect();
        assert_eq!(
            ipci,
            vec![
                t("2017-01-15T00:00:00"),
                t("2018-01-15T00:00:00"),
                t("2019-01-15T00:00:00"),
            ]
        );
        let events = UmpEngine
            .evaluate(&terms(raw), &StateProvider::new())
            .expect("events");
        let last = events.last().expect("IPCI");
        assert_eq!(last.time, t("2025-01-15T00:00:00"));
    }

    /// The scheduled rate reset series observes `MOCRR` at the roll date;
    /// the reset rate accrues from the roll to the termination.
    #[test]
    fn scheduled_rate_resets_observe_the_market_object() {
        let mut raw = base_terms();
        raw["cycleAnchorDateOfRateReset"] = json!("2016-02-15T00:00:00");
        raw["cycleOfRateReset"] = json!("P1ML1");
        raw["marketObjectCodeOfRateReset"] = json!("EUR_Prim");
        raw["rateSpread"] = json!("0.01");
        raw["terminationDate"] = json!("2016-03-15T00:00:00");
        raw["priceAtTerminationDate"] = json!("1000");
        let risk = StateProvider::new().with_rate("EUR_Prim", t("2016-02-15T00:00:00"), dec!(0.06));
        let events = UmpEngine.evaluate(&terms(raw), &risk).expect("events");
        let types: Vec<EventType> = events.iter().map(|e| e.event_type).collect();
        assert_eq!(
            types,
            vec![
                EventType::InitialExchange,
                EventType::RateResetVariable,
                EventType::Termination
            ]
        );
        assert_close(events[1].state.nominal_interest_rate, dec!(0.07));
        // 1000 + 1000 x 0.12 x 31/365 (accrued into IPAC at the reset)
        //      + 1000 x 0.07 x 29/365 (accrual at the reset rate).
        assert_close(events[2].payoff, dec!(1015.7534246575342));
    }

    /// `RPL` mirrors the payoffs and the notional state.
    #[test]
    fn rpl_mirrors_the_payoff_orientation() {
        let mut raw = base_terms();
        raw["contractRole"] = json!("RPL");
        let risk = StateProvider::new().with_observed_event(observed(
            "2016-03-15T00:00:00",
            EventType::PrincipalRedemption,
        ));
        let events = UmpEngine.evaluate(&terms(raw), &risk).expect("events");
        assert_eq!(events[0].payoff, dec!(1000));
        assert_eq!(events[0].state.notional_principal, dec!(-1000));
        assert_eq!(events[1].payoff, dec!(-400));
        assert_eq!(events[1].state.notional_principal, dec!(-600));
    }

    /// Missing required attributes are reported.
    #[test]
    fn missing_required_attributes_are_reported() {
        let empty = ContractTerms::new(ContractType::Ump);
        assert!(matches!(
            UmpEngine.evaluate(&empty, &StateProvider::new()),
            Err(EngineError::MissingAttribute("notionalPrincipal"))
        ));
        let mut raw = base_terms();
        raw.as_object_mut().unwrap().remove("initialExchangeDate");
        assert!(matches!(
            UmpEngine.evaluate(&terms(raw), &StateProvider::new()),
            Err(EngineError::MissingAttribute("initialExchangeDate"))
        ));
        let mut raw = base_terms();
        raw.as_object_mut().unwrap().remove("dayCountConvention");
        assert!(matches!(
            UmpEngine.evaluate(&terms(raw), &StateProvider::new()),
            Err(EngineError::MissingAttribute("dayCountConvention"))
        ));
    }
}
