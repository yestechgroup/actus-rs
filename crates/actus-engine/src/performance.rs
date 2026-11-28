//! Contract performance (`PRF`) of the loan family (SI-015).
//!
//! The techspec carries `Prf` as a state (PAM states table: `Prf(t0) =
//! PRF`) and schedules a credit event `CE` whenever it changes (PAM schedule
//! `t^CE`), with a zero payoff and the `AD` transition. This module builds
//! the ordered list of those changes for one contract:
//!
//! - observed credit events ([`RiskFactorProvider::observed_credit_events`])
//!   naming the contract's `contractID` and carrying `PF`, `DL`, `DQ` or `DF`;
//! - escalations from the grace and delinquency periods: a delayed contract
//!   becomes delinquent at `NPD + GRP`, and a delayed or delinquent one
//!   defaults at `NPD + DQP`, unless an observation changes the stage first.
//!
//! Default is absorbing: nothing follows a `DF`. The engines apply each
//! change through their `AD` transition and stop the schedule at a default.

use chrono::NaiveDateTime;

use actus_model::{ContractPerformance, ContractTerms};

use crate::common::add_period;
use crate::daycount::normalize_timestamp;
use crate::risk::RiskFactorProvider;
use crate::state::ContractState;
use crate::EngineError;

/// One change of the contract performance state, reported as a `CE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PerformanceChange {
    /// The time of the change: the observation time, or the escalation time.
    pub time: NaiveDateTime,
    /// The performance the contract enters.
    pub performance: ContractPerformance,
    /// The non-performing date after the change: kept through the
    /// non-performing stages, set when the contract leaves `PF` and cleared
    /// when it cures.
    pub non_performing_date: Option<NaiveDateTime>,
}

/// Whether `performance` is a credit stage the loan family tracks. `MA` and
/// `TE` are lifecycle states, which the maturity and termination events
/// drive.
fn is_credit_stage(performance: ContractPerformance) -> bool {
    matches!(
        performance,
        ContractPerformance::Performant
            | ContractPerformance::Delayed
            | ContractPerformance::Delinquent
            | ContractPerformance::Default
    )
}

/// The contract performance at the status date: the `contractPerformance`
/// term (default `PF`). `MA` and `TE` are not credit stages and count as
/// performing.
fn initial_performance(terms: &ContractTerms) -> ContractPerformance {
    terms
        .contract_performance
        .filter(|performance| is_credit_stage(*performance))
        .unwrap_or_default()
}

/// Whether the contract is already in default at the status date: the
/// engines then report no events (SI-015).
pub(crate) fn defaulted_at_start(terms: &ContractTerms) -> bool {
    initial_performance(terms) == ContractPerformance::Default
}

/// The next escalation from `current`, measured from the non-performing date
/// `npd`, no earlier than `since` (the last change) and after `t0`.
///
/// From `DL` the candidates are `DQ` at `NPD + GRP` and `DF` at
/// `NPD + DQP`; from `DQ` only the latter. The earliest candidate wins, and
/// a default wins a tie.
fn next_escalation(
    current: ContractPerformance,
    npd: Option<NaiveDateTime>,
    since: NaiveDateTime,
    t0: NaiveDateTime,
    terms: &ContractTerms,
) -> Result<Option<(NaiveDateTime, ContractPerformance)>, EngineError> {
    let Some(npd) = npd else {
        return Ok(None);
    };
    let at = |period: &Option<String>, attribute: &str| -> Result<_, EngineError> {
        period
            .as_deref()
            .map(|raw| add_period(npd, raw, terms, attribute))
            .transpose()
            .map(|time| time.filter(|time| *time >= since && *time > t0))
    };
    let default = at(&terms.delinquency_period, "delinquencyPeriod")?
        .map(|time| (time, ContractPerformance::Default));
    let delinquent = if current == ContractPerformance::Delayed {
        at(&terms.grace_period, "gracePeriod")?.map(|time| (time, ContractPerformance::Delinquent))
    } else {
        None
    };
    Ok(match current {
        ContractPerformance::Delayed | ContractPerformance::Delinquent => {
            match (delinquent, default) {
                (Some(dq), Some(df)) if dq.0 < df.0 => Some(dq),
                (Some(dq), None) => Some(dq),
                (_, df) => df,
            }
        }
        _ => None,
    })
}

/// The performance changes of the contract after the status date `t0`, in
/// time order (SI-015).
///
/// Observed credit events at or before `t0` are history: the terms give the
/// performance at `t0`. An observation that repeats the current stage is no
/// change. An observation and an escalation at the same time apply the
/// observation first. Nothing follows a default.
pub(crate) fn performance_changes(
    terms: &ContractTerms,
    risk: &dyn RiskFactorProvider,
    t0: NaiveDateTime,
) -> Result<Vec<PerformanceChange>, EngineError> {
    let t0 = normalize_timestamp(t0);
    let mut observed: Vec<(NaiveDateTime, ContractPerformance)> = match terms.contract_id.as_deref()
    {
        None => Vec::new(),
        Some(id) => risk
            .observed_credit_events()
            .into_iter()
            .filter(|event| event.contract_id.as_deref() == Some(id))
            .filter(|event| normalize_timestamp(event.time) > t0)
            .filter_map(|event| {
                event
                    .performance
                    .filter(|performance| is_credit_stage(*performance))
                    .map(|performance| (event.time, performance))
            })
            .collect(),
    };
    observed.sort_by_key(|(time, _)| normalize_timestamp(*time));

    let mut current = initial_performance(terms);
    let mut npd = if current == ContractPerformance::Performant {
        None
    } else {
        terms.non_performing_date
    };
    let mut since = t0;
    let mut changes = Vec::new();
    let mut observations = observed.into_iter().peekable();
    while current != ContractPerformance::Default {
        let escalation = next_escalation(current, npd, since, t0, terms)?;
        let next_observed = observations.peek().copied();
        let (time, performance) = match (next_observed, escalation) {
            (Some(obs), Some(esc)) if normalize_timestamp(obs.0) > esc.0 => esc,
            (Some(obs), _) => {
                observations.next();
                obs
            }
            (None, Some(esc)) => esc,
            (None, None) => break,
        };
        since = normalize_timestamp(time);
        if performance == current {
            continue;
        }
        npd = match performance {
            ContractPerformance::Performant => None,
            _ if current == ContractPerformance::Performant => Some(since),
            _ => npd,
        };
        current = performance;
        changes.push(PerformanceChange {
            time,
            performance,
            non_performing_date: npd,
        });
    }
    Ok(changes)
}

/// `Prf⁺` and `NPD⁺` of a credit event: the state transition on top of the
/// engine's `AD` transition.
pub(crate) fn apply_performance(state: &mut ContractState, change: &PerformanceChange) {
    state.contract_performance = change.performance;
    state.non_performing_date = change.non_performing_date;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::{ObservedCreditEvent, StateProvider};
    use actus_model::ContractType;

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").unwrap()
    }

    fn terms() -> ContractTerms {
        let mut terms = ContractTerms::new(ContractType::Pam);
        terms.contract_id = Some("loan01".to_string());
        terms
    }

    fn risk(events: &[(&str, &str, ContractPerformance)]) -> StateProvider {
        events
            .iter()
            .fold(StateProvider::default(), |risk, (id, time, performance)| {
                risk.with_observed_credit_event(ObservedCreditEvent {
                    time: t(time),
                    contract_id: Some((*id).to_string()),
                    performance: Some(*performance),
                })
            })
    }

    fn stages(changes: &[PerformanceChange]) -> Vec<(NaiveDateTime, ContractPerformance)> {
        changes.iter().map(|c| (c.time, c.performance)).collect()
    }

    const T0: &str = "2013-01-01T00:00:00";

    #[test]
    fn observations_of_other_contracts_and_repeats_are_no_change() {
        let risk = risk(&[
            ("other", "2013-02-01T00:00:00", ContractPerformance::Default),
            (
                "loan01",
                "2013-03-01T00:00:00",
                ContractPerformance::Performant,
            ),
            (
                "loan01",
                "2013-04-01T00:00:00",
                ContractPerformance::Delayed,
            ),
            (
                "loan01",
                "2013-05-01T00:00:00",
                ContractPerformance::Delayed,
            ),
            (
                "loan01",
                "2013-06-01T00:00:00",
                ContractPerformance::Matured,
            ),
        ]);
        let changes = performance_changes(&terms(), &risk, t(T0)).unwrap();
        assert_eq!(
            stages(&changes),
            vec![(t("2013-04-01T00:00:00"), ContractPerformance::Delayed)]
        );
        assert_eq!(
            changes[0].non_performing_date,
            Some(t("2013-04-01T00:00:00"))
        );
    }

    #[test]
    fn without_a_contract_id_nothing_applies() {
        let risk = risk(&[(
            "loan01",
            "2013-02-01T00:00:00",
            ContractPerformance::Default,
        )]);
        let mut terms = terms();
        terms.contract_id = None;
        assert!(performance_changes(&terms, &risk, t(T0))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn observations_up_to_the_status_date_are_history() {
        let risk = risk(&[("loan01", T0, ContractPerformance::Default)]);
        assert!(performance_changes(&terms(), &risk, t(T0))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn grace_and_delinquency_periods_escalate_from_the_non_performing_date() {
        let risk = risk(&[(
            "loan01",
            "2013-02-01T00:00:00",
            ContractPerformance::Delayed,
        )]);
        let mut terms = terms();
        terms.grace_period = Some("P15D".to_string());
        terms.delinquency_period = Some("P2M".to_string());
        let changes = performance_changes(&terms, &risk, t(T0)).unwrap();
        assert_eq!(
            stages(&changes),
            vec![
                (t("2013-02-01T00:00:00"), ContractPerformance::Delayed),
                (t("2013-02-16T00:00:00"), ContractPerformance::Delinquent),
                (t("2013-04-01T00:00:00"), ContractPerformance::Default),
            ]
        );
        assert!(changes
            .iter()
            .all(|c| c.non_performing_date == Some(t("2013-02-01T00:00:00"))));
    }

    #[test]
    fn a_cure_cancels_the_escalation_and_a_new_delay_re_anchors_it() {
        let risk = risk(&[
            (
                "loan01",
                "2013-02-01T00:00:00",
                ContractPerformance::Delayed,
            ),
            (
                "loan01",
                "2013-02-10T00:00:00",
                ContractPerformance::Performant,
            ),
            (
                "loan01",
                "2013-03-01T00:00:00",
                ContractPerformance::Delayed,
            ),
        ]);
        let mut terms = terms();
        terms.grace_period = Some("P15D".to_string());
        let changes = performance_changes(&terms, &risk, t(T0)).unwrap();
        assert_eq!(
            stages(&changes),
            vec![
                (t("2013-02-01T00:00:00"), ContractPerformance::Delayed),
                (t("2013-02-10T00:00:00"), ContractPerformance::Performant),
                (t("2013-03-01T00:00:00"), ContractPerformance::Delayed),
                (t("2013-03-16T00:00:00"), ContractPerformance::Delinquent),
            ]
        );
        assert_eq!(changes[1].non_performing_date, None);
        assert_eq!(
            changes[3].non_performing_date,
            Some(t("2013-03-01T00:00:00"))
        );
    }

    #[test]
    fn delinquency_period_alone_defaults_a_delayed_contract() {
        let risk = risk(&[(
            "loan01",
            "2013-02-01T00:00:00",
            ContractPerformance::Delayed,
        )]);
        let mut terms = terms();
        terms.delinquency_period = Some("P1W".to_string());
        let changes = performance_changes(&terms, &risk, t(T0)).unwrap();
        assert_eq!(
            stages(&changes),
            vec![
                (t("2013-02-01T00:00:00"), ContractPerformance::Delayed),
                (t("2013-02-08T00:00:00"), ContractPerformance::Default),
            ]
        );
    }

    #[test]
    fn a_default_wins_a_tie_and_is_absorbing() {
        let risk = risk(&[
            (
                "loan01",
                "2013-02-01T00:00:00",
                ContractPerformance::Delayed,
            ),
            (
                "loan01",
                "2013-03-01T00:00:00",
                ContractPerformance::Performant,
            ),
        ]);
        let mut terms = terms();
        terms.grace_period = Some("P10D".to_string());
        terms.delinquency_period = Some("P10D".to_string());
        let changes = performance_changes(&terms, &risk, t(T0)).unwrap();
        assert_eq!(
            stages(&changes),
            vec![
                (t("2013-02-01T00:00:00"), ContractPerformance::Delayed),
                (t("2013-02-11T00:00:00"), ContractPerformance::Default),
            ]
        );
    }

    #[test]
    fn an_observation_applies_before_a_simultaneous_escalation() {
        let risk = risk(&[
            (
                "loan01",
                "2013-02-01T00:00:00",
                ContractPerformance::Delayed,
            ),
            (
                "loan01",
                "2013-02-16T00:00:00",
                ContractPerformance::Performant,
            ),
        ]);
        let mut terms = terms();
        terms.grace_period = Some("P15D".to_string());
        let changes = performance_changes(&terms, &risk, t(T0)).unwrap();
        assert_eq!(
            changes.last().unwrap().performance,
            ContractPerformance::Performant
        );
        assert_eq!(changes.len(), 2);
    }

    #[test]
    fn an_initial_stage_escalates_from_the_non_performing_date_term() {
        let mut terms = terms();
        terms.contract_performance = Some(ContractPerformance::Delayed);
        terms.non_performing_date = Some(t("2012-12-01T00:00:00"));
        terms.grace_period = Some("P1M".to_string());
        terms.delinquency_period = Some("P3M".to_string());
        // `NPD + GRP` is history at t0; only the default lies ahead.
        let changes = performance_changes(&terms, &StateProvider::default(), t(T0)).unwrap();
        assert_eq!(
            stages(&changes),
            vec![(t("2013-03-01T00:00:00"), ContractPerformance::Default)]
        );

        terms.non_performing_date = None;
        assert!(
            performance_changes(&terms, &StateProvider::default(), t(T0))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn lifecycle_terms_count_as_performing_and_default_terms_start_defaulted() {
        let mut terms = terms();
        terms.contract_performance = Some(ContractPerformance::Matured);
        assert!(!defaulted_at_start(&terms));
        terms.contract_performance = Some(ContractPerformance::Default);
        assert!(defaulted_at_start(&terms));
        let risk = risk(&[(
            "loan01",
            "2013-02-01T00:00:00",
            ContractPerformance::Performant,
        )]);
        assert!(performance_changes(&terms, &risk, t(T0))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn an_invalid_period_is_an_error() {
        let risk = risk(&[(
            "loan01",
            "2013-02-01T00:00:00",
            ContractPerformance::Delayed,
        )]);
        let mut terms = terms();
        terms.grace_period = Some("15D".to_string());
        assert!(matches!(
            performance_changes(&terms, &risk, t(T0)),
            Err(EngineError::InvalidTransition(message)) if message.contains("gracePeriod")
        ));
    }

    #[test]
    fn apply_performance_sets_both_states() {
        let mut state = ContractState::initial(&terms());
        let change = PerformanceChange {
            time: t("2013-02-01T00:00:00"),
            performance: ContractPerformance::Delinquent,
            non_performing_date: Some(t("2013-01-15T00:00:00")),
        };
        apply_performance(&mut state, &change);
        assert_eq!(state.contract_performance, ContractPerformance::Delinquent);
        assert_eq!(state.non_performing_date, Some(t("2013-01-15T00:00:00")));
    }
}
