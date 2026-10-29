//! What belongs to an increment beyond its epics: the sprints it runs in,
//! and the scope baseline it is measured against.
//!
//! - **Sprints** come from the team's boards (sprints whose dates overlap
//!   the increment) or, without boards configured, from the planned issues'
//!   sprint history filtered by the sprint-name convention.
//! - **Baseline** is the planned scope as it stood at increment start: the
//!   items of the planned epics that existed, were linked to their epic and
//!   were still open then. It is frozen at the first sync on or after the
//!   start date; later syncs compare against it to report scope added,
//!   removed and re-estimated.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::model::{Epic, Increment, Issue, Sprint, StatusCategory};
use super::progress::planned_items;
use super::sprint_naming::{filter_to_increment, in_increment, SprintNaming};

/// The increment's sprints among `candidates`. With boards configured the
/// candidates are the boards' own sprints and only their dates decide;
/// otherwise they are the sprints the planned issues sat in, narrowed by the
/// sprint-name convention first. Undated (unstarted, unplanned) sprints are
/// left out either way.
pub fn increment_sprint_ids(
    increment: &Increment,
    candidates: Vec<Sprint>,
    naming: Option<&SprintNaming>,
) -> Vec<i64> {
    let candidates = match naming {
        Some(naming) => filter_to_increment(increment, candidates, naming),
        None => candidates,
    };
    let mut ids: Vec<i64> = candidates
        .iter()
        .filter(|s| in_increment(s, increment))
        .map(|s| s.id)
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// One item of the frozen baseline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BaselineItem {
    pub key: String,
    pub epic_key: String,
    pub summary: String,
    pub sp: f64,
}

#[derive(Debug, Clone)]
pub struct Baseline {
    pub taken_at: DateTime<Utc>,
    pub items: Vec<BaselineItem>,
}

impl Baseline {
    pub fn total_sp(&self) -> f64 {
        self.items.iter().map(|i| i.sp).sum()
    }

    /// Frozen more than a day after the increment started, so it was
    /// reconstructed from history rather than observed.
    pub fn is_reconstructed(&self, increment: &Increment) -> bool {
        self.taken_at > start_of(increment) + Duration::days(1)
    }
}

fn start_of(increment: &Increment) -> DateTime<Utc> {
    increment
        .start_date
        .and_hms_opt(0, 0, 0)
        .expect("midnight is a valid time")
        .and_utc()
}

/// The planned scope as it stood at increment start, reconstructed from
/// current data: items of planned epics that were created, linked to their
/// epic (`epic_linked_at`, by issue key; absent = since creation) and still
/// open at the start. Estimates are today's — re-estimates are tracked from
/// the moment the baseline is frozen.
pub fn reconstruct_baseline(
    increment: &Increment,
    epics: &[Epic],
    issues: &[Issue],
    epic_linked_at: &HashMap<String, DateTime<Utc>>,
) -> Vec<BaselineItem> {
    let start = start_of(increment);
    let mut items: Vec<BaselineItem> = planned_items(epics, issues)
        .into_iter()
        .filter(|i| i.created <= start)
        .filter(|i| epic_linked_at.get(&i.key).is_none_or(|at| *at <= start))
        .filter(|i| i.category_at(start) != StatusCategory::Done)
        .map(|i| BaselineItem {
            key: i.key,
            epic_key: i.epic_key,
            summary: i.summary,
            sp: i.effective_sp,
        })
        .collect();
    items.sort_by(|a, b| a.key.cmp(&b.key));
    items
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ScopeItem {
    pub key: String,
    pub epic_key: String,
    pub summary: String,
    /// Estimate in the baseline; `None` when added since.
    pub baseline_sp: Option<f64>,
    /// Estimate now; `None` when removed since.
    pub current_sp: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ScopeChange {
    pub baseline_taken_at: DateTime<Utc>,
    /// Frozen after the increment had started, from history.
    pub reconstructed: bool,
    pub baseline_sp: f64,
    pub current_sp: f64,
    pub added_sp: f64,
    pub removed_sp: f64,
    /// Net change in estimates of items in both (negative = shrunk).
    pub reestimated_sp: f64,
    pub added: Vec<ScopeItem>,
    pub removed: Vec<ScopeItem>,
    pub reestimated: Vec<ScopeItem>,
}

/// Compare the increment's current scope (descoped items excluded) with
/// its baseline.
pub fn scope_change(increment: &Increment, baseline: &Baseline, current: &[Issue]) -> ScopeChange {
    let now: HashMap<&str, &Issue> = current
        .iter()
        .filter(|i| i.in_scope())
        .map(|i| (i.key.as_str(), i))
        .collect();
    let then: HashMap<&str, &BaselineItem> =
        baseline.items.iter().map(|b| (b.key.as_str(), b)).collect();

    let mut added: Vec<ScopeItem> = now
        .values()
        .filter(|i| !then.contains_key(i.key.as_str()))
        .map(|i| ScopeItem {
            key: i.key.clone(),
            epic_key: i.epic_key.clone(),
            summary: i.summary.clone(),
            baseline_sp: None,
            current_sp: Some(i.effective_sp),
        })
        .collect();
    let mut removed: Vec<ScopeItem> = baseline
        .items
        .iter()
        .filter(|b| !now.contains_key(b.key.as_str()))
        .map(|b| ScopeItem {
            key: b.key.clone(),
            epic_key: b.epic_key.clone(),
            summary: b.summary.clone(),
            baseline_sp: Some(b.sp),
            current_sp: None,
        })
        .collect();
    let mut reestimated: Vec<ScopeItem> = baseline
        .items
        .iter()
        .filter_map(|b| {
            let i = now.get(b.key.as_str())?;
            ((i.effective_sp - b.sp).abs() > 1e-9).then(|| ScopeItem {
                key: b.key.clone(),
                epic_key: b.epic_key.clone(),
                summary: i.summary.clone(),
                baseline_sp: Some(b.sp),
                current_sp: Some(i.effective_sp),
            })
        })
        .collect();
    for list in [&mut added, &mut removed, &mut reestimated] {
        list.sort_by(|a, b| a.key.cmp(&b.key));
    }

    let sum = |items: &[ScopeItem], f: fn(&ScopeItem) -> f64| items.iter().map(f).sum::<f64>();
    ScopeChange {
        baseline_taken_at: baseline.taken_at,
        reconstructed: baseline.is_reconstructed(increment),
        baseline_sp: baseline.total_sp(),
        current_sp: now.values().map(|i| i.effective_sp).sum(),
        added_sp: sum(&added, |i| i.current_sp.unwrap_or(0.0)),
        removed_sp: sum(&removed, |i| i.baseline_sp.unwrap_or(0.0)),
        reestimated_sp: sum(&reestimated, |i| i.current_sp.unwrap_or(0.0) - i.baseline_sp.unwrap_or(0.0)),
        added,
        removed,
        reestimated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::test_support::*;
    use crate::domain::model::{SprintState, StatusCategory::*, StatusEvent};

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
    fn board_sprints_are_chosen_by_date_alone() {
        let inc = increment();
        let undated = Sprint {
            id: 9,
            name: "Someday".into(),
            state: SprintState::Future,
            start_date: None,
            end_date: None,
            complete_date: None,
            board_id: Some(1),
        };
        let sprints = vec![
            sprint(1, "Old", SprintState::Closed, dt(2025, 12, 1), dt(2025, 12, 14)),
            // Another team's naming wouldn't parse — dates still place it.
            sprint(2, "Phoenix 7:1", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 18)),
            sprint(3, "Pegasus 25:2", SprintState::Active, dt(2026, 1, 19), dt(2026, 2, 1)),
            undated,
        ];
        assert_eq!(increment_sprint_ids(&inc, sprints, None), vec![2, 3]);
    }

    #[test]
    fn a_sprint_belongs_where_most_of_it_falls() {
        // Increment 25 ends 27 Mar; Increment 26's first sprint starts on 26 Mar.
        let inc = increment();
        let sprints = vec![
            sprint(1, "Pegasus 25:1", SprintState::Closed, dt(2026, 1, 2), dt(2026, 1, 16)),
            sprint(2, "Pegasus 25:6", SprintState::Closed, dt(2026, 3, 13), dt(2026, 3, 27)),
            sprint(3, "Pegasus 26:1", SprintState::Active, dt(2026, 3, 26), dt(2026, 4, 9)),
        ];
        assert_eq!(increment_sprint_ids(&inc, sprints, None), vec![1, 2]);
    }

    #[test]
    fn without_boards_the_naming_convention_narrows_first() {
        let inc = increment();
        let sprints = vec![
            sprint(1, "Pegasus 24:6", SprintState::Closed, dt(2026, 1, 1), dt(2026, 1, 9)),
            sprint(2, "Pegasus 25:1", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 18)),
            sprint(3, "Pegasus 25:2", SprintState::Active, dt(2026, 1, 19), dt(2026, 2, 1)),
        ];
        // 24:6 overlaps the window by a few days but belongs to increment 24.
        assert_eq!(increment_sprint_ids(&inc, sprints, Some(&SprintNaming::default())), vec![2, 3]);
    }

    #[test]
    fn baseline_is_what_was_planned_and_open_at_the_start() {
        let inc = increment();
        let mut childless = epic("E-2", "No breakdown");
        childless.sp = Some(8.0);
        let mut removed = epic("E-3", "Removed");
        removed.removed_from_plan = true;
        let epics = vec![epic("E-1", "Planned"), childless, removed];

        let open = issue("A-1", "E-1", 3.0, New);
        let mut done_before = issue("A-2", "E-1", 5.0, Done);
        done_before.done_at = Some(dt(2025, 12, 20));
        done_before.status_events = vec![StatusEvent { at: dt(2025, 12, 20), from: InProgress, to: Done }];
        let mut created_later = issue("A-3", "E-1", 2.0, New);
        created_later.created = dt(2026, 2, 1);
        let moved_in_later = issue("A-4", "E-1", 1.0, New);
        let mut done_during = issue("A-5", "E-1", 13.0, Done);
        done_during.done_at = Some(dt(2026, 2, 1));
        done_during.status_events = vec![StatusEvent { at: dt(2026, 2, 1), from: New, to: Done }];
        let gone = issue("C-1", "E-3", 20.0, New);

        let linked: HashMap<String, DateTime<Utc>> = [("A-4".to_string(), dt(2026, 1, 20))].into_iter().collect();
        let items = reconstruct_baseline(
            &inc,
            &epics,
            &[open, done_before, created_later, moved_in_later, done_during, gone],
            &linked,
        );
        let keys: Vec<&str> = items.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, vec!["A-1", "A-5", "E-2"]);
    }

    #[test]
    fn scope_change_splits_added_removed_and_reestimated() {
        let inc = increment();
        let baseline = Baseline {
            taken_at: dt(2026, 1, 5),
            items: vec![
                BaselineItem { key: "A-1".into(), epic_key: "E-1".into(), summary: "kept".into(), sp: 3.0 },
                BaselineItem { key: "A-2".into(), epic_key: "E-1".into(), summary: "grew".into(), sp: 5.0 },
                BaselineItem { key: "A-3".into(), epic_key: "E-1".into(), summary: "dropped".into(), sp: 8.0 },
            ],
        };
        let mut descoped = issue("A-3", "E-1", 8.0, Done);
        descoped.descoped = true;
        let current = vec![
            issue("A-1", "E-1", 3.0, Done),
            issue("A-2", "E-1", 8.0, InProgress),
            descoped,
            issue("A-9", "E-1", 2.0, New),
        ];
        let c = scope_change(&inc, &baseline, &current);
        assert_eq!(c.baseline_sp, 16.0);
        assert_eq!(c.current_sp, 13.0);
        assert_eq!((c.added_sp, c.removed_sp, c.reestimated_sp), (2.0, 8.0, 3.0));
        assert_eq!(c.added[0].key, "A-9");
        assert_eq!(c.removed[0].key, "A-3");
        assert_eq!(c.reestimated[0].key, "A-2");
        // 16 + 2 − 8 + 3 = 13: the parts explain the whole.
        assert_eq!(c.baseline_sp + c.added_sp - c.removed_sp + c.reestimated_sp, c.current_sp);
        assert!(!c.reconstructed);
    }
}
