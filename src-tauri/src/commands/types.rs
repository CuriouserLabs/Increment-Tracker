//! Command input/output DTOs shared with the frontend (exported via ts-rs).

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::domain::model::{DoneDefinition, Increment};
use crate::domain::sprint_naming::SprintNaming;
use crate::domain::thresholds::Thresholds;
use crate::jira::auth::AuthMode;
use crate::jira::fields::FieldMapping;
use crate::jira::plan_field::PlanHint;

/// Non-secret connection settings persisted in SQLite. The PAT itself lives
/// only in the OS keychain.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConnectionConfig {
    pub base_url: String,
    pub username: String,
    pub auth_mode: Option<AuthMode>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TestConnectionInput {
    pub base_url: String,
    pub username: String,
    pub pat: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConnectionTestResult {
    pub auth_mode: AuthMode,
    pub display_name: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SaveConnectionInput {
    pub base_url: String,
    pub username: String,
    /// Omitted = keep the already-stored PAT.
    pub pat: Option<String>,
    pub auth_mode: Option<AuthMode>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConnectionView {
    pub base_url: String,
    pub username: String,
    pub auth_mode: Option<AuthMode>,
    pub has_pat: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SettingsView {
    pub connection: Option<ConnectionView>,
    pub field_mapping: Option<FieldMapping>,
    pub projects: Vec<String>,
    pub blocked_statuses: Vec<String>,
    pub epic_children_clause: Option<String>,
    pub sprint_naming: SprintNaming,
    pub done_definition: DoneDefinition,
    /// Boards whose sprints define each increment's sprints; empty = use the
    /// sprint-name convention.
    pub boards: Vec<BoardRef>,
    pub thresholds: Thresholds,
    pub sync_prefs: SyncPrefs,
    pub increments: Vec<Increment>,
    #[ts(type = "number | null")]
    pub active_increment_id: Option<i64>,
}

/// When the app syncs on its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct SyncPrefs {
    /// Sync the selected increment when the app opens, if its data is more
    /// than an hour old.
    pub sync_on_open: bool,
    /// Sync every this many minutes while the app is open; 0 = never.
    pub auto_sync_minutes: u32,
}

impl Default for SyncPrefs {
    fn default() -> Self {
        Self {
            sync_on_open: true,
            auto_sync_minutes: 0,
        }
    }
}

/// A Jira field, for picking the field mapping by name.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JiraField {
    pub id: String,
    pub name: String,
    /// "number", "date", "sprint", "epic_link" or "other".
    pub kind: String,
}

/// How many recent issues of the selected projects have a field filled in.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FieldUsage {
    #[ts(type = "number")]
    pub with_value: i64,
    #[ts(type = "number")]
    pub total: i64,
}

/// What a sync of an increment definition would pick up, before saving it.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct IncrementPreview {
    pub epics: u32,
    pub epic_sample: Vec<JqlSampleIssue>,
    pub child_issues: u32,
    /// Epics the children query found nothing under.
    pub childless_epics: Vec<String>,
    /// Issues the children query returned that belong to none of the epics.
    pub dropped_issues: u32,
    /// The increment's sprints, by start date.
    pub sprints: Vec<String>,
    /// "boards" (selected boards, by date) or "names" (sprint-name convention).
    pub sprint_source: String,
    /// Set when the app adjusted the query (e.g. added `issuetype = Epic`).
    pub notice: Option<String>,
    /// Epics with work in the increment's sprints that the query doesn't
    /// match, busiest first.
    pub other_epics: Vec<String>,
    /// Set when those epics name the increment in a version field: which
    /// one, and the query that uses it.
    pub plan_hint: Option<PlanHint>,
}

/// An increment as exported with the settings.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct IncrementDefinition {
    pub name: String,
    pub jql: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
}

/// Everything needed to set the app up for a team, minus the token and the
/// cached Jira data, shared as JSON.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct SettingsExport {
    pub version: u32,
    pub connection: Option<ConnectionConfig>,
    pub projects: Vec<String>,
    pub boards: Vec<BoardRef>,
    pub field_mapping: Option<FieldMapping>,
    pub blocked_statuses: Option<Vec<String>>,
    pub epic_children_clause: Option<String>,
    pub sprint_naming: Option<SprintNaming>,
    pub done_definition: Option<DoneDefinition>,
    pub thresholds: Option<Thresholds>,
    pub sync_prefs: Option<SyncPrefs>,
    pub increments: Vec<IncrementDefinition>,
}

impl Default for SettingsExport {
    fn default() -> Self {
        Self {
            version: 1,
            connection: None,
            projects: vec![],
            boards: vec![],
            field_mapping: None,
            blocked_statuses: None,
            epic_children_clause: None,
            sprint_naming: None,
            done_definition: None,
            thresholds: None,
            sync_prefs: None,
            increments: vec![],
        }
    }
}

/// What importing settings changed.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImportResult {
    pub increments_added: u32,
    pub increments_updated: u32,
    /// The connection is imported only when none is set up yet.
    pub connection_imported: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProjectView {
    pub key: String,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct IncrementInput {
    #[ts(type = "number | null")]
    pub id: Option<i64>,
    pub name: String,
    pub jql: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JqlSampleIssue {
    pub key: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JqlValidation {
    #[ts(type = "number")]
    pub total: i64,
    pub sample: Vec<JqlSampleIssue>,
    /// Set when the app adjusted the query (e.g. added `issuetype = Epic`).
    pub notice: Option<String>,
}

/// A Jira scrum board the team's sprints run on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BoardRef {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SyncSummary {
    pub epics: u32,
    pub issues: u32,
    /// Issues found in the increment's sprints outside its epics.
    pub unplanned_issues: u32,
    /// Sprints the increment runs in.
    pub sprints: u32,
    #[ts(type = "number")]
    pub duration_ms: u64,
    /// Issues the children query returned that belong to no increment epic.
    pub dropped_issues: u32,
    /// Things the user should know about this sync (partial data etc.).
    pub warnings: Vec<String>,
}

/// A change made in the planner to one epic's dates. No dates = take the
/// epic off the plan (back to Jira's dates, if any).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlanEdit {
    pub epic_key: String,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
}

/// Whether planned dates can be written to the epics in Jira.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JiraPlanAccess {
    pub can_write: bool,
    /// Jira's names of the epic start and end fields, e.g. "Target start".
    pub start_field: Option<String>,
    pub end_field: Option<String>,
    /// Why not, when `can_write` is false.
    pub reason: Option<String>,
}

/// The outcome of writing planned dates to Jira.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlanPushResult {
    pub updated: Vec<String>,
    pub failed: Vec<PlanPushFailure>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlanPushFailure {
    pub epic_key: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SyncProgress {
    pub stage: String,
    pub detail: String,
}
