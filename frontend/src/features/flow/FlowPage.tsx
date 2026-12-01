// Blockers and ageing work in progress — what is stuck, and what has been
// in flight longer than a sprint. The team's whole workload: the plan and
// the unplanned work in its sprints.

import { useFlow, useSettings } from "@/api/queries";
import type { WipItem } from "@/api/types";
import { Badge } from "@/components/Badge";
import { EpicDot } from "@/components/EpicDot";
import { DataTable, type Column } from "@/components/DataTable";
import { KpiCard } from "@/components/KpiCard";
import { StatusChip } from "@/components/StatusChip";
import { fmtSp } from "@/lib/format";
import { openInJira, openKeysInJira } from "@/lib/jira";
import { useUiStore } from "@/store/ui";

export function FlowPage() {
  const { incrementId } = useUiStore();
  const { data, isLoading, error } = useFlow(incrementId);
  const { data: settings } = useSettings();

  if (isLoading) return <div className="empty">Loading work in progress…</div>;
  if (error) return <div className="error-banner">{String(error)}</div>;
  if (!data) return null;

  const baseUrl = settings?.connection?.baseUrl;
  const columns: Column<WipItem>[] = [
    { key: "key", header: "Key", width: "110px", render: (w) => <span className="key">{w.issue.key}</span> },
    { key: "summary", header: "Summary", render: (w) => w.issue.summary },
    {
      key: "epic",
      header: "Epic",
      width: "200px",
      render: (w) =>
        w.issue.origin === "no_epic" ? (
          <Badge kind="unplanned" title="No epic" />
        ) : (
          <span className="faint">
            <EpicDot epicKey={w.issue.epicKey} />
            {w.epicName ?? w.issue.epicKey}
          </span>
        ),
    },
    { key: "assignee", header: "Assignee", width: "150px", render: (w) => w.issue.assignee ?? "—" },
    {
      key: "status",
      header: "Status",
      width: "130px",
      render: (w) => <StatusChip category={w.issue.statusCategory} label={w.issue.status} />,
    },
    { key: "sp", header: "SP", width: "60px", align: "right", render: (w) => fmtSp(w.issue.effectiveSp) },
    {
      key: "age",
      header: "In progress",
      width: "110px",
      align: "right",
      render: (w) => <span className={`age ${w.ageing ? "ageing" : ""}`}>{w.ageDays} d</span>,
    },
  ];
  const table = (title: string, rows: WipItem[], empty: string) => (
    <div className="card mb" style={{ padding: 0 }}>
      <div className="row" style={{ padding: "12px 16px 0", justifyContent: "space-between" }}>
        <h3 style={{ margin: 0 }}>
          {title} ({rows.length})
        </h3>
        {rows.length > 0 && (
          <button
            className="btn secondary small"
            onClick={() => openKeysInJira(baseUrl, rows.map((w) => w.issue.key))}
          >
            Open in Jira ↗
          </button>
        )}
      </div>
      <DataTable
        columns={columns}
        rows={rows}
        rowKey={(w) => w.issue.key}
        onRowClick={(w) => openInJira(baseUrl, w.issue.key)}
        emptyMessage={empty}
      />
    </div>
  );

  return (
    <div>
      <h1 className="page-title">
        Blockers and ageing work
        <small>ageing = in progress for more than {data.ageingAfterDays} days (one sprint)</small>
      </h1>
      <div className="kpi-strip">
        <KpiCard
          label="Blocked"
          value={String(data.blocked.length)}
          sub={`${fmtSp(data.blockedSp)} SP waiting`}
          tone={data.blocked.length > 0 ? "bad" : "good"}
          hint="Open issues in one of the blocked statuses set in Settings."
        />
        <KpiCard
          label="In progress"
          value={String(data.inProgress.length)}
          sub="items in flight"
          hint="Open issues in an in-progress status, planned or not."
        />
        <KpiCard
          label="Ageing"
          value={String(data.ageingCount)}
          sub={`in progress > ${data.ageingAfterDays} days`}
          tone={data.ageingCount > 0 ? "warn" : "good"}
          hint="Age is measured from the last time the issue moved into progress; without history, from its creation."
        />
        <KpiCard
          label="Oldest"
          value={data.inProgress.length > 0 ? `${data.inProgress[0].ageDays} d` : "—"}
          sub={data.inProgress[0]?.issue.key ?? "nothing in progress"}
        />
      </div>
      {table("Blocked", data.blocked, "Nothing is blocked.")}
      {table("In progress — oldest first", data.inProgress, "Nothing is in progress.")}
    </div>
  );
}
