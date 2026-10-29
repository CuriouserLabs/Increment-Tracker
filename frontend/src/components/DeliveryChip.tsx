// An epic's delivery status: one vocabulary for the board, the Epics table,
// the timeline and epic detail. Glyph + label, never colour alone.

import type { DeliveryStatus, EpicDelivery } from "@/api/types";
import { fmtDate, fmtPct } from "@/lib/format";

export const DELIVERY_LABELS: Record<DeliveryStatus, string> = {
  off_track: "Off track",
  at_risk: "At risk",
  on_track: "On track",
  done: "Done",
};

const GLYPHS: Record<DeliveryStatus, string> = {
  off_track: "✕",
  at_risk: "⚠",
  on_track: "●",
  done: "✓",
};

export function DeliveryChip({ status, title }: { status: DeliveryStatus; title?: string }) {
  return (
    <span className={`delivery ${status}`} title={title}>
      {GLYPHS[status]} {DELIVERY_LABELS[status]}
    </span>
  );
}

/** "Mar 13 (P85 Mar 27)" — the likely finish and the safe one. */
export function finishLabel(d: EpicDelivery): string {
  if (d.status === "done") return "—";
  if (d.onTimeLikelihood == null) return "no forecast yet";
  if (d.p50Finish == null) return "beyond the horizon";
  const p85 = d.p85Finish ? fmtDate(d.p85Finish) : "later";
  return `${fmtDate(d.p50Finish)} (P85 ${p85})`;
}

/** Tooltip: the reason plus the odds. */
export function deliveryTitle(d: EpicDelivery): string {
  const odds = d.onTimeLikelihood != null ? ` ${fmtPct(d.onTimeLikelihood)} chance by ${fmtDate(d.target)}.` : "";
  return `${d.reason}${odds}`;
}
