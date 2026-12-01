// What changed over the last week or two — ready for a stand-up or a
// stakeholder update. Everything is rebuilt from the issues' own history.

import { useState } from "react";
import { useNavigate } from "react-router-dom";

import { useChanges, useDashboard, useSettings } from "@/api/queries";
import type { Issue } from "@/api/types";
import { EpicDot } from "@/components/EpicDot";
import { IssueTable } from "@/components/IssueTable";
import { KpiCard } from "@/components/KpiCard";
import { Tabs } from "@/components/Tabs";
import { fmtDateLong, fmtPct, fmtSigned, fmtSp } from "@/lib/format";
import { openInJira, openKeysInJira } from "@/lib/jira";
import { useUiStore } from "@/store/ui";

type Window = "7" | "14";

export function ChangesPage() {
  const { incrementId } = useUiStore();
  const [days, setDays] = useState<Window>("7");
  const { data, isLoading, error } = useChanges(incrementId, Number(days));
  const { data: settings } = useSettings();
  const { data: dashboard } = useDashboard(incrementId);
  const navigate = useNavigate();

  const header = (
    <div className="row mb" style={{ justifyContent: "space-between" }}>
      <h1 className="page-title" style={{ margin: 0 }}>
        What changed
        {data && <small>since {fmtDateLong(data.since)}</small>}
      </h1>
      <Tabs
        tabs={[
          { id: "7", label: "Last 7 days" },
          { id: "14", label: "Last 14 days" },
        ]}
        value={days}
        onChange={setDays}
      />
    </div>
  );
  if (isLoading) return <div>{header}<div className="empty">Loading changes…</div></div>;
  if (error) return <div className="error-banner">{String(error)}</div>;
  if (!data) return null;

  const baseUrl = settings?.connection?.baseUrl;
  const open = (key: string) => openInJira(baseUrl, key);
  const progressDelta = Math.round((data.progressNow - data.progressThen) * 100);
  const scopeDelta = data.scopeThenSp == null ? null : data.scopeNowSp - data.scopeThenSp;
  const list = (title: string, issues: Issue[], empty: string) => (
    <div className="card mb" style={{ padding: 0 }}>
      <div className="row" style={{ padding: "12px 16px 0", justifyContent: "space-between" }}>
        <h3 style={{ margin: 0 }}>
          {title} ({issues.length})
        </h3>
        {issues.length > 0 && (
          <button className="btn secondary small" onClick={() => openKeysInJira(baseUrl, issues.map((i) => i.key))}>
            Open in Jira ↗
          </button>
        )}
      </div>
      <IssueTable issues={issues} sprints={dashboard?.sprints} onOpen={open} emptyMessage={empty} />
    </div>
  );

  return (
    <div>
      {header}
      <div className="kpi-strip">
        <KpiCard
          label="Progress"
          value={`${progressDelta >= 0 ? "+" : ""}${progressDelta} pts`}
          sub={`${fmtPct(data.progressThen)} → ${fmtPct(data.progressNow)}`}
          tone={progressDelta > 0 ? "good" : "neutral"}
          hint="Increment progress then (issues that existed then, in the status they had) versus now, on the same basis as Home."
        />
        <KpiCard
          label="Finished"
          value={String(data.completed.length)}
          sub={`${fmtSp(data.completedSp)} SP, planned and unplanned`}
        />
        <KpiCard
          label="Epics completed"
          value={String(data.epicsCompleted.length)}
          sub={data.epicsCompleted.map((e) => e.key).join(", ") || "none"}
          tone={data.epicsCompleted.length > 0 ? "good" : "neutral"}
        />
        <KpiCard
          label="Scope"
          value={scopeDelta == null ? "—" : `${fmtSigned(scopeDelta)} SP`}
          sub={scopeDelta == null ? "no sync that long ago" : `${fmtSp(data.scopeThenSp!)} → ${fmtSp(data.scopeNowSp)} SP`}
          hint="Scope at the last sync on or before the window start versus now."
          onClick={() => navigate("/scope")}
        />
      </div>

      {data.epicsCompleted.length > 0 && (
        <div className="card mb">
          <h3>Epics completed</h3>
          {data.epicsCompleted.map((e) => (
            <div key={e.key} className="row clickable-row" style={{ padding: "4px 0" }} onClick={() => navigate(`/epics/${e.key}`)}>
              <span className="key">
                <EpicDot epicKey={e.key} />
                {e.key}
              </span>
              <span>{e.name}</span>
            </div>
          ))}
        </div>
      )}
      {list("Finished", data.completed, "Nothing finished in this window.")}
      {list("Reopened", data.reopened, "Nothing was reopened.")}
      {list("New work", data.created, "No new issues.")}
    </div>
  );
}
