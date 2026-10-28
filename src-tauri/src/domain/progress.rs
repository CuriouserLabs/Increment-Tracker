//! Progress formulas (§4 of the spec). The model is deliberately simple:
//! **progress = done ÷ total, binary, no partial credit** — in-flight work
//! is reported alongside, never blended in. Descoped issues leave both
//! numerator and denominator.
//!
//! "Done ÷ total" is measured in story points when enough of the work is
//! estimated, and in item count when it isn't: an epic of unestimated bugs
//! is not 0% done just because nobody sized them. Every screen gets an
//! epic's number from [`epic_breakdown`], and the increment's from
//! [`increment_scope`], so the same thing never shows two percentages.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::model::{Epic, Increment, Issue, StatusCategory, StatusEvent, WorkOrigin};

/// Share of items that must carry an estimate before story points are a
/// fair measure; below it progress counts items.
pub const MIN_ESTIMATE_COVERAGE: f64 = 0.7;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProgressBasis {
    /// Story-point weighted.
    #[default]
    StoryPoints,
    /// Item count — too few estimates for story points to mean anything.
    ItemCount,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProgressBreakdown {
    pub total_sp: f64,
    pub done_sp: f64,
    pub in_progress_sp: f64,
    pub not_started_sp: f64,
    pub blocked_sp: f64,
    pub descoped_sp: f64,
    /// Share done on `basis`, in [0, 1]; 0 when nothing is in scope.
    pub progress: f64,
    /// Share in flight on `basis`, in [0, 1].
    pub in_progress: f64,
    pub basis: ProgressBasis,
    /// done_sp / total_sp, whatever the basis.
    pub sp_progress: f64,
    /// done_count / total_count, whatever the basis.
    pub count_progress: f64,
    pub total_count: u32,
    pub done_count: u32,
    pub in_progress_count: u32,
    pub unestimated_count: u32,
    /// Share of in-scope items that carry an estimate.
    pub estimate_coverage: f64,
    pub imputed_sp: f64,
}

/// Give unestimated issues the median estimate of their issue type across
/// the increment, so SP totals aren't a lie, and flag them (`sp_imputed`).
/// A type nobody estimates (bugs, often) stays at 0 — the item-count basis
/// covers it rather than borrowing story sizes.
pub fn impute_story_points(issues: &mut [Issue]) {
    let mut by_type: HashMap<String, Vec<f64>> = HashMap::new();
    for i in issues.iter() {
        if let Some(sp) = i.sp {
            if i.in_scope() {
                by_type.entry(i.issue_type.clone()).or_default().push(sp);
            }
        }
    }
    let medians: HashMap<String, f64> = by_type
        .into_iter()
        .map(|(k, mut v)| {
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let m = if v.len() % 2 == 1 {
                v[v.len() / 2]
            } else {
                (v[v.len() / 2 - 1] + v[v.len() / 2]) / 2.0
            };
            (k, m)
        })
        .collect();

    for i in issues.iter_mut() {
        match i.sp {
            Some(sp) => {
                i.effective_sp = sp;
                i.sp_imputed = false;
            }
            None => match medians.get(&i.issue_type) {
                Some(m) => {
                    i.effective_sp = *m;
                    i.sp_imputed = true;
                }
                None => {
                    i.effective_sp = 0.0;
                    i.sp_imputed = false;
                }
            },
        }
    }
}

pub fn breakdown(issues: &[Issue]) -> ProgressBreakdown {
    let mut b = ProgressBreakdown::default();
    for i in issues {
        if !i.in_scope() {
            b.descoped_sp += i.effective_sp;
            continue;
        }
        b.total_count += 1;
        b.total_sp += i.effective_sp;
        if i.sp.is_none() {
            b.unestimated_count += 1;
        }
        if i.sp_imputed {
            b.imputed_sp += i.effective_sp;
        }
        match i.status_category {
            StatusCategory::Done => {
                b.done_sp += i.effective_sp;
                b.done_count += 1;
            }
            StatusCategory::InProgress => {
                b.in_progress_sp += i.effective_sp;
                b.in_progress_count += 1;
            }
            StatusCategory::New => b.not_started_sp += i.effective_sp,
        }
        if i.blocked && i.status_category != StatusCategory::Done {
            b.blocked_sp += i.effective_sp;
        }
    }
    let ratio = |part: f64, whole: f64| if whole > 0.0 { part / whole } else { 0.0 };
    let count = b.total_count as f64;
    b.sp_progress = ratio(b.done_sp, b.total_sp);
    b.count_progress = ratio(b.done_count as f64, count);
    b.estimate_coverage = ratio(count - b.unestimated_count as f64, count);
    b.basis = if b.total_sp > 0.0 && b.estimate_coverage >= MIN_ESTIMATE_COVERAGE {
        ProgressBasis::StoryPoints
    } else {
        ProgressBasis::ItemCount
    };
    (b.progress, b.in_progress) = match b.basis {
        ProgressBasis::StoryPoints => (b.sp_progress, ratio(b.in_progress_sp, b.total_sp)),
        ProgressBasis::ItemCount => (b.count_progress, ratio(b.in_progress_count as f64, count)),
    };
    b
}

/// An epic without child issues stands in for itself, with its own
/// estimate, status and resolution date — badged "no breakdown" in the UI,
/// because that is a planning smell.
fn stand_in(epic: &Epic) -> Issue {
    let done_at = epic
        .resolved_at
        .filter(|_| epic.status_category == StatusCategory::Done);
    Issue {
        key: epic.key.clone(),
        epic_key: epic.key.clone(),
        origin: WorkOrigin::Planned,
        issue_type: "Epic".into(),
        summary: epic.name.clone(),
        sp: epic.sp,
        effective_sp: epic.sp.unwrap_or(0.0),
        sp_imputed: false,
        status: String::new(),
        status_category: epic.status_category,
        resolution: None,
        descoped: false,
        blocked: false,
        assignee: epic.owner.clone(),
        created: DateTime::<Utc>::MIN_UTC,
        done_at,
        reopened: false,
        current_sprint_id: None,
        sprints: vec![],
        status_events: done_at
            .map(|at| {
                vec![StatusEvent {
                    at,
                    from: StatusCategory::InProgress,
                    to: StatusCategory::Done,
                }]
            })
            .unwrap_or_default(),
        spill_count: 0,
    }
}

/// What an epic's progress is measured over: its children, or itself when
/// it has none.
fn epic_items(epic: &Epic, children: &[Issue]) -> Vec<Issue> {
    if children.is_empty() {
        vec![stand_in(epic)]
    } else {
        children.to_vec()
    }
}

/// The one epic-progress formula every screen uses. `children` are all of
/// the epic's child issues in the increment, descoped ones included.
pub fn epic_breakdown(epic: &Epic, children: &[Issue]) -> ProgressBreakdown {
    breakdown(&epic_items(epic, children))
}

/// When Jira's own epic status disagrees with its children, say how.
pub fn epic_status_note(epic: &Epic, children: &[Issue]) -> Option<String> {
    let in_scope: Vec<&Issue> = children.iter().filter(|i| i.in_scope()).collect();
    if in_scope.is_empty() {
        return None;
    }
    let open = in_scope.iter().filter(|i| !i.is_done()).count();
    match (epic.status_category == StatusCategory::Done, open) {
        (true, 1) => Some("Closed in Jira, but 1 child issue is still open".into()),
        (true, n) if n > 1 => Some(format!("Closed in Jira, but {n} child issues are still open")),
        (false, 0) => Some("All child issues are done, but the epic is still open in Jira".into()),
        _ => None,
    }
}

/// Issues that count toward the increment's totals: children of epics still
/// in the plan. Epics that left the increment JQL stay visible with their
/// children, but their work is no longer the increment's scope.
pub fn planned_issues(epics: &[Epic], issues: &[Issue]) -> Vec<Issue> {
    let planned: HashSet<&str> = epics
        .iter()
        .filter(|e| !e.removed_from_plan)
        .map(|e| e.key.as_str())
        .collect();
    issues
        .iter()
        .filter(|i| planned.contains(i.epic_key.as_str()))
        .cloned()
        .collect()
}

/// Every planned epic's items: its children, or the epic itself when it
/// has none.
pub fn planned_items(epics: &[Epic], issues: &[Issue]) -> Vec<Issue> {
    let mut by_epic: HashMap<&str, Vec<Issue>> = HashMap::new();
    for i in issues {
        by_epic.entry(i.epic_key.as_str()).or_default().push(i.clone());
    }
    epics
        .iter()
        .filter(|e| !e.removed_from_plan)
        .flat_map(|e| epic_items(e, by_epic.get(e.key.as_str()).map(Vec::as_slice).unwrap_or(&[])))
        .collect()
}

/// The work an increment is measured on: every planned epic's items minus
/// work delivered before the increment started — a carried-over epic's
/// earlier progress belongs to the increment that delivered it.
pub fn increment_scope(increment: &Increment, epics: &[Epic], issues: &[Issue]) -> Vec<Issue> {
    let start = increment
        .start_date
        .and_hms_opt(0, 0, 0)
        .expect("midnight is a valid time")
        .and_utc();
    planned_items(epics, issues)
        .into_iter()
        .filter(|i| !(i.is_done() && i.done_at.is_some_and(|at| at < start)))
        .collect()
}

/// Linear time expectation in [0, 1] — deliberately naive and explainable.
pub fn expected_progress(start: NaiveDate, end: NaiveDate, today: NaiveDate) -> f64 {
    let total = (end - start).num_days();
    if total <= 0 {
        return if today >= end { 1.0 } else { 0.0 };
    }
    let elapsed = (today - start).num_days();
    (elapsed as f64 / total as f64).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::test_support::*;
    use crate::domain::model::StatusCategory::*;

    fn unestimated(key: &str, epic: &str, cat: StatusCategory) -> Issue {
        let mut i = issue(key, epic, 0.0, cat);
        i.sp = None;
        i
    }

    #[test]
    fn breakdown_is_sp_weighted_and_binary() {
        let mut issues = vec![
            issue("A-1", "E-1", 8.0, Done),
            issue("A-2", "E-1", 5.0, InProgress),
            issue("A-3", "E-1", 3.0, New),
        ];
        issues[1].blocked = true;
        let b = breakdown(&issues);
        assert_eq!(b.basis, ProgressBasis::StoryPoints);
        assert_eq!(b.total_sp, 16.0);
        assert_eq!(b.done_sp, 8.0);
        assert_eq!(b.in_progress_sp, 5.0);
        assert_eq!(b.not_started_sp, 3.0);
        assert_eq!(b.blocked_sp, 5.0);
        assert!((b.progress - 0.5).abs() < 1e-9);
        assert!((b.in_progress - 5.0 / 16.0).abs() < 1e-9);
        assert!((b.count_progress - 1.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn descoped_issues_leave_numerator_and_denominator() {
        let mut wont_do = issue("A-9", "E-1", 13.0, Done);
        wont_do.descoped = true;
        wont_do.resolution = Some("Won't Do".into());
        let issues = vec![issue("A-1", "E-1", 5.0, Done), wont_do];
        let b = breakdown(&issues);
        assert_eq!(b.total_sp, 5.0);
        assert_eq!(b.done_sp, 5.0);
        assert_eq!(b.descoped_sp, 13.0);
        assert!((b.progress - 1.0).abs() < 1e-9);
    }

    #[test]
    fn unestimated_but_finished_work_is_not_zero_percent() {
        // Regression: an epic of done, unestimated items used to read 0%.
        let mut issues = vec![unestimated("A-1", "E-1", Done), unestimated("A-2", "E-1", Done)];
        impute_story_points(&mut issues);
        let b = breakdown(&issues);
        assert_eq!(b.basis, ProgressBasis::ItemCount);
        assert_eq!(b.progress, 1.0);
    }

    #[test]
    fn zero_point_estimates_fall_back_to_item_count() {
        let issues = vec![issue("A-1", "E-1", 0.0, Done), issue("A-2", "E-1", 0.0, New)];
        let b = breakdown(&issues);
        assert_eq!(b.basis, ProgressBasis::ItemCount);
        assert_eq!(b.progress, 0.5);
    }

    #[test]
    fn sparse_estimates_switch_to_item_count() {
        // 1 of 4 items estimated (25% < 70%): the lone 13 SP story would
        // otherwise decide the whole epic.
        let mut issues = vec![
            issue("A-0", "E-1", 13.0, New),
            unestimated("A-1", "E-1", Done),
            unestimated("A-2", "E-1", Done),
            unestimated("A-3", "E-1", Done),
        ];
        impute_story_points(&mut issues);
        let b = breakdown(&issues);
        assert_eq!(b.basis, ProgressBasis::ItemCount);
        assert!((b.progress - 0.75).abs() < 1e-9);
        assert!((b.estimate_coverage - 0.25).abs() < 1e-9);
    }

    #[test]
    fn imputes_the_issue_type_median_across_the_increment() {
        let mut issues = vec![
            issue("A-1", "E-1", 2.0, Done),
            issue("A-2", "E-2", 8.0, New),
            issue("A-3", "E-3", 5.0, New),
            unestimated("A-4", "E-1", New),
            unestimated("B-1", "E-1", New),
        ];
        issues[4].issue_type = "Bug".into();
        impute_story_points(&mut issues);
        // Story median across all epics (2, 5, 8), not just E-1's (2).
        assert!(issues[3].sp_imputed);
        assert_eq!(issues[3].effective_sp, 5.0);
        // Nobody estimates bugs: not borrowed from stories.
        assert!(!issues[4].sp_imputed);
        assert_eq!(issues[4].effective_sp, 0.0);
        let b = breakdown(&issues);
        assert_eq!(b.unestimated_count, 2);
        assert_eq!(b.imputed_sp, 5.0);
    }

    #[test]
    fn childless_epic_stands_in_for_itself() {
        let mut e = epic("E-9", "No breakdown");
        e.sp = Some(13.0);
        e.status_category = Done;
        let b = epic_breakdown(&e, &[]);
        assert_eq!(b.total_sp, 13.0);
        assert_eq!(b.progress, 1.0);

        // Unestimated and still open: counted as one open item.
        let open = epic("E-8", "Open, unestimated");
        let b = epic_breakdown(&open, &[]);
        assert_eq!(b.basis, ProgressBasis::ItemCount);
        assert_eq!((b.done_count, b.total_count), (0, 1));
    }

    #[test]
    fn status_note_flags_disagreement_with_children() {
        let mut closed = epic("E-1", "Closed early");
        closed.status_category = Done;
        let kids = vec![issue("A-1", "E-1", 3.0, Done), issue("A-2", "E-1", 3.0, New)];
        assert_eq!(
            epic_status_note(&closed, &kids).as_deref(),
            Some("Closed in Jira, but 1 child issue is still open")
        );

        let open = epic("E-2", "Never closed");
        let done_kids = vec![issue("B-1", "E-2", 3.0, Done)];
        assert!(epic_status_note(&open, &done_kids).unwrap().contains("still open in Jira"));
        assert_eq!(epic_status_note(&open, &kids), None);
        assert_eq!(epic_status_note(&open, &[]), None);
    }

    #[test]
    fn planned_issues_leave_out_removed_epics() {
        let mut gone = epic("E-2", "Moved to next increment");
        gone.removed_from_plan = true;
        let epics = vec![epic("E-1", "Planned"), gone];
        let issues = vec![issue("A-1", "E-1", 5.0, Done), issue("A-2", "E-2", 8.0, New)];
        let planned = planned_issues(&epics, &issues);
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].key, "A-1");
    }

    #[test]
    fn increment_scope_counts_only_work_left_at_the_start() {
        let inc = Increment {
            id: 1,
            name: "Increment 25".into(),
            jql: String::new(),
            start_date: date(2026, 1, 5),
            end_date: date(2026, 3, 27),
            is_active: true,
        };
        let mut carried = epic("E-1", "Carried over");
        carried.carried_from = Some("Increment 24".into());
        let mut childless = epic("E-2", "No breakdown");
        childless.sp = Some(8.0);
        let mut removed = epic("E-3", "Removed");
        removed.removed_from_plan = true;

        let mut earlier = issue("A-1", "E-1", 5.0, Done); // delivered in Increment 24
        earlier.done_at = Some(dt(2025, 12, 10));
        let mut now = issue("A-2", "E-1", 3.0, Done); // delivered in Increment 25
        now.done_at = Some(dt(2026, 1, 20));
        let open = issue("A-3", "E-1", 2.0, New);
        let gone = issue("C-1", "E-3", 13.0, New);

        let scope = increment_scope(&inc, &[carried, childless, removed], &[earlier, now, open, gone]);
        let mut keys: Vec<&str> = scope.iter().map(|i| i.key.as_str()).collect();
        keys.sort();
        assert_eq!(keys, vec!["A-2", "A-3", "E-2"]);
        let b = breakdown(&scope);
        assert_eq!(b.total_sp, 13.0); // 3 + 2 + the childless epic's 8
        assert_eq!(b.done_sp, 3.0);
    }

    #[test]
    fn expected_progress_is_linear_and_clamped() {
        let s = date(2026, 1, 1);
        let e = date(2026, 1, 11);
        assert_eq!(expected_progress(s, e, date(2025, 12, 1)), 0.0);
        assert!((expected_progress(s, e, date(2026, 1, 6)) - 0.5).abs() < 1e-9);
        assert_eq!(expected_progress(s, e, date(2026, 2, 1)), 1.0);
    }
}
