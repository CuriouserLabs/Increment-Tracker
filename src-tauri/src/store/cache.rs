//! SQLite cache for synced Jira data. Write path: replace the increment's
//! issues/links/events wholesale per sync (a sync is the unit of
//! consistency). Read path: reconstruct domain types for the query layer.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{params, Connection};
use serde::Serialize;
use ts_rs::TS;

use crate::domain::model::*;
use crate::domain::progress::{breakdown, increment_scope};
use crate::domain::scope::{Baseline, BaselineItem};
use crate::error::{AppError, AppResult};

// ---------------------------------------------------------------------------
// Increments
// ---------------------------------------------------------------------------

pub fn list_increments(conn: &Connection) -> AppResult<Vec<Increment>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, jql, start_date, end_date, is_active FROM increments ORDER BY start_date DESC",
    )?;
    let rows = stmt.query_map([], row_to_increment)?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn get_increment(conn: &Connection, id: i64) -> AppResult<Increment> {
    let mut stmt = conn.prepare(
        "SELECT id, name, jql, start_date, end_date, is_active FROM increments WHERE id = ?1",
    )?;
    let mut rows = stmt.query([id])?;
    match rows.next()? {
        Some(row) => Ok(row_to_increment(row)?),
        None => Err(AppError::Config(format!("Increment {id} not found"))),
    }
}

fn row_to_increment(row: &rusqlite::Row) -> rusqlite::Result<Increment> {
    Ok(Increment {
        id: row.get(0)?,
        name: row.get(1)?,
        jql: row.get(2)?,
        start_date: parse_date_col(row.get::<_, String>(3)?),
        end_date: parse_date_col(row.get::<_, String>(4)?),
        is_active: row.get::<_, i64>(5)? != 0,
    })
}

pub fn upsert_increment(
    conn: &Connection,
    id: Option<i64>,
    name: &str,
    jql: &str,
    start: NaiveDate,
    end: NaiveDate,
) -> AppResult<Increment> {
    let id = match id {
        Some(id) => {
            // The baseline is the scope at the start; a new start needs a new one.
            if get_increment(conn, id)?.start_date != start {
                reset_baseline(conn, id)?;
            }
            conn.execute(
                "UPDATE increments SET name=?1, jql=?2, start_date=?3, end_date=?4 WHERE id=?5",
                params![name, jql, start.to_string(), end.to_string(), id],
            )?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO increments(name, jql, start_date, end_date, is_active) VALUES (?1,?2,?3,?4,0)",
                params![name, jql, start.to_string(), end.to_string()],
            )?;
            conn.last_insert_rowid()
        }
    };
    // First increment becomes active automatically.
    let actives: i64 = conn.query_row("SELECT COUNT(*) FROM increments WHERE is_active = 1", [], |r| r.get(0))?;
    if actives == 0 {
        conn.execute("UPDATE increments SET is_active = 1 WHERE id = ?1", [id])?;
    }
    get_increment(conn, id)
}

pub fn delete_increment(conn: &Connection, id: i64) -> AppResult<()> {
    conn.execute("DELETE FROM issue_sprints WHERE increment_id = ?1", [id])?;
    conn.execute("DELETE FROM status_events WHERE increment_id = ?1", [id])?;
    conn.execute("DELETE FROM issues WHERE increment_id = ?1", [id])?;
    conn.execute("DELETE FROM epics WHERE increment_id = ?1", [id])?;
    conn.execute("DELETE FROM increment_sprints WHERE increment_id = ?1", [id])?;
    reset_baseline(conn, id)?;
    conn.execute("DELETE FROM snapshots WHERE increment_id = ?1", [id])?;
    conn.execute("DELETE FROM sync_state WHERE increment_id = ?1", [id])?;
    conn.execute("DELETE FROM sync_log WHERE increment_id = ?1", [id])?;
    conn.execute("DELETE FROM increments WHERE id = ?1", [id])?;
    Ok(())
}

pub fn set_active_increment(conn: &Connection, id: i64) -> AppResult<()> {
    conn.execute("UPDATE increments SET is_active = 0", [])?;
    conn.execute("UPDATE increments SET is_active = 1 WHERE id = ?1", [id])?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Scope baseline
// ---------------------------------------------------------------------------

pub fn load_baseline(conn: &Connection, increment_id: i64) -> AppResult<Option<Baseline>> {
    let taken_at: Option<String> = {
        let mut stmt = conn.prepare("SELECT taken_at FROM baselines WHERE increment_id = ?1")?;
        let mut rows = stmt.query([increment_id])?;
        rows.next()?.map(|r| r.get(0)).transpose()?
    };
    let Some(taken_at) = taken_at else {
        return Ok(None);
    };
    let mut stmt = conn.prepare(
        "SELECT key, epic_key, summary, sp FROM baseline_items WHERE increment_id = ?1 ORDER BY key",
    )?;
    let items = stmt
        .query_map([increment_id], |row| {
            Ok(BaselineItem {
                key: row.get(0)?,
                epic_key: row.get(1)?,
                summary: row.get(2)?,
                sp: row.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(Baseline {
        taken_at: parse_dt_col(taken_at),
        items,
    }))
}

/// Forget the baseline; the next sync on or after the start freezes a new one.
pub fn reset_baseline(conn: &Connection, increment_id: i64) -> AppResult<()> {
    conn.execute("DELETE FROM baseline_items WHERE increment_id = ?1", [increment_id])?;
    conn.execute("DELETE FROM baselines WHERE increment_id = ?1", [increment_id])?;
    Ok(())
}

fn insert_baseline(conn: &Connection, increment_id: i64, baseline: &Baseline) -> AppResult<()> {
    reset_baseline(conn, increment_id)?;
    conn.execute(
        "INSERT INTO baselines(increment_id, taken_at) VALUES (?1, ?2)",
        params![increment_id, baseline.taken_at.to_rfc3339()],
    )?;
    for item in &baseline.items {
        conn.execute(
            "INSERT OR REPLACE INTO baseline_items(increment_id, key, epic_key, summary, sp) VALUES (?1,?2,?3,?4,?5)",
            params![increment_id, item.key, item.epic_key, item.summary, item.sp],
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Sync write path
// ---------------------------------------------------------------------------

/// Keys of every epic cached for the increment, including ones already
/// badged "removed from plan".
pub fn epic_keys(conn: &Connection, increment_id: i64) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare("SELECT key FROM epics WHERE increment_id = ?1 ORDER BY key")?;
    let rows = stmt.query_map([increment_id], |row| row.get(0))?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Every epic the increment shows — its own, removed ones, and the epics
/// its sprints' other work belongs to — with its Jira colour, if any.
pub fn epic_colors(conn: &Connection, increment_id: i64) -> AppResult<Vec<(String, Option<String>)>> {
    let mut stmt = conn.prepare(
        "SELECT key, color FROM epics WHERE increment_id = ?1
         UNION
         SELECT DISTINCT epic_key, NULL FROM issues
         WHERE increment_id = ?1 AND epic_key <> ''
           AND epic_key NOT IN (SELECT key FROM epics WHERE increment_id = ?1)",
    )?;
    let rows = stmt.query_map([increment_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// An epic's start and end dates in Jira.
pub type JiraDates = (Option<NaiveDate>, Option<NaiveDate>);

/// Jira's start and end dates of the increment's planned epics, as of the
/// last sync.
pub fn jira_epic_dates(conn: &Connection, increment_id: i64) -> AppResult<HashMap<String, JiraDates>> {
    let mut stmt = conn.prepare(
        "SELECT key, start_date, end_date FROM epics WHERE increment_id = ?1 AND removed_from_plan = 0",
    )?;
    let rows = stmt.query_map([increment_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            (
                row.get::<_, Option<String>>(1)?.map(parse_date_col),
                row.get::<_, Option<String>>(2)?.map(parse_date_col),
            ),
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Record dates just written to Jira on every cached copy of the epic, so
/// the app shows them before the next sync.
pub fn set_epic_dates(conn: &Connection, epic_key: &str, start: NaiveDate, end: NaiveDate) -> AppResult<()> {
    conn.execute(
        "UPDATE epics SET start_date = ?2, end_date = ?3 WHERE key = ?1",
        params![epic_key, start.to_string(), end.to_string()],
    )?;
    Ok(())
}

/// `epics` are the epics currently matched by the increment JQL; cached
/// epics missing from it are kept and badged "removed from plan". `issues`
/// may include children of those removed epics — they stay visible on the
/// epic but are left out of the increment snapshot — and unplanned work
/// found in the increment's sprints. `increment_sprint_ids` are the sprints
/// the increment runs in; `new_baseline` is frozen when given.
#[allow(clippy::too_many_arguments)]
pub fn save_sync_result(
    conn: &mut Connection,
    increment_id: i64,
    epics: &[Epic],
    issues: &[Issue],
    sprints: &[Sprint],
    increment_sprint_ids: &[i64],
    new_baseline: Option<&Baseline>,
    warnings: &[String],
) -> AppResult<()> {
    let tx = conn.transaction()?;

    tx.execute("DELETE FROM increment_sprints WHERE increment_id = ?1", [increment_id])?;
    for id in increment_sprint_ids {
        tx.execute(
            "INSERT OR IGNORE INTO increment_sprints(increment_id, sprint_id) VALUES (?1, ?2)",
            params![increment_id, id],
        )?;
    }
    if let Some(baseline) = new_baseline {
        insert_baseline(&tx, increment_id, baseline)?;
    }

    // Epics that vanished from the JQL stay visible, badged "removed from plan".
    tx.execute(
        "UPDATE epics SET removed_from_plan = 1 WHERE increment_id = ?1",
        [increment_id],
    )?;
    for e in epics {
        tx.execute(
            "INSERT INTO epics(key, increment_id, name, owner, sp, start_date, end_date, status_category, carried_from,
                resolved_at, rank, color, removed_from_plan)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,0)
             ON CONFLICT(increment_id, key) DO UPDATE SET name=?3, owner=?4, sp=?5,
               start_date=?6, end_date=?7, status_category=?8, carried_from=?9, resolved_at=?10, rank=?11,
               color=?12, removed_from_plan=0",
            params![
                e.key,
                increment_id,
                e.name,
                e.owner,
                e.sp,
                e.start_date.map(|d| d.to_string()),
                e.end_date.map(|d| d.to_string()),
                e.status_category.as_str(),
                e.carried_from,
                e.resolved_at.map(|d| d.to_rfc3339()),
                e.rank,
                e.color,
            ],
        )?;
    }

    // Replace this increment's issue data wholesale; other increments that
    // share an epic or issue keep their own copies.
    tx.execute("DELETE FROM issue_sprints WHERE increment_id = ?1", [increment_id])?;
    tx.execute("DELETE FROM status_events WHERE increment_id = ?1", [increment_id])?;
    tx.execute("DELETE FROM issues WHERE increment_id = ?1", [increment_id])?;

    let mut seen: HashSet<&str> = HashSet::new();
    for i in issues {
        // A custom children clause can return the same issue twice.
        if !seen.insert(i.key.as_str()) {
            continue;
        }
        tx.execute(
            "INSERT INTO issues(key, epic_key, summary, sp, effective_sp, sp_imputed, status, status_category,
                resolution, descoped, blocked, assignee, created, done_at, reopened, current_sprint_id, spill_count,
                increment_id, issue_type, origin)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)",
            params![
                i.key,
                i.epic_key,
                i.summary,
                i.sp,
                i.effective_sp,
                i.sp_imputed as i64,
                i.status,
                i.status_category.as_str(),
                i.resolution,
                i.descoped as i64,
                i.blocked as i64,
                i.assignee,
                i.created.to_rfc3339(),
                i.done_at.map(|d| d.to_rfc3339()),
                i.reopened as i64,
                i.current_sprint_id,
                i.spill_count,
                increment_id,
                i.issue_type,
                i.origin.as_str(),
            ],
        )?;
        for l in &i.sprints {
            tx.execute(
                "INSERT OR REPLACE INTO issue_sprints(increment_id, issue_key, sprint_id, was_committed, added_mid_sprint, done_at_close)
                 VALUES (?1,?2,?3,?4,?5,?6)",
                params![
                    increment_id,
                    i.key,
                    l.sprint_id,
                    l.was_committed as i64,
                    l.added_mid_sprint as i64,
                    l.done_at_close.map(|b| b as i64),
                ],
            )?;
        }
        for ev in &i.status_events {
            tx.execute(
                "INSERT INTO status_events(increment_id, issue_key, at, from_category, to_category) VALUES (?1,?2,?3,?4,?5)",
                params![increment_id, i.key, ev.at.to_rfc3339(), ev.from.as_str(), ev.to.as_str()],
            )?;
        }
    }

    for s in sprints {
        tx.execute(
            "INSERT INTO sprints(id, name, state, start_date, end_date, complete_date, board_id) VALUES (?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(id) DO UPDATE SET name=?2, state=?3, start_date=?4, end_date=?5, complete_date=?6, board_id=?7",
            params![
                s.id,
                s.name,
                s.state.as_str(),
                s.start_date.map(|d| d.to_rfc3339()),
                s.end_date.map(|d| d.to_rfc3339()),
                s.complete_date.map(|d| d.to_rfc3339()),
                s.board_id,
            ],
        )?;
    }

    // Snapshot for the burn-up scope line + sync timestamp, measured on the
    // same scope as the dashboard (`epics` are the ones still in the plan).
    let increment = get_increment(&tx, increment_id)?;
    let b = breakdown(&increment_scope(&increment, epics, issues));
    let now = Utc::now().to_rfc3339();
    tx.execute(
        "INSERT INTO snapshots(increment_id, taken_at, done_sp, scope_sp, in_progress_sp) VALUES (?1,?2,?3,?4,?5)",
        params![increment_id, now, b.done_sp, b.total_sp, b.in_progress_sp],
    )?;
    tx.execute(
        "INSERT INTO sync_state(increment_id, last_full_sync, warnings) VALUES (?1, ?2, ?3)
         ON CONFLICT(increment_id) DO UPDATE SET last_full_sync = ?2, warnings = ?3",
        params![increment_id, now, serde_json::to_string(warnings)?],
    )?;

    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Read path
// ---------------------------------------------------------------------------

pub struct IncrementBundle {
    pub increment: Increment,
    pub epics: Vec<Epic>,
    pub issues: Vec<Issue>,
    /// The increment's sprints plus any other sprint its issues sat in.
    pub sprints: Vec<Sprint>,
    /// The sprints the increment runs in, as chosen at the last sync; empty
    /// for data synced before they were recorded.
    pub increment_sprint_ids: Vec<i64>,
    pub snapshots: Vec<Snapshot>,
    pub baseline: Option<Baseline>,
    pub last_synced: Option<DateTime<Utc>>,
    /// Warnings the last sync reported (dropped issues, missing history…).
    pub sync_warnings: Vec<String>,
}

pub fn load_bundle(conn: &Connection, increment_id: i64) -> AppResult<IncrementBundle> {
    let increment = get_increment(conn, increment_id)?;

    let mut stmt = conn.prepare(
        "SELECT key, name, owner, sp, start_date, end_date, status_category, carried_from, removed_from_plan,
                resolved_at, rank, color
         FROM epics WHERE increment_id = ?1",
    )?;
    let epics: Vec<Epic> = stmt
        .query_map([increment_id], |row| {
            Ok(Epic {
                key: row.get(0)?,
                name: row.get(1)?,
                owner: row.get(2)?,
                sp: row.get(3)?,
                start_date: row.get::<_, Option<String>>(4)?.map(parse_date_col),
                end_date: row.get::<_, Option<String>>(5)?.map(parse_date_col),
                status_category: StatusCategory::parse(&row.get::<_, String>(6)?),
                resolved_at: row.get::<_, Option<String>>(9)?.map(parse_dt_col),
                carried_from: row.get(7)?,
                removed_from_plan: row.get::<_, i64>(8)? != 0,
                rank: row.get(10)?,
                dates_from_plan: false,
                color: row.get(11)?,
            })
        })?
        .collect::<Result<_, _>>()?;

    let mut stmt = conn.prepare(
        "SELECT key, epic_key, summary, sp, effective_sp, sp_imputed, status, status_category,
                resolution, descoped, blocked, assignee, created, done_at, reopened,
                current_sprint_id, spill_count, issue_type, origin
         FROM issues WHERE increment_id = ?1",
    )?;
    let mut issues: Vec<Issue> = stmt
        .query_map([increment_id], |row| {
            Ok(Issue {
                key: row.get(0)?,
                epic_key: row.get(1)?,
                origin: WorkOrigin::parse(&row.get::<_, String>(18)?),
                issue_type: row.get(17)?,
                summary: row.get(2)?,
                sp: row.get(3)?,
                effective_sp: row.get(4)?,
                sp_imputed: row.get::<_, i64>(5)? != 0,
                status: row.get(6)?,
                status_category: StatusCategory::parse(&row.get::<_, String>(7)?),
                resolution: row.get(8)?,
                descoped: row.get::<_, i64>(9)? != 0,
                blocked: row.get::<_, i64>(10)? != 0,
                assignee: row.get(11)?,
                created: parse_dt_col(row.get::<_, String>(12)?),
                done_at: row.get::<_, Option<String>>(13)?.map(parse_dt_col),
                reopened: row.get::<_, i64>(14)? != 0,
                current_sprint_id: row.get(15)?,
                spill_count: row.get::<_, i64>(16)? as u32,
                sprints: vec![],
                status_events: vec![],
            })
        })?
        .collect::<Result<_, _>>()?;

    // Attach sprint links and status events (one query each, grouped by issue).
    {
        let mut links: HashMap<String, Vec<IssueSprint>> = HashMap::new();
        let mut stmt = conn.prepare(
            "SELECT issue_key, sprint_id, was_committed, added_mid_sprint, done_at_close
             FROM issue_sprints WHERE increment_id = ?1 ORDER BY issue_key, sprint_id",
        )?;
        let rows = stmt.query_map([increment_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                IssueSprint {
                    sprint_id: row.get(1)?,
                    was_committed: row.get::<_, i64>(2)? != 0,
                    added_mid_sprint: row.get::<_, i64>(3)? != 0,
                    done_at_close: row.get::<_, Option<i64>>(4)?.map(|v| v != 0),
                },
            ))
        })?;
        for row in rows {
            let (key, link) = row?;
            links.entry(key).or_default().push(link);
        }

        let mut events: HashMap<String, Vec<StatusEvent>> = HashMap::new();
        let mut stmt = conn.prepare(
            "SELECT issue_key, at, from_category, to_category
             FROM status_events WHERE increment_id = ?1 ORDER BY at, id",
        )?;
        let rows = stmt.query_map([increment_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                StatusEvent {
                    at: parse_dt_col(row.get::<_, String>(1)?),
                    from: StatusCategory::parse(&row.get::<_, String>(2)?),
                    to: StatusCategory::parse(&row.get::<_, String>(3)?),
                },
            ))
        })?;
        for row in rows {
            let (key, ev) = row?;
            events.entry(key).or_default().push(ev);
        }

        for issue in issues.iter_mut() {
            issue.sprints = links.remove(&issue.key).unwrap_or_default();
            issue.status_events = events.remove(&issue.key).unwrap_or_default();
        }
    }

    let mut stmt = conn.prepare(
        "SELECT id, name, state, start_date, end_date, complete_date, board_id FROM sprints",
    )?;
    let all_sprints: Vec<Sprint> = stmt
        .query_map([], |row| {
            Ok(Sprint {
                id: row.get(0)?,
                name: row.get(1)?,
                state: SprintState::parse(&row.get::<_, String>(2)?),
                start_date: row.get::<_, Option<String>>(3)?.map(parse_dt_col),
                end_date: row.get::<_, Option<String>>(4)?.map(parse_dt_col),
                complete_date: row.get::<_, Option<String>>(5)?.map(parse_dt_col),
                board_id: row.get(6)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut stmt = conn.prepare(
        "SELECT sprint_id FROM increment_sprints WHERE increment_id = ?1 ORDER BY sprint_id",
    )?;
    let increment_sprint_ids: Vec<i64> = stmt
        .query_map([increment_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    // The increment's own sprints (even empty ones) and any its issues sat in.
    let wanted: HashSet<i64> = issues
        .iter()
        .flat_map(|i| i.sprints.iter().map(|l| l.sprint_id))
        .chain(increment_sprint_ids.iter().copied())
        .collect();
    let sprints = all_sprints
        .into_iter()
        .filter(|s| wanted.contains(&s.id))
        .collect();

    let mut stmt = conn.prepare(
        "SELECT taken_at, done_sp, scope_sp, in_progress_sp FROM snapshots WHERE increment_id = ?1 ORDER BY taken_at",
    )?;
    let snapshots: Vec<Snapshot> = stmt
        .query_map([increment_id], |row| {
            Ok(Snapshot {
                taken_at: parse_dt_col(row.get::<_, String>(0)?),
                done_sp: row.get(1)?,
                scope_sp: row.get(2)?,
                in_progress_sp: row.get(3)?,
            })
        })?
        .collect::<Result<_, _>>()?;

    let (last_synced, sync_warnings) = {
        let mut stmt =
            conn.prepare("SELECT last_full_sync, warnings FROM sync_state WHERE increment_id = ?1")?;
        let mut rows = stmt.query([increment_id])?;
        match rows.next()? {
            Some(row) => (
                Some(parse_dt_col(row.get::<_, String>(0)?)),
                serde_json::from_str(&row.get::<_, String>(1)?).unwrap_or_default(),
            ),
            None => (None, Vec::new()),
        }
    };

    Ok(IncrementBundle {
        baseline: load_baseline(conn, increment_id)?,
        increment,
        epics,
        issues,
        sprints,
        increment_sprint_ids,
        snapshots,
        last_synced,
        sync_warnings,
    })
}

pub fn clear_all_data(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        "DELETE FROM issue_sprints; DELETE FROM status_events; DELETE FROM issues;
         DELETE FROM epics; DELETE FROM sprints; DELETE FROM snapshots; DELETE FROM sync_state;
         DELETE FROM increment_sprints; DELETE FROM baseline_items; DELETE FROM baselines;
         DELETE FROM sync_log;",
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Sync log
// ---------------------------------------------------------------------------

/// Entries kept in the sync log; older ones are dropped.
const SYNC_LOG_KEEP: i64 = 200;

/// One sync, as recorded in the sync log.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SyncLogEntry {
    #[ts(type = "number")]
    pub id: i64,
    pub increment_name: String,
    pub started_at: DateTime<Utc>,
    #[ts(type = "number")]
    pub duration_ms: i64,
    /// "ok", "failed" or "cancelled".
    pub outcome: String,
    pub message: String,
    pub warnings: Vec<String>,
}

pub fn log_sync(
    conn: &Connection,
    increment_id: i64,
    started_at: DateTime<Utc>,
    duration_ms: i64,
    outcome: &str,
    message: &str,
    warnings: &[String],
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO sync_log(increment_id, started_at, duration_ms, outcome, message, warnings)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            increment_id,
            started_at.to_rfc3339(),
            duration_ms,
            outcome,
            message,
            serde_json::to_string(&warnings)?
        ],
    )?;
    conn.execute(
        "DELETE FROM sync_log WHERE id <= (SELECT MAX(id) FROM sync_log) - ?1",
        [SYNC_LOG_KEEP],
    )?;
    Ok(())
}

/// The latest syncs, newest first.
pub fn sync_log(conn: &Connection, limit: u32) -> AppResult<Vec<SyncLogEntry>> {
    let mut stmt = conn.prepare(
        "SELECT l.id, COALESCE(i.name, '(deleted increment)'), l.started_at, l.duration_ms, l.outcome,
                l.message, l.warnings
         FROM sync_log l LEFT JOIN increments i ON i.id = l.increment_id
         ORDER BY l.id DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], |row| {
        Ok(SyncLogEntry {
            id: row.get(0)?,
            increment_name: row.get(1)?,
            started_at: parse_dt_col(row.get::<_, String>(2)?),
            duration_ms: row.get(3)?,
            outcome: row.get(4)?,
            message: row.get(5)?,
            warnings: serde_json::from_str(&row.get::<_, String>(6)?).unwrap_or_default(),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn parse_date_col(s: String) -> NaiveDate {
    NaiveDate::parse_from_str(&s, "%Y-%m-%d").unwrap_or_default()
}

fn parse_dt_col(s: String) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&s)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::test_support::*;
    use crate::domain::model::StatusCategory::*;
    use crate::store::db::open_in_memory;

    #[test]
    fn logs_each_sync_newest_first() {
        let conn = open_in_memory().unwrap();
        let inc = upsert_increment(&conn, None, "Increment 25", "x", date(2026, 1, 5), date(2026, 3, 27)).unwrap();
        log_sync(&conn, inc.id, dt(2026, 1, 6), 1200, "ok", "3 epics", &["w".to_string()]).unwrap();
        log_sync(&conn, inc.id, dt(2026, 1, 7), 300, "cancelled", "Sync cancelled", &[]).unwrap();
        let log = sync_log(&conn, 10).unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!((log[0].outcome.as_str(), log[1].outcome.as_str()), ("cancelled", "ok"));
        assert_eq!((log[1].message.as_str(), log[1].duration_ms), ("3 epics", 1200));
        assert_eq!(log[1].warnings, vec!["w"]);
        assert_eq!(log[0].increment_name, "Increment 25");
    }

    #[test]
    fn round_trips_a_sync_result() {
        let mut conn = open_in_memory().unwrap();
        let inc = upsert_increment(
            &conn,
            None,
            "Increment 25",
            "fixVersion = \"Increment 25\"",
            date(2026, 1, 5),
            date(2026, 3, 27),
        )
        .unwrap();
        assert!(inc.is_active, "first increment should auto-activate");

        let mut ranked = epic("E-1", "Epic One");
        ranked.rank = Some(3);
        let epics = vec![ranked];
        let mut i = issue("A-1", "E-1", 5.0, InProgress);
        i.sprints = vec![IssueSprint {
            sprint_id: 1,
            was_committed: true,
            added_mid_sprint: false,
            done_at_close: Some(false),
        }];
        i.status_events = vec![StatusEvent {
            at: dt(2026, 1, 10),
            from: New,
            to: InProgress,
        }];
        i.spill_count = 1;
        let sprints = vec![sprint(1, "S1", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 19))];

        let warnings = vec!["2 issue(s) were skipped".to_string()];
        save_sync_result(&mut conn, inc.id, &epics, &[i], &sprints, &[], None, &warnings).unwrap();

        let bundle = load_bundle(&conn, inc.id).unwrap();
        assert_eq!(bundle.epics[0].rank, Some(3));
        assert_eq!(bundle.sync_warnings, warnings);
        assert_eq!(bundle.epics.len(), 1);
        assert_eq!(bundle.issues.len(), 1);
        assert_eq!(bundle.sprints.len(), 1);
        assert_eq!(bundle.snapshots.len(), 1);
        assert!(bundle.last_synced.is_some());
        let loaded = &bundle.issues[0];
        assert_eq!(loaded.spill_count, 1);
        assert_eq!(loaded.sprints.len(), 1);
        assert_eq!(loaded.status_events.len(), 1);
        assert_eq!(loaded.sprints[0].done_at_close, Some(false));

        // Second sync without the epic keeps it, badged removed-from-plan.
        save_sync_result(&mut conn, inc.id, &[], &[], &[], &[], None, &[]).unwrap();
        let bundle = load_bundle(&conn, inc.id).unwrap();
        assert_eq!(bundle.epics.len(), 1);
        assert!(bundle.epics[0].removed_from_plan);
    }

    fn two_increments(conn: &Connection) -> (Increment, Increment) {
        let a = upsert_increment(conn, None, "Increment 24", "a", date(2025, 10, 1), date(2025, 12, 26)).unwrap();
        let b = upsert_increment(conn, None, "Increment 25", "b", date(2026, 1, 5), date(2026, 3, 27)).unwrap();
        (a, b)
    }

    fn keys(bundle: &IncrementBundle) -> (Vec<String>, Vec<String>) {
        let mut e: Vec<String> = bundle.epics.iter().map(|e| e.key.clone()).collect();
        let mut i: Vec<String> = bundle.issues.iter().map(|i| i.key.clone()).collect();
        e.sort();
        i.sort();
        (e, i)
    }

    #[test]
    fn shared_epic_stays_in_both_increments_whatever_the_sync_order() {
        // A carried-over epic (fixVersion 24 and 25) is matched by both JQLs.
        let shared = epic("E-1", "Carried epic");
        let child = issue("A-1", "E-1", 5.0, InProgress);

        for inc25_first in [true, false] {
            let mut conn = open_in_memory().unwrap();
            let (inc24, inc25) = two_increments(&conn);
            let order = if inc25_first { [inc25.id, inc24.id] } else { [inc24.id, inc25.id] };
            for id in order {
                save_sync_result(&mut conn, id, &[shared.clone()], &[child.clone()], &[], &[], None, &[]).unwrap();
            }
            for id in [inc24.id, inc25.id] {
                let b = load_bundle(&conn, id).unwrap();
                assert_eq!(keys(&b), (vec!["E-1".into()], vec!["A-1".into()]));
                assert!(!b.epics[0].removed_from_plan);
            }
        }
    }

    #[test]
    fn issue_reparented_into_another_increment_does_not_abort_sync() {
        let mut conn = open_in_memory().unwrap();
        let (inc24, inc25) = two_increments(&conn);
        save_sync_result(&mut conn, inc24.id, &[epic("E-1", "Old")], &[issue("A-1", "E-1", 3.0, New)], &[], &[], None, &[])
            .unwrap();
        // A-1 is moved under E-2 (Increment 25) in Jira; Increment 24 is not re-synced.
        save_sync_result(&mut conn, inc25.id, &[epic("E-2", "New")], &[issue("A-1", "E-2", 3.0, New)], &[], &[], None, &[])
            .unwrap();
        assert_eq!(load_bundle(&conn, inc25.id).unwrap().issues[0].epic_key, "E-2");
        assert_eq!(load_bundle(&conn, inc24.id).unwrap().issues[0].epic_key, "E-1");
    }

    #[test]
    fn removed_epic_keeps_its_children_but_leaves_the_snapshot() {
        let mut conn = open_in_memory().unwrap();
        let inc = upsert_increment(&conn, None, "Increment 25", "x", date(2026, 1, 5), date(2026, 3, 27)).unwrap();
        let epics = [epic("E-1", "Stays"), epic("E-2", "Leaves the JQL")];
        let issues = [issue("A-1", "E-1", 5.0, Done), issue("A-2", "E-2", 8.0, Done)];
        save_sync_result(&mut conn, inc.id, &epics, &issues, &[], &[], None, &[]).unwrap();
        // E-2 no longer matches the JQL; the sync still fetches its children.
        save_sync_result(&mut conn, inc.id, &epics[..1], &issues, &[], &[], None, &[]).unwrap();

        let b = load_bundle(&conn, inc.id).unwrap();
        let e2 = b.epics.iter().find(|e| e.key == "E-2").unwrap();
        assert!(e2.removed_from_plan);
        assert!(b.issues.iter().any(|i| i.epic_key == "E-2"), "E-2 keeps its children");
        let last = b.snapshots.last().unwrap();
        assert_eq!(last.scope_sp, 5.0, "only epics still in the plan are scope");
    }

    #[test]
    fn duplicate_issue_in_one_sync_is_stored_once() {
        let mut conn = open_in_memory().unwrap();
        let inc = upsert_increment(&conn, None, "Increment 25", "x", date(2026, 1, 5), date(2026, 3, 27)).unwrap();
        let mut a = issue("A-1", "E-1", 5.0, InProgress);
        a.status_events = vec![StatusEvent { at: dt(2026, 1, 10), from: New, to: InProgress }];
        save_sync_result(&mut conn, inc.id, &[epic("E-1", "Epic")], &[a.clone(), a], &[], &[], None, &[]).unwrap();
        let b = load_bundle(&conn, inc.id).unwrap();
        assert_eq!(b.issues.len(), 1);
        assert_eq!(b.issues[0].status_events.len(), 1);
    }

    #[test]
    fn snapshot_measures_only_work_left_at_increment_start() {
        let mut conn = open_in_memory().unwrap();
        let inc = upsert_increment(&conn, None, "Increment 25", "x", date(2026, 1, 5), date(2026, 3, 27)).unwrap();
        let mut carried = epic("E-1", "Carried over");
        carried.resolved_at = None;
        let mut childless = epic("E-2", "No breakdown");
        childless.sp = Some(8.0);
        childless.status_category = Done;
        childless.resolved_at = Some(dt(2026, 2, 2));
        let mut earlier = issue("A-1", "E-1", 5.0, Done);
        earlier.done_at = Some(dt(2025, 12, 1));
        let mut bug = issue("A-2", "E-1", 3.0, InProgress);
        bug.issue_type = "Bug".into();

        save_sync_result(&mut conn, inc.id, &[carried, childless], &[earlier, bug], &[], &[], None, &[]).unwrap();
        let b = load_bundle(&conn, inc.id).unwrap();
        let snap = b.snapshots.last().unwrap();
        assert_eq!(snap.scope_sp, 11.0, "A-2's 3 SP + the childless epic's 8; A-1 shipped last increment");
        assert_eq!(snap.done_sp, 8.0);
        let bug = b.issues.iter().find(|i| i.key == "A-2").unwrap();
        assert_eq!(bug.issue_type, "Bug");
        let e2 = b.epics.iter().find(|e| e.key == "E-2").unwrap();
        assert_eq!(e2.resolved_at, Some(dt(2026, 2, 2)));
    }

    #[test]
    fn sprint_complete_date_round_trips() {
        let mut conn = open_in_memory().unwrap();
        let inc = upsert_increment(&conn, None, "Increment 25", "x", date(2026, 1, 5), date(2026, 3, 27)).unwrap();
        let mut s = sprint(1, "S1", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 16));
        s.complete_date = Some(dt(2026, 1, 19));
        let mut i = issue("A-1", "E-1", 5.0, Done);
        i.sprints = vec![IssueSprint { sprint_id: 1, was_committed: true, added_mid_sprint: false, done_at_close: Some(true) }];
        save_sync_result(&mut conn, inc.id, &[epic("E-1", "Epic")], &[i], &[s], &[], None, &[]).unwrap();
        let b = load_bundle(&conn, inc.id).unwrap();
        assert_eq!(b.sprints[0].complete_date, Some(dt(2026, 1, 19)));
        assert_eq!(b.sprints[0].closed_at(), Some(dt(2026, 1, 19)));
    }

    #[test]
    fn increment_sprints_and_unplanned_work_round_trip() {
        let mut conn = open_in_memory().unwrap();
        let inc = upsert_increment(&conn, None, "Increment 25", "x", date(2026, 1, 5), date(2026, 3, 27)).unwrap();
        let s1 = sprint(1, "S1", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 16));
        // A board sprint nobody's issue sits in still belongs to the increment.
        let s2 = sprint(2, "S2", SprintState::Active, dt(2026, 1, 19), dt(2026, 1, 30));
        let mut bug = issue("B-1", "", 2.0, New);
        bug.origin = WorkOrigin::NoEpic;
        bug.sprints = vec![IssueSprint { sprint_id: 1, was_committed: false, added_mid_sprint: true, done_at_close: Some(false) }];
        save_sync_result(&mut conn, inc.id, &[epic("E-1", "Epic")], &[bug], &[s1, s2], &[1, 2], None, &[]).unwrap();

        let b = load_bundle(&conn, inc.id).unwrap();
        assert_eq!(b.increment_sprint_ids, vec![1, 2]);
        let mut ids: Vec<i64> = b.sprints.iter().map(|s| s.id).collect();
        ids.sort();
        assert_eq!(ids, vec![1, 2]);
        assert_eq!(b.issues[0].origin, WorkOrigin::NoEpic);
        assert_eq!(b.snapshots.last().unwrap().scope_sp, 0.0, "unplanned work isn't scope");
    }

    #[test]
    fn baseline_is_kept_until_the_start_date_moves() {
        let mut conn = open_in_memory().unwrap();
        let inc = upsert_increment(&conn, None, "Increment 25", "x", date(2026, 1, 5), date(2026, 3, 27)).unwrap();
        let baseline = Baseline {
            taken_at: dt(2026, 1, 5),
            items: vec![BaselineItem { key: "A-1".into(), epic_key: "E-1".into(), summary: "s".into(), sp: 3.0 }],
        };
        save_sync_result(&mut conn, inc.id, &[], &[], &[], &[], Some(&baseline), &[]).unwrap();
        // Later syncs leave it alone.
        save_sync_result(&mut conn, inc.id, &[], &[], &[], &[], None, &[]).unwrap();
        let loaded = load_bundle(&conn, inc.id).unwrap().baseline.expect("frozen");
        assert_eq!(loaded.items, baseline.items);
        assert_eq!(loaded.taken_at, baseline.taken_at);

        // Renaming keeps it; moving the start date drops it.
        upsert_increment(&conn, Some(inc.id), "Increment 25 (renamed)", "x", date(2026, 1, 5), date(2026, 3, 27)).unwrap();
        assert!(load_baseline(&conn, inc.id).unwrap().is_some());
        upsert_increment(&conn, Some(inc.id), "Increment 25", "x", date(2026, 1, 12), date(2026, 3, 27)).unwrap();
        assert!(load_baseline(&conn, inc.id).unwrap().is_none());
    }
}
