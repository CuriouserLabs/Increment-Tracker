// Epic plan: the team lays the increment's epics out on the timeline, the
// way they would on a whiteboard, and saves it. The app uses the planned
// dates everywhere (delivery board, timeline, data health). When the
// account may edit the epics, "Update Jira" writes them to the epics' date
// fields too.

import { useMemo, useState } from "react";
import { useNavigate } from "react-router-dom";

import { useEpicPlan, useJiraPlanAccess, usePushEpicPlan, useSaveEpicPlan } from "@/api/queries";
import type { JiraPlanAccess, PlanPushResult, PlanRow } from "@/api/types";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { EmptyState } from "@/components/EmptyState";
import { fmtDate, timeAgo } from "@/lib/format";
import {
  type DraftDates,
  type Span,
  draftFor,
  fmtDay,
  fmtSpan,
  sprintColumns,
  toBar,
  toDay,
  toEdits,
  todayDay,
  visibleRange,
} from "@/lib/plan";
import { useUiStore } from "@/store/ui";
import { PlanBoard } from "./PlanBoard";

const NO_DRAFT: Record<string, DraftDates> = {};

export function PlanPage() {
  const incrementId = useUiStore((s) => s.incrementId);
  const draft = useUiStore((s) => (incrementId != null ? s.planDrafts[incrementId] : undefined)) ?? NO_DRAFT;
  const setPlanDraft = useUiStore((s) => s.setPlanDraft);
  const clearPlanDraft = useUiStore((s) => s.clearPlanDraft);
  const { data, isLoading, error } = useEpicPlan(incrementId);
  const access = useJiraPlanAccess(incrementId, (data?.rows.length ?? 0) > 0);
  const save = useSaveEpicPlan();
  const push = usePushEpicPlan();
  const [confirm, setConfirm] = useState<"push" | "discard" | null>(null);
  const navigate = useNavigate();

  const bars = useMemo(() => (data?.rows ?? []).map((r) => toBar(r, draft[r.epicKey])), [data, draft]);
  const columns = useMemo(() => sprintColumns(data?.sprints ?? []), [data]);
  // Sized from the sprints and the saved dates (not Jira's outdated ones,
  // nor the draft), so the scale stays put while bars move.
  const range = useMemo(() => {
    if (!data) return null;
    const saved = data.rows.map((r) => toBar(r, undefined).saved).filter((s): s is Span => !!s);
    return visibleRange(data.increment.startDate, data.increment.endDate, [...saved, ...columns.map((c) => c.span)]);
  }, [data, columns]);

  if (incrementId == null) {
    return <EmptyState title="No increment selected" message="Create an increment in Settings, then sync it." />;
  }
  if (isLoading) return <div className="empty">Loading the plan…</div>;
  if (error) return <div className="error-banner">{String(error)}</div>;
  if (!data || !range) return null;
  if (!data.lastSynced && data.rows.length === 0) {
    return (
      <EmptyState
        title="Not synced yet"
        message="Sync the increment to load its epics, then lay them out here."
      />
    );
  }
  if (data.rows.length === 0) {
    return (
      <EmptyState
        title="No epics in this increment"
        message="Check the increment's query in Settings → Increments, then sync."
      />
    );
  }

  const dirty = bars.filter((b) => b.dirty);
  const pushable = data.rows.filter((r) => r.planStart && r.planEnd);
  const inc = data.increment;
  // Sprints mostly after the end date: the sync and the dashboard leave them out.
  const pastEnd = columns.filter((c) => (c.span.start + c.span.end) / 2 > toDay(inc.endDate));

  const onSave = async () => {
    const edits = toEdits(Object.fromEntries(dirty.map((b) => [b.row.epicKey, draft[b.row.epicKey]])));
    try {
      await save.mutateAsync({ incrementId, edits });
    } catch {
      return; // Shown from save.error; the draft stays for another try.
    }
    clearPlanDraft(incrementId);
    push.reset();
  };

  return (
    <div>
      <div className="row plan-toolbar">
        <div>
          <h1 className="page-title" style={{ marginBottom: 2 }}>
            Epic plan
          </h1>
          <div className="faint">
            {inc.name} · {fmtDate(inc.startDate)} → {fmtDate(inc.endDate)} · synced {timeAgo(data.lastSynced)}
          </div>
        </div>
        <div className="spacer" />
        {dirty.length > 0 && (
          <span className="faint">
            {dirty.length} unsaved change{dirty.length === 1 ? "" : "s"}
          </span>
        )}
        <button
          className="btn secondary"
          disabled={dirty.length === 0 || save.isPending}
          onClick={() => setConfirm("discard")}
        >
          Discard
        </button>
        <button className="btn" disabled={dirty.length === 0 || save.isPending} onClick={() => void onSave()}>
          {save.isPending ? "Saving…" : "Save plan"}
        </button>
      </div>

      {save.isError && <div className="error-banner">{String(save.error)}</div>}
      {pastEnd.length > 0 && (
        <div className="notice-banner row">
          <span>
            {inc.name} ends {fmtDate(inc.endDate)} in Settings, so the dashboard and forecast leave out{" "}
            {pastEnd.map((c) => c.name).join(", ")}. To count {pastEnd.length === 1 ? "it" : "them"}, set the end date
            to {fmtDay(pastEnd[pastEnd.length - 1].span.end)} under Settings → Increments, then sync.
          </span>
          <div className="spacer" />
          <button className="btn secondary small" onClick={() => navigate("/settings")}>
            Open Settings
          </button>
        </div>
      )}
      <JiraStatus
        access={access.data}
        pushable={pushable}
        unsaved={dirty.length > 0}
        pushing={push.isPending}
        result={push.data}
        pushError={push.isError ? String(push.error) : null}
        onPush={() => setConfirm("push")}
      />

      <div className="row plan-help">
        <span className="faint">
          Drag a bar to move it, drag its ends to change the dates, click it for exact dates. Click an empty row to
          plan that epic for a sprint.
        </span>
        <div className="spacer" />
        <span className="plan-legend">
          <i className="swatch plan" /> Planned here
          <i className="swatch jira" /> From Jira
          <i className="swatch ghost" /> Jira's dates, when different
        </span>
      </div>

      <div className="card plan-card">
        <PlanBoard
          bars={bars}
          range={range}
          increment={{ start: toDay(inc.startDate), end: toDay(inc.endDate) }}
          columns={columns}
          today={todayDay()}
          onChange={(bar, next) => setPlanDraft(incrementId, bar.row.epicKey, draftFor(bar, next))}
        />
      </div>

      <ConfirmDialog
        open={confirm === "discard"}
        title={`Discard ${dirty.length} unsaved change${dirty.length === 1 ? "" : "s"}?`}
        message="The bars go back to the saved plan."
        confirmLabel="Discard"
        danger
        onConfirm={() => {
          clearPlanDraft(incrementId);
          setConfirm(null);
        }}
        onCancel={() => setConfirm(null)}
      />
      <ConfirmDialog
        open={confirm === "push"}
        title={`Update ${pushable.length} epic${pushable.length === 1 ? "" : "s"} in Jira?`}
        message={<PushSummary access={access.data} rows={pushable} />}
        confirmLabel="Update Jira"
        onConfirm={() => {
          setConfirm(null);
          push.mutate(pushable.map((r) => r.epicKey));
        }}
        onCancel={() => setConfirm(null)}
      />
    </div>
  );
}

interface JiraStatusProps {
  access: JiraPlanAccess | undefined;
  pushable: PlanRow[];
  unsaved: boolean;
  pushing: boolean;
  result: PlanPushResult | undefined;
  pushError: string | null;
  onPush: () => void;
}

/** Where the saved plan stands against Jira, and the way to update Jira when allowed. */
function JiraStatus({ access, pushable, unsaved, pushing, result, pushError, onPush }: JiraStatusProps) {
  const n = pushable.length;
  return (
    <>
      {pushError && <div className="error-banner">Couldn't update Jira: {pushError}</div>}
      {result && result.updated.length > 0 && (
        <div className="notice-banner">
          Updated {result.updated.length} epic{result.updated.length === 1 ? "" : "s"} in Jira.
        </div>
      )}
      {result && result.failed.length > 0 && (
        <div className="error-banner">
          {result.failed.length} epic{result.failed.length === 1 ? "" : "s"} couldn't be updated in Jira; the app
          keeps using their planned dates.
          <ul className="warnings" style={{ marginTop: 6 }}>
            {result.failed.map((f) => (
              <li key={f.epicKey}>
                <span className="key">{f.epicKey}</span>: {f.message}
              </li>
            ))}
          </ul>
        </div>
      )}
      {n > 0 && access?.canWrite && (
        <div className="notice-banner row">
          <span>
            {n} epic{n === 1 ? " has" : "s have"} planned dates that Jira doesn't have yet. The app already uses them.
          </span>
          <div className="spacer" />
          <button
            className="btn small"
            disabled={unsaved || pushing}
            title={unsaved ? "Save the plan first" : `Set ${access.startField} and ${access.endField} on the epics`}
            onClick={onPush}
          >
            {pushing ? "Updating Jira…" : "Update Jira"}
          </button>
        </div>
      )}
      {n > 0 && access && !access.canWrite && (
        <div className="faint mb">
          {n} epic{n === 1 ? " has" : "s have"} planned dates that only this app uses. {access.reason}
        </div>
      )}
    </>
  );
}

function PushSummary({ access, rows }: { access: JiraPlanAccess | undefined; rows: PlanRow[] }) {
  const shown = rows.slice(0, 12);
  return (
    <div>
      <p style={{ marginTop: 0 }}>
        This sets <b>{access?.startField ?? "the start date"}</b> and <b>{access?.endField ?? "the end date"}</b> on:
      </p>
      <ul className="plan-push-list">
        {shown.map((r) => (
          <li key={r.epicKey}>
            <span className="key">{r.epicKey}</span> {fmtSpan({ start: toDay(r.planStart!), end: toDay(r.planEnd!) })}
          </li>
        ))}
        {rows.length > shown.length && <li className="faint">and {rows.length - shown.length} more</li>}
      </ul>
      <p style={{ marginBottom: 0 }}>Jira records the change in each epic's history, like any edit.</p>
    </div>
  );
}
