import { describe, expect, it } from "vitest";

import type { PlanRow } from "@/api/types";
import {
  type Span,
  clickSpan,
  dragSpan,
  draftFor,
  drawSpan,
  durationLabel,
  fromDay,
  mondays,
  parallelRuns,
  sprintColumns,
  toBar,
  toDay,
  toEdits,
  visibleRange,
} from "./plan";

const d = toDay;
const span = (a: string, b: string): Span => ({ start: d(a), end: d(b) });
const iso = (s: Span) => [fromDay(s.start), fromDay(s.end)];

// Two-week sprints, Monday to Friday, from Sep 14.
const sprints = [span("2026-09-14", "2026-09-25"), span("2026-09-28", "2026-10-09"), span("2026-10-12", "2026-10-23")];
const targets = { starts: sprints.map((s) => s.start), ends: sprints.map((s) => s.end) };
const range = span("2026-09-07", "2026-11-30");

const row = (patch: Partial<PlanRow>): PlanRow => ({
  epicKey: "CA-1",
  name: "Epic",
  owner: null,
  statusCategory: "in_progress",
  jiraStart: null,
  jiraEnd: null,
  planStart: null,
  planEnd: null,
  basis: "story_points",
  totalSp: 0,
  totalCount: 0,
  progress: 0,
  ...patch,
});

describe("days", () => {
  it("round-trips dates without time-zone drift", () => {
    expect(fromDay(d("2026-09-14"))).toBe("2026-09-14");
    expect(fromDay(d("2026-09-14T06:00:00.000Z"))).toBe("2026-09-14");
    expect(d("2026-09-15") - d("2026-09-14")).toBe(1);
  });

  it("finds the Mondays in a range", () => {
    expect(mondays(span("2026-09-10", "2026-09-30")).map(fromDay)).toEqual(["2026-09-14", "2026-09-21", "2026-09-28"]);
  });

  it("labels durations the way a team says them", () => {
    expect(durationLabel(span("2026-09-14", "2026-09-16"))).toBe("3 days");
    expect(durationLabel(span("2026-09-14", "2026-09-25"))).toBe("2 weeks"); // Mon → Fri, two sprints weeks
    expect(durationLabel(span("2026-09-14", "2026-10-09"))).toBe("4 weeks");
    expect(durationLabel(span("2026-09-14", "2026-09-23"))).toBe("1½ weeks");
  });
});

describe("sprintColumns", () => {
  const sprint = (id: number, start: string, end: string) => ({ name: `S${id}`, startDate: start, endDate: end, inJira: true });

  it("ends back-to-back sprints on the last working day before the next one", () => {
    // Jira: each sprint ends the Monday the next one starts.
    const cols = sprintColumns([
      sprint(2, "2026-09-28T13:29:00+00:00", "2026-10-12T13:29:00+00:00"),
      sprint(1, "2026-09-14T13:29:00+00:00", "2026-09-28T13:29:00+00:00"),
    ]);
    expect(cols.map((c) => [c.name, ...iso(c.span)])).toEqual([
      ["S1", "2026-09-14", "2026-09-25"],
      ["S2", "2026-09-28", "2026-10-12"], // last sprint: nothing after it
    ]);
  });

  it("keeps a sprint that ends on a weekday as it is", () => {
    const cols = sprintColumns([sprint(1, "2026-09-14T08:00:00Z", "2026-09-25T16:00:00Z")]);
    expect(iso(cols[0].span)).toEqual(["2026-09-14", "2026-09-25"]);
  });
});

describe("visibleRange", () => {
  it("pads the increment and stretches to fit epics, within a limit", () => {
    expect(iso(visibleRange("2026-09-14", "2026-11-23", []))).toEqual(["2026-09-07", "2026-11-30"]);
    const early = visibleRange("2026-09-14", "2026-11-23", [span("2026-09-01", "2026-09-20")]);
    expect(fromDay(early.start)).toBe("2026-08-30");
    const ancient = visibleRange("2026-09-14", "2026-11-23", [span("2026-01-01", "2026-09-20")]);
    expect(fromDay(ancient.start)).toBe("2026-08-24");
  });
});

describe("dragging", () => {
  const bar = span("2026-09-14", "2026-09-25");

  it("moves by whole days and lands near-boundaries on the sprint", () => {
    // 13 days right puts the start on Sun Sep 27: snaps to Mon Sep 28.
    expect(iso(dragSpan(bar, "move", 13, range, targets, false))).toEqual(["2026-09-28", "2026-10-09"]);
    // Alt held: no snapping.
    expect(iso(dragSpan(bar, "move", 13, range, targets, true))).toEqual(["2026-09-27", "2026-10-08"]);
    // Far from any boundary: exactly where dropped.
    expect(iso(dragSpan(bar, "move", 3, range, targets, false))).toEqual(["2026-09-17", "2026-09-28"]);
  });

  it("stretches and shrinks from either end, never past the other end", () => {
    expect(iso(dragSpan(bar, "end", 15, range, targets, false))).toEqual(["2026-09-14", "2026-10-09"]);
    expect(iso(dragSpan(bar, "start", 30, range, targets, true))).toEqual(["2026-09-25", "2026-09-25"]);
    expect(iso(dragSpan(bar, "end", -30, range, targets, true))).toEqual(["2026-09-14", "2026-09-14"]);
  });

  it("stays inside the visible days", () => {
    expect(iso(dragSpan(bar, "move", -60, range, targets, true))).toEqual(["2026-09-07", "2026-09-18"]);
    expect(iso(dragSpan(bar, "end", 200, range, targets, true))).toEqual(["2026-09-14", "2026-11-30"]);
  });

  it("doesn't pull a bar that starts before the view further out", () => {
    const old = span("2026-08-01", "2026-09-20");
    expect(iso(dragSpan(old, "move", -5, range, targets, true))).toEqual(iso(old));
    expect(iso(dragSpan(old, "move", 7, range, targets, true))).toEqual(["2026-08-08", "2026-09-27"]);
  });

  it("draws a span either way and plans a clicked sprint", () => {
    expect(iso(drawSpan(d("2026-10-01"), d("2026-09-15"), range, targets, false))).toEqual(["2026-09-14", "2026-10-01"]);
    expect(iso(clickSpan(d("2026-09-30"), sprints.map((s, i) => ({ key: `${i}`, name: `S${i}`, span: s, inJira: true })), range))).toEqual([
      "2026-09-28",
      "2026-10-09",
    ]);
    expect(iso(clickSpan(d("2026-11-02"), [], range))).toEqual(["2026-11-02", "2026-11-15"]);
  });
});

describe("parallelRuns", () => {
  it("counts epics in flight per run of days", () => {
    const runs = parallelRuns([span("2026-09-14", "2026-09-25"), span("2026-09-21", "2026-10-02")]);
    expect(runs.map((r) => [...iso(r.span), r.count])).toEqual([
      ["2026-09-14", "2026-09-20", 1],
      ["2026-09-21", "2026-09-25", 2],
      ["2026-09-26", "2026-10-02", 1],
    ]);
    expect(parallelRuns([])).toEqual([]);
  });
});

describe("bars and drafts", () => {
  it("shows the saved plan over Jira's dates", () => {
    const b = toBar(row({ jiraStart: "2026-07-13", jiraEnd: "2026-09-07", planStart: "2026-09-14", planEnd: "2026-10-09" }), undefined);
    expect(b.source).toBe("plan");
    expect(iso(b.current!)).toEqual(["2026-09-14", "2026-10-09"]);
    expect(b.dirty).toBe(false);
  });

  it("needs both of Jira's dates to draw a bar", () => {
    const b = toBar(row({ jiraEnd: "2026-09-07" }), undefined);
    expect([b.source, b.current]).toEqual(["none", null]);
  });

  it("records an edit only when it changes what's saved", () => {
    const jiraOnly = toBar(row({ jiraStart: "2026-09-14", jiraEnd: "2026-09-25" }), undefined);
    expect(draftFor(jiraOnly, span("2026-09-14", "2026-09-25"))).toBeUndefined();
    expect(draftFor(jiraOnly, span("2026-09-28", "2026-10-09"))).toEqual({ start: "2026-09-28", end: "2026-10-09" });
    // Removing a plan that doesn't exist is no edit; removing a saved one is.
    expect(draftFor(jiraOnly, null)).toBeUndefined();
    const planned = toBar(row({ planStart: "2026-09-14", planEnd: "2026-09-25" }), undefined);
    expect(draftFor(planned, null)).toBeNull();
  });

  it("falls back to Jira's dates when the plan is removed", () => {
    const r = row({ jiraStart: "2026-07-13", jiraEnd: "2026-09-07", planStart: "2026-09-14", planEnd: "2026-10-09" });
    const b = toBar(r, null);
    expect([b.source, b.dirty, iso(b.current!)]).toEqual(["jira", true, ["2026-07-13", "2026-09-07"]]);
  });

  it("turns drafts into save edits", () => {
    expect(toEdits({ "CA-1": { start: "2026-09-14", end: "2026-09-25" }, "CA-2": null })).toEqual([
      { epicKey: "CA-1", startDate: "2026-09-14", endDate: "2026-09-25" },
      { epicKey: "CA-2", startDate: null, endDate: null },
    ]);
  });
});
