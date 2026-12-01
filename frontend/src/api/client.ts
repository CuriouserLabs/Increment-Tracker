// Typed wrappers around Tauri commands. The only place `invoke` is called.

import { invoke } from "@tauri-apps/api/core";
import type {
  BoardRef,
  ChangeReport,
  ConnectionTestResult,
  ConnectionView,
  DashboardData,
  DoneDefinition,
  EpicDetail,
  EpicListRow,
  EpicPlanView,
  FieldMapping,
  FieldUsage,
  FlowReport,
  HealthReport,
  ImportResult,
  Increment,
  IncrementInput,
  IncrementPreview,
  IncrementSuggestion,
  JiraField,
  JiraPlanAccess,
  JqlValidation,
  PlanEdit,
  PlanPushResult,
  ProjectView,
  SaveConnectionInput,
  ScopeChange,
  SettingsView,
  SpilloverReport,
  SprintCompletionPoint,
  SprintNaming,
  SprintDetail,
  SyncLogEntry,
  SyncPrefs,
  SyncSummary,
  TestConnectionInput,
  Thresholds,
} from "./types";

export const api = {
  // Connection
  testConnection: (input: TestConnectionInput) =>
    invoke<ConnectionTestResult>("test_connection", { input }),
  saveConnection: (input: SaveConnectionInput) =>
    invoke<ConnectionView>("save_connection", { input }),
  listProjects: () => invoke<ProjectView[]>("list_projects"),
  discoverFields: () => invoke<FieldMapping>("discover_fields"),
  saveFieldMapping: (mapping: FieldMapping) =>
    invoke<void>("save_field_mapping", { mapping }),
  saveProjects: (projects: string[]) => invoke<void>("save_projects", { projects }),

  // Settings
  getSettings: () => invoke<SettingsView>("get_settings"),
  saveBlockedStatuses: (statuses: string[]) =>
    invoke<void>("save_blocked_statuses", { statuses }),
  saveEpicChildrenClause: (clause: string | null) =>
    invoke<void>("save_epic_children_clause", { clause }),
  saveSprintNaming: (naming: SprintNaming) =>
    invoke<void>("save_sprint_naming", { naming }),
  saveDoneDefinition: (definition: DoneDefinition) =>
    invoke<void>("save_done_definition", { definition }),
  listJiraResolutions: () => invoke<string[]>("list_jira_resolutions"),
  listDoneStatuses: () => invoke<string[]>("list_done_statuses"),
  listBoards: () => invoke<BoardRef[]>("list_boards"),
  saveBoards: (boards: BoardRef[]) => invoke<void>("save_boards", { boards }),
  resetBaseline: (incrementId: number) => invoke<void>("reset_baseline", { incrementId }),
  listIncrements: () => invoke<Increment[]>("list_increments"),
  saveIncrement: (input: IncrementInput) => invoke<Increment>("save_increment", { input }),
  deleteIncrement: (id: number) => invoke<void>("delete_increment", { id }),
  setActiveIncrement: (id: number) => invoke<void>("set_active_increment", { id }),
  validateJql: (jql: string) => invoke<JqlValidation>("validate_jql", { jql }),
  clearLocalData: () => invoke<void>("clear_local_data"),
  saveThresholds: (thresholds: Thresholds) => invoke<Thresholds>("save_thresholds", { thresholds }),
  saveSyncPrefs: (prefs: SyncPrefs) => invoke<void>("save_sync_prefs", { prefs }),
  listJiraFields: () => invoke<JiraField[]>("list_jira_fields"),
  fieldUsage: (fieldId: string) => invoke<FieldUsage>("field_usage", { fieldId }),
  suggestIncrement: () => invoke<IncrementSuggestion | null>("suggest_increment"),
  previewIncrement: (input: IncrementInput) => invoke<IncrementPreview>("preview_increment", { input }),
  exportSettings: () => invoke<string>("export_settings"),
  importSettings: (json: string) => invoke<ImportResult>("import_settings", { json }),

  // Sync
  syncIncrement: (incrementId: number) =>
    invoke<SyncSummary>("sync_increment", { incrementId }),
  cancelSync: () => invoke<void>("cancel_sync"),
  getSyncLog: () => invoke<SyncLogEntry[]>("get_sync_log"),

  // Epic plan
  getEpicPlan: (incrementId: number) => invoke<EpicPlanView>("get_epic_plan", { incrementId }),
  saveEpicPlan: (incrementId: number, edits: PlanEdit[]) =>
    invoke<void>("save_epic_plan", { incrementId, edits }),
  jiraPlanAccess: (incrementId: number) => invoke<JiraPlanAccess>("jira_plan_access", { incrementId }),
  pushEpicPlan: (epicKeys: string[]) => invoke<PlanPushResult>("push_epic_plan", { epicKeys }),

  // Queries
  getDashboard: (incrementId: number) =>
    invoke<DashboardData>("get_dashboard", { incrementId }),
  getEpics: (incrementId: number) => invoke<EpicListRow[]>("get_epics", { incrementId }),
  getEpicDetail: (incrementId: number, epicKey: string) =>
    invoke<EpicDetail>("get_epic_detail", { incrementId, epicKey }),
  getSprints: (incrementId: number) =>
    invoke<SprintCompletionPoint[]>("get_sprints", { incrementId }),
  getSprintDetail: (incrementId: number, sprintId: number) =>
    invoke<SprintDetail>("get_sprint_detail", { incrementId, sprintId }),
  getSpillover: (incrementId: number) =>
    invoke<SpilloverReport>("get_spillover", { incrementId }),
  getScopeChange: (incrementId: number) =>
    invoke<ScopeChange | null>("get_scope_change", { incrementId }),
  getFlow: (incrementId: number) => invoke<FlowReport>("get_flow", { incrementId }),
  getChanges: (incrementId: number, days: number) =>
    invoke<ChangeReport>("get_changes", { incrementId, days }),
  getHealth: (incrementId: number) => invoke<HealthReport>("get_health", { incrementId }),
  getEpicColors: (incrementId: number) =>
    invoke<Record<string, string>>("get_epic_colors", { incrementId }),
};
