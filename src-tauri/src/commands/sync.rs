//! The sync engine: epics → child issues (+changelog) → sprint metadata →
//! domain mapping → SQLite, emitting `sync://progress` events throughout.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use tauri::{AppHandle, Emitter, State};

use crate::domain::model::{DoneDefinition, Sprint, SprintState};
use crate::domain::{mapper, progress};
use crate::error::{AppError, AppResult};
use crate::jira::dto::IssueDto;
use crate::jira::fields::FieldMapping;
use crate::jira::search;
use crate::store::cache;
use crate::AppState;

use super::settings::{ensure_epic_jql, DEFAULT_BLOCKED_STATUSES};
use super::types::{SyncProgress, SyncSummary};
use super::{build_client, load_connection_config, load_json_setting};

const EPIC_KEY_CHUNK: usize = 50;
/// How many example keys a sync warning names.
const WARNING_SAMPLE: usize = 5;

fn emit_progress(app: &AppHandle, stage: &str, detail: String) {
    let _ = app.emit(
        "sync://progress",
        SyncProgress {
            stage: stage.to_string(),
            detail,
        },
    );
}

#[tauri::command]
pub async fn sync_increment(
    app: AppHandle,
    state: State<'_, AppState>,
    increment_id: i64,
) -> AppResult<SyncSummary> {
    let started = Instant::now();
    let mut warnings: Vec<String> = Vec::new();

    // -- Load configuration (scoped so the DB lock never crosses an await) --
    let (cfg, mapping, blocked, done, children_clause, increment, earlier_increments, cached_epic_keys) = {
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
        (cfg, mapping, blocked, done, clause, increment, earlier, cached_epic_keys)
    };
    let client = build_client(&cfg)?;

    // -- Field mapping: discover on first sync ------------------------------
    let mapping = match mapping {
        Some(m) if m.is_usable() => m,
        _ => {
            emit_progress(&app, "fields", "Discovering custom fields…".into());
            let discovered = crate::jira::fields::discover(&client.fields().await?);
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

    emit_progress(&app, "statuses", "Loading workflow statuses…".into());
    let statuses = mapper::build_status_categories(&client.statuses().await?, &done.not_done_statuses);

    // -- Epics ---------------------------------------------------------------
    emit_progress(&app, "epics", "Fetching epics…".into());
    let (epic_jql, _) = ensure_epic_jql(&increment.jql);
    let mut epic_fields: Vec<&str> =
        vec!["summary", "assignee", "status", "fixVersions", "duedate", "resolutiondate"];
    epic_fields.extend(mapping.story_point_fields().map(String::as_str));
    for f in [&mapping.epic_start, &mapping.epic_end] {
        if let Some(id) = f {
            epic_fields.push(id);
        }
    }
    let epic_outcome = search::search_all(&client, &epic_jql, &epic_fields, false, |n, total| {
        emit_progress(&app, "epics", format!("Fetched {n} of {total} epics"));
    })
    .await?;
    let epics: Vec<_> = epic_outcome
        .issues
        .iter()
        .map(|dto| mapper::map_epic(dto, &mapping, &increment.name, &earlier_increments, &statuses))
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

    // -- Full history where the embedded changelog was cut short --------------
    let truncated: Vec<usize> = child_dtos
        .iter()
        .enumerate()
        .filter(|(_, d)| d.changelog.as_ref().is_some_and(|c| c.is_truncated()))
        .map(|(idx, _)| idx)
        .collect();
    let mut history_failed: Vec<String> = Vec::new();
    for (n, &idx) in truncated.iter().enumerate() {
        emit_progress(
            &app,
            "history",
            format!("Loading full history {} of {}", n + 1, truncated.len()),
        );
        let key = child_dtos[idx].key.clone();
        match client.issue_changelog(&key).await {
            Ok(histories) => {
                if let Some(log) = child_dtos[idx].changelog.as_mut() {
                    log.histories = histories;
                }
            }
            Err(_) => history_failed.push(key),
        }
    }
    if !history_failed.is_empty() {
        warnings.push(format!(
            "The full history of {} issue(s) could not be loaded ({}); their sprint and status history may be incomplete.",
            history_failed.len(),
            sample(&history_failed)
        ));
    }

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

    // -- Sprint metadata ------------------------------------------------------
    emit_progress(&app, "sprints", "Resolving sprint details…".into());
    let mut sprints: HashMap<i64, Sprint> = HashMap::new();
    for m in &mapped_issues {
        for r in &m.sprint_refs {
            sprints
                .entry(r.id)
                .or_insert_with(|| mapper::sprint_from_ref(r));
        }
    }
    // Enrich sprints whose dates the issue field didn't carry; tolerate
    // per-sprint failures (board permissions vary).
    let incomplete: Vec<i64> = sprints
        .values()
        .filter(|s| {
            s.start_date.is_none()
                || s.end_date.is_none()
                || (s.state == SprintState::Closed && s.complete_date.is_none())
        })
        .map(|s| s.id)
        .collect();
    for id in incomplete {
        if let Ok(dto) = client.sprint(id).await {
            sprints.insert(
                id,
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
                },
            );
        }
    }

    // -- Finalize domain objects ----------------------------------------------
    let mut issues: Vec<_> = mapped_issues
        .into_iter()
        .map(|m| mapper::attach_sprints(m, &sprints))
        .collect();
    progress::impute_story_points(&mut issues);

    // -- Persist ----------------------------------------------------------------
    emit_progress(&app, "store", "Saving to local cache…".into());
    let sprint_list: Vec<Sprint> = sprints.into_values().collect();
    let summary = {
        let mut conn = state.db.lock().unwrap();
        cache::save_sync_result(&mut conn, increment_id, &epics, &issues, &sprint_list)?;
        SyncSummary {
            epics: epics.len() as u32,
            issues: issues.len() as u32,
            sprints: sprint_list.len() as u32,
            duration_ms: started.elapsed().as_millis() as u64,
            dropped_issues: dropped.len() as u32,
            warnings,
        }
    };
    emit_progress(&app, "done", "Sync complete".into());
    Ok(summary)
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
    fn warning_samples_are_capped() {
        let keys: Vec<String> = (1..=7).map(|n| format!("A-{n}")).collect();
        assert_eq!(sample(&keys), "A-1, A-2, A-3, A-4, A-5, …");
        assert_eq!(sample(&["A-1"]), "A-1");
    }
}
