//! Epic delivery status — the one "is this epic going to make it?" answer
//! every screen shows. With a forecast, epics are burned down in the PO's
//! priority order (Jira rank) at the simulated throughput, so each gets a
//! finish date and a chance of meeting its target. Before enough sprints
//! have closed there is no throughput to simulate, and the status falls
//! back to progress against elapsed time.

use std::collections::HashMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::forecast::Projection;
use super::model::{Epic, Increment, Issue};
use super::progress::{epic_breakdown, expected_progress, ProgressBasis};
use super::thresholds::Thresholds;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DeliveryStatus {
    OffTrack,
    AtRisk,
    OnTrack,
    Done,
}

impl DeliveryStatus {
    pub fn is_risky(&self) -> bool {
        matches!(self, DeliveryStatus::AtRisk | DeliveryStatus::OffTrack)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EpicDelivery {
    pub status: DeliveryStatus,
    /// Why, in words, for the tooltip.
    pub reason: String,
    /// Work left, on `basis` (the increment's, so epics add up).
    pub remaining: f64,
    pub basis: ProgressBasis,
    /// The epic's end date, else the increment's.
    pub target: NaiveDate,
    pub p50_finish: Option<NaiveDate>,
    pub p85_finish: Option<NaiveDate>,
    /// Share of simulations finishing by `target`; `None` without a forecast.
    pub on_time_likelihood: Option<f64>,
    /// Nothing done or in progress yet.
    pub not_started: bool,
}

/// Planned epics in delivery order: Jira rank, then (unranked) the most
/// progressed first, then key.
pub fn delivery_order<'a>(epics: &'a [Epic], issues: &[Issue]) -> Vec<&'a Epic> {
    let progress: HashMap<&str, f64> = epics
        .iter()
        .map(|e| (e.key.as_str(), epic_breakdown(e, &children(issues, &e.key)).progress))
        .collect();
    let mut ordered: Vec<&Epic> = epics.iter().filter(|e| !e.removed_from_plan).collect();
    ordered.sort_by(|a, b| {
        a.rank
            .unwrap_or(u32::MAX)
            .cmp(&b.rank.unwrap_or(u32::MAX))
            .then(progress[b.key.as_str()].partial_cmp(&progress[a.key.as_str()]).unwrap())
            .then(a.key.cmp(&b.key))
    });
    ordered
}

/// Delivery status of every planned epic, keyed by epic. `scope` is the
/// increment's scope (what remaining work is measured on); `basis` its
/// progress basis. With a forecast, an epic is on track when at least
/// `on_track_likelihood` of simulations meet its target and at risk down to
/// `at_risk_likelihood`; without one, at risk when it lags elapsed time by
/// more than `at_risk_lag` and off track at twice that.
#[allow(clippy::too_many_arguments)]
pub fn assess(
    increment: &Increment,
    epics: &[Epic],
    issues: &[Issue],
    scope: &[Issue],
    basis: ProgressBasis,
    projection: Option<&Projection>,
    thresholds: &Thresholds,
    today: NaiveDate,
) -> HashMap<String, EpicDelivery> {
    let ranked = epics.iter().any(|e| e.rank.is_some());
    let order = if ranked { "in rank order" } else { "most progressed first" };
    let mut ahead = 0.0;
    let mut out = HashMap::new();
    for e in delivery_order(epics, issues) {
        let b = epic_breakdown(e, &children(issues, &e.key));
        let remaining: f64 = scope
            .iter()
            .filter(|i| i.epic_key == e.key && i.in_scope() && !i.is_done())
            .map(|i| match basis {
                ProgressBasis::StoryPoints => i.effective_sp,
                ProgressBasis::ItemCount => 1.0,
            })
            .sum();
        let target = e.end_date.unwrap_or(increment.end_date);
        let not_started = b.done_count == 0 && b.in_progress_count == 0;
        let mut d = EpicDelivery {
            status: DeliveryStatus::OnTrack,
            reason: String::new(),
            remaining,
            basis,
            target,
            p50_finish: None,
            p85_finish: None,
            on_time_likelihood: None,
            not_started,
        };

        if (b.total_count > 0 && b.progress >= 1.0) || (b.total_count == 0 && remaining <= 0.0) {
            d.status = DeliveryStatus::Done;
            d.reason = "All in-scope work is done.".into();
        } else if let Some(p) = projection {
            // Everything ranked above this epic finishes first.
            ahead += remaining;
            let (p50, p85, likelihood) = p.finish(ahead, target);
            d.p50_finish = p50;
            d.p85_finish = p85;
            d.on_time_likelihood = Some(likelihood);
            d.status = if likelihood >= thresholds.on_track_likelihood {
                DeliveryStatus::OnTrack
            } else if likelihood >= thresholds.at_risk_likelihood {
                DeliveryStatus::AtRisk
            } else {
                DeliveryStatus::OffTrack
            };
            d.reason = format!(
                "{:.0}% of simulations finish it by {target}, working the epics {order} at the team's throughput.",
                likelihood * 100.0
            );
        } else {
            let expected = expected_progress(e.start_date.unwrap_or(increment.start_date), target, today);
            let lag = expected - b.progress;
            d.status = if lag > 2.0 * thresholds.at_risk_lag {
                DeliveryStatus::OffTrack
            } else if lag > thresholds.at_risk_lag {
                DeliveryStatus::AtRisk
            } else {
                DeliveryStatus::OnTrack
            };
            d.reason = format!(
                "{:.0}% done with {:.0}% of its time gone (no forecast until two sprints have closed).",
                b.progress * 100.0,
                expected * 100.0
            );
        }
        out.insert(e.key.clone(), d);
    }
    out
}

fn children(issues: &[Issue], epic_key: &str) -> Vec<Issue> {
    issues.iter().filter(|i| i.epic_key == epic_key).cloned().collect()
}

/// Open blocked issues under an epic.
pub fn blocked_count(issues: &[Issue], epic_key: &str) -> u32 {
    issues
        .iter()
        .filter(|i| i.epic_key == epic_key && i.in_scope() && !i.is_done() && i.blocked)
        .count() as u32
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::forecast::project;
    use crate::domain::model::test_support::*;
    use crate::domain::model::{IssueSprint, Sprint, SprintState, StatusCategory::*};
    use crate::domain::progress::{breakdown, increment_scope, planned_issues};
    use chrono::Duration;

    fn increment() -> Increment {
        Increment {
            id: 1,
            name: "Increment 25".into(),
            jql: String::new(),
            start_date: date(2026, 1, 5),
            end_date: date(2026, 3, 27),
            is_active: true,
        }
    }

    fn ranked(key: &str, rank: u32) -> Epic {
        let mut e = epic(key, key);
        e.rank = Some(rank);
        e
    }

    fn sprints() -> Vec<Sprint> {
        (0..6)
            .map(|n| {
                let start = dt(2026, 1, 5) + Duration::days(14 * n);
                let state = match n {
                    0 | 1 => SprintState::Closed,
                    2 => SprintState::Active,
                    _ => SprintState::Future,
                };
                sprint(n + 1, &format!("S{}", n + 1), state, start, start + Duration::days(14))
            })
            .collect()
    }

    fn run(epics: &[Epic], issues: &[Issue], with_forecast: bool) -> HashMap<String, EpicDelivery> {
        let inc = increment();
        let scope = increment_scope(&inc, epics, issues);
        let planned = planned_issues(epics, issues);
        let now = dt(2026, 2, 2);
        let projection = with_forecast
            .then(|| project(&inc, &sprints(), &scope, &planned, now))
            .flatten();
        assert_eq!(projection.is_some(), with_forecast);
        let t = Thresholds::default();
        assess(&inc, epics, issues, &scope, breakdown(&scope).basis, projection.as_ref(), &t, now.date_naive())
    }

    #[test]
    fn epics_are_burned_down_in_rank_order() {
        // 10 SP per sprint, four sprints left = 40 SP of capacity. The
        // top-ranked 30 SP fit; the next 30 SP don't.
        let mut issues = Vec::new();
        for (n, sprint_id) in [(1, 1), (2, 2)] {
            let mut i = issue(&format!("D-{n}"), "E-DONE", 10.0, Done);
            i.sprints = vec![IssueSprint { sprint_id, was_committed: true, added_mid_sprint: false, done_at_close: Some(true) }];
            issues.push(i);
        }
        issues.push(issue("A-1", "E-TOP", 30.0, InProgress));
        issues.push(issue("B-1", "E-NEXT", 30.0, New));
        // Ranked so the done epic sits between the two open ones.
        let epics = vec![ranked("E-NEXT", 3), ranked("E-DONE", 2), ranked("E-TOP", 1)];

        let d = run(&epics, &issues, true);
        assert_eq!(d["E-DONE"].status, DeliveryStatus::Done);
        assert_eq!(d["E-TOP"].status, DeliveryStatus::OnTrack, "{}", d["E-TOP"].reason);
        assert_eq!(d["E-NEXT"].status, DeliveryStatus::OffTrack, "{}", d["E-NEXT"].reason);
        assert!(d["E-NEXT"].not_started);
        assert!(d["E-TOP"].p50_finish < d["E-NEXT"].p50_finish);
        assert_eq!(d["E-NEXT"].remaining, 30.0);
    }

    #[test]
    fn without_a_forecast_status_follows_elapsed_time() {
        // A month in (~33% of the time), nothing done: lag > 30% -> off track
        // for the big epic; a half-done epic is on track.
        let issues = vec![
            issue("A-1", "E-1", 8.0, New),
            issue("B-1", "E-2", 5.0, Done),
            issue("B-2", "E-2", 5.0, New),
        ];
        let epics = vec![epic("E-1", "Behind"), epic("E-2", "Fine")];
        let inc = increment();
        let scope = increment_scope(&inc, &epics, &issues);
        let t = Thresholds::default();
        let d = assess(&inc, &epics, &issues, &scope, ProgressBasis::StoryPoints, None, &t, date(2026, 2, 10));
        assert_eq!(d["E-1"].status, DeliveryStatus::OffTrack, "{}", d["E-1"].reason);
        assert_eq!(d["E-2"].status, DeliveryStatus::OnTrack);
        assert!(d["E-1"].on_time_likelihood.is_none());
    }

    #[test]
    fn removed_epics_get_no_status() {
        let mut gone = epic("E-9", "Dropped");
        gone.removed_from_plan = true;
        let d = run(&[gone], &[issue("A-1", "E-9", 3.0, New)], false);
        assert!(d.is_empty());
    }
}
