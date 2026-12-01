// TanStack Query hooks over the command layer. Query keys are scoped per
// increment; a successful sync invalidates everything for that increment.

import {
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";

import { api } from "./client";
import type { IncrementInput, PlanEdit } from "./types";

export const keys = {
  settings: ["settings"] as const,
  projects: ["projects"] as const,
  dashboard: (inc: number) => ["dashboard", inc] as const,
  epics: (inc: number) => ["epics", inc] as const,
  epic: (inc: number, key: string) => ["epic", inc, key] as const,
  sprints: (inc: number) => ["sprints", inc] as const,
  sprint: (inc: number, id: number) => ["sprint", inc, id] as const,
  spillover: (inc: number) => ["spillover", inc] as const,
  scope: (inc: number) => ["scope", inc] as const,
  flow: (inc: number) => ["flow", inc] as const,
  changes: (inc: number, days: number) => ["changes", inc, days] as const,
  health: (inc: number) => ["health", inc] as const,
  epicPlan: (inc: number) => ["epicPlan", inc] as const,
  epicColors: (inc: number) => ["epicColors", inc] as const,
  planAccess: (inc: number) => ["planAccess", inc] as const,
  boards: ["boards"] as const,
  jiraFields: ["jiraFields"] as const,
  syncLog: ["syncLog"] as const,
};

export function useSettings() {
  return useQuery({ queryKey: keys.settings, queryFn: api.getSettings });
}

export function useDashboard(incrementId: number | null) {
  return useQuery({
    queryKey: keys.dashboard(incrementId ?? -1),
    queryFn: () => api.getDashboard(incrementId!),
    enabled: incrementId != null,
  });
}

export function useEpics(incrementId: number | null) {
  return useQuery({
    queryKey: keys.epics(incrementId ?? -1),
    queryFn: () => api.getEpics(incrementId!),
    enabled: incrementId != null,
  });
}

export function useEpicDetail(incrementId: number | null, epicKey: string | undefined) {
  return useQuery({
    queryKey: keys.epic(incrementId ?? -1, epicKey ?? ""),
    queryFn: () => api.getEpicDetail(incrementId!, epicKey!),
    enabled: incrementId != null && !!epicKey,
  });
}

export function useSprints(incrementId: number | null) {
  return useQuery({
    queryKey: keys.sprints(incrementId ?? -1),
    queryFn: () => api.getSprints(incrementId!),
    enabled: incrementId != null,
  });
}

export function useSprintDetail(incrementId: number | null, sprintId: number | undefined) {
  return useQuery({
    queryKey: keys.sprint(incrementId ?? -1, sprintId ?? -1),
    queryFn: () => api.getSprintDetail(incrementId!, sprintId!),
    enabled: incrementId != null && sprintId != null,
  });
}

export function useSpillover(incrementId: number | null) {
  return useQuery({
    queryKey: keys.spillover(incrementId ?? -1),
    queryFn: () => api.getSpillover(incrementId!),
    enabled: incrementId != null,
  });
}

export function useScopeChange(incrementId: number | null) {
  return useQuery({
    queryKey: keys.scope(incrementId ?? -1),
    queryFn: () => api.getScopeChange(incrementId!),
    enabled: incrementId != null,
  });
}

export function useFlow(incrementId: number | null) {
  return useQuery({
    queryKey: keys.flow(incrementId ?? -1),
    queryFn: () => api.getFlow(incrementId!),
    enabled: incrementId != null,
  });
}

export function useChanges(incrementId: number | null, days: number) {
  return useQuery({
    queryKey: keys.changes(incrementId ?? -1, days),
    queryFn: () => api.getChanges(incrementId!, days),
    enabled: incrementId != null,
  });
}

export function useHealth(incrementId: number | null) {
  return useQuery({
    queryKey: keys.health(incrementId ?? -1),
    queryFn: () => api.getHealth(incrementId!),
    enabled: incrementId != null,
  });
}

/** A colour per epic key: Jira's epic colour, else one the app picked. */
export function useEpicColors(incrementId: number | null) {
  return useQuery({
    queryKey: keys.epicColors(incrementId ?? -1),
    queryFn: () => api.getEpicColors(incrementId!),
    enabled: incrementId != null,
    staleTime: Infinity,
  });
}

export function useEpicPlan(incrementId: number | null) {
  return useQuery({
    queryKey: keys.epicPlan(incrementId ?? -1),
    queryFn: () => api.getEpicPlan(incrementId!),
    enabled: incrementId != null,
  });
}

/** Asks Jira (a read) whether this account may set the epic date fields. */
export function useJiraPlanAccess(incrementId: number | null, enabled: boolean) {
  return useQuery({
    queryKey: keys.planAccess(incrementId ?? -1),
    queryFn: () => api.jiraPlanAccess(incrementId!),
    enabled: incrementId != null && enabled,
    staleTime: 10 * 60_000,
    retry: false,
  });
}

/** Everything but the Jira access check, which a plan change doesn't affect. */
const allButPlanAccess = { predicate: (q: { queryKey: readonly unknown[] }) => q.queryKey[0] !== "planAccess" };

/** Planned dates feed every screen, so everything is re-read after a save. */
export function useSaveEpicPlan() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ incrementId, edits }: { incrementId: number; edits: PlanEdit[] }) =>
      api.saveEpicPlan(incrementId, edits),
    onSuccess: () => qc.invalidateQueries(allButPlanAccess),
  });
}

export function usePushEpicPlan() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (epicKeys: string[]) => api.pushEpicPlan(epicKeys),
    onSettled: () => qc.invalidateQueries(allButPlanAccess),
  });
}

export function useSyncLog() {
  return useQuery({ queryKey: keys.syncLog, queryFn: api.getSyncLog });
}

export function useSyncMutation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (incrementId: number) => api.syncIncrement(incrementId),
    onSuccess: () => {
      // All read models may have changed.
      qc.invalidateQueries();
    },
    // A failed or cancelled sync still adds a log entry.
    onError: () => qc.invalidateQueries({ queryKey: keys.syncLog }),
  });
}

export function useSaveIncrement() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: IncrementInput) => api.saveIncrement(input),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.settings }),
  });
}
