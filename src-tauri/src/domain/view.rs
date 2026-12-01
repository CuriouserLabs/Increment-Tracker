//! View models returned by Tauri commands — chart-ready series and table
//! rows. Computed once in Rust; the frontend never re-derives a number.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::delivery::{DeliveryStatus, EpicDelivery};
use super::forecast::Forecast;
use super::model::{Epic, Increment, Issue, Sprint, SprintState};
use super::progress::{ProgressBasis, ProgressBreakdown};

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Kpis {
    /// Share of the increment's scope done, on `basis`.
    pub progress: f64,
    pub basis: ProgressBasis,
    pub done_count: u32,
    pub total_count: u32,
    pub done_sp: f64,
    pub total_sp: f64,
    pub in_progress_sp: f64,
    pub blocked_sp: f64,
    /// Scope at increment start; `None` until the baseline is frozen (first
    /// sync on or after the start date). The scope fields below are 0 then.
    pub baseline_sp: Option<f64>,
    pub scope_added_sp: f64,
    pub scope_removed_sp: f64,
    /// Net re-estimation of baseline items (negative = shrunk).
    pub scope_reestimated_sp: f64,
    pub descoped_sp: f64,
    pub unestimated_count: u32,
    pub imputed_ratio: f64,
    /// Share of the work in the increment's started sprints that came from
    /// outside the plan, on `basis`.
    pub unplanned_share: f64,
    pub unplanned_sp: f64,
    pub unplanned_count: u32,
    pub sprint_work_sp: f64,
    pub sprint_work_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GanttRow {
    pub epic_key: String,
    pub name: String,
    pub owner: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
    /// The dates come from the epic plan in this app, not from Jira.
    pub dates_from_plan: bool,
    /// Share done on `basis`.
    pub progress: f64,
    /// Share in flight on `basis`.
    pub in_progress: f64,
    pub basis: ProgressBasis,
    pub done_sp: f64,
    pub in_progress_sp: f64,
    pub total_sp: f64,
    pub done_count: u32,
    pub total_count: u32,
    /// `None` for epics removed from the plan.
    pub delivery: Option<DeliveryStatus>,
    pub carried_over: bool,
    pub removed_from_plan: bool,
    pub spill_sp: f64,
    pub unestimated_count: u32,
    pub no_children: bool,
    /// Set when the epic's Jira status disagrees with its children.
    pub status_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BurnupPoint {
    pub label: String,
    pub date: NaiveDate,
    /// `None` for points in the future (the increment end).
    pub done_sp: Option<f64>,
    pub scope_sp: f64,
    pub ideal_sp: f64,
    /// Forecast cone from now to the end (SP basis only): 85% of
    /// simulations reach at least `low`, half reach `mid`, 15% `high`.
    pub forecast_low: Option<f64>,
    pub forecast_mid: Option<f64>,
    pub forecast_high: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SprintCompletionPoint {
    #[ts(type = "number")]
    pub sprint_id: i64,
    pub name: String,
    pub state: SprintState,
    /// In the sprint at its start (or within the first day).
    pub committed_sp: f64,
    /// Committed work done at sprint close (closed) or so far (active).
    pub committed_done_sp: f64,
    /// Added after the sprint started.
    pub added_sp: f64,
    pub added_done_sp: f64,
    /// committed_done_sp + added_done_sp.
    pub done_sp: f64,
    /// Not done at close, committed or added.
    pub spilled_sp: f64,
    /// Sprint work from outside the increment plan (other epics, no epic).
    pub unplanned_sp: f64,
    /// All sprint work by origin (planned + other epic + no epic = committed + added).
    pub planned_sp: f64,
    pub other_epic_sp: f64,
    pub no_epic_sp: f64,
    pub planned_count: u32,
    pub other_epic_count: u32,
    pub no_epic_count: u32,
    /// committed_done_sp / committed_sp.
    pub completion_rate: f64,
    pub spillover_rate: f64,
    pub committed_count: u32,
    pub spilled_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InsightSeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Insight {
    pub id: String,
    pub severity: InsightSeverity,
    pub title: String,
    pub detail: String,
    pub sp_impact: f64,
    /// In-app page with the evidence.
    pub link: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DashboardData {
    pub increment: Increment,
    pub kpis: Kpis,
    /// `None` until two sprints of the increment have closed.
    pub forecast: Option<Forecast>,
    /// Planned epics in delivery order (Jira rank) — the delivery board.
    pub epics: Vec<EpicListRow>,
    /// Timeline rows.
    pub gantt: Vec<GanttRow>,
    pub burnup: Vec<BurnupPoint>,
    pub sprint_completion: Vec<SprintCompletionPoint>,
    pub insights: Vec<Insight>,
    pub sprints: Vec<Sprint>,
    pub last_synced: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EpicListRow {
    pub epic: Epic,
    pub breakdown: ProgressBreakdown,
    /// `None` for epics removed from the plan.
    pub delivery: Option<EpicDelivery>,
    pub spill_count: u32,
    pub blocked_count: u32,
    pub status_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EpicDetail {
    pub epic: Epic,
    pub breakdown: ProgressBreakdown,
    pub delivery: Option<EpicDelivery>,
    pub status_note: Option<String>,
    pub issues: Vec<Issue>,
    pub descoped: Vec<Issue>,
    pub sprints: Vec<Sprint>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SprintDetail {
    pub sprint: Sprint,
    pub stats: SprintCompletionPoint,
    pub committed: Vec<Issue>,
    pub added: Vec<Issue>,
    pub spilled: Vec<Issue>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SpilledIssueRow {
    pub issue: Issue,
    pub sprint_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SpilloverReport {
    pub carried_forward_sp: f64,
    /// Issues that spilled across ≥ 2 sprints — the chronic offenders.
    pub chronic: Vec<SpilledIssueRow>,
    /// Every spilled, still-open issue, worst first.
    pub all: Vec<SpilledIssueRow>,
    /// Epics carried over from a previous increment.
    pub carried_epics: Vec<Epic>,
    pub per_sprint: Vec<SprintCompletionPoint>,
}
