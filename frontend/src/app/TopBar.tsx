// Global context bar: increment selector (scopes every screen), sync button
// with live progress and cancel, and the automatic syncs from Settings.

import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef } from "react";
import { useNavigate } from "react-router-dom";

import { api } from "@/api/client";
import { keys, useDashboard, useSettings, useSyncMutation } from "@/api/queries";
import type { SyncProgress } from "@/api/types";
import { useUiStore } from "@/store/ui";
import { useQueryClient } from "@tanstack/react-query";

/** Data older than this is refreshed when the app opens. */
const STALE_ON_OPEN_MS = 60 * 60 * 1000;

export function TopBar() {
  const { data: settings } = useSettings();
  const { incrementId, setIncrementId, syncing, syncDetail, setSyncState } = useUiStore();
  const { data: dashboard } = useDashboard(incrementId);
  const sync = useSyncMutation();
  const { mutateAsync } = sync;
  const qc = useQueryClient();
  const navigate = useNavigate();

  useEffect(() => {
    const unlisten = listen<SyncProgress>("sync://progress", (e) => {
      useUiStore.getState().setSyncState(true, e.payload.detail);
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, []);

  const onSelectIncrement = async (id: number) => {
    setIncrementId(id);
    await api.setActiveIncrement(id);
    qc.invalidateQueries({ queryKey: keys.settings });
  };

  const onSync = useCallback(async () => {
    const id = useUiStore.getState().incrementId;
    if (id == null || useUiStore.getState().syncing) return;
    setSyncState(true, "Starting sync…");
    try {
      await mutateAsync(id);
    } catch {
      // Shown from sync.error below and in the sync log.
    } finally {
      setSyncState(false);
    }
  }, [mutateAsync, setSyncState]);

  // Sync on open when the data is stale — once per app session.
  const openedSync = useRef(false);
  const prefs = settings?.syncPrefs;
  useEffect(() => {
    if (openedSync.current || !prefs?.syncOnOpen || !settings?.connection || !dashboard) return;
    openedSync.current = true;
    const age = dashboard.lastSynced ? Date.now() - new Date(dashboard.lastSynced).getTime() : Infinity;
    if (age > STALE_ON_OPEN_MS) void onSync();
  }, [prefs?.syncOnOpen, settings?.connection, dashboard, onSync]);

  // Sync on a timer while the app is open.
  useEffect(() => {
    const minutes = prefs?.autoSyncMinutes ?? 0;
    if (minutes <= 0 || !settings?.connection) return;
    const timer = window.setInterval(() => void onSync(), minutes * 60_000);
    return () => window.clearInterval(timer);
  }, [prefs?.autoSyncMinutes, settings?.connection, onSync]);

  const increments = settings?.increments ?? [];
  const warnings = sync.data?.warnings ?? [];
  const failure = sync.isError ? String(sync.error) : null;
  const cancelled = failure?.startsWith("Sync cancelled");

  return (
    <header className="topbar">
      <select
        className="select"
        value={incrementId ?? ""}
        onChange={(e) => onSelectIncrement(Number(e.target.value))}
        disabled={increments.length === 0}
      >
        {increments.length === 0 && <option value="">No increments configured</option>}
        {increments.map((inc) => (
          <option key={inc.id} value={inc.id}>
            {inc.name}
          </option>
        ))}
      </select>
      {syncing && <span className="synced">{syncDetail ?? "Syncing…"}</span>}
      <div className="spacer" />
      {!syncing && failure && (
        <span
          className="synced clickable-row"
          style={{ color: cancelled ? "var(--text-faint)" : "var(--bad)", maxWidth: 520 }}
          title={failure}
          onClick={() => navigate("/settings")}
        >
          {cancelled ? "Sync cancelled" : `Sync failed: ${failure}`}
        </span>
      )}
      {!syncing && !failure && warnings.length > 0 && (
        <span
          className="synced clickable-row"
          style={{ color: "var(--warn)" }}
          title={warnings.join("\n\n")}
          onClick={() => navigate("/health")}
        >
          ⚠ {warnings.length} sync warning{warnings.length > 1 ? "s" : ""}
        </span>
      )}
      {syncing ? (
        <button className="btn secondary" onClick={() => void api.cancelSync()}>
          Cancel
        </button>
      ) : (
        <button className="btn" onClick={() => void onSync()} disabled={incrementId == null}>
          Sync
        </button>
      )}
    </header>
  );
}
