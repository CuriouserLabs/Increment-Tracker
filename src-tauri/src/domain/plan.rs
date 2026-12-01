//! The epic plan: start and end dates the team sets by dragging bars in the
//! app's planner. Jira often has no dates for an epic, or stale ones from an
//! earlier increment, so the plan stands in until Jira catches up:
//!
//! - every screen uses an epic's planned dates when it has them;
//! - a sync that finds Jira holding the planned dates retires the plan,
//!   because Jira carries it now;
//! - a sync that finds the dates changed in Jira after the plan was saved
//!   retires it too: the newer edit wins.
//!
//! Pure rules. Storage is `store::plans`; writing to Jira is
//! `commands::plan`.

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::delivery::delivery_order;
use super::model::{Epic, Increment, Issue, Sprint, StatusCategory};
use super::progress::{epic_breakdown, ProgressBasis};
use super::sprint_naming::{target_increment_number, SprintNaming};

/// An epic's planned dates as saved, with Jira's dates at that moment, so a
/// later change in Jira can be told apart from one the plan already saw.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedPlan {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub jira_start: Option<NaiveDate>,
    pub jira_end: Option<NaiveDate>,
    pub saved_at: DateTime<Utc>,
}

/// The plan to store for an edit in the planner, given Jira's current dates.
/// `None` when no plan is needed: the edit takes the epic off the plan, or
/// sets exactly the dates Jira already has.
pub fn plan_for_edit(
    dates: Option<(NaiveDate, NaiveDate)>,
    jira_start: Option<NaiveDate>,
    jira_end: Option<NaiveDate>,
    now: DateTime<Utc>,
) -> Option<SavedPlan> {
    let (start, end) = dates?;
    if (Some(start), Some(end)) == (jira_start, jira_end) {
        return None;
    }
    Some(SavedPlan { start, end, jira_start, jira_end, saved_at: now })
}

/// Give every planned epic its planned dates.
pub fn apply(epics: &mut [Epic], plans: &HashMap<String, SavedPlan>) {
    for e in epics.iter_mut() {
        if let Some(p) = plans.get(&e.key) {
            e.start_date = Some(p.start);
            e.end_date = Some(p.end);
            e.dates_from_plan = true;
        }
    }
}

/// What a sync does with a saved plan once it has the epic's dates fresh
/// from Jira.
#[derive(Debug, Clone, PartialEq)]
pub enum Reconcile {
    /// Jira's dates are the ones the plan was saved against.
    Keep,
    /// Jira's dates changed before the plan was saved (the planner was
    /// looking at an older sync): keep the plan, remember Jira's dates.
    Rebase {
        jira_start: Option<NaiveDate>,
        jira_end: Option<NaiveDate>,
    },
    /// Jira now holds the planned dates; the plan has done its job.
    InJira,
    /// The dates were changed in Jira after the plan was saved.
    ChangedInJira,
}

/// `jira_updated` is when the epic last changed in Jira (any field). A date
/// change is only known to be newer than the plan when the epic changed
/// after the plan was saved; otherwise the plan is kept.
pub fn reconcile(
    plan: &SavedPlan,
    jira_start: Option<NaiveDate>,
    jira_end: Option<NaiveDate>,
    jira_updated: Option<DateTime<Utc>>,
) -> Reconcile {
    if (jira_start, jira_end) == (Some(plan.start), Some(plan.end)) {
        Reconcile::InJira
    } else if (jira_start, jira_end) == (plan.jira_start, plan.jira_end) {
        Reconcile::Keep
    } else if jira_updated.is_some_and(|at| at > plan.saved_at) {
        Reconcile::ChangedInJira
    } else {
        Reconcile::Rebase { jira_start, jira_end }
    }
}

/// One epic on the planner.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlanRow {
    pub epic_key: String,
    pub name: String,
    pub owner: Option<String>,
    pub status_category: StatusCategory,
    /// Jira's dates as of the last sync.
    pub jira_start: Option<NaiveDate>,
    pub jira_end: Option<NaiveDate>,
    /// The saved plan; `None` when the epic isn't planned in the app.
    pub plan_start: Option<NaiveDate>,
    pub plan_end: Option<NaiveDate>,
    /// The epic's size, to judge a bar's length by.
    pub basis: ProgressBasis,
    pub total_sp: f64,
    pub total_count: u32,
    /// Share done on `basis`.
    pub progress: f64,
}

/// Everything the planner shows for an increment.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EpicPlanView {
    pub increment: Increment,
    /// The increment's epics in Jira rank order, done ones last.
    pub rows: Vec<PlanRow>,
    /// The planner's columns by start date: every sprint of the increment.
    pub sprints: Vec<PlanSprint>,
    pub last_synced: Option<DateTime<Utc>>,
}

/// A sprint column on the planner: one of the increment's sprints in Jira,
/// or one Jira doesn't have yet, laid out at the team's sprint length.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlanSprint {
    pub name: String,
    pub start_date: DateTime<Utc>,
    pub end_date: DateTime<Utc>,
    /// False for a sprint not created in Jira yet.
    pub in_jira: bool,
}

/// Sprint length when there's no sprint to learn it from.
const DEFAULT_SPRINT_DAYS: i64 = 14;

/// Every sprint of the increment, so the team can plan all of it on day one:
/// `own` (the increment's sprints, chosen by date at sync), plus sprints in
/// `known` named for this increment that its dates leave out (the last one,
/// when the end date is set early), plus the ones Jira doesn't have yet, up
/// to the sprints per increment. Those continue the rhythm of the last
/// sprint and its naming ("Pegasus 26:5" → "Pegasus 26:6"); they never
/// start after the increment ends.
pub fn planner_sprints(increment: &Increment, own: &[Sprint], known: &[Sprint], naming: &SprintNaming) -> Vec<PlanSprint> {
    let column = |s: &Sprint| {
        Some(PlanSprint {
            name: s.name.clone(),
            start_date: s.start_date?,
            end_date: s.end_date?,
            in_jira: true,
        })
    };
    let mut cols: Vec<PlanSprint> = own.iter().filter_map(column).collect();
    let all: Vec<Sprint> = own.iter().chain(known).cloned().collect();
    if let Some(target) = target_increment_number(increment, &all, naming) {
        for s in known {
            let ours = naming.parse(&s.name).is_some_and(|p| p.increment == target);
            if ours && !cols.iter().any(|c| c.name == s.name) {
                cols.extend(column(s));
            }
        }
    }
    cols.sort_by_key(|c| c.start_date);

    let mut lengths: Vec<i64> = cols.iter().map(|c| ((c.end_date - c.start_date).num_hours() + 12) / 24).collect();
    lengths.sort_unstable();
    let days = lengths.get(lengths.len() / 2).copied().filter(|d| *d > 0).unwrap_or(DEFAULT_SPRINT_DAYS);
    let cadence = Duration::days(days);
    let last = cols.last().cloned();
    let last_number = last.as_ref().and_then(|l| naming.parse(&l.name)).map(|p| p.sprint);
    let first_start = increment.start_date.and_hms_opt(0, 0, 0).expect("midnight is a valid time").and_utc();
    for k in 1.. {
        if cols.len() >= naming.sprints_per_increment as usize {
            break;
        }
        let start = match &last {
            Some(l) => l.start_date + cadence * k,
            None => first_start + cadence * (k - 1),
        };
        if start.date_naive() >= increment.end_date {
            break;
        }
        let name = last
            .as_ref()
            .zip(last_number)
            .and_then(|(l, n)| naming.renumber(&l.name, n + k as i64))
            .unwrap_or_else(|| format!("Sprint {}", cols.len() + 1));
        cols.push(PlanSprint { name, start_date: start, end_date: start + cadence, in_jira: false });
    }
    cols
}

/// Planner rows for the increment's epics. `epics` carry Jira's dates (not
/// yet overlaid with the plan).
pub fn rows(epics: &[Epic], issues: &[Issue], plans: &HashMap<String, SavedPlan>) -> Vec<PlanRow> {
    let (done, open): (Vec<&Epic>, Vec<&Epic>) = delivery_order(epics, issues)
        .into_iter()
        .partition(|e| e.status_category == StatusCategory::Done);
    open.into_iter()
        .chain(done)
        .map(|e| {
            let children: Vec<Issue> = issues.iter().filter(|i| i.epic_key == e.key).cloned().collect();
            let b = epic_breakdown(e, &children);
            let plan = plans.get(&e.key);
            PlanRow {
                epic_key: e.key.clone(),
                name: e.name.clone(),
                owner: e.owner.clone(),
                status_category: e.status_category,
                jira_start: e.start_date,
                jira_end: e.end_date,
                plan_start: plan.map(|p| p.start),
                plan_end: plan.map(|p| p.end),
                basis: b.basis,
                total_sp: b.total_sp,
                total_count: b.total_count,
                progress: b.progress,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::test_support::*;
    use crate::domain::model::SprintState::{self, Active, Closed};
    use crate::domain::model::StatusCategory::*;

    fn saved(start: NaiveDate, end: NaiveDate, jira: (Option<NaiveDate>, Option<NaiveDate>)) -> SavedPlan {
        SavedPlan { start, end, jira_start: jira.0, jira_end: jira.1, saved_at: dt(2026, 9, 10) }
    }

    #[test]
    fn an_edit_matching_jira_or_without_dates_needs_no_plan() {
        let (s, e) = (date(2026, 9, 14), date(2026, 10, 9));
        assert_eq!(plan_for_edit(None, Some(s), Some(e), dt(2026, 9, 10)), None);
        assert_eq!(plan_for_edit(Some((s, e)), Some(s), Some(e), dt(2026, 9, 10)), None);
        let p = plan_for_edit(Some((s, e)), None, Some(date(2026, 9, 7)), dt(2026, 9, 10)).unwrap();
        assert_eq!((p.start, p.end, p.jira_start, p.jira_end), (s, e, None, Some(date(2026, 9, 7))));
    }

    #[test]
    fn planned_dates_replace_jira_dates_and_are_flagged() {
        let mut stale = epic("E-1", "Carried over");
        stale.end_date = Some(date(2026, 9, 7));
        let mut epics = vec![stale, epic("E-2", "Unplanned")];
        let plans = HashMap::from([(
            "E-1".to_string(),
            saved(date(2026, 9, 14), date(2026, 10, 9), (None, Some(date(2026, 9, 7)))),
        )]);
        apply(&mut epics, &plans);
        assert_eq!((epics[0].start_date, epics[0].end_date), (Some(date(2026, 9, 14)), Some(date(2026, 10, 9))));
        assert!(epics[0].dates_from_plan);
        assert_eq!((epics[1].start_date, epics[1].dates_from_plan), (None, false));
    }

    #[test]
    fn sync_keeps_retires_or_rebases_the_plan() {
        let (s, e) = (date(2026, 9, 14), date(2026, 10, 9));
        let plan = saved(s, e, (None, Some(date(2026, 9, 7))));
        // Jira unchanged since the plan was saved.
        assert_eq!(reconcile(&plan, None, Some(date(2026, 9, 7)), Some(dt(2026, 9, 20))), Reconcile::Keep);
        // Someone entered the plan in Jira (or the app pushed it).
        assert_eq!(reconcile(&plan, Some(s), Some(e), Some(dt(2026, 9, 20))), Reconcile::InJira);
        // Dates edited in Jira after the plan was saved: Jira wins.
        let later = reconcile(&plan, Some(s), Some(date(2026, 11, 1)), Some(dt(2026, 9, 20)));
        assert_eq!(later, Reconcile::ChangedInJira);
        // Edited before the plan was saved (the planner saw an old sync): plan wins.
        let earlier = reconcile(&plan, Some(s), Some(date(2026, 11, 1)), Some(dt(2026, 9, 1)));
        assert_eq!(earlier, Reconcile::Rebase { jira_start: Some(s), jira_end: Some(date(2026, 11, 1)) });
        // Unknown edit time: keep the team's plan.
        assert!(matches!(reconcile(&plan, Some(s), None, None), Reconcile::Rebase { .. }));
    }

    fn increment(start: NaiveDate, end: NaiveDate) -> Increment {
        Increment { id: 1, name: "Increment 26".into(), jql: "x".into(), start_date: start, end_date: end, is_active: true }
    }

    fn pegasus(n: u32, start: DateTime<Utc>, state: SprintState) -> Sprint {
        sprint(n as i64, &format!("Pegasus 26:{n}"), state, start, start + Duration::days(14))
    }

    fn names(cols: &[PlanSprint]) -> Vec<(String, bool)> {
        cols.iter().map(|c| (c.name.clone(), c.in_jira)).collect()
    }

    #[test]
    fn a_sprint_named_for_the_increment_counts_even_past_its_end_date() {
        // Increment 26 set to end Nov 23; 26:6 (Nov 23 - Dec 7) is in Jira.
        let inc = increment(date(2026, 9, 14), date(2026, 11, 23));
        let own: Vec<Sprint> = (1..=5).map(|n| pegasus(n, dt(2026, 9, 14) + Duration::days(14 * (n as i64 - 1)), Closed)).collect();
        let sixth = pegasus(6, dt(2026, 11, 23), Active);
        let old = sprint(99, "Pegasus 25:6", Closed, dt(2026, 8, 31), dt(2026, 9, 14));
        let cols = planner_sprints(&inc, &own, &[old, sixth.clone(), own[0].clone()], &SprintNaming::default());
        assert_eq!(cols.len(), 6);
        assert_eq!(names(&cols)[5], ("Pegasus 26:6".to_string(), true));
    }

    #[test]
    fn sprints_jira_lacks_yet_follow_the_cadence_and_naming() {
        // At the start of the increment only the first sprint exists.
        let inc = increment(date(2026, 9, 14), date(2026, 12, 7));
        let own = vec![pegasus(1, dt(2026, 9, 14), Active)];
        let cols = planner_sprints(&inc, &own, &own, &SprintNaming::default());
        assert_eq!(
            names(&cols),
            vec![
                ("Pegasus 26:1".to_string(), true),
                ("Pegasus 26:2".to_string(), false),
                ("Pegasus 26:3".to_string(), false),
                ("Pegasus 26:4".to_string(), false),
                ("Pegasus 26:5".to_string(), false),
                ("Pegasus 26:6".to_string(), false),
            ]
        );
        assert_eq!(cols[5].start_date, dt(2026, 11, 23));
        assert_eq!(cols[5].end_date, dt(2026, 12, 7));
    }

    #[test]
    fn without_sprints_the_increment_is_cut_into_two_week_sprints() {
        let cols = planner_sprints(&increment(date(2026, 12, 7), date(2027, 1, 31)), &[], &[], &SprintNaming::default());
        // Eight weeks: four sprints, none starting after the end.
        assert_eq!(names(&cols).iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), vec!["Sprint 1", "Sprint 2", "Sprint 3", "Sprint 4"]);
        assert!(cols.iter().all(|c| !c.in_jira));
        assert_eq!(cols[0].start_date.date_naive(), date(2026, 12, 7));
    }

    #[test]
    fn rows_follow_rank_with_done_epics_last() {
        let mut a = epic("E-1", "First");
        a.rank = Some(2);
        let mut b = epic("E-2", "Done");
        b.rank = Some(1);
        b.status_category = Done;
        let mut c = epic("E-3", "Second");
        c.rank = Some(3);
        c.start_date = Some(date(2026, 9, 14));
        let mut removed = epic("E-4", "Removed");
        removed.removed_from_plan = true;
        let issues = vec![issue("A-1", "E-1", 5.0, InProgress), issue("A-2", "E-1", 3.0, Done)];
        let plans = HashMap::from([("E-1".to_string(), saved(date(2026, 9, 14), date(2026, 9, 25), (None, None)))]);

        let r = rows(&[a, b, c, removed], &issues, &plans);
        let keys: Vec<&str> = r.iter().map(|r| r.epic_key.as_str()).collect();
        assert_eq!(keys, vec!["E-1", "E-3", "E-2"]);
        assert_eq!((r[0].plan_start, r[0].plan_end), (Some(date(2026, 9, 14)), Some(date(2026, 9, 25))));
        assert_eq!(r[0].total_sp, 8.0);
        assert_eq!((r[1].jira_start, r[1].plan_start), (Some(date(2026, 9, 14)), None));
    }
}
