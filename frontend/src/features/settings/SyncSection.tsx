// When the app syncs on its own, and the log of every sync — what it found,
// how long it took, and what went wrong.

import { useQueryClient } from "@tanstack/react-query";

import { api } from "@/api/client";
import { keys, useSyncLog } from "@/api/queries";
import type { SettingsView, SyncLogEntry } from "@/api/types";
import { DataTable, type Column } from "@/components/DataTable";
import { timeAgo } from "@/lib/format";

const INTERVALS = [0, 15, 30, 60, 120];

export function SyncSection({ settings }: { settings: SettingsView }) {
  const qc = useQueryClient();
  const { data: log = [] } = useSyncLog();
  const prefs = settings.syncPrefs;

  const save = async (patch: Partial<typeof prefs>) => {
    await api.saveSyncPrefs({ ...prefs, ...patch });
    qc.invalidateQueries({ queryKey: keys.settings });
  };

  const columns: Column<SyncLogEntry>[] = [
    { key: "when", header: "When", width: "110px", render: (e) => <span title={e.startedAt}>{timeAgo(e.startedAt)}</span> },
    { key: "increment", header: "Increment", width: "130px", render: (e) => e.incrementName },
    {
      key: "outcome",
      header: "Result",
      width: "90px",
      render: (e) => <span className={`sync-outcome ${e.outcome}`}>{e.outcome}</span>,
    },
    {
      key: "message",
      header: "Details",
      render: (e) => (
        <span title={e.warnings.join("\n\n") || undefined}>
          {e.message}
          {e.warnings.length > 0 && <span className="faint"> · {e.warnings.length} warning(s)</span>}
        </span>
      ),
    },
    {
      key: "took",
      header: "Took",
      width: "70px",
      align: "right",
      render: (e) => `${Math.max(1, Math.round(e.durationMs / 1000))} s`,
    },
  ];

  return (
    <div className="card section">
      <h3>Sync</h3>
      <div className="row" style={{ flexWrap: "wrap", gap: 16 }}>
        <label className="row" style={{ gap: 6 }}>
          <input type="checkbox" checked={prefs.syncOnOpen} onChange={(e) => save({ syncOnOpen: e.target.checked })} />
          Sync when the app opens if the data is over an hour old
        </label>
        <label className="row" style={{ gap: 6 }}>
          Also sync every
          <select
            className="select"
            value={prefs.autoSyncMinutes}
            onChange={(e) => save({ autoSyncMinutes: Number(e.target.value) })}
          >
            {INTERVALS.map((m) => (
              <option key={m} value={m}>
                {m === 0 ? "— never —" : `${m} minutes`}
              </option>
            ))}
          </select>
          while it's open
        </label>
      </div>
      <p className="faint">Each sync re-reads the increment from Jira; Cancel in the top bar stops one without changing anything.</p>
      <div style={{ margin: "0 -16px -16px" }}>
        <DataTable columns={columns} rows={log} rowKey={(e) => String(e.id)} emptyMessage="No syncs yet." />
      </div>
    </div>
  );
}
