//! The epic plan in SQLite: the team's own dates per epic (see
//! `domain::plan` for how they're used and retired).

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{params, Connection};

use crate::domain::plan::SavedPlan;
use crate::error::AppResult;

pub fn load(conn: &Connection) -> AppResult<HashMap<String, SavedPlan>> {
    let mut stmt =
        conn.prepare("SELECT epic_key, start_date, end_date, jira_start, jira_end, saved_at FROM epic_plans")?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            SavedPlan {
                start: parse_date(row.get(1)?),
                end: parse_date(row.get(2)?),
                jira_start: row.get::<_, Option<String>>(3)?.map(parse_date),
                jira_end: row.get::<_, Option<String>>(4)?.map(parse_date),
                saved_at: DateTime::parse_from_rfc3339(&row.get::<_, String>(5)?)
                    .map(|d| d.with_timezone(&Utc))
                    .unwrap_or_default(),
            },
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn put(conn: &Connection, epic_key: &str, plan: &SavedPlan) -> AppResult<()> {
    conn.execute(
        "INSERT INTO epic_plans(epic_key, start_date, end_date, jira_start, jira_end, saved_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(epic_key) DO UPDATE SET start_date = excluded.start_date, end_date = excluded.end_date,
           jira_start = excluded.jira_start, jira_end = excluded.jira_end, saved_at = excluded.saved_at",
        params![
            epic_key,
            plan.start.to_string(),
            plan.end.to_string(),
            plan.jira_start.map(|d| d.to_string()),
            plan.jira_end.map(|d| d.to_string()),
            plan.saved_at.to_rfc3339(),
        ],
    )?;
    Ok(())
}

pub fn remove(conn: &Connection, epic_key: &str) -> AppResult<()> {
    conn.execute("DELETE FROM epic_plans WHERE epic_key = ?1", [epic_key])?;
    Ok(())
}

/// Remember Jira's current dates for a plan that stays.
pub fn rebase(conn: &Connection, epic_key: &str, jira_start: Option<NaiveDate>, jira_end: Option<NaiveDate>) -> AppResult<()> {
    conn.execute(
        "UPDATE epic_plans SET jira_start = ?2, jira_end = ?3 WHERE epic_key = ?1",
        params![epic_key, jira_start.map(|d| d.to_string()), jira_end.map(|d| d.to_string())],
    )?;
    Ok(())
}

fn parse_date(s: String) -> NaiveDate {
    NaiveDate::parse_from_str(&s, "%Y-%m-%d").unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::test_support::*;
    use crate::store::db::open_in_memory;

    #[test]
    fn plans_round_trip_update_and_go() {
        let conn = open_in_memory().unwrap();
        let plan = SavedPlan {
            start: date(2026, 9, 14),
            end: date(2026, 10, 9),
            jira_start: None,
            jira_end: Some(date(2026, 9, 7)),
            saved_at: dt(2026, 9, 10),
        };
        put(&conn, "CA-1", &plan).unwrap();
        assert_eq!(load(&conn).unwrap()["CA-1"], plan);

        let moved = SavedPlan { end: date(2026, 10, 23), ..plan.clone() };
        put(&conn, "CA-1", &moved).unwrap();
        rebase(&conn, "CA-1", Some(date(2026, 9, 1)), None).unwrap();
        let loaded = &load(&conn).unwrap()["CA-1"];
        assert_eq!((loaded.end, loaded.jira_start, loaded.jira_end), (date(2026, 10, 23), Some(date(2026, 9, 1)), None));

        remove(&conn, "CA-1").unwrap();
        assert!(load(&conn).unwrap().is_empty());
    }
}
