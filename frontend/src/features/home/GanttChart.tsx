// The timeline: epics that have dates, on the increment's real time axis.
// Sprint headers sit at their actual dates; bar = the epic's dates, fill =
// done, hatched = in progress, vertical line = today. Epics without dates
// are measured against the increment end on the delivery board instead.

import { useNavigate } from "react-router-dom";

import type { GanttRow, Increment, Sprint } from "@/api/types";
import { Badge } from "@/components/Badge";
import { DeliveryChip } from "@/components/DeliveryChip";
import { EpicDot, epicStyle, useEpicColor } from "@/components/EpicDot";
import { fmtPct, timeFraction } from "@/lib/format";

interface Props {
  increment: Increment;
  rows: GanttRow[];
  sprints: Sprint[];
}

export function GanttChart({ increment, rows, sprints }: Props) {
  const navigate = useNavigate();
  const colorOf = useEpicColor();
  const at = (d: string) => timeFraction(increment.startDate, increment.endDate, d) * 100;
  const todayPct = timeFraction(increment.startDate, increment.endDate, new Date()) * 100;

  const dated = rows.filter((r) => r.startDate && r.endDate && !r.removedFromPlan);
  const undated = rows.length - dated.length;
  const columns = sprints
    .filter((s) => s.startDate && s.endDate)
    .map((s) => ({ sprint: s, left: at(s.startDate!), right: at(s.endDate!) }))
    .filter((c) => c.right > c.left);

  if (dated.length === 0) {
    return (
      <div className="empty">
        No epic has both a start and an end date yet.{" "}
        <a className="clickable-row" onClick={() => navigate("/plan")}>
          Lay them out on the Epic plan
        </a>
        , or set them in Jira.
      </div>
    );
  }

  return (
    <div className="gantt">
      <div className="gantt-header">
        <div className="gantt-label-col faint">
          {dated.length} epics{undated > 0 ? ` · ${undated} without dates not shown` : ""}
        </div>
        <div className="gantt-track-col">
          {columns.map(({ sprint, left, right }) => (
            <div
              key={sprint.id}
              className="gantt-sprint-col"
              style={{ left: `${left}%`, width: `${right - left}%` }}
              title={`Open ${sprint.name}`}
              onClick={() => navigate(`/sprints/${sprint.id}`)}
            >
              {sprint.name}
            </div>
          ))}
        </div>
      </div>

      <div style={{ position: "relative" }}>
        {dated.map((row) => {
          const left = at(row.startDate!);
          const width = Math.max(at(row.endDate!) - left, 2);
          const risky = row.delivery === "at_risk" || row.delivery === "off_track";
          return (
            <div
              key={row.epicKey}
              className="gantt-row"
              style={epicStyle(colorOf(row.epicKey))}
              onClick={() => navigate(`/epics/${row.epicKey}`)}
              title={`${row.epicKey} — ${fmtPct(row.progress)} done${
                row.basis === "item_count" ? ` (${row.doneCount}/${row.totalCount} items)` : ""
              }${row.datesFromPlan ? " · dates from the epic plan" : ""}`}
            >
              <div className="gantt-label-col epic-label">
                <span className="epic-name">
                  <EpicDot epicKey={row.epicKey} />
                  {row.name}
                </span>
                <span className="epic-meta">
                  <span className="key">{row.epicKey}</span>
                  {row.owner && <span>{row.owner}</span>}
                  {row.delivery && row.delivery !== "on_track" && <DeliveryChip status={row.delivery} />}
                  {row.carriedOver && <Badge kind="carried" />}
                  {row.noChildren && <Badge kind="nochildren" />}
                  {row.statusNote && <Badge kind="mismatch" title={row.statusNote} />}
                </span>
              </div>
              <div className="gantt-track">
                <div
                  className={`gantt-bar ${risky ? "at-risk" : ""}`}
                  style={{ left: `${left}%`, width: `${width}%` }}
                >
                  <div className="fill-done" style={{ width: `${row.progress * 100}%` }} />
                  <div
                    className="fill-inprogress"
                    style={{ left: `${row.progress * 100}%`, width: `${row.inProgress * 100}%` }}
                  />
                  <span className="pct">{fmtPct(row.progress)}</span>
                </div>
              </div>
            </div>
          );
        })}
        {/* Today line spans all rows, offset by the label column width. */}
        <div className="gantt-today" style={{ left: `calc(230px + (100% - 230px) * ${todayPct / 100})` }} />
      </div>
    </div>
  );
}
