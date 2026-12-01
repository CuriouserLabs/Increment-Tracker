// The planner board: one lane per epic over the increment's real time axis.
// Drag a bar to move it, drag its ends to change dates, click a bar for
// exact dates; click (or drag across) an empty lane to plan that epic. The
// lane at the bottom counts the open epics in flight each day, so overlaps
// show at a glance.

import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { KeyboardEvent as ReactKeyboardEvent, PointerEvent as ReactPointerEvent } from "react";
import { useNavigate } from "react-router-dom";

import { EpicDot, epicStyle, useEpicColor } from "@/components/EpicDot";
import { fmtAmount } from "@/lib/format";
import {
  type Bar,
  type Day,
  type DragMode,
  type Span,
  type SprintColumn,
  clickSpan,
  dragSpan,
  drawSpan,
  durationLabel,
  fmtDay,
  fmtSpan,
  fromDay,
  mondays,
  overlaps,
  parallelRuns,
  sameSpan,
  spanDays,
  toDay,
} from "@/lib/plan";

interface Props {
  bars: Bar[];
  /** The days on screen. */
  range: Span;
  increment: Span;
  columns: SprintColumn[];
  today: Day;
  onChange: (bar: Bar, next: Span | null) => void;
}

interface Drag {
  key: string;
  mode: DragMode | "draw";
  pointerX: number;
  /** The bar's dates at the start; for "draw", the day pressed. */
  origin: Span;
  trackLeft: number;
  pxPerDay: number;
  span: Span;
  moved: boolean;
}

/** Pointer travel before a press counts as a drag rather than a click. */
const DRAG_SLOP_PX = 3;

export function PlanBoard({ bars, range, increment, columns, today, onChange }: Props) {
  const navigate = useNavigate();
  const colorOf = useEpicColor();
  const headRef = useRef<HTMLDivElement>(null);
  const [trackWidth, setTrackWidth] = useState(800);
  const [drag, setDrag] = useState<Drag | null>(null);
  const [editing, setEditing] = useState<string | null>(null);

  useLayoutEffect(() => {
    const el = headRef.current;
    if (!el) return;
    const measure = () => setTrackWidth(el.getBoundingClientRect().width || 800);
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const total = spanDays(range);
  const pxPerDay = trackWidth / total;
  const pct = (d: Day) => ((d - range.start) / total) * 100;
  // Drawn clipped to the visible days; dragging still works on the real dates.
  const place = (s: Span) => {
    const start = Math.max(s.start, range.start);
    const end = Math.min(s.end, range.end);
    return end < start
      ? { display: "none" }
      : { left: `${pct(start)}%`, width: `${(spanDays({ start, end }) / total) * 100}%` };
  };

  const targets = useMemo(
    () => ({
      starts: [increment.start, ...columns.map((c) => c.span.start)],
      ends: [increment.end, ...columns.map((c) => c.span.end)],
    }),
    [columns, increment],
  );

  /** What each lane shows right now, mid-drag included. */
  const shownOf = (bar: Bar): Span | null =>
    drag?.key === bar.row.epicKey && drag.moved ? drag.span : bar.current;
  const open = bars.filter((b) => b.row.statusCategory !== "done");
  const openSpans = open.map(shownOf).filter((s): s is Span => !!s);
  const runs = parallelRuns(openSpans);
  const peak = runs.reduce((m, r) => Math.max(m, r.count), 0);

  const begin = (e: ReactPointerEvent<HTMLElement>, bar: Bar, mode: Drag["mode"]) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    const track = (e.currentTarget.closest(".plan-track") as HTMLElement).getBoundingClientRect();
    const ppd = track.width / total;
    const day = range.start + Math.floor((e.clientX - track.left) / ppd);
    const origin = mode === "draw" ? { start: day, end: day } : bar.current!;
    e.currentTarget.setPointerCapture(e.pointerId);
    setEditing(null);
    setDrag({
      key: bar.row.epicKey,
      mode,
      pointerX: e.clientX,
      origin,
      trackLeft: track.left,
      pxPerDay: ppd,
      span: origin,
      moved: false,
    });
  };

  const move = (e: ReactPointerEvent<HTMLElement>) => {
    if (!drag) return;
    const dx = e.clientX - drag.pointerX;
    if (!drag.moved && Math.abs(dx) < DRAG_SLOP_PX) return;
    const free = e.altKey;
    const span =
      drag.mode === "draw"
        ? drawSpan(
            drag.origin.start,
            range.start + Math.floor((e.clientX - drag.trackLeft) / drag.pxPerDay),
            range,
            targets,
            free,
          )
        : dragSpan(drag.origin, drag.mode, Math.round(dx / drag.pxPerDay), range, targets, free);
    setDrag({ ...drag, span, moved: true });
  };

  const end = (bar: Bar) => {
    if (!drag) return;
    setDrag(null);
    if (drag.moved) onChange(bar, drag.span);
    else if (drag.mode === "draw") onChange(bar, clickSpan(drag.origin.start, columns, range));
    else setEditing(bar.row.epicKey);
  };

  const onKey = (e: ReactKeyboardEvent, bar: Bar) => {
    const s = bar.current;
    if (!s) return;
    let next: Span | null | undefined;
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      const d = e.key === "ArrowLeft" ? -1 : 1;
      next = e.shiftKey ? { start: s.start, end: Math.max(s.start, s.end + d) } : { start: s.start + d, end: s.end + d };
    } else if (e.key === "Enter") {
      setEditing(bar.row.epicKey);
    } else if ((e.key === "Delete" || e.key === "Backspace") && bar.source === "plan") {
      next = null;
    }
    if (next !== undefined) {
      e.preventDefault();
      onChange(bar, next);
    }
  };

  const weekStep = 7 * pxPerDay < 56 ? 2 : 1;
  const weeks = mondays(range).filter((_, i) => i % weekStep === 0);

  return (
    <div className="plan-board">
      <div className="plan-canvas" aria-hidden>
        {increment.start > range.start && (
          <div className="plan-outside" style={{ left: 0, width: `${pct(increment.start)}%` }} />
        )}
        {increment.end < range.end && (
          <div className="plan-outside" style={{ left: `${pct(increment.end + 1)}%`, right: 0 }} />
        )}
        {columns.map((c) => (
          <div key={c.key} className="plan-gridline" style={{ left: `${pct(c.span.start)}%` }} />
        ))}
        {today >= range.start && today <= range.end && (
          <div className="plan-today" style={{ left: `${pct(today + 0.5)}%` }} />
        )}
      </div>

      <div className="plan-head">
        <div className="plan-label faint">
          {bars.length} epic{bars.length === 1 ? "" : "s"}
        </div>
        <div className="plan-track" ref={headRef}>
          <div className="plan-sprints">
            {columns.map((c) => (
              <div
                key={c.key}
                className={`plan-sprint ${c.inJira ? "" : "projected"}`}
                style={place(c.span)}
                title={`${c.name}: ${fmtSpan(c.span)}${
                  c.inJira ? "" : " · not in Jira yet; laid out from the sprint length"
                }`}
              >
                {c.name}
              </div>
            ))}
          </div>
          <div className="plan-weeks">
            {weeks.map((d) => (
              <span key={d} style={{ left: `${pct(d)}%` }}>
                {fmtDay(d)}
              </span>
            ))}
          </div>
        </div>
      </div>

      {bars.map((bar) => {
        const { row } = bar;
        const key = row.epicKey;
        const raw = shownOf(bar);
        // A bar wholly outside the view (dates left over from an earlier
        // increment) can't be grabbed; its lane plans it afresh instead.
        const shown = raw && raw.end >= range.start && raw.start <= range.end ? raw : null;
        const offscreen = raw && !shown ? raw : null;
        const dragging = drag?.key === key && drag.moved;
        const done = row.statusCategory === "done";
        const widthPx = shown
          ? (Math.min(shown.end, range.end) - Math.max(shown.start, range.start) + 1) * pxPerDay
          : 0;
        const others = dragging && shown
          ? open.filter((b) => b.row.epicKey !== key).map(shownOf).filter((s): s is Span => !!s && overlaps(s, shown)).length
          : 0;
        const partial = !bar.jira && (row.jiraStart ?? row.jiraEnd);
        const size =
          row.totalCount === 0 && row.totalSp === 0
            ? "no estimate"
            : fmtAmount(row.basis === "story_points" ? row.totalSp : row.totalCount, row.basis);
        return (
          <div key={key} className={`plan-row ${done ? "done" : ""}`} style={epicStyle(colorOf(key))}>
            <div className="plan-label">
              <div className="plan-name" title={row.name}>
                {bar.dirty && (
                  <span className="plan-dot" title="Unsaved change">
                    ●
                  </span>
                )}
                <EpicDot epicKey={key} />
                {row.name}
              </div>
              <div className="plan-meta">
                <span className="key clickable-row" onClick={() => navigate(`/epics/${key}`)} title="Open the epic">
                  {key}
                </span>
                {row.owner && <span>{row.owner}</span>}
                <span>{size}</span>
                {done && <span className="badge done">✓ done</span>}
              </div>
            </div>
            <div
              className={`plan-track ${shown ? "" : "vacant"}`}
              onPointerDown={shown ? undefined : (e) => begin(e, bar, "draw")}
              onPointerMove={move}
              onPointerUp={() => end(bar)}
              onPointerCancel={() => setDrag(null)}
            >
              {bar.jira && shown && !sameSpan(bar.jira, shown) && (
                <div className="plan-ghost" style={place(bar.jira)} title={`In Jira: ${fmtSpan(bar.jira)}`} />
              )}
              {partial && !shown && (
                <div
                  className="plan-point"
                  style={{ left: `${pct(toDay(partial) + 0.5)}%` }}
                  title={`Jira has only one date for this epic: ${fmtDay(toDay(partial))}`}
                />
              )}
              {shown ? (
                <div
                  role="button"
                  tabIndex={0}
                  className={[
                    "plan-bar",
                    bar.source === "jira" && !dragging ? "jira" : "",
                    bar.dirty || dragging ? "dirty" : "",
                    dragging ? "dragging" : "",
                  ].join(" ")}
                  style={place(shown)}
                  title={`${fmtSpan(shown)} · ${durationLabel(shown)} · ${
                    bar.source === "jira" ? "dates from Jira" : "planned here"
                  }`}
                  aria-label={`${key}: ${fmtSpan(shown)}. Arrow keys move it, Shift with arrows changes the end, Enter edits.`}
                  onPointerDown={(e) => begin(e, bar, "move")}
                  onKeyDown={(e) => onKey(e, bar)}
                >
                  <span className="plan-handle start" onPointerDown={(e) => begin(e, bar, "start")} />
                  <span className="plan-bar-text">
                    {widthPx > 150 ? `${fmtSpan(shown)} · ${durationLabel(shown)}` : widthPx > 64 ? durationLabel(shown) : ""}
                  </span>
                  <span className="plan-handle end" onPointerDown={(e) => begin(e, bar, "end")} />
                </div>
              ) : offscreen ? (
                <span className="plan-empty-hint always">
                  {bar.source === "jira" ? "Jira says" : "Planned for"} {fmtSpan(offscreen)}, outside this increment.
                  Click a sprint to re-plan it.
                </span>
              ) : (
                <span className="plan-empty-hint">Click a sprint to plan this epic, or drag across the dates</span>
              )}
              {dragging && shown && (
                <div className="plan-tip" style={{ left: `${pct(shown.start)}%` }}>
                  {fmtSpan(shown)} · {durationLabel(shown)}
                  {!done && ` · alongside ${others} other epic${others === 1 ? "" : "s"}`}
                </div>
              )}
              {editing === key && bar.current && (
                <DateEditor
                  bar={bar}
                  span={bar.current}
                  alignRight={pct(bar.current.start) > 62}
                  anchor={pct(bar.current.start)}
                  onChange={(next) => onChange(bar, next)}
                  onClose={() => setEditing(null)}
                />
              )}
            </div>
          </div>
        );
      })}

      <div className="plan-row plan-lane">
        <div className="plan-label">
          <div className="plan-name">In parallel</div>
          <div className="plan-meta">
            {peak > 0 ? `at most ${peak} open epic${peak === 1 ? "" : "s"} at once` : "nothing planned yet"}
          </div>
        </div>
        <div className="plan-track">
          {runs.map((r) => (
            <div
              key={r.span.start}
              className={`plan-load ${r.count === peak ? "peak" : ""}`}
              style={{ ...place(r.span), height: `${(r.count / peak) * 100}%` }}
              title={`${fmtSpan(r.span)}: ${r.count} open epic${r.count === 1 ? "" : "s"} in flight`}
            >
              {spanDays(r.span) * pxPerDay >= 16 ? r.count : ""}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

interface EditorProps {
  bar: Bar;
  span: Span;
  anchor: number;
  alignRight: boolean;
  onChange: (next: Span | null) => void;
  onClose: () => void;
}

/** Exact dates for one epic, under its bar. Changes apply as you type. */
function DateEditor({ bar, span, anchor, alignRight, onChange, onClose }: EditorProps) {
  const ref = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  close.current = onClose;

  useEffect(() => {
    const onDown = (e: PointerEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) close.current();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close.current();
    };
    // Next tick, so the click that opened the editor doesn't close it.
    const t = window.setTimeout(() => document.addEventListener("pointerdown", onDown));
    window.addEventListener("keydown", onKey);
    return () => {
      window.clearTimeout(t);
      document.removeEventListener("pointerdown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  const set = (which: "start" | "end", iso: string) => {
    if (!iso) return;
    const d = toDay(iso);
    const next = which === "start" ? { start: d, end: Math.max(d, span.end) } : { start: Math.min(d, span.start), end: d };
    onChange(next);
  };

  return (
    <div
      ref={ref}
      className="plan-editor"
      style={alignRight ? { right: 8 } : { left: `${anchor}%` }}
      onPointerDown={(e) => e.stopPropagation()}
    >
      <div className="plan-editor-title">
        <span className="key">{bar.row.epicKey}</span> {bar.row.name}
      </div>
      <div className="row" style={{ gap: 8 }}>
        <label className="plan-editor-field">
          Start
          <input type="date" className="input" value={fromDay(span.start)} onChange={(e) => set("start", e.target.value)} />
        </label>
        <label className="plan-editor-field">
          End
          <input type="date" className="input" value={fromDay(span.end)} onChange={(e) => set("end", e.target.value)} />
        </label>
      </div>
      <div className="faint" style={{ marginTop: 6 }}>
        {durationLabel(span)}
        {bar.jira && !sameSpan(bar.jira, span) && ` · in Jira: ${fmtSpan(bar.jira)}`}
      </div>
      <div className="row" style={{ justifyContent: "space-between", marginTop: 10 }}>
        {bar.source === "plan" ? (
          <button
            className="btn secondary small"
            onClick={() => {
              onChange(null);
              onClose();
            }}
          >
            {bar.jira ? "Use Jira's dates" : "Remove from plan"}
          </button>
        ) : (
          <span />
        )}
        <button className="btn small" onClick={onClose}>
          Done
        </button>
      </div>
    </div>
  );
}
