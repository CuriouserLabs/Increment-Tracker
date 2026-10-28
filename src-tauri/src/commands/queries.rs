//! Read-side commands: load the cached increment bundle and assemble
//! chart-ready view models via the domain layer. No network calls here —
//! these answer instantly from SQLite.

use chrono::Utc;
use tauri::State;

use crate::domain::model::{Epic, Increment, Issue, Sprint};
use crate::domain::progress::{
    breakdown, epic_breakdown, epic_status_note, expected_progress, increment_scope, planned_issues,
};
use crate::domain::scope::{self, ScopeChange};
use crate::domain::sprint_naming::{self, SprintNaming};
use crate::domain::view::*;
use crate::domain::{insights, spillover, timeline};
use crate::error::{AppError, AppResult};
use crate::store::cache::{self, IncrementBundle};
use crate::AppState;

fn load(state: &State<'_, AppState>, increment_id: i64) -> AppResult<IncrementBundle> {
    let conn = state.db.lock().unwrap();
    cache::load_bundle(&conn, increment_id)
}

fn load_sprint_naming(state: &State<'_, AppState>) -> SprintNaming {
    let conn = state.db.lock().unwrap();
    super::load_json_setting(&conn, super::KEY_SPRINT_NAMING)
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// Sprints belonging to the increment in view: the ones chosen at sync
/// (board sprints in the increment's window, or the naming convention).
/// Data synced before that was recorded falls back to the naming filter.
/// Spilled issues drag along old sprints from previous increments; those
/// stay out of "the increment's sprints".
fn increment_sprints(
    increment: &Increment,
    sprints: Vec<Sprint>,
    increment_sprint_ids: &[i64],
    naming: &SprintNaming,
) -> Vec<Sprint> {
    if increment_sprint_ids.is_empty() {
        sprint_naming::filter_to_increment(increment, sprints, naming)
    } else {
        sprints
            .into_iter()
            .filter(|s| increment_sprint_ids.contains(&s.id))
            .collect()
    }
}

fn epic_issues<'a>(issues: &'a [Issue], epic_key: &str) -> Vec<Issue> {
    issues
        .iter()
        .filter(|i| i.epic_key == epic_key)
        .cloned()
        .collect()
}

#[tauri::command]
pub fn get_dashboard(state: State<'_, AppState>, increment_id: i64) -> AppResult<DashboardData> {
    let naming = load_sprint_naming(&state);
    let bundle = load(&state, increment_id)?;
    let now = Utc::now();
    let today = now.date_naive();
    let inc = &bundle.increment;
    // Drop old sprints that spilled issues dragged in from prior increments.
    let sprints = increment_sprints(inc, bundle.sprints, &bundle.increment_sprint_ids, &naming);
    // Progress is measured on the increment's scope: planned epics' work
    // that was still open when the increment started. Spillover counts
    // cover every open issue of the planned epics.
    let scope = increment_scope(inc, &bundle.epics, &bundle.issues);
    let planned = planned_issues(&bundle.epics, &bundle.issues);

    let b = breakdown(&scope);
    let expected = expected_progress(inc.start_date, inc.end_date, today);

    // Scope change against the baseline frozen at increment start.
    let change = bundle
        .baseline
        .as_ref()
        .map(|base| scope::scope_change(inc, base, &scope));

    let chronic_spill_count = planned
        .iter()
        .filter(|i| i.in_scope() && !i.is_done() && i.spill_count >= 2)
        .count() as u32;

    let kpis = Kpis {
        progress: b.progress,
        basis: b.basis,
        done_count: b.done_count,
        total_count: b.total_count,
        done_sp: b.done_sp,
        total_sp: b.total_sp,
        in_progress_sp: b.in_progress_sp,
        blocked_sp: b.blocked_sp,
        expected_progress: expected,
        variance: b.progress - expected,
        carried_forward_sp: spillover::carried_forward_sp(&planned),
        chronic_spill_count,
        baseline_sp: change.as_ref().map(|c| c.baseline_sp),
        scope_added_sp: change.as_ref().map_or(0.0, |c| c.added_sp),
        scope_removed_sp: change.as_ref().map_or(0.0, |c| c.removed_sp),
        scope_reestimated_sp: change.as_ref().map_or(0.0, |c| c.reestimated_sp),
        descoped_sp: b.descoped_sp,
        unestimated_count: b.unestimated_count,
        imputed_ratio: if b.total_sp > 0.0 {
            b.imputed_sp / b.total_sp
        } else {
            0.0
        },
    };

    Ok(DashboardData {
        kpis,
        gantt: timeline::gantt(inc, &bundle.epics, &bundle.issues, today),
        burnup: timeline::burnup(
            inc,
            &sprints,
            &scope,
            &bundle.snapshots,
            bundle.baseline.as_ref().map(|b| b.total_sp()),
            now,
        ),
        sprint_completion: timeline::sprint_completion(&sprints, &bundle.issues),
        insights: insights::generate(inc, &bundle.epics, &bundle.issues, &sprints, today),
        sprints: sorted_sprints(sprints),
        last_synced: bundle.last_synced,
        increment: bundle.increment,
    })
}

#[tauri::command]
pub fn get_epics(state: State<'_, AppState>, increment_id: i64) -> AppResult<Vec<EpicListRow>> {
    let naming = load_sprint_naming(&state);
    let bundle = load(&state, increment_id)?;
    let today = Utc::now().date_naive();
    let inc = &bundle.increment;
    let sprints = increment_sprints(inc, bundle.sprints, &bundle.increment_sprint_ids, &naming);

    let mut rows: Vec<EpicListRow> = bundle
        .epics
        .iter()
        .map(|e| epic_row(e, &bundle.issues, &sprints, inc, today))
        .collect();
    rows.sort_by(|a, b| b.breakdown.total_sp.partial_cmp(&a.breakdown.total_sp).unwrap());
    Ok(rows)
}

#[tauri::command]
pub fn get_epic_detail(
    state: State<'_, AppState>,
    increment_id: i64,
    epic_key: String,
) -> AppResult<EpicDetail> {
    let naming = load_sprint_naming(&state);
    let bundle = load(&state, increment_id)?;
    let epic = bundle
        .epics
        .iter()
        .find(|e| e.key == epic_key)
        .cloned()
        .ok_or_else(|| AppError::Config(format!("Epic {epic_key} not found in this increment")))?;

    let mut children = epic_issues(&bundle.issues, &epic_key);
    children.sort_by(|a, b| a.key.cmp(&b.key));
    let b = epic_breakdown(&epic, &children);
    let status_note = epic_status_note(&epic, &children);
    let (descoped, issues): (Vec<Issue>, Vec<Issue>) =
        children.into_iter().partition(|i| i.descoped);

    let today = Utc::now().date_naive();
    let start = epic.start_date.unwrap_or(bundle.increment.start_date);
    let end = epic.end_date.unwrap_or(bundle.increment.end_date);
    let expected = expected_progress(start, end, today);

    let referenced: std::collections::HashSet<i64> = issues
        .iter()
        .flat_map(|i| i.sprints.iter().map(|l| l.sprint_id))
        .collect();
    let sprints: Vec<Sprint> = sorted_sprints(
        increment_sprints(&bundle.increment, bundle.sprints, &bundle.increment_sprint_ids, &naming)
            .into_iter()
            .filter(|s| referenced.contains(&s.id))
            .collect(),
    );

    Ok(EpicDetail {
        at_risk: b.progress < 1.0 && (expected - b.progress) > timeline::AT_RISK_LAG,
        status_note,
        expected_progress: expected,
        breakdown: b,
        epic,
        issues,
        descoped,
        sprints,
    })
}

#[tauri::command]
pub fn get_sprints(
    state: State<'_, AppState>,
    increment_id: i64,
) -> AppResult<Vec<SprintCompletionPoint>> {
    let naming = load_sprint_naming(&state);
    let bundle = load(&state, increment_id)?;
    let sprints = increment_sprints(&bundle.increment, bundle.sprints, &bundle.increment_sprint_ids, &naming);
    Ok(timeline::sprint_completion(&sprints, &bundle.issues))
}

#[tauri::command]
pub fn get_sprint_detail(
    state: State<'_, AppState>,
    increment_id: i64,
    sprint_id: i64,
) -> AppResult<SprintDetail> {
    let bundle = load(&state, increment_id)?;
    let sprint = bundle
        .sprints
        .iter()
        .find(|s| s.id == sprint_id)
        .cloned()
        .ok_or_else(|| AppError::Config(format!("Sprint {sprint_id} not found")))?;

    let stats = spillover::sprint_stats(&sprint, &bundle.issues);
    let in_sprint: Vec<&Issue> = bundle
        .issues
        .iter()
        .filter(|i| i.in_scope() && i.sprints.iter().any(|l| l.sprint_id == sprint_id))
        .collect();

    let link = |i: &Issue| i.sprints.iter().find(|l| l.sprint_id == sprint_id).cloned();
    let committed = in_sprint
        .iter()
        .filter(|i| link(i).map(|l| l.was_committed).unwrap_or(false))
        .map(|i| (*i).clone())
        .collect();
    let added = in_sprint
        .iter()
        .filter(|i| link(i).map(|l| l.added_mid_sprint).unwrap_or(false))
        .map(|i| (*i).clone())
        .collect();
    let spilled = in_sprint
        .iter()
        .filter(|i| link(i).map(|l| l.done_at_close == Some(false)).unwrap_or(false))
        .map(|i| (*i).clone())
        .collect();

    Ok(SprintDetail {
        sprint,
        stats,
        committed,
        added,
        spilled,
    })
}

#[tauri::command]
pub fn get_spillover(state: State<'_, AppState>, increment_id: i64) -> AppResult<SpilloverReport> {
    let naming = load_sprint_naming(&state);
    let bundle = load(&state, increment_id)?;
    // Per-sprint stats cover the increment's sprints; spilled issues still
    // name every sprint they spilled from.
    let in_increment = increment_sprints(
        &bundle.increment,
        bundle.sprints.clone(),
        &bundle.increment_sprint_ids,
        &naming,
    );
    Ok(spillover::report(&bundle.epics, &bundle.issues, &bundle.sprints, &in_increment))
}

/// Scope added, removed and re-estimated since the baseline; `None` until
/// the baseline is frozen (first sync on or after the start date).
#[tauri::command]
pub fn get_scope_change(state: State<'_, AppState>, increment_id: i64) -> AppResult<Option<ScopeChange>> {
    let bundle = load(&state, increment_id)?;
    let current = increment_scope(&bundle.increment, &bundle.epics, &bundle.issues);
    Ok(bundle
        .baseline
        .as_ref()
        .map(|base| scope::scope_change(&bundle.increment, base, &current)))
}

// ---------------------------------------------------------------------------

fn epic_row(
    e: &Epic,
    issues: &[Issue],
    sprints: &[Sprint],
    inc: &crate::domain::model::Increment,
    today: chrono::NaiveDate,
) -> EpicListRow {
    let children = epic_issues(issues, &e.key);
    let b = epic_breakdown(e, &children);
    let start = e.start_date.unwrap_or(inc.start_date);
    let end = e.end_date.unwrap_or(inc.end_date);
    let expected = expected_progress(start, end, today);

    let spill_count = children
        .iter()
        .filter(|i| i.in_scope() && i.spill_count >= 1)
        .count() as u32;

    // "S1 – S4" style span across the epic's child issues.
    let mut touched: Vec<&Sprint> = sprints
        .iter()
        .filter(|s| {
            children
                .iter()
                .any(|i| i.sprints.iter().any(|l| l.sprint_id == s.id))
        })
        .collect();
    touched.sort_by_key(|s| s.start_date);
    let sprint_span = match (touched.first(), touched.last()) {
        (Some(f), Some(l)) if f.id != l.id => Some(format!("{} – {}", f.name, l.name)),
        (Some(f), _) => Some(f.name.clone()),
        _ => None,
    };

    EpicListRow {
        epic: e.clone(),
        status_note: epic_status_note(e, &children),
        at_risk: b.progress < 1.0 && (expected - b.progress) > timeline::AT_RISK_LAG,
        pace: b.progress - expected,
        expected_progress: expected,
        breakdown: b,
        spill_count,
        sprint_span,
    }
}

fn sorted_sprints(mut sprints: Vec<Sprint>) -> Vec<Sprint> {
    sprints.sort_by_key(|s| (s.start_date, s.id));
    sprints
}
