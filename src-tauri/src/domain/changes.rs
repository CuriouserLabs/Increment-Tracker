//! What changed over the last few days — for stand-ups and stakeholder
//! updates. Rebuilt from the issues' own history, so it needs no earlier
//! copy of the data: work finished, reopened or created in the window,
//! epics completed, and progress then versus now.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::flow::team_work;
use super::model::{Epic, Issue, Snapshot, StatusCategory};
use super::progress::{breakdown, epic_breakdown, ProgressBasis};

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChangeReport {
    pub since: DateTime<Utc>,
    pub days: u32,
    pub basis: ProgressBasis,
    /// Increment progress at `since` and now, on `basis`.
    pub progress_then: f64,
    pub progress_now: f64,
    /// Scope from the last sync at or before `since`; `None` when there was none.
    pub scope_then_sp: Option<f64>,
    pub scope_now_sp: f64,
    /// Team work (planned and unplanned) finished in the window.
    pub completed: Vec<Issue>,
    pub completed_sp: f64,
    /// Team work created in the window.
    pub created: Vec<Issue>,
    /// Work that went from done back to open in the window and is still open.
    pub reopened: Vec<Issue>,
    /// Planned epics whose last open work finished in the window.
    pub epics_completed: Vec<Epic>,
}

/// `scope` is the increment's scope; `issues` everything cached for it.
pub fn report(
    epics: &[Epic],
    issues: &[Issue],
    scope: &[Issue],
    snapshots: &[Snapshot],
    days: u32,
    now: DateTime<Utc>,
) -> ChangeReport {
    let since = now - Duration::days(days as i64);
    let team = team_work(epics, issues);

    // Progress then: the items that existed then, in the state they were in.
    let then: Vec<Issue> = scope
        .iter()
        .filter(|i| i.created <= since)
        .map(|i| {
            let mut past = i.clone();
            past.status_category = i.category_at(since);
            past
        })
        .collect();
    let b_now = breakdown(scope);
    let b_then = breakdown(&then);
    let share = |b: &super::progress::ProgressBreakdown| match b_now.basis {
        ProgressBasis::StoryPoints => b.sp_progress,
        ProgressBasis::ItemCount => b.count_progress,
    };

    let in_window = |t: DateTime<Utc>| t > since && t <= now;
    let mut completed: Vec<Issue> = team
        .iter()
        .filter(|i| i.in_scope() && i.is_done() && i.done_at.is_some_and(in_window))
        .cloned()
        .collect();
    completed.sort_by_key(|i| std::cmp::Reverse(i.done_at));
    let mut created: Vec<Issue> = team.iter().filter(|i| in_window(i.created)).cloned().collect();
    created.sort_by_key(|i| std::cmp::Reverse(i.created));
    let reopened: Vec<Issue> = team
        .iter()
        .filter(|i| !i.is_done())
        .filter(|i| {
            i.status_events
                .iter()
                .any(|ev| ev.from == StatusCategory::Done && ev.to != StatusCategory::Done && in_window(ev.at))
        })
        .cloned()
        .collect();

    let epics_completed: Vec<Epic> = epics
        .iter()
        .filter(|e| !e.removed_from_plan)
        .filter(|e| {
            let children: Vec<Issue> = issues.iter().filter(|i| i.epic_key == e.key).cloned().collect();
            let b = epic_breakdown(e, &children);
            let finished_at = if children.is_empty() {
                e.resolved_at
            } else {
                children.iter().filter(|i| i.in_scope()).filter_map(|i| i.done_at).max()
            };
            b.total_count > 0 && b.progress >= 1.0 && finished_at.is_some_and(in_window)
        })
        .cloned()
        .collect();

    ChangeReport {
        since,
        days,
        basis: b_now.basis,
        progress_then: share(&b_then),
        progress_now: share(&b_now),
        scope_then_sp: snapshots
            .iter()
            .filter(|s| s.taken_at <= since)
            .max_by_key(|s| s.taken_at)
            .map(|s| s.scope_sp),
        scope_now_sp: b_now.total_sp,
        completed_sp: completed.iter().map(|i| i.effective_sp).sum(),
        completed,
        created,
        reopened,
        epics_completed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::test_support::*;
    use crate::domain::model::{StatusCategory::*, StatusEvent};

    #[test]
    fn reports_the_window_from_history() {
        let now = dt(2026, 2, 10);
        // Finished in the window, closing its epic.
        let mut a = issue("A-1", "E-1", 5.0, Done);
        a.done_at = Some(dt(2026, 2, 8));
        a.status_events = vec![StatusEvent { at: dt(2026, 2, 8), from: InProgress, to: Done }];
        // Finished long ago.
        let mut b = issue("B-1", "E-2", 5.0, Done);
        b.done_at = Some(dt(2026, 1, 20));
        b.status_events = vec![StatusEvent { at: dt(2026, 1, 20), from: InProgress, to: Done }];
        // Reopened in the window.
        let mut c = issue("B-2", "E-2", 3.0, InProgress);
        c.status_events = vec![
            StatusEvent { at: dt(2026, 1, 15), from: InProgress, to: Done },
            StatusEvent { at: dt(2026, 2, 9), from: Done, to: InProgress },
        ];
        // Created in the window.
        let mut d = issue("B-3", "E-2", 2.0, New);
        d.created = dt(2026, 2, 9);

        let epics = vec![epic("E-1", "Closing"), epic("E-2", "Open")];
        let issues = vec![a, b, c, d];
        let snapshot = Snapshot { taken_at: dt(2026, 2, 1), done_sp: 8.0, scope_sp: 13.0, in_progress_sp: 0.0 };
        let r = report(&epics, &issues, &issues, &[snapshot], 7, now);

        assert_eq!(r.completed.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(), vec!["A-1"]);
        assert_eq!(r.completed_sp, 5.0);
        assert_eq!(r.reopened[0].key, "B-2");
        assert_eq!(r.created[0].key, "B-3");
        assert_eq!(r.epics_completed[0].key, "E-1");
        // Then: B-1 and B-2 done of 13 SP that existed (B-3 didn't). Now: A-1, B-1 of 15.
        assert!((r.progress_then - 8.0 / 13.0).abs() < 1e-9, "{}", r.progress_then);
        assert!((r.progress_now - 10.0 / 15.0).abs() < 1e-9);
        assert_eq!((r.scope_then_sp, r.scope_now_sp), (Some(13.0), 15.0));
    }
}
