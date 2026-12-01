//! The epic planner: read the plan, save the team's edits, and — when the
//! account may edit the epics — write the planned dates to Jira. The app
//! writes to Jira only on an explicit `push_epic_plan`, and only the two
//! mapped epic date fields.

use chrono::Utc;
use tauri::State;

use crate::domain::plan::{self, EpicPlanView, SavedPlan};
use crate::error::{AppError, AppResult};
use crate::jira::client::JiraClient;
use crate::jira::fields::{FieldMapping, EPIC_END_NAMES, EPIC_START_NAMES};
use crate::store::{cache, plans};
use crate::AppState;

use super::types::{JiraPlanAccess, PlanEdit, PlanPushFailure, PlanPushResult};
use super::{build_client, load_connection_config, load_json_setting, KEY_FIELD_MAPPING};

const MAP_DATE_FIELDS: &str =
    "Map the epic start and end date fields under Settings → Field mapping to update Jira from here.";

#[tauri::command]
pub fn get_epic_plan(state: State<'_, AppState>, increment_id: i64) -> AppResult<EpicPlanView> {
    let (bundle, saved) = {
        let conn = state.db.lock().unwrap();
        (cache::load_bundle(&conn, increment_id)?, plans::load(&conn)?)
    };
    let own = super::queries::sorted_sprints(super::queries::bundle_sprints(&state, &bundle));
    let naming = super::queries::load_sprint_naming(&state);
    Ok(EpicPlanView {
        rows: plan::rows(&bundle.epics, &bundle.issues, &saved),
        sprints: plan::planner_sprints(&bundle.increment, &own, &bundle.sprints, &naming),
        last_synced: bundle.last_synced,
        increment: bundle.increment,
    })
}

/// Save planner edits for the increment's epics, all or nothing.
#[tauri::command]
pub fn save_epic_plan(state: State<'_, AppState>, increment_id: i64, edits: Vec<PlanEdit>) -> AppResult<()> {
    let mut conn = state.db.lock().unwrap();
    let jira = cache::jira_epic_dates(&conn, increment_id)?;
    let now = Utc::now();
    let tx = conn.transaction()?;
    for edit in &edits {
        let (jira_start, jira_end) = *jira.get(&edit.epic_key).ok_or_else(|| {
            AppError::Other(format!("{} isn't in this increment any more. Sync, then plan again.", edit.epic_key))
        })?;
        let dates = match (edit.start_date, edit.end_date) {
            (Some(start), Some(end)) if start <= end => Some((start, end)),
            (None, None) => None,
            _ => return Err(AppError::Other(format!("{} needs a start on or before its end.", edit.epic_key))),
        };
        match plan::plan_for_edit(dates, jira_start, jira_end, now) {
            Some(p) => plans::put(&tx, &edit.epic_key, &p)?,
            None => plans::remove(&tx, &edit.epic_key)?,
        }
    }
    tx.commit()?;
    Ok(())
}

/// Whether this account may set the epic date fields, checked on one of the
/// increment's epics with Jira's edit metadata (a read).
#[tauri::command]
pub async fn jira_plan_access(state: State<'_, AppState>, increment_id: i64) -> AppResult<JiraPlanAccess> {
    let (cfg, mapping, sample) = {
        let conn = state.db.lock().unwrap();
        let mapping: Option<FieldMapping> = load_json_setting(&conn, KEY_FIELD_MAPPING)?;
        let sample = cache::jira_epic_dates(&conn, increment_id)?.into_keys().min();
        (load_connection_config(&conn)?, mapping, sample)
    };
    let denied = |reason: String| JiraPlanAccess {
        can_write: false,
        start_field: None,
        end_field: None,
        reason: Some(reason),
    };
    let Some((start_id, end_id)) = date_fields(mapping.as_ref()) else {
        return Ok(denied(MAP_DATE_FIELDS.into()));
    };
    let Some(key) = sample else {
        return Ok(denied("Sync the increment first.".into()));
    };
    let client = build_client(&cfg)?;
    let meta = match client.edit_meta(&key).await {
        Ok(meta) => meta,
        Err(e) => return Ok(denied(format!("Couldn't check Jira: {}", e.user_message()))),
    };
    let editable = |id: &str| meta.fields.get(id).map(|f| f.name.clone().unwrap_or_else(|| id.to_string()));
    match (editable(&start_id), editable(&end_id)) {
        (Some(start), Some(end)) => Ok(JiraPlanAccess {
            can_write: true,
            start_field: Some(start),
            end_field: Some(end),
            reason: None,
        }),
        _ if meta.fields.is_empty() => Ok(denied(format!(
            "Your Jira account can't edit {key}: that needs the Edit Issues permission in its project."
        ))),
        (start, end) => {
            let missing: Vec<(&str, &str, &[&str])> = [
                (start.is_none(), start_id.as_str(), "Epic start date", EPIC_START_NAMES),
                (end.is_none(), end_id.as_str(), "Epic end date", EPIC_END_NAMES),
            ]
            .into_iter()
            .filter_map(|(gone, id, setting, names)| gone.then_some((id, setting, names)))
            .collect();
            let ids: Vec<&str> = missing.iter().map(|(id, ..)| *id).collect();
            let mut reason = format!(
                "{} can't be set on {key} from here: it isn't on the epic's edit screen in Jira.",
                field_names(&client, &ids).await.join(" and ")
            );
            // Usually the mapping points at a look-alike field; say which one the epics take.
            let mut suggested = false;
            for (_, setting, names) in missing {
                let alternative = names
                    .iter()
                    .find_map(|n| meta.fields.values().find_map(|f| f.name.clone().filter(|f| f.eq_ignore_ascii_case(n))));
                if let Some(alt) = alternative {
                    reason.push_str(&format!(" Your epics take \"{alt}\": pick it for {setting} under Settings → Field mapping."));
                    suggested = true;
                }
            }
            if !suggested {
                reason.push_str(" A Jira admin can add it to the screen.");
            }
            Ok(denied(reason))
        }
    }
}

/// Write the saved plan of these epics to Jira. Each epic succeeds or fails
/// on its own; a written epic's plan is retired, since Jira holds it now.
#[tauri::command]
pub async fn push_epic_plan(state: State<'_, AppState>, epic_keys: Vec<String>) -> AppResult<PlanPushResult> {
    let (cfg, mapping, saved) = {
        let conn = state.db.lock().unwrap();
        let mapping: Option<FieldMapping> = load_json_setting(&conn, KEY_FIELD_MAPPING)?;
        (load_connection_config(&conn)?, mapping, plans::load(&conn)?)
    };
    let (start_id, end_id) = date_fields(mapping.as_ref()).ok_or_else(|| AppError::Config(MAP_DATE_FIELDS.into()))?;
    let client = build_client(&cfg)?;
    let mut result = PlanPushResult { updated: vec![], failed: vec![] };
    for key in epic_keys {
        let Some(p) = saved.get(&key) else {
            result.failed.push(PlanPushFailure {
                epic_key: key,
                message: "It has no saved plan. Save the plan first.".into(),
            });
            continue;
        };
        match push_one(&client, &key, p, &start_id, &end_id).await {
            Ok(()) => {
                let conn = state.db.lock().unwrap();
                cache::set_epic_dates(&conn, &key, p.start, p.end)?;
                plans::remove(&conn, &key)?;
                result.updated.push(key);
            }
            Err(e) => result.failed.push(PlanPushFailure { epic_key: key, message: e.user_message() }),
        }
    }
    Ok(result)
}

async fn push_one(client: &JiraClient, key: &str, plan: &SavedPlan, start_id: &str, end_id: &str) -> AppResult<()> {
    let meta = client.edit_meta(key).await?;
    let mut fields = serde_json::Map::new();
    for (id, date) in [(start_id, plan.start), (end_id, plan.end)] {
        let field = meta
            .fields
            .get(id)
            .ok_or_else(|| AppError::Other(format!("Jira doesn't let this account set {id} on {key}.")))?;
        fields.insert(id.to_string(), field.date_value(date).into());
    }
    client.update_fields(key, fields.into()).await
}

fn date_fields(mapping: Option<&FieldMapping>) -> Option<(String, String)> {
    let m = mapping?;
    Some((m.epic_start.clone()?, m.epic_end.clone()?))
}

/// Jira's names for these field ids, falling back to the ids.
async fn field_names(client: &JiraClient, ids: &[&str]) -> Vec<String> {
    let known = client.fields().await.unwrap_or_default();
    ids.iter()
        .map(|id| {
            known
                .iter()
                .find(|f| f.id == *id)
                .map(|f| format!("\"{}\"", f.name))
                .unwrap_or_else(|| id.to_string())
        })
        .collect()
}
