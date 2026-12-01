// Planner geometry and draft state — presentation only. Dates are whole
// days (UTC day numbers) so dragging never meets a time zone; a span's end
// is inclusive, the way Jira's "Target end" is the last working day.

import type { PlanEdit, PlanRow, PlanSprint } from "@/api/types";

export type Day = number;

/** An epic's dates, both ends inclusive. */
export interface Span {
  start: Day;
  end: Day;
}

/** A planner edit not saved yet: new dates, or `null` = take off the plan. */
export type DraftDates = { start: string; end: string } | null;

const DAY_MS = 86_400_000;
/** Days shown either side of the increment. */
const PAD_DAYS = 7;
/** How far an epic's dates may stretch the view beyond the increment. */
const MAX_EXTRA_DAYS = 21;
/** Dropping an edge this close to a sprint boundary lands on it (covers weekends). */
export const SNAP_DAYS = 2;
/** A bar planned by a click outside any sprint. */
export const DEFAULT_SPAN_DAYS = 14;

export function toDay(iso: string): Day {
  const [y, m, d] = iso.slice(0, 10).split("-").map(Number);
  return Math.round(Date.UTC(y, m - 1, d) / DAY_MS);
}

export function fromDay(day: Day): string {
  return new Date(day * DAY_MS).toISOString().slice(0, 10);
}

export function todayDay(now = new Date()): Day {
  return Math.round(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()) / DAY_MS);
}

/** "Sep 14" */
export function fmtDay(day: Day): string {
  return new Date(day * DAY_MS).toLocaleDateString(undefined, { month: "short", day: "numeric", timeZone: "UTC" });
}

export function fmtSpan(s: Span): string {
  return `${fmtDay(s.start)} → ${fmtDay(s.end)}`;
}

export function spanDays(s: Span): number {
  return s.end - s.start + 1;
}

/** "3 days", "2 weeks", "1½ weeks". Monday to Friday two weeks later counts as 2 weeks. */
export function durationLabel(s: Span): string {
  const days = spanDays(s);
  if (days < 7) return `${days} day${days === 1 ? "" : "s"}`;
  const weeks = Math.round(days / 7);
  if (Math.abs(weeks * 7 - days) <= 2) return `${weeks} week${weeks === 1 ? "" : "s"}`;
  return `${Math.floor(Math.round(days / 3.5) / 2)}½ weeks`;
}

export function sameSpan(a: Span | null, b: Span | null): boolean {
  return a === b || (!!a && !!b && a.start === b.start && a.end === b.end);
}

function span(start: string | null, end: string | null): Span | null {
  return start && end ? { start: toDay(start), end: toDay(end) } : null;
}

/** The days on screen: the increment, padded, stretched to fit the epics' dates up to a limit. */
export function visibleRange(incrementStart: string, incrementEnd: string, spans: Span[]): Span {
  const s = toDay(incrementStart);
  const e = toDay(incrementEnd);
  let start = s - PAD_DAYS;
  let end = e + PAD_DAYS;
  for (const x of spans) {
    start = Math.min(start, x.start - 2);
    end = Math.max(end, x.end + 2);
  }
  return { start: Math.max(start, s - MAX_EXTRA_DAYS), end: Math.min(end, e + MAX_EXTRA_DAYS) };
}

/** Mondays in the range, for the week ticks. 1970-01-05 (day 4) was a Monday. */
export function mondays(range: Span): Day[] {
  const first = range.start + ((((4 - range.start) % 7) + 7) % 7);
  const out: Day[] = [];
  for (let d = first; d <= range.end; d += 7) out.push(d);
  return out;
}

export interface SprintColumn {
  key: string;
  name: string;
  span: Span;
  /** False for a sprint Jira doesn't have yet, laid out from the cadence. */
  inJira: boolean;
}

/** Saturday or Sunday (1970-01-01, day 0, was a Thursday). */
function isWeekend(day: Day): boolean {
  const weekday = (((day + 4) % 7) + 7) % 7; // 0 = Sunday
  return weekday === 0 || weekday === 6;
}

/**
 * The sprints as day spans. Jira often ends a sprint on the day the next one
 * starts; the column ends the day before, and on the Friday when that's a
 * weekend, so planning an epic "for a sprint" gives working dates and
 * back-to-back sprints don't overlap.
 */
export function sprintColumns(sprints: PlanSprint[]): SprintColumn[] {
  const cols = sprints
    .map((s) => ({
      key: `${s.name}|${s.startDate}`,
      name: s.name,
      span: { start: toDay(s.startDate), end: toDay(s.endDate) },
      inJira: s.inJira,
    }))
    .sort((a, b) => a.span.start - b.span.start);
  return cols
    .map((c, i) => {
      let end = c.span.end;
      if (cols.some((n, j) => j !== i && n.span.start === end && n.span.start > c.span.start)) end -= 1;
      while (isWeekend(end) && end - 2 > c.span.start) end -= 1;
      return { ...c, span: { start: c.span.start, end } };
    })
    .filter((c) => c.span.end >= c.span.start);
}

/** The nearest of `targets` within SNAP_DAYS of `day`. */
function nearest(day: Day, targets: Day[]): Day | null {
  let best: Day | null = null;
  for (const t of targets) {
    if (Math.abs(t - day) <= SNAP_DAYS && (best === null || Math.abs(t - day) < Math.abs(best - day))) best = t;
  }
  return best;
}

/** `day` moved onto the nearest of `targets` within SNAP_DAYS, if any. */
export function snap(day: Day, targets: Day[]): Day {
  return nearest(day, targets) ?? day;
}

export interface SnapTargets {
  starts: Day[];
  ends: Day[];
}

export type DragMode = "move" | "start" | "end";

/**
 * `origin` dragged by `delta` days. Edges snap to sprint boundaries unless
 * `free`; nothing is pushed further out of the visible range than it was.
 */
export function dragSpan(origin: Span, mode: DragMode, delta: number, range: Span, targets: SnapTargets, free: boolean): Span {
  if (mode === "move") {
    let d = delta;
    if (!free) {
      // Land whichever edge is nearer a boundary on it; leave it if one already is.
      const s = nearest(origin.start + d, targets.starts);
      const e = nearest(origin.end + d, targets.ends);
      const nudges = [s === null ? null : s - (origin.start + d), e === null ? null : e - (origin.end + d)].filter(
        (n): n is number => n !== null,
      );
      if (nudges.length > 0 && !nudges.includes(0)) {
        d += nudges.reduce((a, b) => (Math.abs(b) < Math.abs(a) ? b : a));
      }
    }
    const min = Math.min(0, range.start - origin.start);
    const max = Math.max(0, range.end - origin.end);
    d = Math.max(min, Math.min(max, d));
    return { start: origin.start + d, end: origin.end + d };
  }
  if (mode === "start") {
    let start = origin.start + delta;
    if (!free) start = snap(start, targets.starts);
    start = Math.max(Math.min(range.start, origin.start), Math.min(origin.end, start));
    return { start, end: origin.end };
  }
  let end = origin.end + delta;
  if (!free) end = snap(end, targets.ends);
  end = Math.min(Math.max(range.end, origin.end), Math.max(origin.start, end));
  return { start: origin.start, end };
}

/** A span drawn from `anchor` to `day`, edges snapped. */
export function drawSpan(anchor: Day, day: Day, range: Span, targets: SnapTargets, free: boolean): Span {
  let start = Math.min(anchor, day);
  let end = Math.max(anchor, day);
  if (!free) {
    start = snap(start, targets.starts);
    end = Math.max(start, snap(end, targets.ends));
  }
  return { start: Math.max(range.start, start), end: Math.min(range.end, end) };
}

/** The span a click on `day` plans: the sprint under it, else two weeks from it. */
export function clickSpan(day: Day, columns: SprintColumn[], range: Span): Span {
  const col = columns.find((c) => c.span.start <= day && day <= c.span.end);
  if (col) return col.span;
  return { start: day, end: Math.min(range.end, day + DEFAULT_SPAN_DAYS - 1) };
}

export function overlaps(a: Span, b: Span): boolean {
  return a.start <= b.end && b.start <= a.end;
}

/** Runs of days with the same number of epics in flight (count > 0). */
export function parallelRuns(spans: Span[]): { span: Span; count: number }[] {
  if (spans.length === 0) return [];
  const delta = new Map<Day, number>();
  for (const s of spans) {
    delta.set(s.start, (delta.get(s.start) ?? 0) + 1);
    delta.set(s.end + 1, (delta.get(s.end + 1) ?? 0) - 1);
  }
  const days = [...delta.keys()].sort((a, b) => a - b);
  const runs: { span: Span; count: number }[] = [];
  let count = 0;
  for (let i = 0; i < days.length - 1; i++) {
    count += delta.get(days[i])!;
    if (count > 0) runs.push({ span: { start: days[i], end: days[i + 1] - 1 }, count });
  }
  return runs;
}

/** One planner row as drawn: what's saved, and what's on screen with the draft applied. */
export interface Bar {
  row: PlanRow;
  /** Jira's dates, when it has both. */
  jira: Span | null;
  /** What the app uses now: the saved plan, else Jira's dates. */
  saved: Span | null;
  savedFromPlan: boolean;
  /** On screen. */
  current: Span | null;
  source: "plan" | "jira" | "none";
  /** Differs from what's saved. */
  dirty: boolean;
}

export function toBar(row: PlanRow, draft: DraftDates | undefined): Bar {
  const jira = span(row.jiraStart, row.jiraEnd);
  const plan = span(row.planStart, row.planEnd);
  const saved = plan ?? jira;
  let current: Span | null;
  let source: Bar["source"];
  if (draft === undefined) {
    current = saved;
    source = plan ? "plan" : jira ? "jira" : "none";
  } else if (draft === null) {
    current = jira;
    source = jira ? "jira" : "none";
  } else {
    current = { start: toDay(draft.start), end: toDay(draft.end) };
    source = "plan";
  }
  const dirty = draft !== undefined && (!sameSpan(current, saved) || (draft === null && !!plan));
  return { row, jira, saved, savedFromPlan: !!plan, current, source, dirty };
}

/**
 * The draft entry for putting `next` on screen for a bar: `undefined` when
 * that's what's saved already (no edit), `null` to fall back to Jira.
 */
export function draftFor(bar: Bar, next: Span | null): DraftDates | undefined {
  if (next === null) return bar.savedFromPlan ? null : undefined;
  if (sameSpan(next, bar.saved)) return undefined;
  return { start: fromDay(next.start), end: fromDay(next.end) };
}

export function toEdits(draft: Record<string, DraftDates>): PlanEdit[] {
  return Object.entries(draft).map(([epicKey, d]) => ({
    epicKey,
    startDate: d?.start ?? null,
    endDate: d?.end ?? null,
  }));
}
