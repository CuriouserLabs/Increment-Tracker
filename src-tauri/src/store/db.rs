//! SQLite bootstrap and schema migrations (versioned via `user_version`).

use std::path::Path;

use rusqlite::Connection;

use crate::error::AppResult;

pub fn open_at(path: &Path) -> AppResult<Connection> {
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrate(&conn)?;
    Ok(conn)
}

#[cfg(test)]
pub fn open_in_memory() -> AppResult<Connection> {
    let conn = Connection::open_in_memory()?;
    migrate(&conn)?;
    Ok(conn)
}

fn migrate(conn: &Connection) -> AppResult<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 1 {
        conn.execute_batch(SCHEMA_V1)?;
    }
    if version < 2 {
        conn.execute_batch(MIGRATE_V2)?;
    }
    if version < 3 {
        conn.execute_batch(MIGRATE_V3)?;
    }
    if version < 4 {
        conn.execute_batch(MIGRATE_V4)?;
    }
    if version < 5 {
        conn.execute_batch(MIGRATE_V5)?;
    }
    if version < 6 {
        conn.execute_batch(MIGRATE_V6)?;
    }
    if version < 7 {
        conn.execute_batch(MIGRATE_V7)?;
    }
    if version < 8 {
        conn.execute_batch(MIGRATE_V8)?;
    }
    Ok(())
}

const SCHEMA_V1: &str = r#"
            CREATE TABLE IF NOT EXISTS settings (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS increments (
                id         INTEGER PRIMARY KEY AUTOINCREMENT,
                name       TEXT NOT NULL,
                jql        TEXT NOT NULL,
                start_date TEXT NOT NULL,
                end_date   TEXT NOT NULL,
                is_active  INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS epics (
                key               TEXT PRIMARY KEY,
                increment_id      INTEGER NOT NULL,
                name              TEXT NOT NULL,
                owner             TEXT,
                sp                REAL,
                start_date        TEXT,
                end_date          TEXT,
                status_category   TEXT NOT NULL,
                carried_from      TEXT,
                removed_from_plan INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS issues (
                key               TEXT PRIMARY KEY,
                epic_key          TEXT NOT NULL,
                summary           TEXT NOT NULL,
                sp                REAL,
                effective_sp      REAL NOT NULL,
                sp_imputed        INTEGER NOT NULL,
                status            TEXT NOT NULL,
                status_category   TEXT NOT NULL,
                resolution        TEXT,
                descoped          INTEGER NOT NULL,
                blocked           INTEGER NOT NULL,
                assignee          TEXT,
                created           TEXT NOT NULL,
                done_at           TEXT,
                reopened          INTEGER NOT NULL,
                current_sprint_id INTEGER,
                spill_count       INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_issues_epic ON issues(epic_key);
            CREATE TABLE IF NOT EXISTS sprints (
                id         INTEGER PRIMARY KEY,
                name       TEXT NOT NULL,
                state      TEXT NOT NULL,
                start_date TEXT,
                end_date   TEXT,
                board_id   INTEGER
            );
            CREATE TABLE IF NOT EXISTS issue_sprints (
                issue_key        TEXT NOT NULL,
                sprint_id        INTEGER NOT NULL,
                was_committed    INTEGER NOT NULL,
                added_mid_sprint INTEGER NOT NULL,
                done_at_close    INTEGER,
                PRIMARY KEY (issue_key, sprint_id)
            );
            CREATE TABLE IF NOT EXISTS status_events (
                id            INTEGER PRIMARY KEY AUTOINCREMENT,
                issue_key     TEXT NOT NULL,
                at            TEXT NOT NULL,
                from_category TEXT NOT NULL,
                to_category   TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_status_events_issue ON status_events(issue_key);
            CREATE TABLE IF NOT EXISTS snapshots (
                id             INTEGER PRIMARY KEY AUTOINCREMENT,
                increment_id   INTEGER NOT NULL,
                taken_at       TEXT NOT NULL,
                done_sp        REAL NOT NULL,
                scope_sp       REAL NOT NULL,
                in_progress_sp REAL NOT NULL
            );
            CREATE TABLE IF NOT EXISTS sync_state (
                increment_id   INTEGER PRIMARY KEY,
                last_full_sync TEXT NOT NULL
            );
            PRAGMA user_version = 1;
"#;

/// v2: epics and issues are cached per increment. v1 keyed them by Jira key
/// alone, so an epic planned in two increments (carried over) belonged to
/// whichever increment synced last. The cache is rebuilt on the next sync;
/// settings, increments and snapshots are kept.
const MIGRATE_V2: &str = r#"
            BEGIN;
            DROP TABLE IF EXISTS issue_sprints;
            DROP TABLE IF EXISTS status_events;
            DROP TABLE IF EXISTS issues;
            DROP TABLE IF EXISTS epics;
            DELETE FROM sync_state;
            CREATE TABLE epics (
                increment_id      INTEGER NOT NULL,
                key               TEXT NOT NULL,
                name              TEXT NOT NULL,
                owner             TEXT,
                sp                REAL,
                start_date        TEXT,
                end_date          TEXT,
                status_category   TEXT NOT NULL,
                carried_from      TEXT,
                removed_from_plan INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (increment_id, key)
            );
            CREATE TABLE issues (
                increment_id      INTEGER NOT NULL,
                key               TEXT NOT NULL,
                epic_key          TEXT NOT NULL,
                summary           TEXT NOT NULL,
                sp                REAL,
                effective_sp      REAL NOT NULL,
                sp_imputed        INTEGER NOT NULL,
                status            TEXT NOT NULL,
                status_category   TEXT NOT NULL,
                resolution        TEXT,
                descoped          INTEGER NOT NULL,
                blocked           INTEGER NOT NULL,
                assignee          TEXT,
                created           TEXT NOT NULL,
                done_at           TEXT,
                reopened          INTEGER NOT NULL,
                current_sprint_id INTEGER,
                spill_count       INTEGER NOT NULL,
                PRIMARY KEY (increment_id, key)
            );
            CREATE INDEX idx_issues_epic ON issues(increment_id, epic_key);
            CREATE TABLE issue_sprints (
                increment_id     INTEGER NOT NULL,
                issue_key        TEXT NOT NULL,
                sprint_id        INTEGER NOT NULL,
                was_committed    INTEGER NOT NULL,
                added_mid_sprint INTEGER NOT NULL,
                done_at_close    INTEGER,
                PRIMARY KEY (increment_id, issue_key, sprint_id)
            );
            CREATE TABLE status_events (
                id            INTEGER PRIMARY KEY AUTOINCREMENT,
                increment_id  INTEGER NOT NULL,
                issue_key     TEXT NOT NULL,
                at            TEXT NOT NULL,
                from_category TEXT NOT NULL,
                to_category   TEXT NOT NULL
            );
            CREATE INDEX idx_status_events_issue ON status_events(increment_id, issue_key);
            ALTER TABLE sprints ADD COLUMN complete_date TEXT;
            PRAGMA user_version = 2;
            COMMIT;
"#;

/// v3: issue type (estimate imputation is per type) and epic resolution
/// date (dates a childless epic's completion). Filled by the next sync.
const MIGRATE_V3: &str = r#"
            BEGIN;
            ALTER TABLE issues ADD COLUMN issue_type TEXT NOT NULL DEFAULT '';
            ALTER TABLE epics ADD COLUMN resolved_at TEXT;
            PRAGMA user_version = 3;
            COMMIT;
"#;

/// v4: sprint work from outside the plan (`issues.origin`), the sprints
/// each increment runs in, and the scope baseline frozen at increment start.
const MIGRATE_V4: &str = r#"
            BEGIN;
            ALTER TABLE issues ADD COLUMN origin TEXT NOT NULL DEFAULT 'planned';
            CREATE TABLE increment_sprints (
                increment_id INTEGER NOT NULL,
                sprint_id    INTEGER NOT NULL,
                PRIMARY KEY (increment_id, sprint_id)
            );
            CREATE TABLE baselines (
                increment_id INTEGER PRIMARY KEY,
                taken_at     TEXT NOT NULL
            );
            CREATE TABLE baseline_items (
                increment_id INTEGER NOT NULL,
                key          TEXT NOT NULL,
                epic_key     TEXT NOT NULL,
                summary      TEXT NOT NULL,
                sp           REAL NOT NULL,
                PRIMARY KEY (increment_id, key)
            );
            PRAGMA user_version = 4;
            COMMIT;
"#;

/// v5: epics' Jira rank (the PO's priority order) and the last sync's
/// warnings, so the data-health view can show them after a restart.
const MIGRATE_V5: &str = r#"
            BEGIN;
            ALTER TABLE epics ADD COLUMN rank INTEGER;
            ALTER TABLE sync_state ADD COLUMN warnings TEXT NOT NULL DEFAULT '[]';
            PRAGMA user_version = 5;
            COMMIT;
"#;

/// v6: a log of every sync — when, how long, and how it went.
const MIGRATE_V6: &str = r#"
            BEGIN;
            CREATE TABLE sync_log (
                id           INTEGER PRIMARY KEY AUTOINCREMENT,
                increment_id INTEGER NOT NULL,
                started_at   TEXT NOT NULL,
                duration_ms  INTEGER NOT NULL,
                outcome      TEXT NOT NULL,
                message      TEXT NOT NULL,
                warnings     TEXT NOT NULL DEFAULT '[]'
            );
            PRAGMA user_version = 6;
            COMMIT;
"#;

/// v7: the epic plan, the team's own start and end dates per epic. Keyed by
/// epic alone (an epic's dates don't depend on the increment viewing it)
/// and not part of the Jira cache, so clearing cached data keeps it.
const MIGRATE_V7: &str = r#"
            BEGIN;
            CREATE TABLE epic_plans (
                epic_key   TEXT PRIMARY KEY,
                start_date TEXT NOT NULL,
                end_date   TEXT NOT NULL,
                jira_start TEXT,
                jira_end   TEXT,
                saved_at   TEXT NOT NULL
            );
            PRAGMA user_version = 7;
            COMMIT;
"#;

/// v8: each epic's colour in Jira.
const MIGRATE_V8: &str = r#"
            BEGIN;
            ALTER TABLE epics ADD COLUMN color TEXT;
            PRAGMA user_version = 8;
            COMMIT;
"#;

pub fn get_setting(conn: &Connection, key: &str) -> AppResult<Option<String>> {
    let mut stmt = conn.prepare("SELECT value FROM settings WHERE key = ?1")?;
    let mut rows = stmt.query([key])?;
    Ok(match rows.next()? {
        Some(row) => Some(row.get(0)?),
        None => None,
    })
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO settings(key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_migration_keeps_configuration_and_resets_the_cache() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA_V1).unwrap();
        conn.execute_batch(
            "INSERT INTO settings(key, value) VALUES ('projects', '[\"ABC\"]');
             INSERT INTO increments(name, jql, start_date, end_date, is_active)
               VALUES ('Increment 25', 'x', '2026-01-05', '2026-03-27', 1);
             INSERT INTO epics(key, increment_id, name, status_category) VALUES ('E-1', 1, 'Epic', 'new');
             INSERT INTO sprints(id, name, state) VALUES (7, 'S7', 'closed');
             INSERT INTO snapshots(increment_id, taken_at, done_sp, scope_sp, in_progress_sp)
               VALUES (1, '2026-01-10T00:00:00Z', 1, 10, 2);
             INSERT INTO sync_state(increment_id, last_full_sync) VALUES (1, '2026-01-10T00:00:00Z');",
        )
        .unwrap();

        migrate(&conn).unwrap();

        let count = |table: &str| -> i64 {
            conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(get_setting(&conn, "projects").unwrap().as_deref(), Some("[\"ABC\"]"));
        assert_eq!(count("increments"), 1);
        assert_eq!(count("snapshots"), 1);
        assert_eq!(count("sprints"), 1);
        assert_eq!(count("epics"), 0, "cache rebuilt on next sync");
        assert_eq!(count("sync_state"), 0, "increment shows as not yet synced");
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 8);

        // The same epic can now be cached for two increments.
        conn.execute_batch(
            "INSERT INTO epics(increment_id, key, name, status_category) VALUES (1, 'E-1', 'Epic', 'new');
             INSERT INTO epics(increment_id, key, name, status_category) VALUES (2, 'E-1', 'Epic', 'new');",
        )
        .unwrap();
    }
}
