//! Chart-series computation: Gantt rows, burn-up points, sprint-completion
//! bars. Pure functions over domain values — the frontend only renders.

use std::collections::HashMap;

use chrono::{DateTime, Utc};

use super::delivery::EpicDelivery;
use super::forecast::ConePoint;
use super::model::{Epic, Increment, Issue, Snapshot, Sprint, SprintState, StatusCategory};
use super::progress::{epic_breakdown, epic_status_note, expected_progress};
use super::spillover::sprint_stats;
use super::view::{BurnupPoint, GanttRow, SprintCompletionPoint};

pub fn gantt(epics: &[Epic], issues: &[Issue], delivery: &HashMap<String, EpicDelivery>) -> Vec<GanttRow> {
    let mut by_epic: HashMap<&str, Vec<&Issue>> = HashMap::new();
    for i in issues {
        by_epic.entry(i.epic_key.as_str()).or_default().push(i);
    }

    let mut rows: Vec<GanttRow> = epics
        .iter()
        .map(|e| {
            let children: Vec<Issue> = by_epic
                .get(e.key.as_str())
                .map(|v| v.iter().map(|i| (*i).clone()).collect())
                .unwrap_or_default();
            let no_children = children.is_empty();
            // Same formula as the Epics table and epic detail.
            let b = epic_breakdown(e, &children);
            let spill_sp = children
                .iter()
                .filter(|i| i.in_scope() && !i.is_done() && i.spill_count >= 1)
                .map(|i| i.effective_sp)
                .sum();
            GanttRow {
                epic_key: e.key.clone(),
                name: e.name.clone(),
                owner: e.owner.clone(),
                start_date: e.start_date,
                end_date: e.end_date,
                dates_from_plan: e.dates_from_plan,
                progress: b.progress,
                in_progress: b.in_progress,
                basis: b.basis,
                done_sp: b.done_sp,
                in_progress_sp: b.in_progress_sp,
                total_sp: b.total_sp,
                done_count: b.done_count,
                total_count: b.total_count,
                delivery: delivery.get(&e.key).map(|d| d.status),
                carried_over: e.carried_from.is_some(),
                removed_from_plan: e.removed_from_plan,
                spill_sp,
                unestimated_count: b.unestimated_count,
                no_children,
                status_note: epic_status_note(e, &children),
            }
        })
        .collect();
    // Biggest epics first — they dominate the increment outcome.
    rows.sort_by(|a, b| b.total_sp.partial_cmp(&a.total_sp).unwrap());
    rows
}

/// Burn-up over the increment's scope (work still open at its start): a
/// point at the start, at each sprint close within the increment, now, and
/// the end as the target. The done line replays status history; the scope
/// line starts at the baseline and follows sync snapshots, so scope creep
/// shows as a rising ceiling; the ideal line is the share of the scope known
/// at each point that linear progress would have delivered.
pub fn burnup(
    increment: &Increment,
    sprints: &[Sprint],
    scope: &[Issue],
    snapshots: &[Snapshot],
    baseline_sp: Option<f64>,
    now: DateTime<Utc>,
) -> Vec<BurnupPoint> {
    let in_scope: Vec<&Issue> = scope.iter().filter(|i| i.in_scope()).collect();
    let total_scope: f64 = in_scope.iter().map(|i| i.effective_sp).sum();
    let inc_start = increment.start_date;
    let inc_end = increment.end_date;
    let start = inc_start.and_hms_opt(0, 0, 0).expect("midnight is a valid time").and_utc();

    let done_at = |t: DateTime<Utc>| -> f64 {
        in_scope
            .iter()
            .filter(|i| i.category_at(t) == StatusCategory::Done)
            .map(|i| i.effective_sp)
            .sum()
    };
    // Scope steps: the baseline at the start (else the first snapshot taken
    // during the increment), then each later snapshot, then today's scope.
    let mut during: Vec<&Snapshot> = snapshots.iter().filter(|s| s.taken_at > start).collect();
    during.sort_by_key(|s| s.taken_at);
    let at_start = baseline_sp
        .or_else(|| during.first().map(|s| s.scope_sp))
        .unwrap_or(total_scope);
    let scope_at = |t: DateTime<Utc>| -> f64 {
        if t >= now {
            return total_scope;
        }
        during
            .iter()
            .rev()
            .find(|s| s.taken_at <= t)
            .map(|s| s.scope_sp)
            .unwrap_or(at_start)
    };
    let point = |label: String, t: DateTime<Utc>| {
        let scope_sp = scope_at(t);
        BurnupPoint {
            label,
            date: t.date_naive(),
            done_sp: Some(done_at(t)),
            scope_sp,
            ideal_sp: scope_sp * expected_progress(inc_start, inc_end, t.date_naive()),
            forecast_low: None,
            forecast_mid: None,
            forecast_high: None,
        }
    };

    let mut points: Vec<BurnupPoint> = vec![point("Start".into(), start)];

    let mut closed: Vec<(&Sprint, DateTime<Utc>)> = sprints
        .iter()
        .filter(|s| s.state == SprintState::Closed)
        .filter_map(|s| s.closed_at().map(|at| (s, at)))
        .filter(|(_, at)| *at > start && at.date_naive() <= inc_end && *at <= now)
        .collect();
    closed.sort_by_key(|(_, at)| *at);
    points.extend(closed.into_iter().map(|(s, at)| point(s.name.clone(), at)));

    if now.date_naive() <= inc_end && now > start {
        points.push(point("Now".into(), now));
    }
    if now.date_naive() < inc_end {
        points.push(BurnupPoint {
            label: "End".into(),
            date: inc_end,
            done_sp: None,
            scope_sp: total_scope,
            ideal_sp: total_scope,
            forecast_low: None,
            forecast_mid: None,
            forecast_high: None,
        });
    }
    points
}

/// Lay the forecast cone (story points) onto a burn-up: anchored at "Now",
/// one point per sprint still to run, and the end. Steps that end on or
/// after the increment end fold into the end point.
pub fn add_forecast_cone(points: &mut Vec<BurnupPoint>, increment: &Increment, cone: &[ConePoint]) {
    let Some(now_idx) = points.iter().position(|p| p.label == "Now") else {
        return;
    };
    let now = &mut points[now_idx];
    let (done_now, now_date, scope_now) = (now.done_sp.unwrap_or(0.0), now.date, now.scope_sp);
    (now.forecast_low, now.forecast_mid, now.forecast_high) = (Some(done_now), Some(done_now), Some(done_now));

    let set = |p: &mut BurnupPoint, c: &ConePoint| {
        (p.forecast_low, p.forecast_mid, p.forecast_high) = (Some(c.low), Some(c.mid), Some(c.high));
    };
    let mut extra: Vec<BurnupPoint> = Vec::new();
    for c in cone.iter().filter(|c| c.date > now_date) {
        if c.date >= increment.end_date {
            if let Some(end) = points.iter_mut().find(|p| p.label == "End") {
                set(end, c);
            }
            continue;
        }
        let mut p = BurnupPoint {
            label: c.label.clone(),
            date: c.date,
            done_sp: None,
            scope_sp: scope_now,
            ideal_sp: scope_now * expected_progress(increment.start_date, increment.end_date, c.date),
            forecast_low: None,
            forecast_mid: None,
            forecast_high: None,
        };
        set(&mut p, c);
        extra.push(p);
    }
    points.extend(extra);
    // "End" stays after a step that ends the same day.
    points.sort_by_key(|p| (p.date, p.label == "End"));
}

/// Sprint-completion bars, ordered by start date (closed + active sprints).
pub fn sprint_completion(sprints: &[Sprint], issues: &[Issue]) -> Vec<SprintCompletionPoint> {
    let mut relevant: Vec<&Sprint> = sprints
        .iter()
        .filter(|s| s.state != SprintState::Future)
        .collect();
    relevant.sort_by_key(|s| s.start_date.unwrap_or_else(Utc::now));
    relevant.iter().map(|s| sprint_stats(s, issues)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::test_support::*;
    use crate::domain::delivery::{assess, DeliveryStatus};
    use crate::domain::model::{IssueSprint, StatusCategory::*, StatusEvent};
    use crate::domain::progress::{increment_scope, ProgressBasis};
    use crate::domain::thresholds::Thresholds;

    fn increment() -> Increment {
        Increment {
            id: 1,
            name: "Increment 25".into(),
            jql: "fixVersion = \"Increment 25\"".into(),
            start_date: date(2026, 1, 5),
            end_date: date(2026, 3, 27),
            is_active: true,
        }
    }

    #[test]
    fn gantt_shows_the_delivery_status_and_sorts_by_size() {
        let inc = increment();
        let epics = vec![epic("E-1", "Small ahead"), epic("E-2", "Big behind")];
        // E-1: 1/1 done. E-2: 0/20 done with half the time gone.
        let issues = vec![issue("A-1", "E-1", 1.0, Done), issue("A-2", "E-2", 20.0, New)];
        let scope = increment_scope(&inc, &epics, &issues);
        let t = Thresholds::default();
        let delivery = assess(&inc, &epics, &issues, &scope, ProgressBasis::StoryPoints, None, &t, date(2026, 2, 15));
        let rows = gantt(&epics, &issues, &delivery);
        assert_eq!(rows[0].epic_key, "E-2"); // biggest first
        assert_eq!(rows[0].delivery, Some(DeliveryStatus::OffTrack));
        assert_eq!(rows[1].delivery, Some(DeliveryStatus::Done));
    }

    #[test]
    fn gantt_epic_without_children_falls_back_to_own_sp() {
        let mut e = epic("E-9", "No breakdown");
        e.sp = Some(13.0);
        let rows = gantt(&[e], &[], &HashMap::new());
        assert!(rows[0].no_children);
        assert_eq!(rows[0].total_sp, 13.0);
        assert_eq!(rows[0].progress, 0.0);
    }

    #[test]
    fn gantt_shows_the_same_progress_as_the_epics_table() {
        // Regression: a childless Done epic read 100% here and 0% on Epics.
        let mut childless = epic("E-1", "Done, no children");
        childless.status_category = Done;
        let unestimated: Vec<Issue> = ["A-1", "A-2", "A-3"]
            .iter()
            .enumerate()
            .map(|(n, k)| {
                let mut i = issue(k, "E-2", 0.0, if n == 0 { New } else { Done });
                i.sp = None;
                i
            })
            .collect();
        let epics = vec![childless, epic("E-2", "Unestimated bugs")];
        let rows = gantt(&epics, &unestimated, &HashMap::new());
        for row in &rows {
            let e = epics.iter().find(|e| e.key == row.epic_key).unwrap();
            let children: Vec<Issue> = unestimated.iter().filter(|i| i.epic_key == e.key).cloned().collect();
            assert_eq!(row.progress, epic_breakdown(e, &children).progress, "{}", row.epic_key);
        }
        let e1 = rows.iter().find(|r| r.epic_key == "E-1").unwrap();
        assert_eq!(e1.progress, 1.0);
        let e2 = rows.iter().find(|r| r.epic_key == "E-2").unwrap();
        assert!((e2.progress - 2.0 / 3.0).abs() < 1e-9, "item count: 2 of 3 done");
    }

    #[test]
    fn burnup_replays_history_and_tracks_scope() {
        let inc = increment();
        let s1 = sprint(1, "S1", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 19));
        // 5 SP issue done during S1; 8 SP issue done after S1.
        let mut a = issue("A-1", "E-1", 5.0, Done);
        a.status_events = vec![StatusEvent { at: dt(2026, 1, 10), from: New, to: Done }];
        let mut b = issue("A-2", "E-1", 8.0, Done);
        b.status_events = vec![StatusEvent { at: dt(2026, 2, 10), from: New, to: Done }];
        a.sprints = vec![IssueSprint { sprint_id: 1, was_committed: true, added_mid_sprint: false, done_at_close: Some(true) }];

        let points = burnup(&inc, &[s1], &[a, b], &[], None, dt(2026, 2, 15));
        let labels: Vec<&str> = points.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, vec!["Start", "S1", "Now", "End"]);
        assert_eq!(points[0].done_sp, Some(0.0));
        assert_eq!(points[1].done_sp, Some(5.0)); // only A-1 done by S1 close
        assert_eq!(points[2].done_sp, Some(13.0));
        assert_eq!(points[2].scope_sp, 13.0);
        assert!(points[2].ideal_sp > points[1].ideal_sp);
        // The end is the target: no done value yet, ideal = scope.
        assert_eq!(points[3].done_sp, None);
        assert_eq!(points[3].ideal_sp, 13.0);
    }

    #[test]
    fn burnup_scope_starts_at_the_baseline_without_a_fake_dip() {
        let inc = increment();
        // Closed late: the point sits at the actual close, Jan 21.
        let mut s1 = sprint(1, "S1", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 19));
        s1.complete_date = Some(dt(2026, 1, 21));
        let scope = vec![issue("A-1", "E-1", 5.0, New), issue("A-2", "E-1", 8.0, New)];
        let snapshot = Snapshot { taken_at: dt(2026, 2, 1), done_sp: 0.0, scope_sp: 12.0, in_progress_sp: 0.0 };
        let points = burnup(&inc, &[s1], &scope, &[snapshot], Some(10.0), dt(2026, 2, 15));
        let scopes: Vec<f64> = points.iter().map(|p| p.scope_sp).collect();
        // Start and S1 predate the first snapshot: baseline, not today's 13.
        assert_eq!(scopes, vec![10.0, 10.0, 13.0, 13.0]);
        assert_eq!(points[1].date, date(2026, 1, 21));
    }

    #[test]
    fn forecast_cone_runs_from_now_to_the_end() {
        let inc = increment();
        let scope = vec![issue("A-1", "E-1", 5.0, Done), issue("A-2", "E-1", 15.0, New)];
        let mut points = burnup(&inc, &[], &scope, &[], Some(20.0), dt(2026, 2, 15));
        let cone = vec![
            ConePoint { label: "S4".into(), date: date(2026, 3, 1), low: 7.0, mid: 9.0, high: 12.0 },
            ConePoint { label: "S5".into(), date: date(2026, 3, 29), low: 10.0, mid: 14.0, high: 20.0 },
        ];
        add_forecast_cone(&mut points, &inc, &cone);
        let labels: Vec<&str> = points.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, vec!["Start", "Now", "S4", "End"]);
        assert_eq!(points[1].forecast_mid, Some(5.0), "anchored at done now");
        assert_eq!((points[2].done_sp, points[2].forecast_low), (None, Some(7.0)));
        assert_eq!(points[3].forecast_high, Some(20.0), "S5 ends after the increment: folded into End");
        assert_eq!(points[0].forecast_mid, None);
    }
}
