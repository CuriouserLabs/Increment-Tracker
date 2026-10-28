// Render tests for the shared badge/progress vocabulary.

import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { ProgressBreakdown } from "@/api/types";
import { Badge } from "./Badge";
import { BreakdownBar, ProgressBar } from "./ProgressBar";

const breakdown = (patch: Partial<ProgressBreakdown>): ProgressBreakdown => ({
  totalSp: 0,
  doneSp: 0,
  inProgressSp: 0,
  notStartedSp: 0,
  blockedSp: 0,
  descopedSp: 0,
  progress: 0,
  inProgress: 0,
  basis: "story_points",
  spProgress: 0,
  countProgress: 0,
  totalCount: 0,
  doneCount: 0,
  inProgressCount: 0,
  unestimatedCount: 0,
  estimateCoverage: 1,
  imputedSp: 0,
  ...patch,
});

describe("Badge", () => {
  it("renders the spill badge with a count", () => {
    render(<Badge kind="spill" count={3} />);
    expect(screen.getByText(/spilled ×3/)).toBeTruthy();
  });

  it("omits the count when it is one", () => {
    render(<Badge kind="spill" count={1} />);
    expect(screen.getByText(/^⮔spilled$/)).toBeTruthy();
  });
});

describe("ProgressBar", () => {
  it("shows the percentage paired with the SP fraction", () => {
    render(<ProgressBar done={5} inProgress={3} total={10} />);
    expect(screen.getByText("50% — 5/10 SP")).toBeTruthy();
  });

  it("handles a zero denominator without NaN", () => {
    render(<ProgressBar done={0} total={0} />);
    expect(screen.getByText("0% — 0/0 SP")).toBeTruthy();
  });
});

describe("BreakdownBar", () => {
  it("pairs the SP fraction with the item count", () => {
    const b = breakdown({ totalSp: 10, doneSp: 5, progress: 0.5, totalCount: 4, doneCount: 1 });
    render(<BreakdownBar b={b} />);
    expect(screen.getByText("50% — 5/10 SP · 1/4 items")).toBeTruthy();
  });

  it("counts items when estimates are too sparse", () => {
    const b = breakdown({
      basis: "item_count",
      progress: 0.75,
      totalCount: 4,
      doneCount: 3,
      estimateCoverage: 0.25,
    });
    render(<BreakdownBar b={b} />);
    expect(screen.getByText("75% — 3/4 items")).toBeTruthy();
    expect(screen.getByTitle(/Only 25% of items are estimated/)).toBeTruthy();
  });
});
