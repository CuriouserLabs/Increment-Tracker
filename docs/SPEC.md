# Increment Tracker — Product & Technical Specification

A desktop app (Tauri + Rust + React/TypeScript) for engineering teams that plan in
3-month increments (~6 × 2-week sprints) and want one answer fast:

> **"How are we doing on the epics and issues we committed to in this increment?"**

> **Revised after the 2026 review.** Sections 2, 4, 5, 8, 10 and 11 describe the app as
> it is now: increment scope and a frozen baseline, one progress engine with a story-point
> or item-count basis, a Monte Carlo delivery forecast, the delivery board, the setup
> guide and adjustable thresholds. The reasoning and the five implementation steps are in
> [REVIEW_FINDINGS.md](REVIEW_FINDINGS.md); how to use the app is in
> [USER_GUIDE.md](USER_GUIDE.md).

---

## 1. Product Scope

### v1 — must ship

| Capability | Notes |
|---|---|
| Connect to Jira (base URL + username + PAT) | Supports both Jira Data Center (Bearer PAT) and Jira Cloud (Basic email+API-token). Auto-detected, overridable. |
| Define increments via JQL | e.g. `project in (ABC, XYZ) AND issuetype = Epic AND fixVersion = "Increment 25"` |
| Increment dashboard | Overall progress, Gantt of epics, burn-up, spillover summary |
| Epic list + epic detail drill-down | Story-point progress, child issues grouped by sprint/status |
| Sprint view with spillover detection | Issues that crossed sprint boundaries, carried-forward work |
| Local cache (SQLite) + manual/auto refresh | App is usable offline with last-synced data |
| At-risk insights (in-app only) | Epic at risk, increment off track, repeated spillover |

### Postponed (v2+)

- Multiple Jira connections / multiple teams side by side
- Historical increment comparison and velocity trends across increments
- Export (PDF/PNG report for leadership), scheduled email digests
- Native OS notifications (v1 shows insights in-app only — desktop popups from a
  reporting tool are noise)
- Time-in-status / cycle-time analytics, cumulative flow diagrams
- Editing Jira data (the app is **read-only** in v1 — this keeps auth scope, trust, and
  failure modes simple). One exception since: the Epic plan page can write the epics'
  start and end date fields, on an explicit, confirmed *Update Jira*.
- Custom progress weighting models (v1 ships one opinionated model)

### Minimal useful workflow

1. **Settings** → enter base URL, username, PAT → *Test connection*.
2. Pick project(s); the app suggests an increment JQL template; user names the
   increment ("Increment 25") and confirms dates (auto-derived from epic min-start /
   max-end, editable).
3. **Sync** (one click, progress shown). Everything below works off the local cache.
4. **Home** answers "how are we doing" in <5 seconds of looking.
5. Drill: increment → epic → sprint → issue (opens in browser via Jira deep link).

---

## 2. Information Architecture

Sidebar (flat; the first four answer the PO's questions, the rest support them):

```
◧ Home          ← the increment dashboard (default screen)
▤ Epics         ← every epic in Jira rank order, drill into epic detail
▥ Sprints       ← commitment per sprint, with a Spillover tab
⇅ Scope         ← added / removed / re-estimated since the baseline
⛔ Blockers      ← blocked and ageing work in progress
◷ What changed  ← the last 7 or 14 days, rebuilt from issue history
✚ Data health   ← gaps in the Jira data and configuration, with the issues behind them
⚙ Settings      ← connection, projects, boards, increments, fields, thresholds, sync
```

A setup guide (`/setup`) walks a new user through connection → projects → boards →
fields → increment → first sync; it opens automatically on first run.

The original design had Spillover as its own sidebar item; it is now a tab of Sprints,
since both are about how sprints went.

Changes from the proposed structure, and why:

- **"Increments" is not a sidebar item.** The active increment is a **global selector
  in the top bar** (a dropdown next to the sync button). Every screen is scoped to one
  increment; making it a page would force users to "go somewhere" to do the most common
  action (switching context). Managing/creating increments lives in Settings.
- **"Sprints" instead of "Sprint Spillovers"** as a primary section: users also need
  plain sprint completion ("how did Sprint 3 go?"), not only the failure cases.
Top bar (persistent): increment selector · sync progress · Sync / Cancel · the last
sync's warnings or error, each linking to where it can be fixed.

---

## 3. Jira Data Strategy

### Authentication (assumption stated)

"Username + PAT" means different things per deployment:

- **Jira Data Center / Server**: PATs exist natively → `Authorization: Bearer <PAT>`
  (username not sent; kept for display/`assignee = currentUser()` resolution).
- **Jira Cloud**: "PAT" is an API token → `Authorization: Basic base64(email:token)`.

v1 supports both. Detection: try `GET /rest/api/2/myself` with Bearer; on 401 retry
with Basic. Store the winning mode. A manual override lives in Settings.

### Endpoints used (all standard REST, no apps/plugins required)

| Purpose | Endpoint |
|---|---|
| Validate connection / current user | `GET /rest/api/2/myself` |
| Discover projects | `GET /rest/api/2/project` |
| Discover fields (story points, epic link, sprint) | `GET /rest/api/2/field` |
| Search issues by JQL (paged) | `GET /rest/api/2/search?jql=...&fields=...&expand=changelog` (Cloud v3 uses `POST /rest/api/3/search/jql`) |
| Sprint details (dates, state) | `GET /rest/agile/1.0/sprint/{id}` |
| Board sprints (optional enrichment) | `GET /rest/agile/1.0/board/{id}/sprint` |
| Statuses → status categories | `GET /rest/api/2/status` |

**Field discovery is mandatory, not optional.** Story Points, Epic Link, and Sprint are
custom fields with instance-specific IDs (`customfield_10016` etc.). On first sync the
app calls `/rest/api/2/field`, matches by name (`Story Points`, `Story point estimate`,
`Epic Link`, `Sprint`), caches the mapping, and lets the user correct it in Settings.

### Discovery flow per sync

1. **Epics of the increment** — run the increment's JQL (user-configured, defaulted to
   `project in (...) AND issuetype = Epic AND fixVersion = "<increment>"`).
   The default template uses the standard `fixVersion` field. Teams that plan with a
   custom version field (e.g. *Planned Fix Version*) name it in the JQL instead; Preview
   and sync detect the mismatch from the epics doing the sprints' work (section 8).
2. **Issues under each epic** — one JQL query for all epics at once:
   - Data Center: `"Epic Link" in (ABC-1, ABC-2, ...)`
   - Cloud (company-managed): `parent in (ABC-1, ABC-2, ...)`
   The clause template is configurable; default chosen by detected deployment type.
3. **Sprint membership** — from the Sprint custom field on each issue. Jira returns
   the *full sprint history* (all closed sprints + active sprint) in that field, which
   is precisely what spillover detection needs. Sprint ids are then resolved via the
   Agile API for names/dates/state, cached.
4. **Status transitions** — `expand=changelog` on the search. We extract `status`
   items (from → to, timestamp) and `Sprint` items. This gives:
   - when an issue became Done (for burn-up curves),
   - reopen events (Done → not-Done),
   - sprint reassignment events (for "moved out mid-sprint" vs "added late").
   *Changelog paging caveat:* Cloud caps embedded changelogs at 100 entries/issue;
   issues that hit the cap get a follow-up `GET /issue/{key}/changelog` call. Rare in
   practice for sprint-sized issues.
5. **Completed vs incomplete** — by **status category**, never by status name.
   Jira guarantees every status maps to `new` / `indeterminate` / `done`. Done =
   status category `done`. This survives custom workflows ("Deployed", "Won't Do" —
   see §4 for the Won't Do carve-out).

### Deriving progress with no "percent complete" field (opinionated)

**Progress = story points in Done status category ÷ total story points. Binary. No
partial credit for in-progress work.**

Why: every partial-credit scheme (50% for in-progress, etc.) makes the number
unfalsifiable and erodes trust the first time a "90% done" epic slips. A binary
SP-weighted number is the same arithmetic a delivery lead would do by hand, so they
trust it. In-progress work is shown *alongside* the number (a hatched segment on the
bar), not blended into it.

**Unestimated issues:** counted at the epic's median issue estimate for *totals*
(so the denominator isn't a lie) but flagged with a badge ("3 unestimated"). An epic
with >30% unestimated SP shows a data-quality warning instead of pretending precision.

### Sync & rate limiting

- Full sync = ~3–6 JQL pages for a typical increment (60–80 epics worth of issues at
  100/page with changelog). Incremental sync afterwards: `updated >= "<last sync>"`
  re-fetches only changed issues.
- Requests are serialized with modest concurrency (4), exponential backoff on 429,
  honoring `Retry-After`.

---

## 4. Progress Calculation Logic

All formulas use **story points (SP)** as the unit. Issue counts are shown only as
secondary context. Notation: for an issue *i*, `sp(i)` is its story points (or imputed
median, flagged), `done(i)` is true iff status category = done **and** resolution is
not "Won't Do"/"Duplicate"/"Cannot Reproduce" (those are *descoped*, removed from both
numerator and denominator, and listed in a "Descoped" drawer so the scope change is
visible, not silent).

### Progress basis

Progress is binary — done ÷ total, no partial credit — measured in **story points** when
at least 70% of the items are estimated (adjustable in Settings → Thresholds), and in
**item count** otherwise: an epic of unestimated bugs is not 0% done because nobody
sized them. Unestimated issues get the median estimate of their issue type across the
increment, flagged as imputed. Screens show both numbers ("58% — 210/362 SP · 40/71
items") and say which one the percentage is.

### Epic progress

```
epic_progress = done ÷ total over the epic's child issues, on the basis above
```

Every screen gets it from one function (`epic_breakdown`), so an epic never shows two
percentages. Shown with three segments: **Done** (solid) · **In progress** (hatched) ·
**Not started**. If an epic has no child issues it stands in for itself (its own SP,
status and resolution date) and is badged "no breakdown". An epic whose Jira status
disagrees with its children (closed with open children, or the reverse) is badged.

### Increment scope and progress

```
increment_progress = done ÷ total over the increment scope
increment scope    = the planned epics' items, minus work done before the increment started
```

Work an epic finished in an earlier increment belongs to that increment. "Planned
epics" are the epics matched by the increment JQL; epics that later leave the JQL are
kept and badged **Removed from plan**, and their work leaves the scope.

### Scope baseline

The scope is frozen at the first sync on or after the increment start (rebuilt from
created dates and epic-link history when the first sync comes later). Scope change is
measured against it: items added, removed (descoped, moved out, epic dropped) and
re-estimated, each listed on the Scope page.

### Delivery forecast and epic status

A Monte Carlo simulation replays the planned work done in each closed sprint of the
increment (2,000 runs, fixed seed) over the sprints left — the running sprint counts for
its unexpired share; future sprints come from the boards, else the team's cadence. It
reports the share of scope done by the end in 85% and 50% of runs, the chance of
finishing everything, and finish dates. It needs two closed sprints.

Each planned epic gets one **delivery status** used everywhere: epics are burned down
in Jira rank order (the PO's priority), giving each a chance of meeting its target (its
end date, else the increment end): **On track** at ≥ 85%, **At risk** at ≥ 50%, **Off
track** below. Before the forecast exists, status falls back to progress against elapsed
time: at risk when it lags by more than 15 points, off track at 30. All four numbers are
adjustable in Settings → Thresholds.

### Sprint progress & completion

For sprint *S* with committed set `C(S)` = issues in S at sprint start (derived from
the Sprint-field changelog: in the sprint when it started, or added in the first 24h):

```
sprint_completion = Σ sp(i), i ∈ C(S) done before sprint end / Σ sp(i), i ∈ C(S)
```

Issues **added mid-sprint** are shown separately ("+8 SP added") and excluded from the
commitment denominator — otherwise scope-adding sprints look like failing sprints.

### Spillover

- **Issue spillover**: issue *i* spilled if it appears in a *closed* sprint where it
  was not done at sprint close. `spill_count(i)` = number of such sprints (the Sprint
  field's closed-sprints list makes this cheap). An issue in 3 closed sprints unfinished
  is a much stronger signal than one normal carry-over — show the count.
- **Sprint spillover rate**:

  ```
  spillover_rate(S) = SP committed to S but not done at close / SP committed to S
  ```

- **Epic spillover (increment level)**: an epic spilled if its fixVersion history (or
  presence in a previous increment's saved definition) shows a prior increment, or its
  end date precedes increment start while still incomplete. Badged **Carried over** with
  the originating increment named.
- **Carried-forward work** (Home headline number): SP entering the current sprint that
  were committed to an earlier sprint and remain undone.

### Status edge cases

| Case | Treatment |
|---|---|
| Done issues | Count fully, dated by transition-to-done timestamp (for burn-up) |
| In progress | 0% credit; shown as hatched segment + "in flight" SP |
| Blocked | 0% credit; red tint; counted in "blocked SP" insight feed |
| Reopened (done → not done) | Removed from done SP as of reopen date (burn-up can dip — honest data); badge ↩ Reopened |
| Won't Do / descoped | Removed from numerator & denominator; listed in Descoped drawer |
| Unestimated | Imputed at epic median for totals; badged; >30% imputed ⇒ data-quality warning |

---

## 5. Dashboard Design (Home)

Home answers four questions, top to bottom:

```
┌────────────────────────────────────────────────────────────────────┐
│ Increment 25  Sep 7 → Nov 27 · synced 5 min ago  [Copy summary][PDF]│
├──────────────┬──────────────┬───────────────┬──────────────────────┤
│ Progress     │ Forecast     │ Scope change  │ Unplanned work       │
│ 49%          │ 71% by Nov 27│ +21 / −5 SP   │ 15% of the sprints   │
│ 81/164 SP    │ 85% likely   │ vs 150 at start│                     │
├──────────────┴──────────────┴───────────────┴──────────────────────┤
│ INSIGHTS (each opens its evidence)                                 │
├────────────────────────────────────────────────────────────────────┤
│ [Delivery board | Timeline]          rank order · owner filter     │
│  OFF TRACK  3  Settlement reports   0%   30 SP  Dec 14 · due Nov 27│
│  AT RISK    2  Refund workflow     38%   34 SP  Nov 16 · due Nov 27│
│  ON TRACK   1  Card tokenisation   85%    6 SP  Nov 2  · due Oct 30│
│  ▸ DONE (1)                                                        │
├──────────────────────────────────┬─────────────────────────────────┤
│ BURN-UP + forecast band          │ SAY/DO AND VELOCITY             │
├──────────────────────────────────┼─────────────────────────────────┤
│ PLANNED VS UNPLANNED per sprint  │ LAST 7 DAYS                     │
└──────────────────────────────────┴─────────────────────────────────┘
```

- **Will we make it?** The Progress and Forecast KPIs, and the burn-up's forecast band.
- **What's at risk?** Insights and the **delivery board**: planned epics grouped Off
  track / At risk / On track / Done, in Jira rank order, with work left, forecast finish
  against the due date, and blocked issues. The timeline tab shows epics that have dates
  on a real time axis.
- **What changed?** The Scope change KPI and the last-7-days card.
- **Why are we slipping?** Unplanned share, **Say/Do and velocity** (committed vs done of
  committed, labelled with say/do %, plus velocity against its average), and **planned
  vs unplanned work** per sprint (increment epics / other epics / no epic).

Every KPI explains its formula on hover (ⓘ) and opens the page behind it. *Copy summary*
puts a plain-text status update on the clipboard; *Print / PDF* prints a light one-pager.

Removed in the review: the linear "Pace vs plan" KPI and column (replaced by the
forecast), the Carried-forward KPI (on the Spillover tab), the sprint-span column, and
the Gantt as centerpiece (it read badly with 60+ undated epics).

Explicitly rejected for v1: pie charts (status pies answer no decision), cumulative
flow (expert tool, high cognitive load), per-person workload charts (invites misuse as
a performance metric — owner *bottleneck* shows up in insights instead, framed as a
WIP problem).

---

## 6. UI/UX Behavior

**Interaction spine: summary → drill → Jira.** Every number is clickable; the deepest
level always offers "Open in Jira" (deep link `<base>/browse/KEY`) rather than
re-implementing Jira's issue view.

- **Select an increment:** top-bar dropdown, persisted per window. Switching swaps the
  whole app's scope; cached increments switch instantly.
- **Drill into an epic:** click a Gantt row or Epics-table row → epic detail: header
  (owner, dates, SP bar, risk badge), child issues grouped by **sprint** (toggle:
  group by status), per-sprint mini-progress.
- **Inspect a sprint:** Sprints section, or click a sprint column header in the Gantt.
  Sprint view = committed vs added vs done vs spilled, with the spilled list on top.
- **See delayed/spilled work quickly:** red ⮔ badges everywhere an affected item
  appears; the Spillover section lists worst offenders first (by spill count, then SP).

**Epics table columns (v1):**
`Epic key · Name · Owner · SP done/total (bar) · Pace (▲/▼ vs expected) · Sprint span · Spill ⮔ · Status`

**Issue table columns:**
`Key · Summary · SP · Status (category-colored chip) · Sprint · Spill count ⮔ · Flags (blocked ⛔ / reopened ↩ / added-late +)`

**Filters:** chips above tables for project, epic owner, status category, "only
at-risk", "only spilled". Filter state is per-view and shown as removable chips —
never hidden behind a modal.

**Badges (one consistent vocabulary):**
⚠ at-risk · ⮔ spilled (with count) · ↩ reopened · ⛔ blocked · ＋ added mid-sprint ·
∅ unestimated · ⤴ carried over (epic).

**Executive-friendly rules:** numbers always paired with their fraction
(`58% — 210/362 SP`); no raw Jira jargon on Home (no "status category", no
customfield ids); empty/error states say what to do ("PAT expired — update in
Settings"), not stack traces.

---

## 7. Technical Architecture

**Pattern: hexagonal-lite.** A pure domain core (Rust) with Jira and SQLite as
adapters; the React UI is a thin renderer over Tauri commands. The single most
important rule: **all progress/spillover math lives in Rust domain code with no I/O,
so it is unit-testable with fixture JSON and reusable if a CLI/CI reporter is ever
wanted.**

```
Rust (src-tauri/src/)
├── main.rs / lib.rs            # Tauri setup, command registration
├── commands/                   # Tauri command handlers (thin: parse, call, serialize)
│   ├── connection.rs           #   test_connection, save_credentials
│   ├── sync.rs                 #   sync_increment (emits progress events)
│   ├── queries.rs              #   get_dashboard, get_epic_detail, get_sprint_detail…
│   └── settings.rs
├── jira/                       # ADAPTER: Jira REST integration
│   ├── client.rs               #   reqwest client, auth modes, retry/backoff/429
│   ├── auth.rs                 #   Bearer vs Basic detection
│   ├── search.rs               #   paged JQL search + changelog follow-up
│   ├── agile.rs                #   sprint/board endpoints
│   ├── fields.rs               #   custom-field discovery & mapping
│   └── dto.rs                  #   raw wire types (serde) — never leak past mapper.rs
├── domain/                     # PURE CORE: no I/O, no serde-json, fully unit-tested
│   ├── model.rs                #   Increment, Epic, Issue, Sprint, StatusCategory
│   ├── mapper.rs               #   jira::dto → domain (incl. changelog parsing)
│   ├── progress.rs             #   epic/increment/sprint progress formulas (§4)
│   ├── spillover.rs            #   spill detection & rates
│   ├── insights.rs             #   at-risk rules (§10)
│   └── timeline.rs             #   Gantt/burn-up series computation
├── store/                      # ADAPTER: persistence
│   ├── db.rs                   #   rusqlite + migrations
│   ├── cache.rs                #   issue/sprint cache, incremental-sync watermarks
│   └── secrets.rs              #   keyring crate (macOS Keychain / Win Credential Mgr / Secret Service)
└── error.rs                    # one AppError enum → user-meaningful messages

React (src/)
├── app/                        # shell: router, sidebar, top bar, increment selector
├── api/                        # typed invoke() wrappers + TanStack Query hooks
│   └── types.ts                # generated from Rust via ts-rs (single source of truth)
├── features/
│   ├── home/                   # KPI strip, Gantt, burn-up, sprint-completion chart
│   ├── epics/                  # table + epic detail
│   ├── sprints/
│   ├── spillover/
│   └── settings/
├── components/                 # ProgressBar, Badge, DataTable, FilterChips, EmptyState
└── lib/                        # formatting, date helpers
```

**Decisions & trade-offs:**

- **Chart-ready data is computed in Rust** (`timeline.rs` returns plain series:
  `{sprint, doneSp, scopeSp, idealSp}[]`). The UI never re-derives business numbers —
  one implementation of every formula, testable in one place. Trade-off: a Tauri
  round-trip per view; cheap, since it reads SQLite, not Jira.
- **State management:** TanStack Query over the command layer (caching, refetch on
  sync-complete event) + a small Zustand store for UI-only state (selected increment,
  filters). No Redux — there is almost no client-side mutation.
- **Custom Gantt as SVG/divs in React** (rows × sprint columns is a simple grid);
  burn-up/bars via **Recharts**. Off-the-shelf Gantt libraries are heavyweight and
  fight the "fill = progress" design.
- **Sync runs in a Tauri async task**, emitting `sync://progress` events ("Fetching
  epics… 2/4 pages"); UI stays responsive, sync is cancellable.
- **ts-rs** generates TypeScript types from the Rust domain structs — no drift between
  backend and frontend contracts.
- **Testing:** domain = pure unit tests with recorded Jira JSON fixtures (incl. nasty
  changelogs: reopened, multi-spill, added-late); jira adapter = wiremock contract
  tests; UI = Vitest + Testing Library for tables/badges; one Playwright/tauri-driver
  smoke test (settings → mock sync → dashboard renders).

---

## 8. Settings & Configuration

**Connection:** base URL · username/email · PAT (write-only field: settable, testable,
never displayed) · auth mode (auto/Bearer/Basic) · *Test connection* button.

**Projects:** multi-select fetched from `/rest/api/2/project` after connecting.

**Team boards:** an increment's sprints are the selected boards' sprints whose midpoint
falls within its dates, so a sprint that only touches the window (the next increment's
first sprint starting on this one's last day) isn't counted twice. All work in them is
synced. Without boards, sprints are matched by the
sprint-name pattern (Advanced).

**Increments:** a named list; each = `{ name, jql, start_date, end_date }`. *Suggest from
boards* proposes the running (or next) increment from the boards' sprints; *Clone* starts
the next one from an existing one; *Preview* runs the same queries a sync would and shows
the epics, child issues, epics without children, skipped issues and sprints before saving.
It also lists the epics with work in those sprints that the query doesn't match. When
those epics name the increment in a version field the query doesn't look at (e.g. a
custom *Planned Fix Version* instead of Fix Version), Preview names the field and offers
the query with that field swapped in; a sync records the same finding as a warning. The
version field the query uses is also the one read for carried-over epics.

**Field mapping:** picked by field name from the instance's fields, grouped by type, with
*Check* counting how many recent issues fill each one in. Auto-discovered on first sync;
a fallback chain of Story Points fields is supported.

**Definition of done:** descoping resolutions and done-category statuses that aren't
delivered yet, picked from Jira's own lists.

**Thresholds:** estimate coverage for SP, on-track / at-risk likelihood, lag before at
risk, ageing days, unplanned-work and spillover warnings. Apply immediately.

**Sync:** sync on open when data is over an hour old, an optional interval, and a log
of every sync (result, counts, warnings, duration). Cancel stops a sync without changing
the cache. Errors say what to do (expired token, permissions, bad JQL, VPN).

**Share settings:** export the whole configuration as JSON (no token, no cached data)
and import it on another machine; increments are matched by name.

**Advanced:** epic-children JQL clause template · blocked-status names · sprint-name
pattern.

**Credential storage:** PAT goes in the **OS keychain** via the `keyring` crate
(macOS Keychain, Windows Credential Manager, libsecret on Linux) — never in config
files, never in SQLite, never in frontend state (the React app literally cannot read
it; only Rust touches it). Non-secret settings live in a plain JSON config under the
Tauri app-config dir, safe to back up.

**Cache policy:**
- *Cache:* issues, epics, sprints, changelog-derived events, computed snapshots,
  field mappings — all in SQLite under app-data; enables instant open + offline.
- *Never cache:* the PAT (keychain only), other users' Jira avatars beyond session,
  anything from projects the user deselected (deselect ⇒ purge).
- A visible "synced 12 min ago" stamp everywhere, and Settings → "Clear local data".

---

## 9. JQL Support

Increments are **defined by JQL** — this is the core configurability mechanism and
absorbs every instance-specific quirk (custom "planned fix version" fields, multiple
projects, labels-based planning).

- Default template on creation:
  `project in ({projects}) AND issuetype = Epic AND fixVersion = "{increment_name}"`
- Free-text JQL editor with **Validate** (runs the query, shows count + first 10 epics
  before saving) — instant feedback beats syntax help.
- **Multiple projects:** naturally supported by `project in (...)`; the project
  multi-select in Settings just feeds the template.
- **Query presets (v1, lightweight):** saved *filter* presets per view (e.g. "At-risk
  only", "Owner = me") stored locally. Reusable *JQL snippets* shared across
  increments (e.g. the epic-children clause) are a v2 nicety; v1 keeps one JQL per
  increment plus one advanced clause template.
- Guardrail: the app appends nothing hidden to user JQL except `issuetype = Epic` if
  missing (with a notice) — surprising silent rewrites destroy trust in the numbers.

---

## 10. Notifications & Insights (in-app, conservative)

An **Insights panel** on Home (collapsible, badge with count). Rules fire only on
sync, deduplicate, and each card says *why* it fired and links to the evidence.
Hard cap: if more than ~7 insights fire, show the top 7 by SP impact — a wall of
warnings is the same as none.

| Insight | Rule (all thresholds user-tunable, defaults shown) | Why high-signal |
|---|---|---|
| **Epic off track** | The epic's delivery status is Off track AND ≥1 sprint elapsed | Catches "quietly behind" before the last sprint |
| **Increment off track** | 85% of forecast runs finish less than 85% of the scope by the end | One headline projection, recomputed per sync |
| **Unplanned work** | Last closed sprint's unplanned share > 30% | Explains why planned work slips |
| **Sprint spillover warning** | Last closed sprint `spillover_rate > 25%`, or same issue spilled ≥2 sprints | Chronic spill is the strongest predictor of increment miss |
| **Owner bottleneck** | One owner holds >40% of remaining work across ≥2 at-risk epics | Framed as WIP/load problem ("consider rebalancing"), never as performance |
| **Data quality** | Too few estimates, >30% imputed SP, epics with no children, or epic status mismatches | Bad inputs silently corrupt every number above |

Each card links to its evidence (the epic, the sprint, Spillover, Data health).

No OS push notifications in v1 (deferred): a reporting tool interrupting people
breeds resentment and gets disabled; the insight badge on app open is enough.

---

## 11. Data Model Outline (SQLite)

Schema version 6 (`PRAGMA user_version`); migrations in `store/db.rs`.

```sql
settings(key, value)                                      -- JSON values; PAT in OS keychain
increments(id, name, jql, start_date, end_date, is_active)
epics(increment_id, key, name, owner, sp, start_date, end_date, status_category,
      carried_from, resolved_at, rank, removed_from_plan)  -- PK (increment_id, key)
issues(increment_id, key, epic_key, origin, issue_type, summary, sp, effective_sp,
       sp_imputed, status, status_category, resolution, descoped, blocked, assignee,
       created, done_at, reopened, current_sprint_id, spill_count)
sprints(id, name, state, start_date, end_date, complete_date, board_id)
increment_sprints(increment_id, sprint_id)                -- the sprints it runs in
issue_sprints(increment_id, issue_key, sprint_id, was_committed, added_mid_sprint,
              done_at_close)                              -- spillover backbone
status_events(increment_id, issue_key, from_category, to_category, at)
snapshots(increment_id, taken_at, done_sp, scope_sp, in_progress_sp)
baselines(increment_id, taken_at)
baseline_items(increment_id, key, epic_key, summary, sp)  -- scope at increment start
sync_state(increment_id, last_full_sync, warnings)
sync_log(id, increment_id, started_at, duration_ms, outcome, message, warnings)
```

Each sync replaces an increment's issues wholesale (there is no incremental sync), so
two increments that share an epic keep their own copies.

`issue_sprints` + `status_events` are the two tables everything interesting derives
from; both are populated from the changelog during sync, so queries never re-parse
changelogs.

---

## 12. Implementation Milestones

| # | Milestone (each ends runnable) | Scope | ~Effort |
|---|---|---|---|
| 0 | **Skeleton** | Tauri + React + router + sidebar; CI; ts-rs pipeline | 2–3 d |
| 1 | **Connect & discover** | Settings: connection, keychain storage, test-connection, project + field discovery | 1 wk |
| 2 | **Sync & cache** | Increment JQL config, full sync (epics→issues→sprints→changelog), SQLite cache, progress events | 1.5 wk |
| 3 | **Domain math + Epics view** | progress.rs/spillover.rs with full unit tests; Epics table + epic detail | 1.5 wk |
| 4 | **Home dashboard** | KPI strip, Gantt, burn-up (from snapshots + status_events), sprint completion chart | 1.5 wk |
| 5 | **Sprints & Spillover views** | sprint detail, spillover report, badges everywhere | 1 wk |
| 6 | **Insights + polish** | insight rules, incremental sync, empty/error states, offline mode, packaging (signed dmg/msi) | 1 wk |

≈ 7–8 weeks for one engineer to a credible v1; milestones 3–4 are the heart and the
right place to spend extra care.

---

## Appendix A — Key Assumptions

1. "Planned fix version" = standard `fixVersion`; deviations handled via increment JQL.
2. One Jira connection, one team, one active increment at a time (v1).
3. Story points readable from a single discovered custom field per instance.
4. Sprint history is recoverable from the Sprint custom field + changelog (true for
   Scrum boards; Kanban-only teams are out of scope for v1).
5. Done means status category `done` with a non-descoping resolution.
6. The app is read-only against Jira, except the Epic plan's confirmed *Update Jira*
   (epic start/end date fields only); without edit rights the plan stays in the app.
7. Increment dates: trusted from user config (seeded from epic dates), since Jira has
   no first-class "increment" object.
