// Home = the increment dashboard, built to answer four questions fast:
// Will we make it? (progress + forecast KPIs, burn-up cone) What's at risk?
// (insights, delivery board) What changed? (scope KPI, last 7 days) Why are
// we slipping? (unplanned share, say/do, planned vs unplanned).

import { useState } from "react";
import { useNavigate } from "react-router-dom";

import { useChanges, useDashboard, useSettings } from "@/api/queries";
import type { DashboardData } from "@/api/types";
import { EmptyState } from "@/components/EmptyState";
import { KpiCard } from "@/components/KpiCard";
import { Tabs } from "@/components/Tabs";
import { fmtAmount, fmtDate, fmtPct, fmtSigned, fmtSp, timeAgo } from "@/lib/format";
import { buildSummary } from "@/lib/summary";
import { useUiStore } from "@/store/ui";
import { BurnupChart } from "./BurnupChart";
import { ChangesCard } from "./ChangesCard";
import { DeliveryBoard } from "./DeliveryBoard";
import { GanttChart } from "./GanttChart";
import { InsightsPanel } from "./InsightsPanel";
import { SayDoChart } from "./SayDoChart";
import { WorkMixChart } from "./WorkMixChart";

type BoardTab = "board" | "timeline";

export function HomePage() {
  const { incrementId } = useUiStore();
  const { data: settings } = useSettings();
  const { data, isLoading, error } = useDashboard(incrementId);
  const { data: changes } = useChanges(incrementId, 7);
  const { epicFilters, setEpicFilters } = useUiStore();
  const navigate = useNavigate();
  const [tab, setTab] = useState<BoardTab>("board");
  const [copied, setCopied] = useState(false);

  if (!settings?.connection) {
    return (
      <EmptyState
        title="Welcome to Increment Tracker"
        message="The setup guide connects to Jira and defines your first increment in a few minutes."
        action={
          <button className="btn" onClick={() => navigate("/setup")}>
            Start setup
          </button>
        }
      />
    );
  }
  if (incrementId == null) {
    return (
      <EmptyState
        title="No increment selected"
        message="Create an increment in Settings, then sync."
        action={
          <button className="btn" onClick={() => navigate("/settings")}>
            Open Settings
          </button>
        }
      />
    );
  }
  if (isLoading) return <div className="empty">Loading dashboard…</div>;
  if (error) return <div className="error-banner">{String(error)}</div>;
  if (!data) return null;

  if (data.lastSynced == null) {
    return (
      <EmptyState
        title={`${data.increment.name} has not been synced yet`}
        message="Press Sync in the top bar to pull epics and issues from Jira."
      />
    );
  }

  const owners = [...new Set(data.epics.map((r) => r.epic.owner).filter((o): o is string => !!o))].sort();
  const boardRows = epicFilters.owner ? data.epics.filter((r) => r.epic.owner === epicFilters.owner) : data.epics;
  const copySummary = async () => {
    await navigator.clipboard.writeText(buildSummary(data, changes));
    setCopied(true);
    window.setTimeout(() => setCopied(false), 2000);
  };

  return (
    <div>
      <div className="row" style={{ justifyContent: "space-between", alignItems: "flex-start" }}>
        <h1 className="page-title">
          {data.increment.name}
          <small>
            {fmtDate(data.increment.startDate)} → {fmtDate(data.increment.endDate)} · synced {timeAgo(data.lastSynced)}
          </small>
        </h1>
        <div className="row no-print" style={{ gap: 8 }}>
          <button
            className="btn secondary small"
            title="A plain-text status update for Slack, Teams or email"
            onClick={() => void copySummary()}
          >
            {copied ? "Copied ✓" : "Copy summary"}
          </button>
          <button className="btn secondary small" title="Print, or save as PDF from the print dialog" onClick={() => window.print()}>
            Print / PDF
          </button>
        </div>
      </div>

      <Kpis data={data} />

      <InsightsPanel insights={data.insights} />

      <div className="card section">
        <div className="row mb" style={{ justifyContent: "space-between" }}>
          <Tabs
            tabs={[
              { id: "board", label: "Delivery board" },
              { id: "timeline", label: "Timeline" },
            ]}
            value={tab}
            onChange={setTab}
          />
          <span className="row faint" style={{ gap: 10 }}>
            {tab === "board"
              ? data.epics.some((r) => r.epic.rank != null)
                ? "In Jira rank order · forecast assumes epics are worked in that order"
                : "No Jira rank available · most progressed first"
              : "Epics with start and end dates"}
            {tab === "board" && owners.length > 1 && (
              <select
                className="select no-print"
                value={epicFilters.owner ?? ""}
                onChange={(e) => setEpicFilters({ owner: e.target.value || null })}
              >
                <option value="">All owners</option>
                {owners.map((o) => (
                  <option key={o} value={o}>
                    {o}
                  </option>
                ))}
              </select>
            )}
          </span>
        </div>
        {tab === "board" ? (
          <DeliveryBoard rows={boardRows} />
        ) : (
          <GanttChart increment={data.increment} rows={data.gantt} sprints={data.sprints} />
        )}
      </div>

      <div className="grid-2 section">
        <BurnupChart points={data.burnup} />
        <SayDoChart points={data.sprintCompletion} />
      </div>

      <div className="grid-2">
        <WorkMixChart points={data.sprintCompletion} basis={data.kpis.basis} />
        <ChangesCard incrementId={data.increment.id} />
      </div>
    </div>
  );
}

function Kpis({ data }: { data: DashboardData }) {
  const navigate = useNavigate();
  const { kpis, forecast, increment } = data;
  const end = fmtDate(increment.endDate);

  return (
    <div className="kpi-strip">
      <KpiCard
        label="Progress"
        value={fmtPct(kpis.progress)}
        sub={
          kpis.basis === "item_count"
            ? `${kpis.doneCount}/${kpis.totalCount} items · too few estimates for SP`
            : `${fmtSp(kpis.doneSp)}/${fmtSp(kpis.totalSp)} SP · ${fmtSp(kpis.inProgressSp)} in flight`
        }
        hint="Done ÷ total of the planned epics' work that was still open at the increment start. Story points when at least 70% of items are estimated, otherwise items. Work in progress counts as not done."
        onClick={() => navigate("/epics")}
      />
      {forecast ? (
        <KpiCard
          label={`Forecast by ${end}`}
          value={fmtPct(forecast.p85ShareAtEnd)}
          sub={`85% likely · median ${fmtPct(forecast.p50ShareAtEnd)} · all done ${
            forecast.p50Finish ? `~${fmtDate(forecast.p50Finish)}` : "beyond the horizon"
          }`}
          tone={forecast.p85ShareAtEnd >= 0.9 ? "good" : forecast.p85ShareAtEnd >= 0.75 ? "warn" : "bad"}
          hint={`Monte Carlo: ${forecast.throughput.length} closed sprints delivered ${forecast.throughput
            .map((t) => fmtAmount(t, forecast.basis))
            .join(", ")} of planned work. Replaying those at random over the ${forecast.sprintsLeft.toFixed(
            1,
          )} sprints left, 85% of 2,000 runs finish at least this share by ${end}; ${fmtPct(
            forecast.onTimeLikelihood,
          )} finish everything.`}
          onClick={() => navigate("/epics")}
        />
      ) : (
        <KpiCard
          label={`Forecast by ${end}`}
          value="—"
          sub="needs two closed sprints of throughput"
          hint="The forecast replays the planned work done in each closed sprint of the increment; it needs at least two."
        />
      )}
      <KpiCard
        label="Scope change"
        value={kpis.baselineSp == null ? "—" : `+${fmtSp(kpis.scopeAddedSp)} / −${fmtSp(kpis.scopeRemovedSp)}`}
        sub={
          kpis.baselineSp == null
            ? `baseline is taken at the first sync from ${increment.startDate}`
            : `vs ${fmtSp(kpis.baselineSp)} SP at start · ${fmtSigned(kpis.scopeReestimatedSp)} re-estimated`
        }
        tone={kpis.baselineSp != null && kpis.scopeAddedSp > kpis.baselineSp * 0.1 ? "warn" : "neutral"}
        hint="Story points added and removed (descoped, moved out, epic dropped) since the baseline frozen at the increment start; re-estimates of baseline items are counted separately."
        onClick={() => navigate("/scope")}
      />
      <KpiCard
        label="Unplanned work"
        value={kpis.sprintWorkCount === 0 ? "—" : fmtPct(kpis.unplannedShare)}
        sub={
          kpis.sprintWorkCount === 0
            ? "no started sprints yet"
            : kpis.basis === "item_count"
              ? `${kpis.unplannedCount} of ${kpis.sprintWorkCount} items in the sprints`
              : `${fmtSp(kpis.unplannedSp)} of ${fmtSp(kpis.sprintWorkSp)} SP · ${kpis.unplannedCount} item(s)`
        }
        tone={kpis.unplannedShare > 0.3 ? "warn" : "neutral"}
        hint="Share of everything in the increment's started sprints that belongs to other epics or to no epic — capacity the plan didn't get."
        onClick={() => navigate("/sprints")}
      />
    </div>
  );
}
