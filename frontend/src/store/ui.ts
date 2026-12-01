// UI-only state (Zustand): the selected increment and per-view filters.
// Server data lives in TanStack Query, never here.

import { create } from "zustand";

import type { DraftDates } from "@/lib/plan";

interface EpicFilters {
  owner: string | null;
  atRiskOnly: boolean;
  spilledOnly: boolean;
}

interface UiState {
  /** Selected increment; seeded from settings on first load. */
  incrementId: number | null;
  setIncrementId: (id: number | null) => void;

  epicFilters: EpicFilters;
  setEpicFilters: (patch: Partial<EpicFilters>) => void;

  syncing: boolean;
  syncDetail: string | null;
  setSyncState: (syncing: boolean, detail?: string | null) => void;

  /** Unsaved planner edits per increment, by epic key; kept while moving between pages. */
  planDrafts: Record<number, Record<string, DraftDates>>;
  /** `undefined` drops the epic's edit (back to what's saved). */
  setPlanDraft: (incrementId: number, epicKey: string, dates: DraftDates | undefined) => void;
  clearPlanDraft: (incrementId: number) => void;
}

export const useUiStore = create<UiState>((set) => ({
  incrementId: null,
  setIncrementId: (id) => set({ incrementId: id }),

  epicFilters: { owner: null, atRiskOnly: false, spilledOnly: false },
  setEpicFilters: (patch) =>
    set((s) => ({ epicFilters: { ...s.epicFilters, ...patch } })),

  syncing: false,
  syncDetail: null,
  setSyncState: (syncing, detail = null) => set({ syncing, syncDetail: detail }),

  planDrafts: {},
  setPlanDraft: (incrementId, epicKey, dates) =>
    set((s) => {
      const draft = { ...s.planDrafts[incrementId] };
      if (dates === undefined) delete draft[epicKey];
      else draft[epicKey] = dates;
      return { planDrafts: { ...s.planDrafts, [incrementId]: draft } };
    }),
  clearPlanDraft: (incrementId) =>
    set((s) => ({ planDrafts: { ...s.planDrafts, [incrementId]: {} } })),
}));
