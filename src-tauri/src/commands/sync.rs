//! The sync engine: epics → child issues (+changelog) → sprint metadata →
//! domain mapping → SQLite, emitting `sync://progress` events throughout.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use chrono::{DateTime, Utc};
use tauri::{AppHandle, Emitter, State};

use crate::domain::model::{DoneDefinition, Epic, Increment, Sprint, SprintState, WorkOrigin};
use crate::domain::plan::{self, Reconcile, SavedPlan};
use crate::domain::sprint_naming::SprintNaming;
use crate::domain::{mapper, progress, scope};
use crate::error::{AppError, AppResult};
use crate::jira::client::JiraClient;
use crate::jira::dto::{IssueDto, SprintDto};
use crate::jira::fields::FieldMapping;
use crate::jira::plan_field::{self, PlanHint, VersionField};
use crate::jira::search;
use crate::store::{cache, plans};
use crate::AppState;

use super::settings::{ensure_epic_jql, DEFAULT_BLOCKED_STATUSES};
use super::types::{BoardRef, IncrementInput, IncrementPreview, JqlSampleIssue, SyncProgress, SyncSummary};
use super::{build_client, load_connection_config, load_json_setting};

const EPIC_KEY_CHUNK: usize = 50;
/// How many example keys a sync warning names.
const WARNING_SAMPLE: usize = 5;
/// How many epics outside the plan are checked for the field naming the increment.
const MAX_HINT_EPICS: usize = 100;

fn emit_progress(app: &AppHandle, stage: &str, detail: String) {
    let _ = app.emit(
        "sync://progress",
        SyncProgress {
            stage: stage.to_string(),
            detail,
        },
    );
}

/// Sync an increment and record the outcome in the sync log.
#[tauri::command]
pub async fn sync_increment(
    app: AppHandle,
    state: State<'_, AppState>,
    increment_id: i64,
) -> AppResult<SyncSummary> {
    state.sync_cancel.store(false, Ordering::Relaxed);
    let started_at = Utc::now();
    let result = run_sync(app, state.clone(), increment_id).await;
    let (outcome, message, warnings) = match &result {
        Ok(s) => (
            "ok",
            format!(
                "{} epics · {} issues ({} unplanned) · {} sprints",
                s.epics, s.issues, s.unplanned_issues, s.sprints
            ),
            s.warnings.clone(),
        ),
        Err(e @ AppError::Cancelled) => ("cancelled", e.user_message(), vec![]),
        Err(e) => ("failed", e.user_message(), vec![]),
    };
    let duration_ms = (Utc::now() - started_at).num_milliseconds();
    // Best effort: failing to write the log must not hide the sync's outcome.
    let conn = state.db.lock().unwrap();
    let _ = cache::log_sync(&conn, increment_id, started_at, duration_ms, outcome, &message, &warnings);
    result
}

/// The latest syncs, newest first.
#[tauri::command]
pub fn get_sync_log(state: State<'_, AppState>) -> AppResult<Vec<cache::SyncLogEntry>> {
    let conn = state.db.lock().unwrap();
    cache::sync_log(&conn, 30)
}

/// Ask a running sync to stop at its next step. Nothing it fetched is saved:
/// the cache is only written at the very end.
#[tauri::command]
pub fn cancel_sync(state: State<'_, AppState>) {
    state.sync_cancel.store(true, Ordering::Relaxed);
}

fn check_cancel(state: &State<'_, AppState>) -> AppResult<()> {
    if state.sync_cancel.load(Ordering::Relaxed) {
        Err(AppError::Cancelled)
    } else {
        Ok(())
    }
}

async fn run_sync(app: AppHandle, state: State<'_, AppState>, increment_id: i64) -> AppResult<SyncSummary> {
    let started = Instant::now();
    let mut warnings: Vec<String> = Vec::new();

    // -- Load configuration (scoped so the DB lock never crosses an await) --
    let (
        cfg,
        mapping,
        blocked,
        done,
        children_clause,
        increment,
        earlier_increments,
        cached_epic_keys,
        boards,
        naming,
        has_baseline,
    ) = {
        let conn = state.db.lock().unwrap();
        let cfg = load_connection_config(&conn)?;
        let mapping: Option<FieldMapping> =
            load_json_setting(&conn, super::KEY_FIELD_MAPPING)?;
        let blocked: Vec<String> = load_json_setting(&conn, super::KEY_BLOCKED_STATUSES)?
            .unwrap_or_else(|| DEFAULT_BLOCKED_STATUSES.iter().map(|s| s.to_string()).collect());
        let done: DoneDefinition =
            load_json_setting(&conn, super::KEY_DONE_DEFINITION)?.unwrap_or_default();
        let clause = crate::store::db::get_setting(&conn, super::KEY_EPIC_CHILDREN_CLAUSE)?
            .filter(|c| !c.trim().is_empty());
        let increment = cache::get_increment(&conn, increment_id)?;
        // Configured increments that started before this one: a fix version
        // naming one of them marks an epic as carried over.
        let earlier: Vec<String> = cache::list_increments(&conn)?
            .into_iter()
            .filter(|i| i.start_date < increment.start_date)
            .map(|i| i.name)
            .collect();
        let cached_epic_keys = cache::epic_keys(&conn, increment_id)?;
        let boards: Vec<BoardRef> = load_json_setting(&conn, super::KEY_BOARDS)?.unwrap_or_default();
        let naming: SprintNaming = load_json_setting(&conn, super::KEY_SPRINT_NAMING)?.unwrap_or_default();
        let has_baseline = cache::load_baseline(&conn, increment_id)?.is_some();
        (
            cfg,
            mapping,
            blocked,
            done,
            clause,
            increment,
            earlier,
            cached_epic_keys,
            boards,
            naming,
            has_baseline,
        )
    };
    let client = build_client(&cfg)?;

    // -- Fields: the mapping (discovered on first sync) and the plan field ----
    emit_progress(&app, "fields", "Reading custom fields…".into());
    let jira_fields = match client.fields().await {
        Ok(fields) => fields,
        // Only discovery needs them; without, epics are read by Fix Version.
        Err(_) if mapping.as_ref().is_some_and(FieldMapping::is_usable) => Vec::new(),
        Err(e) => return Err(e),
    };
    let mapping = match mapping {
        Some(m) if m.is_usable() => m,
        _ => {
            let discovered = crate::jira::fields::discover(&jira_fields);
            if !discovered.is_usable() {
                return Err(AppError::Config(
                    "Could not discover Story Points / Sprint fields — set them in Settings → Field mapping.".into(),
                ));
            }
            let conn = state.db.lock().unwrap();
            crate::store::db::set_setting(
                &conn,
                super::KEY_FIELD_MAPPING,
                &serde_json::to_string(&discovered)?,
            )?;
            discovered
        }
    };
    let version_fields = plan_field::version_fields(&jira_fields);
    let color_fields = crate::jira::fields::epic_color_fields(&jira_fields);
    let plan_fields = plan_field::plan_fields(&increment.jql, &version_fields);

    emit_progress(&app, "statuses", "Loading workflow statuses…".into());
    let statuses = mapper::build_status_categories(&client.statuses().await?, &done.not_done_statuses);
    check_cancel(&state)?;

    // -- Epics ---------------------------------------------------------------
    emit_progress(&app, "epics", "Fetching epics…".into());
    let (epic_jql, _) = ensure_epic_jql(&increment.jql);
    let mut epic_fields: Vec<&str> = vec!["summary", "assignee", "status", "duedate", "resolutiondate", "updated"];
    // The version field the increment plans with tells carried-over epics.
    epic_fields.extend(plan_fields.iter().map(String::as_str));
    epic_fields.extend(mapping.story_point_fields().map(String::as_str));
    epic_fields.extend(color_fields.iter().map(String::as_str));
    for f in [&mapping.epic_start, &mapping.epic_end] {
        if let Some(id) = f {
            epic_fields.push(id);
        }
    }
    // Fetched in Jira rank order, so the PO's priority comes along for free.
    let progress = |n: usize, total: i64| emit_progress(&app, "epics", format!("Fetched {n} of {total} epics"));
    let ranked_jql = rank_ordered(&epic_jql);
    let (epic_outcome, ranked) = match &ranked_jql {
        Some(jql) => match search::search_all(&client, jql, &epic_fields, false, progress).await {
            Ok(outcome) => (outcome, true),
            // Jira without Jira Software has no Rank field.
            Err(AppError::Jira { status: 400, .. }) => {
                warnings.push("Jira couldn't order the epics by Rank, so the delivery board orders them by size.".into());
                (search::search_all(&client, &epic_jql, &epic_fields, false, progress).await?, false)
            }
            Err(e) => return Err(e),
        },
        None => (search::search_all(&client, &epic_jql, &epic_fields, false, progress).await?, false),
    };
    let epics: Vec<_> = epic_outcome
        .issues
        .iter()
        .enumerate()
        .map(|(n, dto)| {
            let mut e = mapper::map_epic(dto, &mapping, &plan_fields, &increment.name, &earlier_increments, &statuses);
            e.rank = ranked.then_some(n as u32 + 1);
            e.color = mapper::epic_color(dto, &color_fields);
            e
        })
        .collect();
    // When each epic last changed in Jira: tells a date edit made after the
    // team's plan from one the plan already saw.
    let epic_updated: HashMap<String, Option<DateTime<Utc>>> = epic_outcome
        .issues
        .iter()
        .map(|dto| (dto.key.clone(), mapper::epic_updated_at(dto)))
        .collect();

    // Epics that left the JQL since the last sync stay visible, badged
    // "removed from plan"; their children are still fetched so the epic's
    // own progress stays right.
    let planned_keys: Vec<&str> = epics.iter().map(|e| e.key.as_str()).collect();
    let removed_keys: Vec<&str> = cached_epic_keys
        .iter()
        .map(String::as_str)
        .filter(|k| !planned_keys.contains(k))
        .collect();
    let wanted: HashSet<&str> = planned_keys.iter().chain(&removed_keys).copied().collect();

    check_cancel(&state)?;

    // -- Child issues (one query for all epics, chunked) ---------------------
    let mut issue_fields: Vec<&str> =
        vec!["summary", "issuetype", "status", "resolution", "assignee", "created", "parent"];
    issue_fields.extend(mapping.story_point_fields().map(String::as_str));
    for f in [&mapping.sprint, &mapping.epic_link] {
        if let Some(id) = f {
            issue_fields.push(id);
        }
    }
    let children_query = |keys: &[&str]| {
        children_jql(
            children_clause.as_deref(),
            mapping.epic_link.is_some(),
            &keys.join(", "),
        )
    };

    let mut child_dtos: Vec<IssueDto> = Vec::new();
    for chunk in planned_keys.chunks(EPIC_KEY_CHUNK) {
        let outcome = search::search_all(&client, &children_query(chunk), &issue_fields, true, |n, total| {
            emit_progress(&app, "issues", format!("Fetched {n} of {total} issues"));
        })
        .await?;
        child_dtos.extend(outcome.issues);
        check_cancel(&state)?;
    }
    for chunk in removed_keys.chunks(EPIC_KEY_CHUNK) {
        emit_progress(&app, "issues", "Fetching issues of epics removed from the plan…".into());
        match search::search_all(&client, &children_query(chunk), &issue_fields, true, |_, _| {}).await {
            Ok(outcome) => child_dtos.extend(outcome.issues),
            // An epic deleted in Jira makes the clause invalid; drop its
            // cached children rather than failing the whole sync.
            Err(e @ AppError::Jira { status: 400, .. }) => warnings.push(format!(
                "Could not refresh the issues of {} epic(s) removed from the plan ({}): {e}",
                chunk.len(),
                sample(chunk)
            )),
            Err(e) => return Err(e),
        }
    }
    // A custom children clause can match the same issue more than once.
    let mut seen: HashSet<String> = HashSet::new();
    child_dtos.retain(|d| seen.insert(d.key.clone()));
    let mut history_failed = complete_changelogs(&app, &client, &mut child_dtos, &state.sync_cancel).await;
    check_cancel(&state)?;

    let mut mapped_issues: Vec<mapper::MappedIssue> = Vec::new();
    let mut dropped: Vec<String> = Vec::new();
    for dto in &child_dtos {
        match resolve_epic_key(dto, &mapping, &wanted) {
            Some(epic_key) => {
                mapped_issues.push(mapper::map_issue(dto, &epic_key, &mapping, &statuses, &blocked, &done))
            }
            None => dropped.push(dto.key.clone()),
        }
    }
    if !dropped.is_empty() {
        warnings.push(format!(
            "{} issue(s) matched the epic-children query but don't belong to an increment epic, so they were skipped ({}). Sub-tasks end up here when the children clause includes them.",
            dropped.len(),
            sample(&dropped)
        ));
    }

    // -- The increment's sprints ----------------------------------------------
    emit_progress(&app, "sprints", "Resolving sprint details…".into());
    let mut sprints: HashMap<i64, Sprint> = HashMap::new();
    add_sprint_refs(&mut sprints, &mapped_issues);
    let mut board_sprints: Vec<Sprint> = Vec::new();
    for board in &boards {
        match client.board_sprints(board.id).await {
            Ok(list) => board_sprints.extend(
                list.into_iter()
                    .map(sprint_from_dto)
                    // A board lists other boards' sprints its filter touches.
                    .filter(|s| s.board_id.is_none_or(|b| b == board.id)),
            ),
            Err(e) => warnings.push(format!("Could not read the sprints of board \"{}\": {e}", board.name)),
        }
    }
    for s in &board_sprints {
        sprints.insert(s.id, s.clone());
    }
    let mut enriched: HashSet<i64> = HashSet::new();
    enrich_sprints(&client, &mut sprints, &mut enriched).await;
    let increment_sprint_ids = if board_sprints.is_empty() {
        scope::increment_sprint_ids(&increment, sprints.values().cloned().collect(), Some(&naming))
    } else {
        scope::increment_sprint_ids(&increment, board_sprints, None)
    };

    check_cancel(&state)?;

    // -- Everything else in those sprints (unplanned work) ----------------------
    let mut unplanned = 0usize;
    // Epics outside the plan that the sprints' work belongs to, with issue counts.
    let mut other_epics: HashMap<String, usize> = HashMap::new();
    if !increment_sprint_ids.is_empty() {
        emit_progress(&app, "unplanned", "Fetching the rest of the sprints' work…".into());
        let ids: Vec<String> = increment_sprint_ids.iter().map(i64::to_string).collect();
        let jql = format!(
            "sprint in ({}) AND issuetype not in subTaskIssueTypes()",
            ids.join(", ")
        );
        match search::search_all(&client, &jql, &issue_fields, true, |n, total| {
            emit_progress(&app, "unplanned", format!("Fetched {n} of {total} sprint issues"));
        })
        .await
        {
            Ok(outcome) => {
                let mut extra: Vec<IssueDto> = outcome
                    .issues
                    .into_iter()
                    .filter(|d| seen.insert(d.key.clone()))
                    .collect();
                history_failed.extend(complete_changelogs(&app, &client, &mut extra, &state.sync_cancel).await);
                for dto in &extra {
                    let (epic_key, origin) = classify_sprint_issue(dto, &mapping, &wanted);
                    if origin == WorkOrigin::OtherEpic {
                        *other_epics.entry(epic_key.clone()).or_default() += 1;
                    }
                    let mut m = mapper::map_issue(dto, &epic_key, &mapping, &statuses, &blocked, &done);
                    m.issue.origin = origin;
                    unplanned += (origin != WorkOrigin::Planned) as usize;
                    mapped_issues.push(m);
                }
            }
            // Planned data is still good; report and carry on.
            Err(e @ AppError::Jira { status: 400, .. }) => {
                warnings.push(format!("Could not fetch the rest of the sprints' work: {e}"))
            }
            Err(e) => return Err(e),
        }
        add_sprint_refs(&mut sprints, &mapped_issues);
        enrich_sprints(&client, &mut sprints, &mut enriched).await;
    }
    // When those epics name the increment in a version field the query
    // doesn't look at, the query is most likely checking the wrong field.
    let missed = by_count(&other_epics);
    if let Some(hint) = plan_hint_for(&client, &increment.jql, &increment.name, &missed, &version_fields).await {
        if !hint.field_in_query {
            warnings.push(format!(
                "{} epic(s) with work in this increment's sprints have {} = \"{}\", but the increment's query doesn't look at {} ({}). Edit the query in Settings → Increments, e.g. {}.",
                hint.epics.len(),
                hint.field,
                increment.name,
                hint.field,
                sample(&hint.epics),
                hint.clause
            ));
        }
    }
    if !history_failed.is_empty() {
        warnings.push(format!(
            "The full history of {} issue(s) could not be loaded ({}); their sprint and status history may be incomplete.",
            history_failed.len(),
            sample(&history_failed)
        ));
    }

    // -- Finalize domain objects ----------------------------------------------
    let epic_linked_at: HashMap<String, DateTime<Utc>> = mapped_issues
        .iter()
        .filter_map(|m| m.epic_linked_at.map(|at| (m.issue.key.clone(), at)))
        .collect();
    let mut issues: Vec<_> = mapped_issues
        .into_iter()
        .map(|m| mapper::attach_sprints(m, &sprints))
        .collect();
    progress::impute_story_points(&mut issues);

    // The baseline is frozen at the first sync on or after the start date.
    let now = Utc::now();
    let new_baseline = (!has_baseline && now.date_naive() >= increment.start_date).then(|| {
        scope::Baseline {
            taken_at: now,
            items: scope::reconstruct_baseline(&increment, &epics, &issues, &epic_linked_at),
        }
    });

    check_cancel(&state)?;

    // -- Persist ----------------------------------------------------------------
    emit_progress(&app, "store", "Saving to local cache…".into());
    let sprint_list: Vec<Sprint> = sprints.into_values().collect();
    let summary = {
        let mut conn = state.db.lock().unwrap();
        let plan_changes = reconcile_plans(&plans::load(&conn)?, &epics, &epic_updated);
        let changed_in_jira: Vec<String> = plan_changes
            .iter()
            .filter(|(_, r)| *r == Reconcile::ChangedInJira)
            .map(|(k, _)| k.clone())
            .collect();
        if !changed_in_jira.is_empty() {
            warnings.push(format!(
                "The dates of {} planned epic(s) were changed in Jira after they were planned here ({}); the app now uses Jira's dates for them.",
                changed_in_jira.len(),
                sample(&changed_in_jira)
            ));
        }
        cache::save_sync_result(
            &mut conn,
            increment_id,
            &epics,
            &issues,
            &sprint_list,
            &increment_sprint_ids,
            new_baseline.as_ref(),
            &warnings,
        )?;
        for (key, change) in plan_changes {
            match change {
                Reconcile::Keep => {}
                Reconcile::Rebase { jira_start, jira_end } => plans::rebase(&conn, &key, jira_start, jira_end)?,
                Reconcile::InJira | Reconcile::ChangedInJira => plans::remove(&conn, &key)?,
            }
        }
        SyncSummary {
            epics: epics.len() as u32,
            issues: issues.len() as u32,
            unplanned_issues: unplanned as u32,
            sprints: increment_sprint_ids.len() as u32,
            duration_ms: started.elapsed().as_millis() as u64,
            dropped_issues: dropped.len() as u32,
            warnings,
        }
    };
    emit_progress(&app, "done", "Sync complete".into());
    Ok(summary)
}

/// What to do with each saved plan of the synced epics, now that their Jira
/// dates are fresh.
fn reconcile_plans(
    saved: &HashMap<String, SavedPlan>,
    epics: &[Epic],
    updated: &HashMap<String, Option<DateTime<Utc>>>,
) -> Vec<(String, Reconcile)> {
    epics
        .iter()
        .filter_map(|e| {
            let p = saved.get(&e.key)?;
            let jira_updated = updated.get(&e.key).copied().flatten();
            Some((e.key.clone(), plan::reconcile(p, e.start_date, e.end_date, jira_updated)))
        })
        .collect()
}

/// Replace changelogs that Jira cut short with the full history. Returns the
/// keys whose history couldn't be loaded.
async fn complete_changelogs(
    app: &AppHandle,
    client: &JiraClient,
    dtos: &mut [IssueDto],
    cancel: &AtomicBool,
) -> Vec<String> {
    let truncated: Vec<usize> = dtos
        .iter()
        .enumerate()
        .filter(|(_, d)| d.changelog.as_ref().is_some_and(|c| c.is_truncated()))
        .map(|(idx, _)| idx)
        .collect();
    let mut failed: Vec<String> = Vec::new();
    for (n, &idx) in truncated.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        emit_progress(
            app,
            "history",
            format!("Loading full history {} of {}", n + 1, truncated.len()),
        );
        let key = dtos[idx].key.clone();
        match client.issue_changelog(&key).await {
            Ok(histories) => {
                if let Some(log) = dtos[idx].changelog.as_mut() {
                    log.histories = histories;
                }
            }
            Err(_) => failed.push(key),
        }
    }
    failed
}

fn add_sprint_refs(sprints: &mut HashMap<i64, Sprint>, mapped: &[mapper::MappedIssue]) {
    for m in mapped {
        for r in &m.sprint_refs {
            sprints
                .entry(r.id)
                .or_insert_with(|| mapper::sprint_from_ref(r));
        }
    }
}

/// Fill in sprints whose dates the issue field didn't carry, once per
/// sprint; tolerate per-sprint failures (board permissions vary).
async fn enrich_sprints(client: &JiraClient, sprints: &mut HashMap<i64, Sprint>, tried: &mut HashSet<i64>) {
    let incomplete: Vec<i64> = sprints
        .values()
        .filter(|s| {
            s.start_date.is_none()
                || s.end_date.is_none()
                || (s.state == SprintState::Closed && s.complete_date.is_none())
        })
        .map(|s| s.id)
        .filter(|id| tried.insert(*id))
        .collect();
    for id in incomplete {
        if let Ok(dto) = client.sprint(id).await {
            sprints.insert(id, sprint_from_dto(dto));
        }
    }
}

fn sprint_from_dto(dto: SprintDto) -> Sprint {
    Sprint {
        id: dto.id,
        name: dto.name,
        state: SprintState::from_jira(&dto.state),
        start_date: dto.start_date.as_deref().and_then(mapper::parse_jira_datetime),
        end_date: dto
            .end_date
            .as_deref()
            .or(dto.complete_date.as_deref())
            .and_then(mapper::parse_jira_datetime),
        complete_date: dto.complete_date.as_deref().and_then(mapper::parse_jira_datetime),
        board_id: dto.origin_board_id,
    }
}

/// Where an issue found through the sprint query belongs: under an
/// increment epic the children query missed, under some other epic, or
/// nowhere.
fn classify_sprint_issue(dto: &IssueDto, mapping: &FieldMapping, wanted: &HashSet<&str>) -> (String, WorkOrigin) {
    if let Some(epic_key) = resolve_epic_key(dto, mapping, wanted) {
        return (epic_key, WorkOrigin::Planned);
    }
    let epic_link = mapping
        .epic_link
        .as_ref()
        .and_then(|id| dto.fields.get(id))
        .and_then(|v| v.as_str());
    let parent = dto
        .fields
        .get("parent")
        .and_then(|p| p.get("key"))
        .and_then(|k| k.as_str());
    match epic_link.or(parent) {
        Some(key) => (key.to_string(), WorkOrigin::OtherEpic),
        None => (String::new(), WorkOrigin::NoEpic),
    }
}

/// Keys by descending count, then by key.
fn by_count(counts: &HashMap<String, usize>) -> Vec<String> {
    let mut keys: Vec<(&String, &usize)> = counts.iter().collect();
    keys.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    keys.into_iter().map(|(k, _)| k.clone()).collect()
}

/// Which version field names the increment on `missed`, epics with work in
/// its sprints that its query doesn't match (busiest first). Best effort:
/// lookups that fail are skipped.
async fn plan_hint_for(
    client: &JiraClient,
    jql: &str,
    increment_name: &str,
    missed: &[String],
    fields: &[VersionField],
) -> Option<PlanHint> {
    if missed.is_empty() || fields.is_empty() {
        return None;
    }
    let keys: Vec<&str> = missed.iter().take(MAX_HINT_EPICS).map(String::as_str).collect();
    let ids: Vec<&str> = fields.iter().map(|f| f.id.as_str()).collect();
    let mut epics: Vec<IssueDto> = Vec::new();
    for chunk in keys.chunks(EPIC_KEY_CHUNK) {
        let query = format!("key in ({})", chunk.join(", "));
        if let Ok(outcome) = search::search_all(client, &query, &ids, false, |_, _| {}).await {
            epics.extend(outcome.issues);
        }
    }
    plan_field::plan_hint(jql, increment_name, &epics, fields)
}

/// The epic query ordered by Jira rank; `None` when the increment's JQL
/// already sets an order, which then stands.
fn rank_ordered(jql: &str) -> Option<String> {
    (!jql.to_lowercase().contains("order by")).then(|| format!("{jql} ORDER BY Rank ASC"))
}

/// JQL for the children of `keys` (comma-separated epic keys). Without a
/// configured template it matches both linking models — Data Center's Epic
/// Link and Cloud's `parent` — because a project set can mix the two.
fn children_jql(template: Option<&str>, has_epic_link: bool, keys: &str) -> String {
    match template {
        Some(t) => t.replace("{keys}", keys),
        None if has_epic_link => format!("(\"Epic Link\" in ({keys}) OR parent in ({keys}))"),
        None => format!("parent in ({keys})"),
    }
}

/// The increment epic an issue belongs to: its Epic Link (Data Center) or
/// `parent` (Cloud), whichever names one of the epics we asked for. `None`
/// for anything else the children query returned — e.g. a sub-task, whose
/// parent is a story.
fn resolve_epic_key(dto: &IssueDto, mapping: &FieldMapping, wanted: &HashSet<&str>) -> Option<String> {
    let epic_link = mapping
        .epic_link
        .as_ref()
        .and_then(|id| dto.fields.get(id))
        .and_then(|v| v.as_str());
    let parent = dto
        .fields
        .get("parent")
        .and_then(|p| p.get("key"))
        .and_then(|k| k.as_str());
    [epic_link, parent]
        .into_iter()
        .flatten()
        .find(|k| wanted.contains(k))
        .map(String::from)
}

/// Dry run of an increment definition: the epics its JQL matches, what the
/// children query finds under them, and the sprints it would run in — the
/// same queries a sync makes, without history or saving anything.
#[tauri::command]
pub async fn preview_increment(state: State<'_, AppState>, input: IncrementInput) -> AppResult<IncrementPreview> {
    let (cfg, mapping, clause, boards, naming) = {
        let conn = state.db.lock().unwrap();
        let mapping: Option<FieldMapping> = load_json_setting(&conn, super::KEY_FIELD_MAPPING)?;
        let clause = crate::store::db::get_setting(&conn, super::KEY_EPIC_CHILDREN_CLAUSE)?
            .filter(|c| !c.trim().is_empty());
        let boards: Vec<BoardRef> = load_json_setting(&conn, super::KEY_BOARDS)?.unwrap_or_default();
        let naming: SprintNaming = load_json_setting(&conn, super::KEY_SPRINT_NAMING)?.unwrap_or_default();
        (load_connection_config(&conn)?, mapping, clause, boards, naming)
    };
    let client = build_client(&cfg)?;
    let jira_fields = client.fields().await?;
    let mapping = match mapping {
        Some(m) if m.is_usable() => m,
        _ => crate::jira::fields::discover(&jira_fields),
    };

    let (epic_jql, notice) = ensure_epic_jql(&input.jql);
    let epics = search::search_all(&client, &epic_jql, &["summary"], false, |_, _| {}).await?;
    let keys: Vec<&str> = epics.issues.iter().map(|e| e.key.as_str()).collect();
    let wanted: HashSet<&str> = keys.iter().copied().collect();

    let mut fields: Vec<&str> = vec!["parent", "issuetype"];
    for f in [&mapping.sprint, &mapping.epic_link].into_iter().flatten() {
        fields.push(f);
    }
    let mut children: Vec<IssueDto> = Vec::new();
    for chunk in keys.chunks(EPIC_KEY_CHUNK) {
        let jql = children_jql(clause.as_deref(), mapping.epic_link.is_some(), &chunk.join(", "));
        children.extend(search::search_all(&client, &jql, &fields, false, |_, _| {}).await?.issues);
    }
    let mut seen: HashSet<String> = HashSet::new();
    children.retain(|d| seen.insert(d.key.clone()));
    let owners: Vec<Option<String>> = children.iter().map(|d| resolve_epic_key(d, &mapping, &wanted)).collect();
    let with_children: HashSet<&str> = owners.iter().flatten().map(String::as_str).collect();

    let increment = Increment {
        id: input.id.unwrap_or(0),
        name: input.name.clone(),
        jql: input.jql.clone(),
        start_date: input.start_date,
        end_date: input.end_date,
        is_active: false,
    };
    let (candidates, by_name) = if boards.is_empty() {
        let refs: Vec<Sprint> = children
            .iter()
            .flat_map(|d| mapper::parse_sprint_field(mapping.sprint.as_ref().and_then(|id| d.fields.get(id))))
            .map(|r| mapper::sprint_from_ref(&r))
            .collect();
        (refs, true)
    } else {
        let mut all: Vec<Sprint> = Vec::new();
        for b in &boards {
            all.extend(
                client
                    .board_sprints(b.id)
                    .await?
                    .into_iter()
                    .map(sprint_from_dto)
                    .filter(|s| s.board_id.is_none_or(|id| id == b.id)),
            );
        }
        (all, false)
    };
    let ids = scope::increment_sprint_ids(&increment, candidates.clone(), by_name.then_some(&naming));
    let mut sprints: Vec<&Sprint> = ids
        .iter()
        .filter_map(|id| candidates.iter().find(|s| s.id == *id))
        .collect();
    sprints.sort_by_key(|s| s.start_date);

    // The sprints' work under epics the query doesn't match, and whether
    // those epics name the increment in another version field.
    let mut other: HashMap<String, usize> = HashMap::new();
    if !ids.is_empty() {
        let list: Vec<String> = ids.iter().map(i64::to_string).collect();
        let jql = format!("sprint in ({}) AND issuetype not in subTaskIssueTypes()", list.join(", "));
        if let Ok(outcome) = search::search_all(&client, &jql, &fields, false, |_, _| {}).await {
            for dto in &outcome.issues {
                if let (key, WorkOrigin::OtherEpic) = classify_sprint_issue(dto, &mapping, &wanted) {
                    *other.entry(key).or_default() += 1;
                }
            }
        }
    }
    let other_epics = by_count(&other);
    let version_fields = plan_field::version_fields(&jira_fields);
    let mut plan_hint = plan_hint_for(&client, &input.jql, &input.name, &other_epics, &version_fields).await;
    if let Some(hint) = plan_hint.as_mut() {
        if let Some(jql) = &hint.suggested_jql {
            hint.suggested_epics = search::count(&client, &ensure_epic_jql(jql).0).await.ok().map(|n| n as u32);
        }
    }

    Ok(IncrementPreview {
        epics: keys.len() as u32,
        epic_sample: epics
            .issues
            .iter()
            .take(8)
            .map(|e| JqlSampleIssue {
                key: e.key.clone(),
                summary: e.fields.get("summary").and_then(|s| s.as_str()).unwrap_or_default().to_string(),
            })
            .collect(),
        child_issues: owners.iter().filter(|o| o.is_some()).count() as u32,
        childless_epics: keys
            .iter()
            .filter(|k| !with_children.contains(*k))
            .map(|k| k.to_string())
            .collect(),
        dropped_issues: owners.iter().filter(|o| o.is_none()).count() as u32,
        sprints: sprints.iter().map(|s| s.name.clone()).collect(),
        sprint_source: if by_name { "names" } else { "boards" }.into(),
        notice,
        other_epics,
        plan_hint,
    })
}

fn sample(keys: &[impl AsRef<str>]) -> String {
    let mut s = keys
        .iter()
        .take(WARNING_SAMPLE)
        .map(|k| k.as_ref())
        .collect::<Vec<_>>()
        .join(", ");
    if keys.len() > WARNING_SAMPLE {
        s.push_str(", …");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mapping(epic_link: Option<&str>) -> FieldMapping {
        FieldMapping {
            story_points: Some("customfield_10016".into()),
            story_points_fallbacks: vec![],
            epic_link: epic_link.map(String::from),
            sprint: Some("customfield_10020".into()),
            epic_start: None,
            epic_end: None,
        }
    }

    fn dto(key: &str, fields: serde_json::Value) -> IssueDto {
        serde_json::from_value(json!({ "key": key, "fields": fields })).unwrap()
    }

    #[test]
    fn children_query_covers_epic_link_and_parent() {
        assert_eq!(
            children_jql(None, true, "E-1, E-2"),
            "(\"Epic Link\" in (E-1, E-2) OR parent in (E-1, E-2))"
        );
        assert_eq!(children_jql(None, false, "E-1"), "parent in (E-1)");
        assert_eq!(
            children_jql(Some("issueFunction in issuesInEpics(\"key in ({keys})\")"), true, "E-1"),
            "issueFunction in issuesInEpics(\"key in (E-1)\")"
        );
    }

    #[test]
    fn epic_resolves_from_epic_link_or_parent() {
        let wanted: HashSet<&str> = ["E-1", "E-2"].into_iter().collect();
        let m = mapping(Some("customfield_10014"));

        // Data Center: Epic Link holds the key.
        let dc = dto("A-1", json!({ "customfield_10014": "E-1" }));
        assert_eq!(resolve_epic_key(&dc, &m, &wanted).as_deref(), Some("E-1"));
        // Cloud: Epic Link empty, parent is the epic.
        let cloud = dto("A-2", json!({ "customfield_10014": null, "parent": { "key": "E-2" } }));
        assert_eq!(resolve_epic_key(&cloud, &m, &wanted).as_deref(), Some("E-2"));
        // Cloud project with no Epic Link field mapped at all.
        assert_eq!(resolve_epic_key(&cloud, &mapping(None), &wanted).as_deref(), Some("E-2"));
    }

    #[test]
    fn issues_outside_the_requested_epics_are_not_misfiled() {
        let wanted: HashSet<&str> = ["E-1"].into_iter().collect();
        // A sub-task: its parent is a story, not an increment epic.
        let subtask = dto("A-9", json!({ "parent": { "key": "A-1" } }));
        assert_eq!(resolve_epic_key(&subtask, &mapping(Some("customfield_10014")), &wanted), None);
    }

    #[test]
    fn sprint_work_is_classified_against_the_plan() {
        let wanted: HashSet<&str> = ["E-1"].into_iter().collect();
        let m = mapping(Some("customfield_10014"));
        let missed = dto("A-1", json!({ "customfield_10014": "E-1" }));
        assert_eq!(classify_sprint_issue(&missed, &m, &wanted), ("E-1".into(), WorkOrigin::Planned));
        let support = dto("S-1", json!({ "customfield_10014": "SUP-7" }));
        assert_eq!(classify_sprint_issue(&support, &m, &wanted), ("SUP-7".into(), WorkOrigin::OtherEpic));
        let cloud = dto("S-2", json!({ "parent": { "key": "BAU-3" } }));
        assert_eq!(classify_sprint_issue(&cloud, &m, &wanted), ("BAU-3".into(), WorkOrigin::OtherEpic));
        let bug = dto("B-1", json!({}));
        assert_eq!(classify_sprint_issue(&bug, &m, &wanted), (String::new(), WorkOrigin::NoEpic));
    }

    #[test]
    fn epics_are_ordered_by_rank_unless_the_query_orders_them() {
        assert_eq!(
            rank_ordered("project = ABC AND issuetype = Epic").as_deref(),
            Some("project = ABC AND issuetype = Epic ORDER BY Rank ASC")
        );
        assert_eq!(rank_ordered("project = ABC ORDER BY created DESC"), None);
    }

    #[test]
    fn warning_samples_are_capped() {
        let keys: Vec<String> = (1..=7).map(|n| format!("A-{n}")).collect();
        assert_eq!(sample(&keys), "A-1, A-2, A-3, A-4, A-5, …");
        assert_eq!(sample(&["A-1"]), "A-1");
    }
}
