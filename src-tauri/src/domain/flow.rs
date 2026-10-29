//! Blockers and ageing work in progress: what is stuck, and what has been
//! in flight longer than a sprint. Covers all of the team's work — the plan
//! and the unplanned work in its sprints.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::model::{Epic, Issue, StatusCategory, WorkOrigin};

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WipItem {
    pub issue: Issue,
    pub epic_name: Option<String>,
    /// Days since the issue last moved into progress (or was created).
    #[ts(type = "number")]
    pub age_days: i64,
    pub ageing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FlowReport {
    /// Open issues in a blocked status, oldest first.
    pub blocked: Vec<WipItem>,
    /// Issues in progress, oldest first.
    pub in_progress: Vec<WipItem>,
    /// In progress longer than this (one sprint) is ageing.
    #[ts(type = "number")]
    pub ageing_after_days: i64,
    pub blocked_sp: f64,
    pub ageing_count: u32,
}

/// The team's work: children of planned epics plus the unplanned work in
/// the increment's sprints.
pub fn team_work(epics: &[Epic], issues: &[Issue]) -> Vec<Issue> {
    issues
        .iter()
        .filter(|i| {
            i.origin != WorkOrigin::Planned
                || epics.iter().any(|e| e.key == i.epic_key && !e.removed_from_plan)
        })
        .cloned()
        .collect()
}

/// When the issue last entered "in progress"; its creation when the
/// history doesn't say.
pub fn in_progress_since(issue: &Issue) -> DateTime<Utc> {
    issue
        .status_events
        .iter()
        .rev()
        .find(|ev| ev.to == StatusCategory::InProgress && ev.from != StatusCategory::InProgress)
        .map(|ev| ev.at)
        .unwrap_or(issue.created)
}

pub fn report(epics: &[Epic], issues: &[Issue], ageing_after_days: i64, now: DateTime<Utc>) -> FlowReport {
    let open: Vec<Issue> = team_work(epics, issues)
        .into_iter()
        .filter(|i| i.in_scope() && !i.is_done())
        .collect();
    let item = |i: &Issue| {
        let age_days = (now - in_progress_since(i)).num_days().max(0);
        WipItem {
            epic_name: epics.iter().find(|e| e.key == i.epic_key).map(|e| e.name.clone()),
            age_days,
            ageing: i.status_category == StatusCategory::InProgress && age_days > ageing_after_days,
            issue: i.clone(),
        }
    };
    let oldest_first = |mut v: Vec<WipItem>| {
        v.sort_by(|a, b| b.age_days.cmp(&a.age_days).then(a.issue.key.cmp(&b.issue.key)));
        v
    };
    let blocked = oldest_first(open.iter().filter(|i| i.blocked).map(item).collect());
    let in_progress = oldest_first(
        open.iter()
            .filter(|i| i.status_category == StatusCategory::InProgress)
            .map(item)
            .collect(),
    );
    FlowReport {
        blocked_sp: blocked.iter().map(|w| w.issue.effective_sp).sum(),
        ageing_count: in_progress.iter().filter(|w| w.ageing).count() as u32,
        blocked,
        in_progress,
        ageing_after_days,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::test_support::*;
    use crate::domain::model::{StatusCategory::*, StatusEvent};

    #[test]
    fn ages_work_from_when_it_last_started() {
        let mut restarted = issue("A-1", "E-1", 5.0, InProgress);
        restarted.status_events = vec![
            StatusEvent { at: dt(2026, 1, 5), from: New, to: InProgress },
            StatusEvent { at: dt(2026, 1, 10), from: InProgress, to: Done },
            StatusEvent { at: dt(2026, 2, 1), from: Done, to: InProgress },
        ];
        let mut stuck = issue("A-2", "E-1", 3.0, InProgress);
        stuck.status_events = vec![StatusEvent { at: dt(2026, 1, 6), from: New, to: InProgress }];
        stuck.blocked = true;
        let mut support = issue("S-1", "", 1.0, InProgress);
        support.origin = WorkOrigin::NoEpic;
        let mut dropped = epic("E-9", "Removed");
        dropped.removed_from_plan = true;
        let issues = vec![restarted, stuck, support, issue("Z-1", "E-9", 2.0, InProgress), issue("A-3", "E-1", 1.0, Done)];

        let r = report(&[epic("E-1", "Planned"), dropped], &issues, 14, dt(2026, 2, 10));
        let keys: Vec<&str> = r.in_progress.iter().map(|w| w.issue.key.as_str()).collect();
        assert_eq!(keys, vec!["S-1", "A-2", "A-1"], "oldest first; removed epics' work left out");
        assert_eq!(r.in_progress[2].age_days, 9, "restarted on Feb 1");
        assert!(!r.in_progress[2].ageing);
        assert!(r.in_progress[1].ageing, "35 days in progress");
        assert_eq!(r.blocked.len(), 1);
        assert_eq!(r.blocked_sp, 3.0);
        assert_eq!(r.ageing_count, 2);
        assert_eq!(r.in_progress[1].epic_name.as_deref(), Some("Planned"));
    }
}
