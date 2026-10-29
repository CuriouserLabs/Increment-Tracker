import { describe, expect, it } from "vitest";

import { fmtAmount, fmtProgress, fmtSigned, fmtSp, timeAgo, timeFraction } from "./format";
import { jqlSearchUrl, MAX_JQL_KEYS } from "./jira";

describe("format helpers", () => {
  it("pairs percentage with its fraction", () => {
    expect(fmtProgress(210, 362)).toBe("58% — 210/362 SP");
    expect(fmtProgress(0, 0)).toBe("0% — 0/0 SP");
  });

  it("trims whole story points, keeps halves", () => {
    expect(fmtSp(8)).toBe("8");
    expect(fmtSp(2.5)).toBe("2.5");
  });

  it("computes clamped time fractions", () => {
    expect(timeFraction("2026-01-01", "2026-01-11", "2026-01-06")).toBeCloseTo(0.5);
    expect(timeFraction("2026-01-01", "2026-01-11", "2025-12-01")).toBe(0);
    expect(timeFraction("2026-01-01", "2026-01-11", "2026-02-01")).toBe(1);
  });

  it("signs story-point deltas", () => {
    expect(fmtSigned(3)).toBe("+3");
    expect(fmtSigned(-2.5)).toBe("−2.5");
    expect(fmtSigned(0)).toBe("0");
  });

  it("names the unit of an amount", () => {
    expect(fmtAmount(12.5, "story_points")).toBe("12.5 SP");
    expect(fmtAmount(1, "item_count")).toBe("1 item");
    expect(fmtAmount(3, "item_count")).toBe("3 items");
  });

  it("builds a Jira search for a list of keys, capped", () => {
    const url = jqlSearchUrl("https://jira.example.com/", ["A-1", "A-2"]);
    expect(url).toBe(
      "https://jira.example.com/issues/?jql=" + encodeURIComponent("key in (A-1, A-2) ORDER BY Rank"),
    );
    const many = Array.from({ length: MAX_JQL_KEYS + 5 }, (_, n) => `A-${n}`);
    expect(decodeURIComponent(jqlSearchUrl("https://j", many))).not.toContain(`A-${MAX_JQL_KEYS}`);
  });

  it("reports never for missing timestamps", () => {
    expect(timeAgo(null)).toBe("never");
  });
});
