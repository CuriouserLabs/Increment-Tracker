//! Settings surface: increments CRUD, JQL validation, misc configuration,
//! and local-data hygiene.

use tauri::State;

use crate::error::AppResult;
use crate::store::{cache, db, secrets};
use crate::AppState;

use super::types::*;
use super::{
    build_client, load_connection_config, load_json_setting, KEY_BLOCKED_STATUSES, KEY_BOARDS,
    KEY_CONNECTION, KEY_DONE_DEFINITION, KEY_EPIC_CHILDREN_CLAUSE, KEY_FIELD_MAPPING, KEY_PROJECTS,
    KEY_SPRINT_NAMING, KEY_SYNC_PREFS, KEY_THRESHOLDS,
};
use crate::domain::model::DoneDefinition;
use crate::domain::sprint_naming::{self, IncrementSuggestion, SprintNaming};
use crate::domain::thresholds::{self, Thresholds};

pub const DEFAULT_BLOCKED_STATUSES: &[&str] = &["Blocked", "On Hold"];

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppResult<SettingsView> {
    let conn = state.db.lock().unwrap();
    let connection = match load_json_setting::<ConnectionConfig>(&conn, KEY_CONNECTION)? {
        Some(cfg) => {
            let has_pat = secrets::get_pat(&cfg.username).is_ok();
            Some(ConnectionView {
                base_url: cfg.base_url,
                username: cfg.username,
                auth_mode: cfg.auth_mode,
                has_pat,
            })
        }
        None => None,
    };
    let increments = cache::list_increments(&conn)?;
    let active_increment_id = increments.iter().find(|i| i.is_active).map(|i| i.id);
    Ok(SettingsView {
        connection,
        field_mapping: load_json_setting(&conn, KEY_FIELD_MAPPING)?,
        projects: load_json_setting(&conn, KEY_PROJECTS)?.unwrap_or_default(),
        blocked_statuses: load_json_setting(&conn, KEY_BLOCKED_STATUSES)?
            .unwrap_or_else(|| DEFAULT_BLOCKED_STATUSES.iter().map(|s| s.to_string()).collect()),
        epic_children_clause: db::get_setting(&conn, KEY_EPIC_CHILDREN_CLAUSE)?,
        sprint_naming: load_json_setting(&conn, KEY_SPRINT_NAMING)?.unwrap_or_default(),
        done_definition: load_json_setting(&conn, KEY_DONE_DEFINITION)?.unwrap_or_default(),
        boards: load_json_setting(&conn, KEY_BOARDS)?.unwrap_or_default(),
        thresholds: load_json_setting(&conn, KEY_THRESHOLDS)?.unwrap_or_default(),
        sync_prefs: load_json_setting(&conn, KEY_SYNC_PREFS)?.unwrap_or_default(),
        increments,
        active_increment_id,
    })
}

#[tauri::command]
pub fn save_blocked_statuses(state: State<'_, AppState>, statuses: Vec<String>) -> AppResult<()> {
    let conn = state.db.lock().unwrap();
    db::set_setting(&conn, KEY_BLOCKED_STATUSES, &serde_json::to_string(&statuses)?)
}

#[tauri::command]
pub fn save_sprint_naming(state: State<'_, AppState>, naming: SprintNaming) -> AppResult<()> {
    let conn = state.db.lock().unwrap();
    db::set_setting(&conn, KEY_SPRINT_NAMING, &serde_json::to_string(&naming)?)
}

/// Takes effect on the next sync (descoping and status categories are
/// decided while mapping Jira data).
#[tauri::command]
pub fn save_done_definition(state: State<'_, AppState>, definition: DoneDefinition) -> AppResult<()> {
    let conn = state.db.lock().unwrap();
    db::set_setting(&conn, KEY_DONE_DEFINITION, &serde_json::to_string(&definition)?)
}

/// The instance's resolution names, for picking which ones mean "descoped".
#[tauri::command]
pub async fn list_jira_resolutions(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    let client = client_from_settings(&state)?;
    let names = client.resolutions().await?.into_iter().map(|r| r.name);
    Ok(sorted_unique(names))
}

/// Names of the instance's done-category statuses, for picking which ones
/// aren't delivered yet.
#[tauri::command]
pub async fn list_done_statuses(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    let client = client_from_settings(&state)?;
    let names = client
        .statuses()
        .await?
        .into_iter()
        .filter(|s| s.status_category.as_ref().is_some_and(|c| c.key == "done"))
        .map(|s| s.name);
    Ok(sorted_unique(names))
}

/// Scrum boards of the selected projects (all boards when none are selected).
#[tauri::command]
pub async fn list_boards(state: State<'_, AppState>) -> AppResult<Vec<BoardRef>> {
    let projects: Vec<String> = {
        let conn = state.db.lock().unwrap();
        load_json_setting(&conn, KEY_PROJECTS)?.unwrap_or_default()
    };
    let client = client_from_settings(&state)?;
    let mut boards: Vec<BoardRef> = Vec::new();
    let scopes: Vec<Option<&str>> = if projects.is_empty() {
        vec![None]
    } else {
        projects.iter().map(|p| Some(p.as_str())).collect()
    };
    for project in scopes {
        for b in client.boards(project).await? {
            if !boards.iter().any(|known| known.id == b.id) {
                boards.push(BoardRef { id: b.id, name: b.name });
            }
        }
    }
    boards.sort_by_key(|b| b.name.to_lowercase());
    Ok(boards)
}

/// Takes effect on the next sync.
#[tauri::command]
pub fn save_boards(state: State<'_, AppState>, boards: Vec<BoardRef>) -> AppResult<()> {
    let conn = state.db.lock().unwrap();
    db::set_setting(&conn, KEY_BOARDS, &serde_json::to_string(&boards)?)
}

/// Takes effect immediately: every screen re-reads its numbers.
#[tauri::command]
pub fn save_thresholds(state: State<'_, AppState>, thresholds: Thresholds) -> AppResult<Thresholds> {
    let t = thresholds.sanitized();
    let conn = state.db.lock().unwrap();
    db::set_setting(&conn, KEY_THRESHOLDS, &serde_json::to_string(&t)?)?;
    thresholds::apply(&t);
    Ok(t)
}

#[tauri::command]
pub fn save_sync_prefs(state: State<'_, AppState>, prefs: SyncPrefs) -> AppResult<()> {
    let conn = state.db.lock().unwrap();
    db::set_setting(&conn, KEY_SYNC_PREFS, &serde_json::to_string(&prefs)?)
}

/// Fields that can be mapped, by name: custom fields plus the due date.
#[tauri::command]
pub async fn list_jira_fields(state: State<'_, AppState>) -> AppResult<Vec<JiraField>> {
    let client = client_from_settings(&state)?;
    let mut fields: Vec<JiraField> = client
        .fields()
        .await?
        .into_iter()
        .filter(|f| f.id.starts_with("customfield_") || f.id == "duedate")
        .map(|f| {
            let custom = f.schema.as_ref().and_then(|s| s.custom.clone()).unwrap_or_default();
            let kind = f.schema.as_ref().and_then(|s| s.field_type.clone()).unwrap_or_default();
            JiraField {
                kind: field_kind(&custom, &kind).into(),
                id: f.id,
                name: f.name,
            }
        })
        .collect();
    fields.sort_by_key(|f| f.name.to_lowercase());
    Ok(fields)
}

fn field_kind(custom: &str, field_type: &str) -> &'static str {
    if custom.contains("gh-sprint") {
        "sprint"
    } else if custom.contains("gh-epic-link") {
        "epic_link"
    } else if field_type == "number" {
        "number"
    } else if field_type == "date" || field_type == "datetime" {
        "date"
    } else {
        "other"
    }
}

/// How many issues created in the selected projects over the last year have
/// `field_id` filled in — the quick check that a mapping is the one in use.
#[tauri::command]
pub async fn field_usage(state: State<'_, AppState>, field_id: String) -> AppResult<FieldUsage> {
    let projects: Vec<String> = {
        let conn = state.db.lock().unwrap();
        load_json_setting(&conn, KEY_PROJECTS)?.unwrap_or_default()
    };
    let client = client_from_settings(&state)?;
    let scope = if projects.is_empty() {
        "created >= -365d".to_string()
    } else {
        format!("project in ({}) AND created >= -365d", projects.join(", "))
    };
    let total = crate::jira::search::count(&client, &scope).await?;
    let with_value =
        crate::jira::search::count(&client, &format!("{scope} AND {} is not EMPTY", jql_field(&field_id))).await?;
    Ok(FieldUsage { with_value, total })
}

/// How JQL names a field: `cf[10016]` for custom fields, the id otherwise.
fn jql_field(id: &str) -> String {
    match id.strip_prefix("customfield_") {
        Some(n) => format!("cf[{n}]"),
        None => id.to_string(),
    }
}

/// The increment running now on the selected boards (or the next one when
/// that is set up already); `None` without boards or sprints to go on.
#[tauri::command]
pub async fn suggest_increment(state: State<'_, AppState>) -> AppResult<Option<IncrementSuggestion>> {
    let (boards, naming, existing) = {
        let conn = state.db.lock().unwrap();
        let boards: Vec<BoardRef> = load_json_setting(&conn, KEY_BOARDS)?.unwrap_or_default();
        let naming: SprintNaming = load_json_setting(&conn, KEY_SPRINT_NAMING)?.unwrap_or_default();
        (boards, naming, cache::list_increments(&conn)?)
    };
    if boards.is_empty() {
        return Ok(None);
    }
    let client = client_from_settings(&state)?;
    let mut sprints = Vec::new();
    for b in &boards {
        for dto in client.board_sprints(b.id).await? {
            if dto.origin_board_id.is_none_or(|id| id == b.id) {
                sprints.push(crate::domain::model::Sprint {
                    id: dto.id,
                    name: dto.name,
                    state: crate::domain::model::SprintState::from_jira(&dto.state),
                    start_date: dto.start_date.as_deref().and_then(crate::domain::mapper::parse_jira_datetime),
                    end_date: dto.end_date.as_deref().and_then(crate::domain::mapper::parse_jira_datetime),
                    complete_date: None,
                    board_id: dto.origin_board_id,
                });
            }
        }
    }
    Ok(sprint_naming::suggest_increment(
        &sprints,
        &naming,
        &existing,
        chrono::Utc::now().date_naive(),
    ))
}

/// The team's whole configuration as JSON (no token, no cached data).
#[tauri::command]
pub fn export_settings(state: State<'_, AppState>) -> AppResult<String> {
    let conn = state.db.lock().unwrap();
    let export = SettingsExport {
        version: 1,
        connection: load_json_setting(&conn, KEY_CONNECTION)?,
        projects: load_json_setting(&conn, KEY_PROJECTS)?.unwrap_or_default(),
        boards: load_json_setting(&conn, KEY_BOARDS)?.unwrap_or_default(),
        field_mapping: load_json_setting(&conn, KEY_FIELD_MAPPING)?,
        blocked_statuses: load_json_setting(&conn, KEY_BLOCKED_STATUSES)?,
        epic_children_clause: db::get_setting(&conn, KEY_EPIC_CHILDREN_CLAUSE)?.filter(|c| !c.trim().is_empty()),
        sprint_naming: load_json_setting(&conn, KEY_SPRINT_NAMING)?,
        done_definition: load_json_setting(&conn, KEY_DONE_DEFINITION)?,
        thresholds: load_json_setting(&conn, KEY_THRESHOLDS)?,
        sync_prefs: load_json_setting(&conn, KEY_SYNC_PREFS)?,
        increments: cache::list_increments(&conn)?
            .into_iter()
            .map(|i| IncrementDefinition {
                name: i.name,
                jql: i.jql,
                start_date: i.start_date,
                end_date: i.end_date,
            })
            .collect(),
    };
    Ok(serde_json::to_string_pretty(&export)?)
}

/// Apply an exported configuration. Settings present in it replace the
/// current ones; increments are matched by name; the connection is taken
/// only when none is set up (the token is never part of an export).
#[tauri::command]
pub fn import_settings(state: State<'_, AppState>, json: String) -> AppResult<ImportResult> {
    let import: SettingsExport = serde_json::from_str(&json)
        .map_err(|e| crate::error::AppError::Config(format!("That isn't an exported settings file: {e}")))?;
    let conn = state.db.lock().unwrap();
    apply_import(&conn, import)
}

fn apply_import(conn: &rusqlite::Connection, import: SettingsExport) -> AppResult<ImportResult> {
    let connection_imported = match &import.connection {
        Some(c) if load_json_setting::<ConnectionConfig>(conn, KEY_CONNECTION)?.is_none() => {
            put(conn, KEY_CONNECTION, c)?;
            true
        }
        _ => false,
    };
    if !import.projects.is_empty() {
        put(conn, KEY_PROJECTS, &import.projects)?;
    }
    if !import.boards.is_empty() {
        put(conn, KEY_BOARDS, &import.boards)?;
    }
    if let Some(m) = &import.field_mapping {
        put(conn, KEY_FIELD_MAPPING, m)?;
    }
    if let Some(b) = &import.blocked_statuses {
        put(conn, KEY_BLOCKED_STATUSES, b)?;
    }
    if let Some(c) = &import.epic_children_clause {
        db::set_setting(conn, KEY_EPIC_CHILDREN_CLAUSE, c)?;
    }
    if let Some(n) = &import.sprint_naming {
        put(conn, KEY_SPRINT_NAMING, n)?;
    }
    if let Some(d) = &import.done_definition {
        put(conn, KEY_DONE_DEFINITION, d)?;
    }
    if let Some(t) = import.thresholds.clone().map(Thresholds::sanitized) {
        put(conn, KEY_THRESHOLDS, &t)?;
        thresholds::apply(&t);
    }
    if let Some(p) = &import.sync_prefs {
        put(conn, KEY_SYNC_PREFS, p)?;
    }
    let existing = cache::list_increments(conn)?;
    let (mut added, mut updated) = (0, 0);
    for def in &import.increments {
        let id = existing.iter().find(|i| i.name.eq_ignore_ascii_case(&def.name)).map(|i| i.id);
        cache::upsert_increment(conn, id, &def.name, &def.jql, def.start_date, def.end_date)?;
        if id.is_some() {
            updated += 1;
        } else {
            added += 1;
        }
    }
    Ok(ImportResult {
        increments_added: added,
        increments_updated: updated,
        connection_imported,
    })
}

/// Store a setting as JSON.
fn put<T: serde::Serialize>(conn: &rusqlite::Connection, key: &str, value: &T) -> AppResult<()> {
    db::set_setting(conn, key, &serde_json::to_string(value)?)
}

/// Forget an increment's scope baseline; the next sync freezes a new one.
#[tauri::command]
pub fn reset_baseline(state: State<'_, AppState>, increment_id: i64) -> AppResult<()> {
    let conn = state.db.lock().unwrap();
    cache::reset_baseline(&conn, increment_id)
}

fn client_from_settings(state: &State<'_, AppState>) -> AppResult<crate::jira::client::JiraClient> {
    let cfg = {
        let conn = state.db.lock().unwrap();
        load_connection_config(&conn)?
    };
    build_client(&cfg)
}

/// Sorted, de-duplicated case-insensitively (team-managed projects repeat
/// status names).
fn sorted_unique(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in names {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&n)) {
            out.push(n);
        }
    }
    out.sort_by_key(|n| n.to_lowercase());
    out
}

#[tauri::command]
pub fn save_epic_children_clause(
    state: State<'_, AppState>,
    clause: Option<String>,
) -> AppResult<()> {
    let conn = state.db.lock().unwrap();
    db::set_setting(
        &conn,
        KEY_EPIC_CHILDREN_CLAUSE,
        clause.as_deref().unwrap_or(""),
    )
}

#[tauri::command]
pub fn list_increments(state: State<'_, AppState>) -> AppResult<Vec<crate::domain::model::Increment>> {
    let conn = state.db.lock().unwrap();
    cache::list_increments(&conn)
}

#[tauri::command]
pub fn save_increment(
    state: State<'_, AppState>,
    input: IncrementInput,
) -> AppResult<crate::domain::model::Increment> {
    let conn = state.db.lock().unwrap();
    cache::upsert_increment(
        &conn,
        input.id,
        &input.name,
        &input.jql,
        input.start_date,
        input.end_date,
    )
}

#[tauri::command]
pub fn delete_increment(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let conn = state.db.lock().unwrap();
    cache::delete_increment(&conn, id)
}

#[tauri::command]
pub fn set_active_increment(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let conn = state.db.lock().unwrap();
    cache::set_active_increment(&conn, id)
}

/// Run an increment JQL and report count + first matches, so the user gets
/// instant feedback before saving. Adds `issuetype = Epic` when missing
/// (with a visible notice — never silently).
#[tauri::command]
pub async fn validate_jql(state: State<'_, AppState>, jql: String) -> AppResult<JqlValidation> {
    let cfg = {
        let conn = state.db.lock().unwrap();
        load_connection_config(&conn)?
    };
    let client = build_client(&cfg)?;
    let (jql, notice) = ensure_epic_jql(&jql);
    let outcome =
        crate::jira::search::search_all(&client, &jql, &["summary"], false, |_, _| {}).await?;
    Ok(JqlValidation {
        total: outcome.total,
        sample: outcome
            .issues
            .iter()
            .take(10)
            .map(|i| JqlSampleIssue {
                key: i.key.clone(),
                summary: i
                    .fields
                    .get("summary")
                    .and_then(|s| s.as_str())
                    .unwrap_or_default()
                    .to_string(),
            })
            .collect(),
        notice,
    })
}

#[tauri::command]
pub fn clear_local_data(state: State<'_, AppState>) -> AppResult<()> {
    let conn = state.db.lock().unwrap();
    cache::clear_all_data(&conn)
}

/// Append `issuetype = Epic` unless the query already constrains issue type.
pub fn ensure_epic_jql(jql: &str) -> (String, Option<String>) {
    let lower = jql.to_lowercase();
    if lower.contains("issuetype") || lower.contains("issue type") {
        (jql.to_string(), None)
    } else {
        (
            format!("({jql}) AND issuetype = Epic"),
            Some("Added `issuetype = Epic` to the query.".into()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::db::open_in_memory;

    #[test]
    fn exported_settings_import_into_a_fresh_install() {
        let source = open_in_memory().unwrap();
        db::set_setting(&source, KEY_PROJECTS, r#"["PAY"]"#).unwrap();
        db::set_setting(&source, KEY_THRESHOLDS, r#"{"ageingDays": 10}"#).unwrap();
        cache::upsert_increment(
            &source,
            None,
            "PI 25",
            "fixVersion = \"PI 25\"",
            chrono::NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
            chrono::NaiveDate::from_ymd_opt(2026, 3, 27).unwrap(),
        )
        .unwrap();
        let export = SettingsExport {
            projects: load_json_setting(&source, KEY_PROJECTS).unwrap().unwrap(),
            thresholds: load_json_setting(&source, KEY_THRESHOLDS).unwrap(),
            increments: cache::list_increments(&source)
                .unwrap()
                .into_iter()
                .map(|i| IncrementDefinition { name: i.name, jql: i.jql, start_date: i.start_date, end_date: i.end_date })
                .collect(),
            ..SettingsExport::default()
        };
        let json = serde_json::to_string(&export).unwrap();

        let target = open_in_memory().unwrap();
        let result = apply_import(&target, serde_json::from_str(&json).unwrap()).unwrap();
        assert_eq!((result.increments_added, result.increments_updated), (1, 0));
        assert!(!result.connection_imported);
        let projects: Vec<String> = load_json_setting(&target, KEY_PROJECTS).unwrap().unwrap();
        assert_eq!(projects, vec!["PAY"]);
        let t: Thresholds = load_json_setting(&target, KEY_THRESHOLDS).unwrap().unwrap();
        assert_eq!(t.ageing_days, 10);
        // Importing again updates the increment by name instead of duplicating it.
        let again = apply_import(&target, serde_json::from_str(&json).unwrap()).unwrap();
        assert_eq!((again.increments_added, again.increments_updated), (0, 1));
        assert_eq!(cache::list_increments(&target).unwrap().len(), 1);
    }

    #[test]
    fn custom_fields_are_named_the_jql_way() {
        assert_eq!(jql_field("customfield_10016"), "cf[10016]");
        assert_eq!(jql_field("duedate"), "duedate");
        assert_eq!(field_kind("com.pyxis.greenhopper.jira:gh-sprint", "array"), "sprint");
        assert_eq!(field_kind("", "number"), "number");
    }

    #[test]
    fn appends_epic_clause_only_when_missing() {
        let (q, notice) = ensure_epic_jql("project = ABC AND fixVersion = \"Increment 25\"");
        assert!(q.ends_with("AND issuetype = Epic"));
        assert!(notice.is_some());

        let (q, notice) = ensure_epic_jql("project = ABC AND issuetype = Epic");
        assert_eq!(q, "project = ABC AND issuetype = Epic");
        assert!(notice.is_none());
    }
}
