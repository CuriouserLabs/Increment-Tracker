//! Read-side commands: load the cached increment bundle and assemble
//! chart-ready view models via the domain layer. No network calls here —
//! these answer instantly from SQLite.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use tauri::State;

use crate::domain::changes::{self, ChangeReport};
use crate::domain::delivery::{self, EpicDelivery};
use crate::domain::flow::{self, FlowReport};
use crate::domain::forecast::{self, Projection};
use crate::domain::health::{self, HealthReport};
use crate::domain::model::{Epic, Increment, Issue, Sprint};
use crate::domain::progress::{
    breakdown, epic_breakdown, epic_status_note, increment_scope, planned_issues, ProgressBasis,
};
use crate::domain::scope::{self, ScopeChange};
use crate::domain::sprint_naming::{self, SprintNaming};
use crate::domain::thresholds::Thresholds;
use crate::domain::view::*;
use crate::domain::{insights, plan, spillover, timeline};
use crate::error::{AppError, AppResult};
use crate::jira::fields::FieldMapping;
use crate::store::cache::{self, IncrementBundle};
use crate::store::plans;
use crate::AppState;

use super::types::BoardRef;

/// The increment's cached data, with the team's epic plan in place of
/// Jira's dates wherever it has one.
fn load(state: &State<'_, AppState>, increment_id: i64) -> AppResult<IncrementBundle> {
    let conn = state.db.lock().unwrap();
    let mut bundle = cache::load_bundle(&conn, increment_id)?;
    plan::apply(&mut bundle.epics, &plans::load(&conn)?);
    Ok(bundle)
}

fn load_thresholds(state: &State<'_, AppState>) -> Thresholds {
    let conn = state.db.lock().unwrap();
    super::load_json_setting::<Thresholds>(&conn, super::KEY_THRESHOLDS)
        .ok()
        .flatten()
        .map(Thresholds::sanitized)
        .unwrap_or_default()
}

pub(super) fn load_sprint_naming(state: &State<'_, AppState>) -> SprintNaming {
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

/// The increment's sprints for a loaded bundle.
pub(super) fn bundle_sprints(state: &State<'_, AppState>, bundle: &IncrementBundle) -> Vec<Sprint> {
    let naming = load_sprint_naming(state);
    increment_sprints(&bundle.increment, bundle.sprints.clone(), &bundle.increment_sprint_ids, &naming)
}

fn epic_issues(issues: &[Issue], epic_key: &str) -> Vec<Issue> {
    issues
        .iter()
        .filter(|i| i.epic_key == epic_key)
        .cloned()
        .collect()
}

/// The forecast and every planned epic's delivery status — computed the
/// same way for every screen that shows them.
struct Outlook {
    projection: Option<Projection>,
    delivery: HashMap<String, EpicDelivery>,
}

fn outlook(
    bundle: &IncrementBundle,
    sprints: &[Sprint],
    scope: &[Issue],
    thresholds: &Thresholds,
    now: DateTime<Utc>,
) -> Outlook {
    let planned = planned_issues(&bundle.epics, &bundle.issues);
    let projection = forecast::project(&bundle.increment, sprints, scope, &planned, now);
    let delivery = delivery::assess(
        &bundle.increment,
        &bundle.epics,
        &bundle.issues,
        scope,
        breakdown(scope).basis,
        projection.as_ref(),
        thresholds,
        now.date_naive(),
    );
    Outlook { projection, delivery }
}

/// Epic rows in delivery order (Jira rank); epics removed from the plan last.
fn epic_rows(epics: &[Epic], issues: &[Issue], delivery: &HashMap<String, EpicDelivery>) -> Vec<EpicListRow> {
    delivery::delivery_order(epics, issues)
        .into_iter()
        .chain(epics.iter().filter(|e| e.removed_from_plan))
        .map(|e| epic_row(e, issues, delivery))
        .collect()
}

#[tauri::command]
pub fn get_dashboard(state: State<'_, AppState>, increment_id: i64) -> AppResult<DashboardData> {
    let bundle = load(&state, increment_id)?;
    let sprints = bundle_sprints(&state, &bundle);
    let now = Utc::now();
    let inc = &bundle.increment;
    // Progress is measured on the increment's scope: planned epics' work
    // that was still open when the increment started.
    let scope = increment_scope(inc, &bundle.epics, &bundle.issues);
    let b = breakdown(&scope);
    let thresholds = load_thresholds(&state);
    let Outlook { projection, delivery } = outlook(&bundle, &sprints, &scope, &thresholds, now);

    // Scope change against the baseline frozen at increment start.
    let change = bundle
        .baseline
        .as_ref()
        .map(|base| scope::scope_change(inc, base, &scope));

    let sprint_completion = timeline::sprint_completion(&sprints, &bundle.issues);
    let sum = |f: fn(&SprintCompletionPoint) -> f64| sprint_completion.iter().map(f).sum::<f64>();
    let unplanned_sp = sum(|p| p.unplanned_sp);
    let sprint_work_sp = sum(|p| p.committed_sp + p.added_sp);
    let unplanned_count = sum(|p| (p.other_epic_count + p.no_epic_count) as f64) as u32;
    let sprint_work_count = sum(|p| (p.planned_count + p.other_epic_count + p.no_epic_count) as f64) as u32;
    let ratio = |part: f64, whole: f64| if whole > 0.0 { part / whole } else { 0.0 };

    let kpis = Kpis {
        progress: b.progress,
        basis: b.basis,
        done_count: b.done_count,
        total_count: b.total_count,
        done_sp: b.done_sp,
        total_sp: b.total_sp,
        in_progress_sp: b.in_progress_sp,
        blocked_sp: b.blocked_sp,
        baseline_sp: change.as_ref().map(|c| c.baseline_sp),
        scope_added_sp: change.as_ref().map_or(0.0, |c| c.added_sp),
        scope_removed_sp: change.as_ref().map_or(0.0, |c| c.removed_sp),
        scope_reestimated_sp: change.as_ref().map_or(0.0, |c| c.reestimated_sp),
        descoped_sp: b.descoped_sp,
        unestimated_count: b.unestimated_count,
        imputed_ratio: ratio(b.imputed_sp, b.total_sp),
        unplanned_share: match b.basis {
            ProgressBasis::StoryPoints => ratio(unplanned_sp, sprint_work_sp),
            ProgressBasis::ItemCount => ratio(unplanned_count as f64, sprint_work_count as f64),
        },
        unplanned_sp,
        unplanned_count,
        sprint_work_sp,
        sprint_work_count,
    };

    let mut burnup = timeline::burnup(
        inc,
        &sprints,
        &scope,
        &bundle.snapshots,
        bundle.baseline.as_ref().map(|b| b.total_sp()),
        now,
    );
    // The burn-up is in story points; an item-count forecast has no cone.
    if let Some(p) = projection.as_ref().filter(|p| p.forecast.basis == ProgressBasis::StoryPoints) {
        timeline::add_forecast_cone(&mut burnup, inc, &p.cone());
    }
    let forecast = projection.map(|p| p.forecast);

    Ok(DashboardData {
        kpis,
        insights: insights::generate(
            inc,
            &bundle.epics,
            &bundle.issues,
            &sprints,
            &delivery,
            forecast.as_ref(),
            &thresholds,
            now.date_naive(),
        ),
        forecast,
        epics: epic_rows(&bundle.epics, &bundle.issues, &delivery)
            .into_iter()
            .filter(|r| !r.epic.removed_from_plan)
            .collect(),
        gantt: timeline::gantt(&bundle.epics, &bundle.issues, &delivery),
        burnup,
        sprint_completion,
        sprints: sorted_sprints(sprints),
        last_synced: bundle.last_synced,
        increment: bundle.increment,
    })
}

#[tauri::command]
pub fn get_epics(state: State<'_, AppState>, increment_id: i64) -> AppResult<Vec<EpicListRow>> {
    let bundle = load(&state, increment_id)?;
    let sprints = bundle_sprints(&state, &bundle);
    let scope = increment_scope(&bundle.increment, &bundle.epics, &bundle.issues);
    let Outlook { delivery, .. } = outlook(&bundle, &sprints, &scope, &load_thresholds(&state), Utc::now());
    Ok(epic_rows(&bundle.epics, &bundle.issues, &delivery))
}

#[tauri::command]
pub fn get_epic_detail(
    state: State<'_, AppState>,
    increment_id: i64,
    epic_key: String,
) -> AppResult<EpicDetail> {
    let bundle = load(&state, increment_id)?;
    let increment_sprints = bundle_sprints(&state, &bundle);
    let epic = bundle
        .epics
        .iter()
        .find(|e| e.key == epic_key)
        .cloned()
        .ok_or_else(|| AppError::Config(format!("Epic {epic_key} not found in this increment")))?;
    let scope = increment_scope(&bundle.increment, &bundle.epics, &bundle.issues);
    let thresholds = load_thresholds(&state);
    let Outlook { mut delivery, .. } = outlook(&bundle, &increment_sprints, &scope, &thresholds, Utc::now());

    let mut children = epic_issues(&bundle.issues, &epic_key);
    children.sort_by(|a, b| a.key.cmp(&b.key));
    let b = epic_breakdown(&epic, &children);
    let status_note = epic_status_note(&epic, &children);
    let (descoped, issues): (Vec<Issue>, Vec<Issue>) =
        children.into_iter().partition(|i| i.descoped);

    let referenced: std::collections::HashSet<i64> = issues
        .iter()
        .flat_map(|i| i.sprints.iter().map(|l| l.sprint_id))
        .collect();
    let sprints: Vec<Sprint> = sorted_sprints(
        increment_sprints
            .into_iter()
            .filter(|s| referenced.contains(&s.id))
            .collect(),
    );

    Ok(EpicDetail {
        delivery: delivery.remove(&epic_key),
        status_note,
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
    let bundle = load(&state, increment_id)?;
    let sprints = bundle_sprints(&state, &bundle);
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
    let bundle = load(&state, increment_id)?;
    // Per-sprint stats cover the increment's sprints; spilled issues still
    // name every sprint they spilled from.
    let in_increment = bundle_sprints(&state, &bundle);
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

/// Blocked work and work in progress for longer than a sprint.
#[tauri::command]
pub fn get_flow(state: State<'_, AppState>, increment_id: i64) -> AppResult<FlowReport> {
    let bundle = load(&state, increment_id)?;
    let sprints = bundle_sprints(&state, &bundle);
    Ok(flow::report(
        &bundle.epics,
        &bundle.issues,
        load_thresholds(&state).ageing_after(forecast::cadence_days(&sprints)),
        Utc::now(),
    ))
}

/// What changed over the last `days` days.
#[tauri::command]
pub fn get_changes(state: State<'_, AppState>, increment_id: i64, days: u32) -> AppResult<ChangeReport> {
    let bundle = load(&state, increment_id)?;
    let scope = increment_scope(&bundle.increment, &bundle.epics, &bundle.issues);
    Ok(changes::report(
        &bundle.epics,
        &bundle.issues,
        &scope,
        &bundle.snapshots,
        days.clamp(1, 90),
        Utc::now(),
    ))
}

/// Gaps in the Jira data and the configuration, with the issues behind them.
/// A colour per epic key: the epic's Jira colour, else one picked so that
/// epics shown together differ.
#[tauri::command]
pub fn get_epic_colors(state: State<'_, AppState>, increment_id: i64) -> AppResult<HashMap<String, String>> {
    let epics = {
        let conn = state.db.lock().unwrap();
        cache::epic_colors(&conn, increment_id)?
    };
    Ok(crate::domain::colors::assign(epics.iter().map(|(k, c)| (k.as_str(), c.as_deref()))))
}

#[tauri::command]
pub fn get_health(state: State<'_, AppState>, increment_id: i64) -> AppResult<HealthReport> {
    let (mapping, boards) = {
        let conn = state.db.lock().unwrap();
        let mapping: Option<FieldMapping> = super::load_json_setting(&conn, super::KEY_FIELD_MAPPING)?;
        let boards: Vec<BoardRef> = super::load_json_setting(&conn, super::KEY_BOARDS)?.unwrap_or_default();
        (mapping, boards)
    };
    let bundle = load(&state, increment_id)?;
    let setup = health::Setup {
        story_points_mapped: mapping
            .is_some_and(|m| m.story_points.is_some() || !m.story_points_fallbacks.is_empty()),
        boards_selected: !boards.is_empty(),
        has_baseline: bundle.baseline.is_some(),
        increment_started: Utc::now().date_naive() >= bundle.increment.start_date,
    };
    Ok(health::report(
        &bundle.increment,
        &bundle.epics,
        &bundle.issues,
        &bundle.increment_sprint_ids,
        &setup,
        bundle.sync_warnings,
    ))
}

// ---------------------------------------------------------------------------

fn epic_row(e: &Epic, issues: &[Issue], delivery: &HashMap<String, EpicDelivery>) -> EpicListRow {
    let children = epic_issues(issues, &e.key);
    EpicListRow {
        epic: e.clone(),
        breakdown: epic_breakdown(e, &children),
        delivery: delivery.get(&e.key).cloned(),
        spill_count: children
            .iter()
            .filter(|i| i.in_scope() && i.spill_count >= 1)
            .count() as u32,
        blocked_count: delivery::blocked_count(&children, &e.key),
        status_note: epic_status_note(e, &children),
    }
}

pub(super) fn sorted_sprints(mut sprints: Vec<Sprint>) -> Vec<Sprint> {
    sprints.sort_by_key(|s| (s.start_date, s.id));
    sprints
}
