# Increment Tracker: Review Findings & Improvement Plan

*Reviewed: 2026-10-29 · Branch `development` @ `af46e3d` (same code as `main` @ `72aae31`)*

This review covers two reported problems: some issues the team works on in a sprint
are missing, and epic progress is sometimes wrong. It also covers how much the current
visualizations are worth to a Product Owner (PO), and how to make the tool easier to
use and configure. Every bug marked **(verified)** was reproduced with a throwaway unit
test against the current code (see [Appendix A](#appendix-a--verification)).

---

## 0. Summary

**Why issues go missing from sprints.** The app never asks Jira "what is in this
sprint?". It only fetches **child issues of the epics matched by the increment JQL**.
It does not fetch bugs or tasks with no epic, work under epics outside the JQL
(support, BAU, tech debt, or an epic missing the fixVersion), or sub-tasks. On top of
that, five bugs hide or drop issues the app *did* fetch:

- Epics are keyed only by `key` in SQLite, so an epic that belongs to two increments
  moves to whichever increment was synced last.
- The child query hard-codes `"Epic Link"`.
- Issues whose epic can't be resolved are dropped silently.
- The sprint-name regex filter can hide whole sprints.
- The epic detail "group by sprint" view leaves out issues whose current sprint was
  filtered away.

**Why epic progress is "sometimes" wrong.** Three screens compute epic progress three
different ways. The Home Gantt falls back to the epic's own status, while the Epics
table, the epic detail page and the increment KPI don't. Other causes:

- Unestimated or 0-SP children make an epic read 0% even when all its work is done.
- Only one Story Points field is read.
- Resolutions like "Won't Fix", "Rejected" and "Cancelled" count as *delivered*.
- Carried-over and removed epics get their children reassigned or deleted on re-sync.

**Visualizations.** The burn-up and the insights are the most valuable, but both have
logic bugs. The Gantt doesn't line up with its own sprint header, and with most epics
lacking dates it turns into a list of full-width bars. The sprint completion chart
double-counts work. The "Scope change" KPI is wrong. What a PO actually needs is
missing: a **forecast** ("will we make it?"), **scope change against a baseline**,
**planned vs unplanned work**, **say/do reliability**, **blockers and ageing work**, and
**what changed**.

**Plan.** Five steps: (1) data integrity and sync completeness, (2) one progress engine
and a configurable definition of "done", (3) the complete sprint picture plus a
baseline, (4) a dashboard redesigned for the PO, (5) configuration and usability. See
[§8](#8-implementation-plan-5-steps).

---

## 1. Repository sync (done before the review)

- `git fetch --all --prune`: local `main` fast-forwarded `e3b4a5c → 72aae31` (3 commits).
  `development` was already up to date with `origin/development`.
- The remote branch `claude/issue-1-4v0olj` has been deleted on GitHub. The local copy
  remains and is already merged, so it's safe to delete.
- `src-tauri/Cargo.toml` shows as modified, but only its line endings differ (no content
  change).

---

## 2. What the tool is trying to achieve

The tool is a Tauri desktop app (Rust backend + React UI) for teams that plan in roughly
3-month **increments** of about 6 two-week sprints. It answers one question: *"How are we
doing on the epics we committed to in this increment?"*

```
Increment JQL ──► epics ──► child issues ("Epic Link"/parent in (...), + changelog)
                                  │
                                  ├─► Sprint field ──► sprints (+ Agile API for dates)
                                  └─► changelog ──► status events, sprint-added times
                                                     │
                       SQLite cache ◄────────────────┘   (replaced wholesale per sync)
                            │
        Rust domain (progress / spillover / insights / chart series)
                            │
       React: Home (KPIs, insights, Gantt, burn-up, sprint bars) · Epics · Sprints · Spillover · Settings
```

Progress is **binary and SP-weighted**: done SP ÷ total SP, with no partial credit.
Unestimated issues are given their epic's median estimate. "Won't Do", "Duplicate" and
"Cannot Reproduce" are treated as descoped. Spillover is derived from the Sprint field
history and the changelog.

---

## 3. Problem A: issues missing from a sprint

| # | Root cause | Where | Effect |
|---|---|---|---|
| **A1** | **Data scope by design.** The app fetches only children of the epics returned by the increment JQL. It never queries `sprint in (...)`. | [sync.rs:98-128](../src-tauri/src/commands/sync.rs#L98-L128) | Bugs and tasks with no epic, children of epics outside the JQL (support, BAU, tech debt, epics missing the fixVersion), and **sub-tasks** never appear. Sprint commitment, done SP, velocity and throughput are all understated. **This is the main cause.** |
| **A2** | **Epic rows are shared across increments (verified).** `epics.key` is the primary key, and the upsert rewrites `increment_id`. | [db.rs:41-52](../src-tauri/src/store/db.rs#L41-L52), [cache.rs:121-139](../src-tauri/src/store/cache.rs#L121-L139) | A carried-over epic (fixVersion 24 *and* 25) belongs to whichever increment was synced **last**. It disappears, with all its children, from the other increment. This explains why things go missing only *sometimes*. |
| **A3** | **Re-parented issues abort the sync (verified).** `issues.key` is the primary key and the insert is a plain `INSERT`. | [db.rs:53-71](../src-tauri/src/store/db.rs#L53-L71), [cache.rs:157-181](../src-tauri/src/store/cache.rs#L157-L181) | If an issue moves from an epic in increment X to an epic in increment Y, syncing Y fails with `UNIQUE constraint failed`. The user keeps seeing stale data. |
| **A4** | **The child query ignores the mapped field.** Whenever *any* epic-link field is mapped, the clause is hard-coded to `"Epic Link" in (...)`. Discovery may also pick `Parent Link`, which in Advanced Roadmaps is epic → initiative. Issues whose epic can't be resolved are then **dropped silently** (`continue`). | [sync.rs:111-125](../src-tauri/src/commands/sync.rs#L111-L125), [sync.rs:192-203](../src-tauri/src/commands/sync.rs#L192-L203), [fields.rs:29](../src-tauri/src/jira/fields.rs#L29) | Projects that link children through `parent` (Cloud team-managed, mixed project sets) return partial or empty child lists. A custom template that matches sub-tasks loses them silently. |
| **A5** | **The sprint-name filter hides whole sprints.** It keeps only sprints whose parsed increment number equals the *most common* number among sprints overlapping the window. The default regex matches any `N:M` in a name. | [sprint_naming.rs:85-140](../src-tauri/src/domain/sprint_naming.rs#L85-L140), [queries.rs:34-40](../src-tauri/src/commands/queries.rs#L34-L40) | When several teams or boards number increments differently, or a sprint name contains something like `10:30`, those sprints vanish from the Sprints page, the Gantt header, the burn-up, the sprint chart and the insights. |
| **A6** | **Epic detail "group by sprint" drops issues.** Groups exist only for sprints that survive the filter, plus "No sprint". `current_sprint_id` also prefers the latest *closed* sprint over a *future* one, because `None` start dates sort first **(verified)**. | [EpicDetailPage.tsx:34-40](../frontend/src/features/epics/EpicDetailPage.tsx#L34-L40), [mapper.rs:353-358](../src-tauri/src/domain/mapper.rs#L353-L358), [mapper.rs:396-406](../src-tauri/src/domain/mapper.rs#L396-L406) | An issue that spilled from an old-increment sprint (e.g. `24:6`) into a future sprint appears in **no group**, so it is invisible on the epic page. |
| **A7** | **Sprints exist only if a fetched issue references them.** | [cache.rs:347-355](../src-tauri/src/store/cache.rs#L347-L355) | A sprint that holds only unplanned work never appears. |
| **A8** | **Changelog truncation isn't handled.** The DTO has no `total`/`maxResults`, and the follow-up `/issue/{key}/changelog` call promised in the spec isn't implemented. | [dto.rs:82-86](../src-tauri/src/jira/dto.rs#L82-L86), [search.rs](../src-tauri/src/jira/search.rs) | On Jira Cloud the changelog embedded in search results is capped, so long-lived issues (exactly the spilled ones) lose early sprint and status history. Committed vs added and spill counts become wrong. |

---

## 4. Problem B: incorrect epic progress (sometimes)

| # | Root cause | Where | Effect |
|---|---|---|---|
| **B1** | **Three different formulas (verified).** Only the Gantt falls back to the epic's own SP and status when an epic has no fetched children. The Epics table, the epic detail page and the increment KPI use only the children. | [timeline.rs:34-51](../src-tauri/src/domain/timeline.rs#L34-L51) vs [queries.rs:242-250](../src-tauri/src/commands/queries.rs#L242-L250), [queries.rs:143-148](../src-tauri/src/commands/queries.rs#L143-L148), [queries.rs:60](../src-tauri/src/commands/queries.rs#L60) | The same epic shows **100% on Home and 0% on Epics**. Childless epics are left out of the increment total entirely. |
| **B2** | **Unestimated or 0-SP work (verified).** If no child of an epic is estimated, `effective_sp = 0`, so the epic reads 0% even when every item is Done. When only a few children are estimated, every unestimated task inherits their median: nine small tasks next to one 13-SP story become 117 SP. | [progress.rs:32-108](../src-tauri/src/domain/progress.rs#L32-L108) | Epics made of bugs or tasks read 0%. The percentage jumps whenever someone estimates (or clears) a single story. |
| **B3** | **Only one Story Points field is read.** Discovery takes the first of "Story Points" / "Story point estimate". | [fields.rs:28](../src-tauri/src/jira/fields.rs#L28), [fields.rs:46-56](../src-tauri/src/jira/fields.rs#L46-L56) | On Cloud, company-managed projects use one field and team-managed projects use the other, and Data Center instances can have several. Issues in "the other" projects look unestimated, which feeds into B2. Wrong only for *some* epics. |
| **B4** | **Descoping resolutions are hard-coded (verified):** `won't do`, `duplicate`, `cannot reproduce`. | [model.rs:149](../src-tauri/src/domain/model.rs#L149) | "Won't Fix" (the Data Center default), "Rejected", "Cancelled", "Declined", "Obsolete" and "Not a Bug" count as **delivered**, which inflates progress. |
| **B5** | **Collisions and removed epics.** A2 and A3 apply here too. On top of that, a removed-from-plan epic's children are deleted on the next sync and never fetched again **(verified)**. | [cache.rs:141-155](../src-tauri/src/store/cache.rs#L141-L155) | Removed epics show 0%. Shared epics show different numbers depending on which increment synced last. |
| **B6** | **Carried-over epics mix in older work.** Their done SP from earlier increments counts toward this increment's progress, pace and burn-up. `carried_from` is set to *any* other fixVersion. | [mapper.rs:237-246](../src-tauri/src/domain/mapper.rs#L237-L246), [timeline.rs:98-104](../src-tauri/src/domain/timeline.rs#L98-L104) | Increment progress is overstated. Release versions, or even a *future* increment, show up as "carried from". |
| **B7** | **The epic's own Jira status is ignored when it has children.** | [progress.rs:75-108](../src-tauri/src/domain/progress.rs#L75-L108) | An epic closed in Jira but with open leftover stories shows less than 100%, and an epic whose children are all done but which is still open shows 100%. Neither case is flagged. |
| **B8** | **Partial child fetch** (A4). | – | Progress is computed on a subset of the epic's work. |

> **Perception note:** the binary model gives in-progress work 0% credit by design. Make
> that visible: show a tooltip with the formula, and show the item-count percentage next
> to the SP percentage.

---

## 5. Other correctness issues found

- **Spillover is measured at the planned end date, not when the sprint was actually
  closed (verified).** "Done at close" is evaluated at the sprint's planned `endDate`.
  The `completeDate` field is never used, and the Data Center blob parser ignores it. A
  team that closes the sprint on Monday after Friday's end date gets weekend and Monday
  completions counted as **spilled**, which disagrees with Jira's Sprint Report.
  ([mapper.rs:377-381](../src-tauri/src/domain/mapper.rs#L377-L381),
  [sync.rs:156-160](../src-tauri/src/commands/sync.rs#L156-L160))
- **Changelog statuses are resolved by name** instead of by status ID. Renamed statuses,
  or the same name with a different category in another project, replay history wrongly.
  ([mapper.rs:44-56](../src-tauri/src/domain/mapper.rs#L44-L56),
  [mapper.rs:190-194](../src-tauri/src/domain/mapper.rs#L190-L194))
- **Burn-up**
  ([timeline.rs:88-162](../src-tauri/src/domain/timeline.rs#L88-L162),
  [BurnupChart.tsx](../frontend/src/features/home/BurnupChart.tsx)):
  - The "Start" point is forced to 0 even though the done line includes work finished
    before the increment, which creates an artificial jump at the first sprint.
  - Before the first snapshot the scope line uses the *current* scope, and afterwards it
    uses snapshot values. That produces a fake dip.
  - The ideal line uses the current scope.
  - The x-axis is categorical rather than time-proportional.
  - Points exist only at sprint ends, and `type="monotone"` smoothing draws continuous
    progress between them, so reopen dips inside a sprint never show.
- **Scope change KPI** is the *net* delta against the first-ever sync, so one side is
  always 0. It is not measured "since planning", and re-imputation counts as scope
  change. ([queries.rs:64-70](../src-tauri/src/commands/queries.rs#L64-L70))
- **Sprint completion chart double-counts.** "Done" and "Spilled" both include
  mid-sprint additions, and a separate "Added" bar is drawn as well, so bar height has no
  clear meaning. ([spillover.rs:43-58](../src-tauri/src/domain/spillover.rs#L43-L58),
  [SprintCompletionChart.tsx:42-56](../frontend/src/features/home/SprintCompletionChart.tsx#L42-L56))
- **Sprints table:** the "Committed SP done" bar divides by committed + added, while the
  "Completion" column divides by committed only.
  ([SprintsPage.tsx:34](../frontend/src/features/sprints/SprintsPage.tsx#L34))
- **Spillover page** uses *unfiltered* sprints, so "Worst sprint" can come from a
  previous increment, and spill counts include spills from older increments.
  ([queries.rs:235-238](../src-tauri/src/commands/queries.rs#L235-L238))
- **Gantt header misalignment:** sprint columns are equal-width flex boxes, but bars are
  positioned by date. Parallel boards produce overlapping columns.
  ([styles.css:235-236](../frontend/src/styles.css#L235-L236),
  [GanttChart.tsx:23-40](../frontend/src/features/home/GanttChart.tsx#L23-L40))
- **The owner-bottleneck insight** uses the *epic* assignee, not the issue assignees.
  ([insights.rs:152-179](../src-tauri/src/domain/insights.rs#L152-L179))
- **Thresholds are hard-coded and inconsistent:** at-risk lag 15%, Home tone −10%,
  Epics table −15%, sprint length 14 days, 24 h commitment grace.
- **Bad timestamps fall back to "now" silently.**
  ([cache.rs:403-407](../src-tauri/src/store/cache.rs#L403-L407))
- **Promised sync features are missing.** The spec describes incremental sync,
  sync-on-open and auto-sync, but none are implemented, so every sync is a full re-fetch.
  Sync errors appear as raw strings in the top bar.

---

## 6. Visualizations

### 6.1 Current visualizations

| Visualization | Logic correct? | Value to a PO | Verdict |
|---|---|---|---|
| **KPI: Progress** | Partly (B1, B2, B4, B6) | High | **Keep**, after the fixes in Step 2 |
| **KPI: Pace vs plan** (linear time) | The math is fine, but the model is naive. Delivery tends to follow an S-curve, so early sprints often look "behind". | Medium | **Replace** with a *forecast* KPI ("P85: 82% of scope by 27 Mar") |
| **KPI: Carried forward SP** | Mixes in spills from older increments | Low on Home | **Move** to Sprints |
| **KPI: Scope change** | Wrong (net delta, not against a baseline) | High as a concept | **Rebuild** on a baseline (Step 3) |
| **Insights panel** | Mostly. Thresholds are hard-coded and the owner rule is wrong. | High | **Keep.** Make each card link to its evidence. |
| **Epic timeline (Gantt)** | Header misaligned. Most epics have no start/end dates, so bars are full-width. Unreadable at 60–80 epics. | Medium | **Replace** as the centerpiece with an *Epic delivery board* (below). Keep the timeline as an optional tab for epics that have dates. |
| **Burn-up** | Several bugs (§5) | **High** | **Keep and fix.** Add a forecast cone. |
| **Sprint completion bars** | Double-counts | Medium | **Replace** with *Say/Do and velocity* |
| **Epics table** | Inherits B1–B6. "Sprint span" adds little. | High | **Keep.** Drop *Sprint span* and *Pace %*. Add forecast finish, RAG, Jira rank, blocked count. |
| **Sprints table / sprint detail** | Denominator inconsistent; data partial (A1) | Medium–High | **Keep and fix.** Add a planned vs unplanned section. |
| **Spillover page** | Unfiltered sprints; overlaps with Sprints | Medium | **Merge** into Sprints as a "Spillover" tab and keep the chronic-offender list |

### 6.2 Remove

- The Gantt's equal-width sprint header (use a real time axis, or the delivery board).
- The separate "Added mid-sprint" thin bar.
- The "Carried forward" KPI on Home.
- The current "Scope change" KPI.
- The "Sprint span" column.
- The linear "Pace ▲/▼ %" column.
- The *Spillover* sidebar item, merged into *Sprints*.

### 6.3 Add (what a PO actually needs)

1. **Delivery forecast ("Will we make it?").** Run a Monte Carlo simulation on the
   throughput of the last N sprints (SP, or item count when estimates are poor). Show the
   P50/P85 share of scope done by the increment end date and the projected finish
   sprint, as a KPI plus a forecast cone on the burn-up.
2. **Scope change waterfall.** Baseline at increment start → + added epics/issues →
   − removed/descoped → ± re-estimates → current scope, with drill-down to the items.
   This answers "why did the date move?".
3. **Epic delivery board (RAG).** Epics grouped as Done / On track / At risk / Off track /
   Not started, ordered by **Jira rank** (the PO's priority). Each row shows remaining SP,
   forecast finish sprint vs target, blocked count and owner.
4. **Planned vs unplanned work per sprint.** A stacked bar of increment-epic work, other
   epics, and no-epic bugs and support. It explains *why* planned work slips, and it
   closes the A1 blind spot.
5. **Say/Do and velocity trend.** Per sprint: committed SP, completed-of-committed SP
   and the say/do %, plus the average and the previous increment for context.
6. **Blockers and ageing WIP.** Blocked items, items in progress longer than N days
   (computed from status events), and "is blocked by" links to other teams.
7. **What changed since the last sync or last week.** Epics newly done or newly at risk,
   scope added, issues moved out of sprints. Ready for stand-ups and stakeholder updates.
8. **Data health panel.** Unestimated issues, epics without children or dates, issues
   dropped because their epic couldn't be resolved, truncated changelogs, unmapped
   fields. Each entry gets an "Open in Jira" JQL link.

---

## 7. Feature and usability suggestions

**Configuration (make it hard to get wrong)**

- **Setup wizard:** Connect → pick **board(s)/team** → pick projects → create an
  increment. Suggest the name and dates from the board's sprints, and verify the result
  with a live preview.
- **Board-based sprint scoping** instead of a regex: an increment's sprints are the
  selected boards' sprints that overlap the increment dates. Keep the regex as an
  advanced option with a "this is how your sprints parse" preview.
- **Field mapping with searchable dropdowns** populated from `/field`, showing sample
  values and how many issues use each field. Allow a **fallback chain of Story Points
  fields**.
- **Configurable "done" and "descoped":** multi-selects populated from `/resolution` and
  `/status` (for example "Ready for Release" is done-category but not delivered), plus
  blocked statuses.
- **Preview before saving:** "38 epics · 412 child issues · 3 epics without children ·
  7 issues dropped".
- **Thresholds in Settings:** at-risk lag, sprint length, commitment grace, insight
  thresholds.
- **Clone increment** ("create Increment 26 from 25") and **settings import/export**
  (JSON) so a team can share one configuration.

**Day-to-day usability**

- Sync on open plus an interval; incremental sync (`updated >= watermark`); a cancel
  button; a sync log; error messages that say what to do.
- Global filters: team/board, project, owner, label/component, issue type.
- Every number explained in a tooltip (formula + fraction), and every number clickable
  through to the items behind it.
- "Open these in Jira" for any list, built from a generated JQL query.
- **Export:** a PDF/PNG one-pager and a "copy summary" (Markdown/Slack) for stakeholder
  updates.
- Later: a multi-team view and increment-over-increment comparison of velocity and
  say/do.

**Engineering hygiene**

- Integration tests using recorded Jira fixtures, for both Data Center and Cloud. Turn
  the 9 reproduction tests into regression tests.
- One `epic_progress()` function used everywhere, so no screen re-derives the number.

---

## 8. Implementation plan (5 steps)

### Step 1: data integrity and sync completeness (backend)

*Fixes: A2, A3, A4, A6, A8, B5, spillover at close, status-by-name.*

**Status: done** (`c130c90`). The child query keeps the `"Epic Link"` name rather than
`cf[<id>]`. Not yet checked against a live Jira sync.

- Schema migration v2. Epics keyed by `(increment_id, key)`. Issues keyed by
  `(increment_id, key)`, or a shared issue table plus an `increment_issues` membership
  table. Add `complete_date` to `sprints`.
- Child query: default to `("Epic Link" in ({keys}) OR parent in ({keys}))`, or
  `cf[<mapped id>]`. Include the keys of removed-from-plan epics. **Count and report
  dropped issues** in `SyncSummary`.
- Fetch the full changelog when it is truncated. Map status changes by **status ID**.
- Evaluate "done at close" at `completeDate`. Make the current sprint *active > future
  > latest closed*.
- Use upserts so a re-parented issue can't abort a sync.

**Done when:** syncing increments in any order gives identical results, and closed-sprint
numbers match Jira's Sprint Report.

### Step 2: one progress engine and a configurable "done"

*Fixes: B1–B4, B6, B7.*

**Status: done.** The estimate-coverage threshold is a constant (70%); making it
configurable is left for Step 5. A childless epic closed as "Won't Do" still counts as
done, because the epic's own resolution isn't fetched.

- A single `epic_progress()` used by the Gantt, Epics, epic detail, KPI and insights.
  The childless fallback is applied consistently and its SP is included in increment
  totals.
- Estimation policy: SP when estimate coverage is at least X%, otherwise item count.
  Impute by **issue-type median across the increment**, not per epic. Show the SP% and
  the count% side by side.
- A Story Points field fallback chain. Descoped resolutions and done statuses configured
  from Jira's own lists.
- Split "done before the increment" from "done during the increment", so increment
  progress, pace and burn-up count only work delivered in this increment.
- `carried_from` only matches *earlier, known* increments. Flag epics whose status
  doesn't match their children.

**Done when:** an epic shows the same percentage on every screen, and regression tests
pass.

### Step 3: complete sprint picture and baseline

*Fixes: A1, A5, A7, scope KPI, burn-up, sprint stats, spillover filtering.*

**Status: done.** Limits:

- Sub-tasks are left out of the sprint query (`issuetype not in subTaskIssueTypes()`).
- Baseline estimates are the ones known when it is frozen. Epics removed from the plan
  before the freeze aren't in it.
- Spill counts on issues still cover every sprint an issue sat in, not just this
  increment's.
- The burn-up's scope line uses snapshots taken before Steps 1–3, so the first points
  after the upgrade may step.

- Sprint scoping by board and date window. Then fetch **all issues in the increment's
  sprints** (`sprint in (...)`, sub-tasks optional) and classify each as planned
  (increment epic), other epic, or no epic.
- Take a **baseline snapshot** at increment start (or backfill it from `created` dates
  and Epic Link changelog entries). Compute added, removed and re-estimated scope
  against it.
- Fix the sprint stats split (committed vs added), filter spillover to the increment's
  sprints, and fix the burn-up (in-increment start, baseline scope, date x-axis, no
  smoothing).

**Done when:** every issue in a sprint appears in the app, and committed/completed match
Jira's Sprint Report.

### Step 4: PO-focused dashboard redesign

**Status: done.** One delivery status per epic (Done / On track / At risk / Off track)
now drives the board, the Epics table, the timeline, epic detail and the insights.
Limits:

- The forecast needs two closed sprints of the increment and uses only this increment's
  throughput. Before that, epic status falls back to progress against elapsed time.
- Epic finish dates assume the team works epics one after another in Jira rank order.
  Ranks arrive with the next sync; until then epics are ordered most-progressed first.
- The burn-up's forecast band is drawn only when progress is measured in story points.
- *What changed* is rebuilt from issue history, so it can't show epics that newly became
  at risk, issues moved out of sprints, or existing issues re-linked into the plan.
- Blockers come from the blocked statuses in Settings. Jira's *Flagged* field and
  "is blocked by" links aren't fetched.
- Say/Do has no previous-increment comparison yet. The likelihood bands (85% / 50%) and
  the ageing threshold (one sprint) are constants, left for Step 5.

- Home:
  - KPIs: **Progress · Forecast (P50/P85) · Scope change vs baseline · Unplanned share**.
  - Insights, with links to their evidence.
  - **Epic delivery board** (RAG, rank, forecast).
  - **Burn-up with a forecast cone**.
  - **Say/Do and velocity**.
  - **Planned vs unplanned**.
- New views: **Blockers and ageing WIP**, **What changed**, **Data health**.
- Make the removals and merges in §6.2. Add tooltips with formulas and click-through
  everywhere.

**Done when:** a PO can answer *"Will we make it? What's at risk? What changed? Why are
we slipping?"* from Home in under a minute.

### Step 5: configuration and usability

**Status: done, with three items deferred.** Built:

- a setup guide (first run and from Settings);
- field pickers by name, with a usage check;
- an increment preview (a dry run of the sync's queries);
- *Suggest from boards* and *Clone* for new increments;
- adjustable thresholds, including the estimate-coverage threshold left over from Step 2;
- settings export and import as JSON;
- sync on open and on a timer, with cancel and a sync log (schema v6);
- error messages that say what to do;
- an owner filter shared by the delivery board and the Epics table;
- *Copy summary* and *Print / PDF*, and *Open in Jira* on every issue list;
- an updated `SPEC.md` and `README.md`, and a new `USER_GUIDE.md`.

Deferred:

- **Incremental sync.** Every sync still re-reads the increment. Merging partial updates
  safely with moved and deleted issues is a project of its own, and full syncs are now
  cancellable and automatic.
- **Global filters beyond owner** (team, project, label, issue type). These need the
  forecast and KPIs recomputed per filter in the backend.
- **A PNG export.** *Print / PDF* covers the one-pager.

- Setup wizard, field and resolution pickers with previews, child-query and sprint-scope
  previews, thresholds in Settings, clone increment, settings import/export.
- Auto and incremental sync with cancel and a sync log; actionable errors; global
  filters.
- Export (PDF/PNG and copy summary) and "Open in Jira" for lists.
- Update `SPEC.md` and `README.md` and add a short user guide.

**Done when:** a new user can configure a team in under 10 minutes without knowing any
`customfield_` IDs.

---

## Appendix A: verification

- Existing suite: `cargo test --lib`, **66 passed**.
- Nine throwaway reproduction tests, each asserting the *current* behaviour, all
  **passed**. That confirms each bug:
  1. A shared epic is taken over by the increment synced last, and its children vanish
     from the other increment (A2).
  2. An issue re-parented to an epic in another increment makes the sync fail with a
     UNIQUE constraint error (A3).
  3. A removed-from-plan epic loses all its children on re-sync (B5).
  4. A childless Done epic shows 100% in the Gantt and 0% via `breakdown` (B1).
  5. A fully done but unestimated epic shows 0% (B2).
  6. The imputation median comes from the few estimated stories, and the epic drops to
     0% when that estimate is cleared (B2).
  7. "Won't Fix", "Rejected", "Cancelled", "Declined" and "Obsolete" are not descoped
     (B4).
  8. A future sprint is never chosen as the current sprint, and the old closed sprint
     wins (A6).
  9. Work finished after the planned end but before the sprint was closed is marked as
     spilled (§5).

## Appendix B: checking the "missing issues" in Jira

Run this for a sprint whose numbers look low. It lists the sprint's issues that the app
cannot see under the current design:

```
sprint = "<sprint name>" AND ("Epic Link" is EMPTY OR "Epic Link" not in (<increment epic keys>))
```

On Cloud, use `parent` instead of `"Epic Link"`. Add `OR issuetype in subTaskIssueTypes()`
to include sub-tasks. Then compare with Jira's **Sprint Report** for the same sprint.
