// Progress bar: solid = done, hatched = in progress.
// Binary progress model — in-flight work is visible but never counted.

import type { ProgressBreakdown } from "@/api/types";
import { fmtPct, fmtProgress } from "@/lib/format";

interface Props {
  done: number;
  inProgress?: number;
  total: number;
  showLabel?: boolean;
  /** Replaces the default "58% — 210/362 SP" label. */
  label?: string;
  title?: string;
}

export function ProgressBar({ done, inProgress = 0, total, showLabel = true, label, title }: Props) {
  const donePct = total > 0 ? (done / total) * 100 : 0;
  const inProgPct = total > 0 ? (inProgress / total) * 100 : 0;
  return (
    <div className="pbar" title={title}>
      <div className="track">
        <div className="done" style={{ width: `${donePct}%` }} />
        <div className="inprogress" style={{ width: `${inProgPct}%` }} />
      </div>
      {showLabel && <span className="label">{label ?? fmtProgress(done, total)}</span>}
    </div>
  );
}

/** Label for a breakdown on whichever basis the backend chose. */
export function breakdownLabel(b: ProgressBreakdown): string {
  const items = `${b.doneCount}/${b.totalCount} items`;
  return b.basis === "item_count"
    ? `${fmtPct(b.progress)} — ${items}`
    : `${fmtProgress(b.doneSp, b.totalSp)} · ${items}`;
}

/** Why the number is measured the way it is. */
export function breakdownExplanation(b: ProgressBreakdown): string {
  const coverage = fmtPct(b.estimateCoverage);
  return b.basis === "item_count"
    ? `Only ${coverage} of items are estimated, so progress counts done items.`
    : `Story-point weighted (${coverage} of items estimated). By item count: ${fmtPct(b.countProgress)}.`;
}

export function BreakdownBar({ b }: { b: ProgressBreakdown }) {
  return (
    <ProgressBar
      done={b.progress}
      inProgress={b.inProgress}
      total={1}
      label={breakdownLabel(b)}
      title={breakdownExplanation(b)}
    />
  );
}
