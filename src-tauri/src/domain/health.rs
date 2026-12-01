//! Data health: the gaps in Jira (and in the configuration) that make the
//! numbers less trustworthy, each with the issues behind it so it can be
//! fixed in Jira.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::model::{Epic, Increment, Issue, WorkOrigin};
use super::progress::{breakdown, epic_status_note, increment_scope};
use super::thresholds::min_estimate_coverage;
use super::view::InsightSeverity;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HealthCheck {
    pub id: String,
    pub severity: InsightSeverity,
    pub title: String,
    pub detail: String,
    /// Issues or epics behind the check, for "Open in Jira".
    pub keys: Vec<String>,
    /// In-app page that fixes or explains it.
    pub link: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HealthReport {
    /// Worst first.
    pub checks: Vec<HealthCheck>,
    /// What the last sync reported.
    pub sync_warnings: Vec<String>,
}

/// Configuration facts the checks need.
pub struct Setup {
    pub story_points_mapped: bool,
    pub boards_selected: bool,
    pub has_baseline: bool,
    pub increment_started: bool,
}

pub fn report(
    increment: &Increment,
    epics: &[Epic],
    issues: &[Issue],
    increment_sprint_ids: &[i64],
    setup: &Setup,
    sync_warnings: Vec<String>,
) -> HealthReport {
    let mut checks: Vec<HealthCheck> = Vec::new();
    let mut add = |id: &str, severity: InsightSeverity, title: String, detail: &str, keys: Vec<String>, link: Option<&str>| {
        checks.push(HealthCheck {
            id: id.into(),
            severity,
            title,
            detail: detail.into(),
            keys,
            link: link.map(Into::into),
        })
    };

    if !setup.story_points_mapped {
        add(
            "no-story-points-field",
            InsightSeverity::Critical,
            "No Story Points field is mapped".into(),
            "Every estimate reads as missing, so progress can only count items. Map the field in Settings.",
            vec![],
            Some("/settings"),
        );
    }

    let scope = increment_scope(increment, epics, issues);
    let b = breakdown(&scope);
    let unestimated: Vec<String> = scope
        .iter()
        .filter(|i| i.in_scope() && !i.is_done() && i.sp.is_none() && i.issue_type != "Epic")
        .map(|i| i.key.clone())
        .collect();
    if !unestimated.is_empty() {
        let low = b.estimate_coverage < min_estimate_coverage();
        add(
            "unestimated",
            if low { InsightSeverity::Warning } else { InsightSeverity::Info },
            format!("{} open issue(s) have no estimate", unestimated.len()),
            if low {
                "Too few estimates for story points, so progress and the forecast count items instead."
            } else {
                "They're counted at the median estimate of their issue type until someone sizes them."
            },
            unestimated,
            None,
        );
    }

    let planned: Vec<&Epic> = epics.iter().filter(|e| !e.removed_from_plan).collect();
    let children = |e: &Epic| -> Vec<Issue> { issues.iter().filter(|i| i.epic_key == e.key).cloned().collect() };
    let childless: Vec<String> = planned
        .iter()
        .filter(|e| children(e).is_empty())
        .map(|e| e.key.clone())
        .collect();
    if !childless.is_empty() {
        add(
            "no-children",
            InsightSeverity::Info,
            format!("{} epic(s) have no child issues", childless.len()),
            "Their progress is all-or-nothing on the epic's own status. Break them down in Jira.",
            childless,
            None,
        );
    }

    let mismatched: Vec<String> = planned
        .iter()
        .filter(|e| epic_status_note(e, &children(e)).is_some())
        .map(|e| e.key.clone())
        .collect();
    if !mismatched.is_empty() {
        add(
            "status-mismatch",
            InsightSeverity::Info,
            format!("{} epic(s) disagree with their child issues", mismatched.len()),
            "Closed with open children, or all children done but still open. Close the epic or its leftovers.",
            mismatched,
            None,
        );
    }

    let undated: Vec<String> = planned
        .iter()
        .filter(|e| e.start_date.is_none() || e.end_date.is_none())
        .map(|e| e.key.clone())
        .collect();
    if !undated.is_empty() {
        add(
            "undated-epics",
            InsightSeverity::Info,
            format!("{} epic(s) have no start or end date", undated.len()),
            "The delivery board measures them against the increment end, and the timeline can't place them. Drag them into place on the Epic plan page.",
            undated,
            None,
        );
    }

    let no_epic: Vec<String> = issues
        .iter()
        .filter(|i| i.origin == WorkOrigin::NoEpic && i.in_scope())
        .map(|i| i.key.clone())
        .collect();
    if !no_epic.is_empty() {
        add(
            "no-epic",
            InsightSeverity::Info,
            format!("{} issue(s) in the increment's sprints have no epic", no_epic.len()),
            "They show as unplanned work. Link them to an epic if they belong to the plan.",
            no_epic,
            None,
        );
    }

    if !increment_sprint_ids.is_empty() {
        let unscheduled: Vec<String> = scope
            .iter()
            .filter(|i| i.in_scope() && !i.is_done() && i.issue_type != "Epic")
            .filter(|i| !i.sprints.iter().any(|l| increment_sprint_ids.contains(&l.sprint_id)))
            .map(|i| i.key.clone())
            .collect();
        if !unscheduled.is_empty() {
            add(
                "unscheduled",
                InsightSeverity::Info,
                format!("{} open planned issue(s) aren't in any of the increment's sprints", unscheduled.len()),
                "Normal early in the increment; late in it, this is work that won't happen.",
                unscheduled,
                None,
            );
        }
    }

    if !setup.boards_selected {
        add(
            "no-boards",
            InsightSeverity::Info,
            "No team boards selected".into(),
            "Sprints are matched by name, which can miss a team's sprints. Pick the boards in Settings.",
            vec![],
            Some("/settings"),
        );
    }
    if setup.increment_started && !setup.has_baseline {
        add(
            "no-baseline",
            InsightSeverity::Info,
            "No scope baseline yet".into(),
            "Sync once to record the scope at the increment start; scope change is measured against it.",
            vec![],
            Some("/scope"),
        );
    }

    checks.sort_by_key(|c| std::cmp::Reverse(c.severity));
    HealthReport { checks, sync_warnings }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::test_support::*;
    use crate::domain::model::{IssueSprint, StatusCategory::*};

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

    #[test]
    fn lists_gaps_with_their_issues_worst_first() {
        let mut unestimated = issue("A-1", "E-1", 0.0, New);
        unestimated.sp = None;
        let mut scheduled = issue("A-2", "E-1", 3.0, New);
        scheduled.sprints = vec![IssueSprint { sprint_id: 7, was_committed: true, added_mid_sprint: false, done_at_close: None }];
        let mut support = issue("S-1", "", 1.0, New);
        support.origin = WorkOrigin::NoEpic;
        let mut dated = epic("E-1", "Dated");
        dated.start_date = Some(date(2026, 1, 5));
        dated.end_date = Some(date(2026, 2, 1));
        let epics = vec![dated, epic("E-2", "Childless")];
        let setup = Setup { story_points_mapped: false, boards_selected: true, has_baseline: true, increment_started: true };

        let r = report(&increment(), &epics, &[unestimated, scheduled, support], &[7], &setup, vec!["w".into()]);
        let ids: Vec<&str> = r.checks.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids[0], "no-story-points-field");
        let keys = |id: &str| r.checks.iter().find(|c| c.id == id).map(|c| c.keys.clone()).unwrap_or_default();
        assert_eq!(keys("unestimated"), vec!["A-1"]);
        assert_eq!(keys("no-children"), vec!["E-2"]);
        assert_eq!(keys("undated-epics"), vec!["E-2"]);
        assert_eq!(keys("no-epic"), vec!["S-1"]);
        assert_eq!(keys("unscheduled"), vec!["A-1"], "A-2 is in sprint 7; the childless epic isn't an issue");
        assert!(!ids.contains(&"no-boards") && !ids.contains(&"no-baseline"));
        assert_eq!(r.sync_warnings, vec!["w"]);
    }
}
