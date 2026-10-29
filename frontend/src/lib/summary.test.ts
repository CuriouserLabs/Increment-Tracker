import { describe, expect, it } from "vitest";

import type { DashboardData, EpicListRow } from "@/api/types";
import { buildSummary } from "./summary";

const row = (key: string, name: string, status: "off_track" | "at_risk" | "on_track", remaining: number) =>
  ({
    epic: { key, name },
    delivery: { status, remaining, basis: "story_points" },
  }) as unknown as EpicListRow;

const dashboard = {
  increment: { name: "Increment 25", startDate: "2026-09-07", endDate: "2026-11-27" },
  kpis: {
    basis: "story_points",
    progress: 0.5,
    doneSp: 80,
    totalSp: 160,
    baselineSp: 150,
    scopeAddedSp: 15,
    scopeRemovedSp: 5,
    sprintWorkCount: 40,
    unplannedShare: 0.2,
  },
  forecast: { p85ShareAtEnd: 0.7, p50ShareAtEnd: 0.8, p50Finish: "2026-12-14" },
  epics: [row("PAY-1", "Refunds", "at_risk", 20), row("PAY-2", "Reports", "off_track", 30), row("PAY-3", "Tokens", "on_track", 5)],
} as unknown as DashboardData;

describe("buildSummary", () => {
  it("leads with progress and forecast, then names the risky epics", () => {
    const lines = buildSummary(dashboard).split("\n");
    expect(lines[0]).toMatch(/^Increment 25 \(Sep 7 → Nov 27\): status /);
    expect(lines.slice(1)).toEqual([
      "• Progress: 50% (80/160 SP)",
      "• Forecast: 70% done by Nov 27 (85% likely; median 80%, everything ~Dec 14)",
      "• Scope: +15 / −5 SP since the start (150 SP)",
      "• Unplanned work: 20% of the sprints",
      "Off track: PAY-2 Reports (30 SP left)",
      "At risk: PAY-1 Refunds (20 SP left)",
    ]);
  });
});
