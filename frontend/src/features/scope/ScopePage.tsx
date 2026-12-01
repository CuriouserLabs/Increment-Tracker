// Scope change against the baseline frozen at increment start: what was
// added, removed (descoped, moved out, epic dropped) and re-estimated.

import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";

import { api } from "@/api/client";
import { keys, useScopeChange, useSettings } from "@/api/queries";
import type { ScopeItem } from "@/api/types";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { DataTable, type Column } from "@/components/DataTable";
import { EmptyState } from "@/components/EmptyState";
import { EpicDot } from "@/components/EpicDot";
import { KpiCard } from "@/components/KpiCard";
import { ListHeader } from "@/components/ListHeader";
import { fmtDateLong, fmtSigned, fmtSp } from "@/lib/format";
import { openInJira } from "@/lib/jira";
import { useUiStore } from "@/store/ui";

export function ScopePage() {
  const { incrementId } = useUiStore();
  const { data: change, isLoading, error } = useScopeChange(incrementId);
  const { data: settings } = useSettings();
  const qc = useQueryClient();
  const [confirmReset, setConfirmReset] = useState(false);

  if (isLoading) return <div className="empty">Loading scope change…</div>;
  if (error) return <div className="error-banner">{String(error)}</div>;
  if (!change) {
    return (
      <EmptyState
        title="No baseline yet"
        message="The scope baseline is taken at the first sync on or after the increment's start date."
      />
    );
  }

  const baseUrl = settings?.connection?.baseUrl;
  const sp = (v: number | null) => (v == null ? "—" : fmtSp(v));
  const columns: Column<ScopeItem>[] = [
    { key: "key", header: "Key", width: "110px", render: (i) => <span className="key">{i.key}</span> },
    { key: "summary", header: "Summary", render: (i) => i.summary },
    { key: "epic", header: "Epic", width: "110px", render: (i) => (
        <span className="faint">
          <EpicDot epicKey={i.epicKey} />
          {i.epicKey}
        </span>
      ) },
    { key: "base", header: "At start", width: "80px", align: "right", render: (i) => sp(i.baselineSp) },
    { key: "now", header: "Now", width: "80px", align: "right", render: (i) => sp(i.currentSp) },
  ];
  const table = (title: string, rows: ScopeItem[], empty: string) => (
    <div className="card mb" style={{ padding: 0 }}>
      <ListHeader title={`${title} (${rows.length})`} keys={rows.map((i) => i.key)} />
      <DataTable
        columns={columns}
        rows={rows}
        rowKey={(i) => i.key}
        onRowClick={(i) => openInJira(baseUrl, i.key)}
        emptyMessage={empty}
      />
    </div>
  );

  const reset = async () => {
    setConfirmReset(false);
    if (incrementId == null) return;
    await api.resetBaseline(incrementId);
    qc.invalidateQueries({ queryKey: keys.scope(incrementId) });
    qc.invalidateQueries({ queryKey: keys.dashboard(incrementId) });
  };

  return (
    <div>
      <h1 className="page-title">
        Scope change
        <small>
          baseline from {fmtDateLong(change.baselineTakenAt)}
          {change.reconstructed && " (reconstructed from history)"}
        </small>
      </h1>

      <div className="kpi-strip">
        <KpiCard label="At start" value={`${fmtSp(change.baselineSp)} SP`} />
        <KpiCard label="Added" value={`+${fmtSp(change.addedSp)} SP`} tone={change.addedSp > 0 ? "warn" : "good"} />
        <KpiCard label="Removed" value={`−${fmtSp(change.removedSp)} SP`} sub="descoped, moved out or epic dropped" />
        <KpiCard
          label="Now"
          value={`${fmtSp(change.currentSp)} SP`}
          sub={`${fmtSigned(change.reestimatedSp)} SP from re-estimates`}
        />
      </div>

      {table("Added since the start", change.added, "Nothing added.")}
      {table("Removed since the start", change.removed, "Nothing removed.")}
      {table("Re-estimated", change.reestimated, "No estimate changed.")}

      <p className="faint">
        Estimates in the baseline are the ones known when it was taken.{" "}
        <button className="btn secondary small" onClick={() => setConfirmReset(true)}>
          Retake baseline on next sync
        </button>
      </p>

      <ConfirmDialog
        open={confirmReset}
        title="Retake the baseline?"
        message="The current baseline is discarded. The next sync rebuilds it from Jira's history as of the increment start."
        confirmLabel="Discard baseline"
        danger
        onConfirm={reset}
        onCancel={() => setConfirmReset(false)}
      />
    </div>
  );
}
