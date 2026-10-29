// Sprints: per-sprint commitment and completion (committed vs added, rates,
// unplanned work), with spillover as a second tab.

import { useNavigate, useSearchParams } from "react-router-dom";

import { useSprints } from "@/api/queries";
import type { SprintCompletionPoint } from "@/api/types";
import { Badge } from "@/components/Badge";
import { DataTable, type Column } from "@/components/DataTable";
import { ProgressBar } from "@/components/ProgressBar";
import { Tabs } from "@/components/Tabs";
import { fmtPct, fmtSp } from "@/lib/format";
import { useUiStore } from "@/store/ui";
import { SpilloverView } from "./SpilloverView";
import { SprintCompletionChart } from "./SprintCompletionChart";

type Tab = "sprints" | "spillover";

export function SprintsPage() {
  const [params, setParams] = useSearchParams();
  const tab: Tab = params.get("tab") === "spillover" ? "spillover" : "sprints";

  return (
    <div>
      <div className="row mb" style={{ justifyContent: "space-between" }}>
        <h1 className="page-title" style={{ margin: 0 }}>
          Sprints
        </h1>
        <Tabs
          tabs={[
            { id: "sprints", label: "Commitment" },
            { id: "spillover", label: "Spillover" },
          ]}
          value={tab}
          onChange={(t) => setParams(t === "sprints" ? {} : { tab: t }, { replace: true })}
        />
      </div>
      {tab === "sprints" ? <SprintTable /> : <SpilloverView />}
    </div>
  );
}

function SprintTable() {
  const { incrementId } = useUiStore();
  const { data: sprints = [], isLoading, error } = useSprints(incrementId);
  const navigate = useNavigate();

  const columns: Column<SprintCompletionPoint>[] = [
    {
      key: "name",
      header: "Sprint",
      width: "160px",
      render: (s) => (
        <span className="row" style={{ gap: 6 }}>
          {s.name}
          {s.state === "active" && <Badge kind="done" label="active" />}
        </span>
      ),
    },
    {
      key: "completion",
      header: "Committed SP done",
      width: "260px",
      render: (s) => <ProgressBar done={s.committedDoneSp} total={s.committedSp} showLabel={false} />,
    },
    {
      key: "committed",
      header: "Committed",
      align: "right",
      render: (s) => `${fmtSp(s.committedSp)} SP`,
    },
    { key: "added", header: "Added", align: "right", render: (s) => `+${fmtSp(s.addedSp)} SP` },
    {
      key: "unplanned",
      header: "Unplanned",
      align: "right",
      render: (s) => {
        const items = s.otherEpicCount + s.noEpicCount;
        return items > 0 ? `${fmtSp(s.unplannedSp)} SP · ${items} item(s)` : "—";
      },
    },
    { key: "done", header: "Done", align: "right", render: (s) => `${fmtSp(s.doneSp)} SP` },
    {
      key: "spill",
      header: "Spilled",
      align: "right",
      render: (s) =>
        s.spilledSp > 0 ? (
          <span style={{ color: "var(--bad)" }}>
            {fmtSp(s.spilledSp)} SP ({fmtPct(s.spilloverRate)})
          </span>
        ) : (
          "—"
        ),
    },
    {
      key: "rate",
      header: "Say/Do",
      align: "right",
      render: (s) => fmtPct(s.completionRate),
    },
  ];

  if (isLoading) return <div className="empty">Loading sprints…</div>;
  if (error) return <div className="error-banner">{String(error)}</div>;

  return (
    <>
      {sprints.length > 0 && (
        <div className="section">
          <SprintCompletionChart points={sprints} />
        </div>
      )}
      <div className="card" style={{ padding: 0 }}>
        <DataTable
          columns={columns}
          rows={sprints}
          rowKey={(s) => String(s.sprintId)}
          onRowClick={(s) => navigate(`/sprints/${s.sprintId}`)}
          emptyMessage="No sprint data yet — sync the increment first."
        />
      </div>
    </>
  );
}
