# Increment Tracker

A desktop app for engineering teams that plan in ~3-month increments (≈6 × 2-week
sprints) and track delivery through Jira epics. It answers one question fast:

> **"How are we doing on the epics and issues we committed to in this increment?"**

Built with **Tauri 2** (desktop shell), **Rust** (Jira integration, domain math,
SQLite cache, keychain auth) and **React + TypeScript** (UI).

- [docs/USER_GUIDE.md](docs/USER_GUIDE.md): setting up a team and reading the dashboard.
- [docs/SPEC.md](docs/SPEC.md): product and technical specification.
- [docs/REVIEW_FINDINGS.md](docs/REVIEW_FINDINGS.md): the 2026 review and the five
  improvement steps.

## Highlights

- **Increments defined by JQL**, e.g. `project in (ABC, XYZ) AND fixVersion = "Increment 25"`.
  Works with Jira Data Center (Bearer PAT) and Jira Cloud (email + API token), auto-detected.
- **Complete sprint picture:** the team boards' sprints, including work outside the plan,
  classified as planned, other epic or no epic.
- **One progress model:** binary done ÷ total, in story points when estimates cover the
  work and in items when they don't, the same on every screen. Scope is measured against
  a baseline frozen at the increment start.
- **Delivery forecast:** a Monte Carlo over the team's throughput gives the share of scope
  done by the end date, and each epic's chance of meeting its due date in Jira rank order.
- **PO dashboard:** progress, forecast, scope change and unplanned share; a delivery board;
  burn-up with a forecast band; say/do and velocity; planned vs unplanned work. Plus
  Blockers, What changed and Data health pages, a copyable status summary, and print to PDF.
- **Epic plan:** lay the increment's epics out on a timeline like a whiteboard: drag bars
  to move them, drag their ends to change dates, and see how many run in parallel. The
  app uses the planned dates wherever Jira has none (or older ones), and *Update Jira*
  writes them to the epics' Target start / Target end when the account may edit them.
- **Easy to configure:** a setup guide, field pickers by name, increment preview, suggest
  and clone, adjustable thresholds, settings import/export, and sync on open or on a timer
  with a sync log.
- **Local-first:** everything synced is cached in SQLite (instant open, offline-friendly);
  the PAT lives only in the OS keychain and never touches disk or the frontend.

## Repository layout

```
frontend/    React + TypeScript UI (Vite, TanStack Query, Zustand, Recharts)
src-tauri/   Rust backend (Tauri shell, hexagonal-lite architecture)
  src/domain/    pure core: models, progress/spillover math, insights, chart series
  src/jira/      adapter: REST client, auth detection, wire DTOs, field discovery
  src/store/     adapter: SQLite cache + OS-keychain secrets
  src/commands/  thin Tauri command handlers
docs/            spec, user guide, review findings
```

Frontend ↔ backend types are generated from the Rust structs via **ts-rs**
(`frontend/src/api/generated/`); the frontend never re-derives a business number.

## Development

Prerequisites: Rust (stable), Node 20+, and the
[Tauri system dependencies](https://tauri.app/start/prerequisites/) for your OS.

```bash
# install JS dependencies
npm install                 # root: Tauri CLI
npm install --prefix frontend

# run the app in dev mode (starts Vite + the Tauri window)
npm run dev

# backend tests
cargo test --lib --manifest-path src-tauri/Cargo.toml

# frontend tests + typecheck + production build
npm run test --prefix frontend
npm run build --prefix frontend

# regenerate TypeScript bindings after changing Rust DTOs
TS_RS_EXPORT_DIR=../frontend/src/api/generated \
  cargo test export_bindings --manifest-path src-tauri/Cargo.toml

# production bundle (dmg/msi/AppImage)
npm run build
```

## First run

The setup guide opens automatically: connect to Jira, pick projects and team boards,
check the fields, define the increment (*Suggest from boards*, then *Preview*), and sync.
The [user guide](docs/USER_GUIDE.md) walks through it. To reuse a teammate's setup,
paste their export into **Settings → Share settings → Import** and add your own token.

## Notes & assumptions

- "Planned fix version" is assumed to be the standard `fixVersion` field; teams that
  use something else simply change the increment JQL (that's why increments are JQL-defined).
- Scrum boards are assumed (sprint history comes from the Sprint field + changelog);
  Kanban-only teams are out of scope.
- Sub-tasks are not tracked, and every sync re-reads the whole increment (no
  incremental sync).
- The app only reads Jira, with one exception: *Update Jira* on the Epic plan page sets
  the two mapped epic date fields, after a confirmation. Everything else works with a
  read-only account.
- Descoped issues (Won't Do / Duplicate / Cannot Reproduce) leave both the numerator
  and denominator of progress and are listed separately, so scope changes stay visible.
