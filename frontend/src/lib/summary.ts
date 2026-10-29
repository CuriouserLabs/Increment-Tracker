// A plain-text status update for stakeholders — pastes cleanly into Slack,
// Teams, email or Markdown. Built from the dashboard's own numbers.

import type { ChangeReport, DashboardData, EpicListRow } from "@/api/types";
import { fmtAmount, fmtDate, fmtPct, fmtSp } from "./format";

export function buildSummary(d: DashboardData, changes?: ChangeReport | null): string {
  const { kpis, forecast, increment } = d;
  const progress =
    kpis.basis === "item_count"
      ? `${fmtPct(kpis.progress)} (${kpis.doneCount}/${kpis.totalCount} items)`
      : `${fmtPct(kpis.progress)} (${fmtSp(kpis.doneSp)}/${fmtSp(kpis.totalSp)} SP)`;
  const lines = [
    `${increment.name} (${fmtDate(increment.startDate)} → ${fmtDate(increment.endDate)}): status ${fmtDate(new Date().toISOString())}`,
    `• Progress: ${progress}`,
  ];
  if (forecast) {
    const finish = forecast.p50Finish ? `, everything ~${fmtDate(forecast.p50Finish)}` : "";
    lines.push(
      `• Forecast: ${fmtPct(forecast.p85ShareAtEnd)} done by ${fmtDate(increment.endDate)} (85% likely; median ${fmtPct(forecast.p50ShareAtEnd)}${finish})`,
    );
  }
  if (kpis.baselineSp != null) {
    lines.push(`• Scope: +${fmtSp(kpis.scopeAddedSp)} / −${fmtSp(kpis.scopeRemovedSp)} SP since the start (${fmtSp(kpis.baselineSp)} SP)`);
  }
  if (kpis.sprintWorkCount > 0) {
    lines.push(`• Unplanned work: ${fmtPct(kpis.unplannedShare)} of the sprints`);
  }
  const epicLine = (label: string, rows: EpicListRow[]) =>
    rows.length > 0 &&
    lines.push(
      `${label}: ` +
        rows
          .map((r) => `${r.epic.key} ${r.epic.name}${r.delivery ? ` (${fmtAmount(r.delivery.remaining, r.delivery.basis)} left)` : ""}`)
          .join("; "),
    );
  epicLine("Off track", d.epics.filter((r) => r.delivery?.status === "off_track"));
  epicLine("At risk", d.epics.filter((r) => r.delivery?.status === "at_risk"));
  if (changes) {
    const parts = [`${changes.completed.length} issue(s) finished (${fmtSp(changes.completedSp)} SP)`];
    if (changes.epicsCompleted.length > 0) {
      parts.push(`epics completed: ${changes.epicsCompleted.map((e) => e.key).join(", ")}`);
    }
    if (changes.reopened.length > 0) parts.push(`${changes.reopened.length} reopened`);
    lines.push(`Last ${changes.days} days: ${parts.join(", ")}`);
  }
  return lines.join("\n");
}
