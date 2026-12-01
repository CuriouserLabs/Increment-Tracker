// The epic delivery board: planned epics grouped Off track → At risk → On
// track → Done, each group in Jira rank order (the PO's priority). Each row:
// progress, work left, forecast finish vs target, blockers. Click to drill in.

import { useNavigate } from "react-router-dom";

import type { DeliveryStatus, EpicListRow } from "@/api/types";
import { Badge } from "@/components/Badge";
import { EpicDot } from "@/components/EpicDot";
import { DataTable, type Column } from "@/components/DataTable";
import { DELIVERY_LABELS, DeliveryChip, deliveryTitle, finishLabel } from "@/components/DeliveryChip";
import { BreakdownBar } from "@/components/ProgressBar";
import { fmtAmount, fmtDate } from "@/lib/format";

const GROUPS: DeliveryStatus[] = ["off_track", "at_risk", "on_track", "done"];

export function epicColumns(): Column<EpicListRow>[] {
  return [
    {
      key: "rank",
      header: "#",
      width: "44px",
      align: "right",
      render: (r) => <span className="faint">{r.epic.rank ?? "—"}</span>,
    },
    {
      key: "name",
      header: "Epic",
      render: (r) => (
        <div className="epic-cell">
          <span className="row" style={{ gap: 6, flexWrap: "wrap" }}>
            <span>
              <EpicDot epicKey={r.epic.key} />
              {r.epic.name}
            </span>
            {r.epic.carriedFrom && <Badge kind="carried" title={`from ${r.epic.carriedFrom}`} />}
            {r.epic.removedFromPlan && <Badge kind="removed" />}
            {r.statusNote && <Badge kind="mismatch" title={r.statusNote} />}
            {r.delivery?.notStarted && r.delivery.status !== "done" && (
              <span className="faint">not started</span>
            )}
          </span>
          <span className="key">{r.epic.key}</span>
        </div>
      ),
    },
    { key: "owner", header: "Owner", width: "140px", render: (r) => r.epic.owner ?? "—" },
    {
      key: "status",
      header: "Delivery",
      width: "110px",
      render: (r) =>
        r.delivery ? <DeliveryChip status={r.delivery.status} title={deliveryTitle(r.delivery)} /> : null,
    },
    { key: "progress", header: "Progress", width: "260px", render: (r) => <BreakdownBar b={r.breakdown} /> },
    {
      key: "remaining",
      header: "Left",
      width: "80px",
      align: "right",
      render: (r) => (r.delivery ? fmtAmount(r.delivery.remaining, r.delivery.basis) : "—"),
    },
    {
      key: "finish",
      header: "Forecast finish",
      width: "160px",
      render: (r) =>
        r.delivery ? (
          <span title={deliveryTitle(r.delivery)}>
            {finishLabel(r.delivery)}
            {r.delivery.status !== "done" && <span className="faint"> · due {fmtDate(r.delivery.target)}</span>}
          </span>
        ) : (
          "—"
        ),
    },
    {
      key: "blocked",
      header: "Blocked",
      width: "90px",
      render: (r) => (r.blockedCount > 0 ? <Badge kind="blocked" label={`${r.blockedCount}`} /> : null),
    },
  ];
}

export function DeliveryBoard({ rows }: { rows: EpicListRow[] }) {
  const navigate = useNavigate();
  const columns = epicColumns();
  const open = (r: EpicListRow) => navigate(`/epics/${r.epic.key}`);

  if (rows.length === 0) return <div className="empty">No epics in this increment.</div>;

  return (
    <div>
      {GROUPS.map((status) => {
        const group = rows.filter((r) => r.delivery?.status === status);
        if (group.length === 0) return null;
        const table = <DataTable columns={columns} rows={group} rowKey={(r) => r.epic.key} onRowClick={open} />;
        const title = (
          <span className={`group-title ${status}`}>
            {DELIVERY_LABELS[status]} ({group.length})
          </span>
        );
        // Done epics are good news, not work: keep them out of the way.
        return status === "done" ? (
          <details key={status} className="board-group">
            <summary>{title}</summary>
            {table}
          </details>
        ) : (
          <div key={status} className="board-group">
            {title}
            {table}
          </div>
        );
      })}
    </div>
  );
}
