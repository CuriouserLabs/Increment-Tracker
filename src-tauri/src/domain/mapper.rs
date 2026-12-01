//! Boundary between Jira wire DTOs and the domain. Mapping happens in two
//! phases because sprint *dates* (needed to decide commitment and
//! done-at-close) may only be known after the agile API is consulted:
//!
//! 1. `map_issue` — parse fields + changelog into a `MappedIssue` that still
//!    carries raw sprint references and sprint-added timestamps.
//! 2. `attach_sprints` — with full sprint metadata, derive the
//!    `IssueSprint` facts (committed / added mid-sprint / done at close)
//!    and the spill count.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use regex::Regex;

use crate::jira::dto::{ChangelogDto, HistoryDto, IssueDto, StatusDto};
use crate::jira::fields::FieldMapping;
use crate::jira::plan_field::version_names;

use super::model::*;

/// Grace window after sprint start during which joining still counts as
/// "committed" (planning meetings often run on day one).
const COMMITMENT_GRACE_HOURS: i64 = 24;

#[derive(Debug, Clone)]
pub struct SprintRef {
    pub id: i64,
    pub name: Option<String>,
    pub state: Option<SprintState>,
    pub start_date: Option<DateTime<Utc>>,
    pub end_date: Option<DateTime<Utc>>,
    pub complete_date: Option<DateTime<Utc>>,
}

#[derive(Debug)]
pub struct MappedIssue {
    pub issue: Issue,
    pub sprint_refs: Vec<SprintRef>,
    /// When (per changelog) each sprint id was first attached to the issue.
    pub sprint_added_at: HashMap<i64, DateTime<Utc>>,
    /// When the issue was last attached to an epic; `None` when the
    /// changelog has no record (linked since creation).
    pub epic_linked_at: Option<DateTime<Utc>>,
}

/// Status → category lookup for current statuses and changelog replay.
/// Changelog items carry the status id (`from`/`to`) as well as its name;
/// the id is authoritative because names get renamed and, in team-managed
/// projects, the same name can exist with different categories. Statuses
/// the team doesn't count as delivered are demoted from Done to in progress.
#[derive(Debug, Clone, Default)]
pub struct StatusCategories {
    by_id: HashMap<String, StatusCategory>,
    by_name: HashMap<String, StatusCategory>,
    not_done: HashSet<String>,
}

impl StatusCategories {
    /// Category of a status, `fallback` when Jira didn't list it.
    pub fn categorize(&self, id: Option<&str>, name: Option<&str>, fallback: StatusCategory) -> StatusCategory {
        let cat = id
            .and_then(|id| self.by_id.get(id))
            .or_else(|| name.and_then(|n| self.by_name.get(&normalize_name(n))))
            .copied()
            .unwrap_or(fallback);
        let not_delivered = name.is_some_and(|n| self.not_done.contains(&normalize_name(n)));
        if cat == StatusCategory::Done && not_delivered {
            StatusCategory::InProgress
        } else {
            cat
        }
    }

    pub fn lookup(&self, id: Option<&str>, name: Option<&str>) -> StatusCategory {
        self.categorize(id, name, StatusCategory::InProgress)
    }
}

/// `not_done` names done-category statuses that don't count as delivered.
pub fn build_status_categories(statuses: &[StatusDto], not_done: &[String]) -> StatusCategories {
    let mut out = StatusCategories {
        not_done: not_done.iter().map(|n| normalize_name(n)).collect(),
        ..Default::default()
    };
    for s in statuses {
        let mut cat = s
            .status_category
            .as_ref()
            .map(|c| StatusCategory::from_jira_key(&c.key))
            .unwrap_or(StatusCategory::InProgress);
        if cat == StatusCategory::Done && out.not_done.contains(&normalize_name(&s.name)) {
            cat = StatusCategory::InProgress;
        }
        if let Some(id) = &s.id {
            out.by_id.insert(id.clone(), cat);
        }
        out.by_name.entry(normalize_name(&s.name)).or_insert(cat);
    }
    out
}

// ---------------------------------------------------------------------------
// Field-value helpers
// ---------------------------------------------------------------------------

fn get_str(fields: &serde_json::Value, path: &[&str]) -> Option<String> {
    let mut v = fields;
    for p in path {
        v = v.get(p)?;
    }
    v.as_str().map(|s| s.to_string())
}

fn get_f64(fields: &serde_json::Value, field: &str) -> Option<f64> {
    fields.get(field).and_then(|v| v.as_f64())
}

/// The first story-point field that carries a number.
fn story_points(fields: &serde_json::Value, mapping: &FieldMapping) -> Option<f64> {
    mapping.story_point_fields().find_map(|id| get_f64(fields, id))
}

/// An issue's status category under the team's done definition, falling
/// back to the category Jira embedded in the field.
fn status_category(fields: &serde_json::Value, statuses: &StatusCategories) -> StatusCategory {
    let embedded = get_str(fields, &["status", "statusCategory", "key"])
        .map(|k| StatusCategory::from_jira_key(&k))
        .unwrap_or(StatusCategory::New);
    statuses.categorize(
        get_str(fields, &["status", "id"]).as_deref(),
        get_str(fields, &["status", "name"]).as_deref(),
        embedded,
    )
}

pub fn parse_jira_datetime(s: &str) -> Option<DateTime<Utc>> {
    // Jira: "2026-01-15T10:30:00.000+0530" (no colon in offset) or RFC3339.
    DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f%z")
        .ok()
        .or_else(|| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
        .or_else(|| {
            NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .ok()
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .map(|nd| nd.and_utc())
        })
}

pub fn parse_jira_date(s: &str) -> Option<NaiveDate> {
    let head = if s.len() >= 10 { &s[..10] } else { s };
    NaiveDate::parse_from_str(head, "%Y-%m-%d").ok()
}

// ---------------------------------------------------------------------------
// Sprint field parsing (Cloud objects and Data Center toString blobs)
// ---------------------------------------------------------------------------

pub fn parse_sprint_field(value: Option<&serde_json::Value>) -> Vec<SprintRef> {
    let Some(serde_json::Value::Array(items)) = value else {
        return vec![];
    };
    let mut refs: Vec<SprintRef> = Vec::new();
    for item in items {
        let parsed = match item {
            serde_json::Value::Object(_) => parse_sprint_object(item),
            serde_json::Value::String(s) => parse_sprint_blob(s),
            _ => None,
        };
        if let Some(r) = parsed {
            if !refs.iter().any(|existing| existing.id == r.id) {
                refs.push(r);
            }
        }
    }
    refs
}

fn parse_sprint_object(v: &serde_json::Value) -> Option<SprintRef> {
    Some(SprintRef {
        id: v.get("id")?.as_i64()?,
        name: v.get("name").and_then(|n| n.as_str()).map(String::from),
        state: v
            .get("state")
            .and_then(|s| s.as_str())
            .map(SprintState::from_jira),
        start_date: v
            .get("startDate")
            .and_then(|d| d.as_str())
            .and_then(parse_jira_datetime),
        end_date: v
            .get("endDate")
            .and_then(|d| d.as_str())
            .and_then(parse_jira_datetime),
        complete_date: v
            .get("completeDate")
            .and_then(|d| d.as_str())
            .and_then(parse_jira_datetime),
    })
}

/// Data Center serializes sprints as
/// `com.atlassian.greenhopper...Sprint@1a2b[id=42,state=CLOSED,name=Sprint 3,startDate=...,endDate=...,...]`.
fn parse_sprint_blob(s: &str) -> Option<SprintRef> {
    fn capture(re: &str, s: &str) -> Option<String> {
        Regex::new(re)
            .ok()?
            .captures(s)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())
            .filter(|v| !v.is_empty() && v != "<null>")
    }
    let id = capture(r"id=(\d+)", s)?.parse::<i64>().ok()?;
    Some(SprintRef {
        id,
        name: capture(r"name=([^,\]]+)", s),
        state: capture(r"state=([A-Za-z]+)", s)
            .as_deref()
            .map(SprintState::from_jira),
        start_date: capture(r"startDate=([^,\]]+)", s)
            .as_deref()
            .and_then(parse_jira_datetime),
        end_date: capture(r"endDate=([^,\]]+)", s)
            .as_deref()
            .and_then(parse_jira_datetime),
        complete_date: capture(r"completeDate=([^,\]]+)", s)
            .as_deref()
            .and_then(parse_jira_datetime),
    })
}

// ---------------------------------------------------------------------------
// Changelog parsing
// ---------------------------------------------------------------------------

#[derive(Default)]
struct ParsedChangelog {
    status_events: Vec<StatusEvent>,
    sprint_added_at: HashMap<i64, DateTime<Utc>>,
    epic_linked_at: Option<DateTime<Utc>>,
}

fn parse_changelog(changelog: Option<&ChangelogDto>, statuses: &StatusCategories) -> ParsedChangelog {
    let mut status_events: Vec<StatusEvent> = Vec::new();
    let mut sprint_added_at: HashMap<i64, DateTime<Utc>> = HashMap::new();
    let mut epic_linked_at: Option<DateTime<Utc>> = None;

    let Some(log) = changelog else {
        return ParsedChangelog::default();
    };

    // Replay oldest first: embedded and paged changelogs don't agree on order.
    let mut histories: Vec<(DateTime<Utc>, &HistoryDto)> = log
        .histories
        .iter()
        .filter_map(|h| parse_jira_datetime(&h.created).map(|at| (at, h)))
        .collect();
    histories.sort_by_key(|(at, _)| *at);

    for (at, history) in histories {
        for item in &history.items {
            match item.field.to_lowercase().as_str() {
                "status" => {
                    status_events.push(StatusEvent {
                        at,
                        from: statuses.lookup(item.from.as_deref(), item.from_string.as_deref()),
                        to: statuses.lookup(item.to.as_deref(), item.to_string.as_deref()),
                    });
                }
                "sprint" => {
                    let ids = |s: &Option<String>| -> Vec<i64> {
                        s.as_deref()
                            .unwrap_or("")
                            .split(',')
                            .filter_map(|p| p.trim().parse::<i64>().ok())
                            .collect()
                    };
                    let before = ids(&item.from);
                    for id in ids(&item.to) {
                        if !before.contains(&id) {
                            sprint_added_at.entry(id).or_insert(at);
                        }
                    }
                }
                // Data Center logs "Epic Link"; Cloud logs the parent change.
                "epic link" | "parent" | "issueparentassociation" => {
                    let linked = item.to.as_deref().is_some_and(|t| !t.trim().is_empty());
                    if linked {
                        epic_linked_at = Some(at);
                    }
                }
                _ => {}
            }
        }
    }
    status_events.sort_by_key(|e| e.at);
    ParsedChangelog {
        status_events,
        sprint_added_at,
        epic_linked_at,
    }
}

// ---------------------------------------------------------------------------
// Epic mapping
// ---------------------------------------------------------------------------

/// `plan_fields` are the version fields the increment plans with (Fix
/// Version, or a custom one such as "Planned Fix Version");
/// `earlier_increments` are the names of configured increments that started
/// before this one.
pub fn map_epic(
    dto: &IssueDto,
    mapping: &FieldMapping,
    plan_fields: &[String],
    increment_name: &str,
    earlier_increments: &[String],
    statuses: &StatusCategories,
) -> Epic {
    let f = &dto.fields;
    let versions: Vec<&str> = plan_fields.iter().flat_map(|id| version_names(f, id)).collect();

    let date_field = |id: &Option<String>| -> Option<NaiveDate> {
        id.as_ref()
            .and_then(|id| get_str(f, &[id.as_str()]))
            .as_deref()
            .and_then(parse_jira_date)
    };

    Epic {
        key: dto.key.clone(),
        name: get_str(f, &["summary"]).unwrap_or_else(|| dto.key.clone()),
        owner: get_str(f, &["assignee", "displayName"]),
        sp: story_points(f, mapping),
        start_date: date_field(&mapping.epic_start),
        end_date: date_field(&mapping.epic_end),
        status_category: status_category(f, statuses),
        resolved_at: get_str(f, &["resolutiondate"])
            .as_deref()
            .and_then(parse_jira_datetime),
        carried_from: carried_from(&versions, increment_name, earlier_increments),
        removed_from_plan: false,
        rank: None,
        dates_from_plan: false,
        color: None,
    }
}

/// The epic's Jira colour, from the first of `fields` that holds one.
pub fn epic_color(dto: &IssueDto, fields: &[String]) -> Option<String> {
    fields.iter().find_map(|id| {
        get_str(&dto.fields, &[id.as_str()])
            .or_else(|| get_str(&dto.fields, &[id.as_str(), "value"]))
            .as_deref()
            .and_then(crate::domain::colors::from_jira)
    })
}

/// When the epic was last changed in Jira (any field).
pub fn epic_updated_at(dto: &IssueDto) -> Option<DateTime<Utc>> {
    get_str(&dto.fields, &["updated"]).as_deref().and_then(parse_jira_datetime)
}

/// The increment an epic was carried over from: among its fix versions,
/// the earliest that is either a configured earlier increment or named
/// like this one with a lower number ("Increment 24" before "Increment
/// 25"). Release versions and later increments don't count.
fn carried_from(versions: &[&str], current: &str, earlier: &[String]) -> Option<String> {
    let current_numbered = numbered_name(current);
    let mut found: Vec<(Option<i64>, &str)> = versions
        .iter()
        .filter(|v| !v.eq_ignore_ascii_case(current))
        .filter_map(|v| {
            let numbered = numbered_name(v);
            let configured = earlier.iter().any(|e| e.eq_ignore_ascii_case(v));
            let lower_in_series = match (&numbered, &current_numbered) {
                (Some((prefix, n)), Some((cur_prefix, cur_n))) => {
                    prefix.eq_ignore_ascii_case(cur_prefix) && n < cur_n
                }
                _ => false,
            };
            (configured || lower_in_series).then(|| (numbered.map(|(_, n)| n), *v))
        })
        .collect();
    found.sort_by_key(|(n, _)| (n.is_none(), *n));
    found.first().map(|(_, v)| v.to_string())
}

/// "Increment 25" → ("Increment", 25).
fn numbered_name(name: &str) -> Option<(String, i64)> {
    let caps = Regex::new(r"^(.*?)\s*(\d+)\s*$").ok()?.captures(name)?;
    Some((caps[1].trim().to_string(), caps[2].parse().ok()?))
}

// ---------------------------------------------------------------------------
// Issue mapping (phase 1)
// ---------------------------------------------------------------------------

pub fn map_issue(
    dto: &IssueDto,
    epic_key: &str,
    mapping: &FieldMapping,
    statuses: &StatusCategories,
    blocked_statuses: &[String],
    done: &DoneDefinition,
) -> MappedIssue {
    let f = &dto.fields;
    let status = get_str(f, &["status", "name"]).unwrap_or_else(|| "Unknown".into());
    let status_category = status_category(f, statuses);
    let resolution = get_str(f, &["resolution", "name"]);
    let descoped = resolution
        .as_deref()
        .map(|r| done.is_descoping(r))
        .unwrap_or(false);
    let blocked = blocked_statuses
        .iter()
        .any(|b| status.eq_ignore_ascii_case(b));
    let created = get_str(f, &["created"])
        .as_deref()
        .and_then(parse_jira_datetime)
        .unwrap_or_else(Utc::now);

    let parsed = parse_changelog(dto.changelog.as_ref(), statuses);
    let done_at = parsed
        .status_events
        .iter()
        .rev()
        .find(|e| e.to == StatusCategory::Done)
        .map(|e| e.at)
        .filter(|_| status_category == StatusCategory::Done);
    let reopened = parsed
        .status_events
        .iter()
        .any(|e| e.from == StatusCategory::Done && e.to != StatusCategory::Done);

    let sprint_refs = parse_sprint_field(mapping.sprint.as_ref().and_then(|id| f.get(id)));
    let sp = story_points(f, mapping);

    let issue = Issue {
        key: dto.key.clone(),
        epic_key: epic_key.to_string(),
        origin: WorkOrigin::Planned,
        issue_type: get_str(f, &["issuetype", "name"]).unwrap_or_default(),
        summary: get_str(f, &["summary"]).unwrap_or_default(),
        sp,
        effective_sp: sp.unwrap_or(0.0),
        sp_imputed: false,
        status,
        status_category,
        resolution,
        descoped,
        blocked,
        assignee: get_str(f, &["assignee", "displayName"]),
        created,
        done_at,
        reopened,
        current_sprint_id: None,
        sprints: vec![],
        status_events: parsed.status_events,
        spill_count: 0,
    };

    MappedIssue {
        issue,
        sprint_refs,
        sprint_added_at: parsed.sprint_added_at,
        epic_linked_at: parsed.epic_linked_at,
    }
}

// ---------------------------------------------------------------------------
// Issue finalization (phase 2)
// ---------------------------------------------------------------------------

/// Attach sprint facts once full sprint metadata is known.
pub fn attach_sprints(mapped: MappedIssue, sprints: &HashMap<i64, Sprint>) -> Issue {
    let mut issue = mapped.issue;
    let grace = Duration::hours(COMMITMENT_GRACE_HOURS);

    let mut links: Vec<IssueSprint> = Vec::new();
    let state_of = |r: &SprintRef| {
        sprints
            .get(&r.id)
            .map(|s| s.state)
            .or(r.state)
            .unwrap_or(SprintState::Future)
    };
    let start_of = |r: &SprintRef| sprints.get(&r.id).and_then(|s| s.start_date).or(r.start_date);
    // Chronological; unstarted (future) sprints last, then by id.
    let mut refs = mapped.sprint_refs;
    refs.sort_by_key(|r| {
        let start = start_of(r);
        (start.is_none(), start, r.id)
    });

    for r in &refs {
        let meta = sprints.get(&r.id);
        let state = state_of(r);
        let start = start_of(r);
        // Judge "done at close" when the sprint was actually closed, as
        // Jira's Sprint Report does; the planned end is only a fallback.
        let closed_at = meta
            .and_then(|s| s.complete_date)
            .or(r.complete_date)
            .or_else(|| meta.and_then(|s| s.end_date))
            .or(r.end_date);

        // When the changelog has no record of this sprint being added, the
        // association predates our visibility — treat it as planned-in.
        let added_at = mapped
            .sprint_added_at
            .get(&r.id)
            .copied()
            .unwrap_or(issue.created);
        let was_committed = match start {
            Some(s) => added_at <= s + grace,
            None => true,
        };
        let done_at_close = match (state, closed_at) {
            (SprintState::Closed, Some(at)) => Some(issue.category_at(at) == StatusCategory::Done),
            (SprintState::Closed, None) => Some(issue.status_category == StatusCategory::Done),
            _ => None,
        };
        links.push(IssueSprint {
            sprint_id: r.id,
            was_committed,
            added_mid_sprint: !was_committed,
            done_at_close,
        });
    }

    issue.spill_count = links
        .iter()
        .filter(|l| l.done_at_close == Some(false))
        .count() as u32
        * (!issue.descoped) as u32;

    // Where the issue sits now: its active sprint, else the next future one
    // it is planned into, else the latest closed one.
    let in_state = |st: SprintState| refs.iter().filter(move |r| state_of(r) == st);
    issue.current_sprint_id = in_state(SprintState::Active)
        .next()
        .or_else(|| in_state(SprintState::Future).next())
        .or_else(|| in_state(SprintState::Closed).last())
        .map(|r| r.id);

    issue.sprints = links;
    issue
}

pub fn sprint_from_ref(r: &SprintRef) -> Sprint {
    Sprint {
        id: r.id,
        name: r.name.clone().unwrap_or_else(|| format!("Sprint {}", r.id)),
        state: r.state.unwrap_or(SprintState::Future),
        start_date: r.start_date,
        end_date: r.end_date,
        complete_date: r.complete_date,
        board_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::test_support::*;
    use serde_json::json;

    fn mapping() -> FieldMapping {
        FieldMapping {
            story_points: Some("customfield_10016".into()),
            story_points_fallbacks: vec![],
            epic_link: Some("customfield_10014".into()),
            sprint: Some("customfield_10020".into()),
            epic_start: None,
            epic_end: Some("duedate".into()),
        }
    }

    fn statuses() -> StatusCategories {
        let dtos: Vec<StatusDto> = serde_json::from_value(json!([
            { "id": "1", "name": "To Do", "statusCategory": { "key": "new" } },
            { "id": "3", "name": "In Progress", "statusCategory": { "key": "indeterminate" } },
            { "id": "10001", "name": "Done", "statusCategory": { "key": "done" } }
        ]))
        .unwrap();
        build_status_categories(&dtos, &[])
    }

    fn issue_dto(fields: serde_json::Value, changelog: Option<serde_json::Value>) -> IssueDto {
        let mut v = json!({ "key": "ABC-1", "fields": fields });
        if let Some(c) = changelog {
            v["changelog"] = c;
        }
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn parses_cloud_sprint_objects_and_dc_blobs() {
        let cloud = json!([{ "id": 7, "name": "Sprint 7", "state": "active",
            "startDate": "2026-05-01T08:00:00.000Z", "endDate": "2026-05-14T18:00:00.000Z" }]);
        let refs = parse_sprint_field(Some(&cloud));
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].id, 7);
        assert_eq!(refs[0].state, Some(SprintState::Active));
        assert!(refs[0].start_date.is_some());

        let dc = json!([
            "com.atlassian.greenhopper.service.sprint.Sprint@a1[id=42,rapidViewId=4,state=CLOSED,name=Sprint 3,startDate=2026-01-05T09:00:00.000+05:30,endDate=2026-01-19T17:00:00.000+05:30,completeDate=2026-01-19T17:01:00.000+05:30,sequence=42]"
        ]);
        let refs = parse_sprint_field(Some(&dc));
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].id, 42);
        assert_eq!(refs[0].name.as_deref(), Some("Sprint 3"));
        assert_eq!(refs[0].state, Some(SprintState::Closed));
        assert!(refs[0].end_date.is_some());
    }

    #[test]
    fn maps_issue_with_status_history_and_reopen() {
        let dto = issue_dto(
            json!({
                "summary": "Implement thing",
                "status": { "name": "In Progress", "statusCategory": { "key": "indeterminate" } },
                "created": "2026-01-02T10:00:00.000+0000",
                "customfield_10016": 5.0,
                "customfield_10020": []
            }),
            Some(json!({ "histories": [
                { "created": "2026-01-10T10:00:00.000+0000",
                  "items": [{ "field": "status", "fromString": "To Do", "toString": "Done" }] },
                { "created": "2026-01-12T10:00:00.000+0000",
                  "items": [{ "field": "status", "fromString": "Done", "toString": "In Progress" }] }
            ]})),
        );
        let m = map_issue(&dto, "EPIC-1", &mapping(), &statuses(), &["Blocked".into()], &DoneDefinition::default());
        assert_eq!(m.issue.sp, Some(5.0));
        assert!(m.issue.reopened);
        assert_eq!(m.issue.done_at, None); // not currently done
        assert_eq!(m.issue.status_category, StatusCategory::InProgress);
        // Mid-history the issue *was* done.
        assert_eq!(m.issue.category_at(dt(2026, 1, 11)), StatusCategory::Done);
        assert_eq!(m.issue.category_at(dt(2026, 1, 13)), StatusCategory::InProgress);
    }

    #[test]
    fn attach_sprints_derives_commitment_and_spill() {
        // Sprint 1 closed (Jan 5–19), sprint 2 active. Issue committed to S1,
        // not done at S1 close -> one spill.
        let dto = issue_dto(
            json!({
                "summary": "Spilly",
                "status": { "name": "In Progress", "statusCategory": { "key": "indeterminate" } },
                "created": "2026-01-01T10:00:00.000+0000",
                "customfield_10016": 3.0,
                "customfield_10020": [
                    { "id": 1, "name": "S1", "state": "closed" },
                    { "id": 2, "name": "S2", "state": "active" }
                ]
            }),
            None,
        );
        let m = map_issue(&dto, "EPIC-1", &mapping(), &statuses(), &[], &DoneDefinition::default());
        let sprints: HashMap<i64, Sprint> = [
            (1, sprint(1, "S1", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 19))),
            (2, sprint(2, "S2", SprintState::Active, dt(2026, 1, 20), dt(2026, 2, 2))),
        ]
        .into_iter()
        .collect();
        let issue = attach_sprints(m, &sprints);
        assert_eq!(issue.spill_count, 1);
        assert_eq!(issue.current_sprint_id, Some(2));
        let s1 = issue.sprints.iter().find(|l| l.sprint_id == 1).unwrap();
        assert!(s1.was_committed);
        assert_eq!(s1.done_at_close, Some(false));
        let s2 = issue.sprints.iter().find(|l| l.sprint_id == 2).unwrap();
        assert_eq!(s2.done_at_close, None);
    }

    #[test]
    fn mid_sprint_addition_detected_from_changelog() {
        let dto = issue_dto(
            json!({
                "summary": "Added late",
                "status": { "name": "To Do", "statusCategory": { "key": "new" } },
                "created": "2026-01-01T10:00:00.000+0000",
                "customfield_10016": 2.0,
                "customfield_10020": [{ "id": 1, "name": "S1", "state": "closed" }]
            }),
            // Added to sprint 1 well after its start.
            Some(json!({ "histories": [
                { "created": "2026-01-12T10:00:00.000+0000",
                  "items": [{ "field": "Sprint", "from": "", "to": "1" }] }
            ]})),
        );
        let m = map_issue(&dto, "EPIC-1", &mapping(), &statuses(), &[], &DoneDefinition::default());
        let sprints: HashMap<i64, Sprint> =
            [(1, sprint(1, "S1", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 19)))]
                .into_iter()
                .collect();
        let issue = attach_sprints(m, &sprints);
        let s1 = &issue.sprints[0];
        assert!(!s1.was_committed);
        assert!(s1.added_mid_sprint);
    }

    #[test]
    fn status_history_resolves_by_id_when_the_name_changed() {
        // "Shipped" was renamed to "Done" since; the id still resolves.
        let dto = issue_dto(
            json!({
                "summary": "Renamed status",
                "status": { "name": "Done", "statusCategory": { "key": "done" } },
                "created": "2026-01-02T10:00:00.000+0000",
                "customfield_10016": 3.0
            }),
            Some(json!({ "histories": [
                { "created": "2026-01-10T10:00:00.000+0000",
                  "items": [{ "field": "status", "from": "3", "fromString": "In Progress",
                              "to": "10001", "toString": "Shipped" }] }
            ]})),
        );
        let m = map_issue(&dto, "EPIC-1", &mapping(), &statuses(), &[], &DoneDefinition::default());
        assert_eq!(m.issue.status_events[0].to, StatusCategory::Done);
        assert!(m.issue.done_at.is_some());
    }

    #[test]
    fn changelog_order_does_not_matter() {
        let histories = json!([
            { "created": "2026-01-03T10:00:00.000+0000",
              "items": [{ "field": "Sprint", "from": "", "to": "1" }] },
            { "created": "2026-01-08T10:00:00.000+0000",
              "items": [{ "field": "status", "from": "1", "to": "3" }] },
            { "created": "2026-01-12T10:00:00.000+0000",
              "items": [{ "field": "Sprint", "from": "1", "to": "1, 2" },
                        { "field": "status", "from": "3", "to": "10001" }] }
        ]);
        let mut newest_first = histories.as_array().unwrap().clone();
        newest_first.reverse();
        let fields = json!({
            "summary": "x",
            "status": { "name": "Done", "statusCategory": { "key": "done" } },
            "created": "2026-01-01T10:00:00.000+0000"
        });
        let a = map_issue(&issue_dto(fields.clone(), Some(json!({ "histories": histories }))), "E", &mapping(), &statuses(), &[], &DoneDefinition::default());
        let b = map_issue(&issue_dto(fields, Some(json!({ "histories": newest_first }))), "E", &mapping(), &statuses(), &[], &DoneDefinition::default());
        assert_eq!(a.sprint_added_at, b.sprint_added_at);
        assert_eq!(a.sprint_added_at[&1], dt(2026, 1, 3) - Duration::hours(2));
        assert_eq!(a.issue.done_at, b.issue.done_at);
        let cats = |m: &MappedIssue| m.issue.status_events.iter().map(|e| e.to).collect::<Vec<_>>();
        assert_eq!(cats(&a), vec![StatusCategory::InProgress, StatusCategory::Done]);
        assert_eq!(cats(&a), cats(&b));
    }

    #[test]
    fn records_when_the_issue_joined_its_epic() {
        let fields = json!({
            "summary": "Moved in",
            "status": { "name": "To Do", "statusCategory": { "key": "new" } },
            "created": "2026-01-02T10:00:00.000+0000"
        });
        let log = json!({ "histories": [
            { "created": "2026-01-20T10:00:00.000+0000",
              "items": [{ "field": "Epic Link", "from": null, "to": "10500", "toString": "E-1" }] }
        ]});
        let m = map_issue(&issue_dto(fields.clone(), Some(log)), "E-1", &mapping(), &statuses(), &[], &DoneDefinition::default());
        assert_eq!(m.epic_linked_at, Some(dt(2026, 1, 20) - Duration::hours(2)));

        // Cloud logs the parent change instead.
        let cloud = json!({ "histories": [
            { "created": "2026-01-21T10:00:00.000+0000",
              "items": [{ "field": "IssueParentAssociation", "from": null, "to": "10500" }] }
        ]});
        let m = map_issue(&issue_dto(fields.clone(), Some(cloud)), "E-1", &mapping(), &statuses(), &[], &DoneDefinition::default());
        assert_eq!(m.epic_linked_at, Some(dt(2026, 1, 21) - Duration::hours(2)));

        let m = map_issue(&issue_dto(fields, None), "E-1", &mapping(), &statuses(), &[], &DoneDefinition::default());
        assert_eq!(m.epic_linked_at, None);
    }

    #[test]
    fn truncated_changelog_is_detected() {
        let full: ChangelogDto = serde_json::from_value(json!({ "histories": [], "total": 0 })).unwrap();
        let cut: ChangelogDto = serde_json::from_value(json!({
            "histories": [{ "created": "2026-01-03T10:00:00.000+0000", "items": [] }],
            "maxResults": 1, "total": 140
        }))
        .unwrap();
        assert!(!full.is_truncated());
        assert!(cut.is_truncated());
    }

    #[test]
    fn dc_sprint_blob_carries_complete_date() {
        let dc = json!([
            "com.atlassian.greenhopper.service.sprint.Sprint@a1[id=42,rapidViewId=4,state=CLOSED,name=Sprint 3,startDate=2026-01-05T09:00:00.000+05:30,endDate=2026-01-16T17:00:00.000+05:30,completeDate=2026-01-19T11:00:00.000+05:30,sequence=42]"
        ]);
        let r = &parse_sprint_field(Some(&dc))[0];
        assert!(r.complete_date.unwrap() > r.end_date.unwrap());
    }

    fn sprint_ref(id: i64) -> SprintRef {
        SprintRef { id, name: None, state: None, start_date: None, end_date: None, complete_date: None }
    }

    #[test]
    fn done_at_close_is_judged_when_the_sprint_was_actually_closed() {
        // Planned end Fri Jan 16; closed after Monday's review on Jan 19.
        // The issue was finished on the Monday morning.
        let mut i = issue("A-1", "E-1", 5.0, StatusCategory::Done);
        i.status_events = vec![StatusEvent {
            at: dt(2026, 1, 19) - Duration::hours(3),
            from: StatusCategory::InProgress,
            to: StatusCategory::Done,
        }];
        let mapped = MappedIssue { issue: i, sprint_refs: vec![sprint_ref(1)], sprint_added_at: HashMap::new(), epic_linked_at: None };
        let mut s1 = sprint(1, "S1", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 16));
        s1.complete_date = Some(dt(2026, 1, 19));
        let issue = attach_sprints(mapped, &[(1, s1)].into_iter().collect());
        assert_eq!(issue.sprints[0].done_at_close, Some(true));
        assert_eq!(issue.spill_count, 0);
    }

    #[test]
    fn current_sprint_is_the_planned_future_sprint_not_an_old_closed_one() {
        let i = issue("A-1", "E-1", 3.0, StatusCategory::New);
        let mapped = MappedIssue {
            issue: i,
            sprint_refs: vec![sprint_ref(1), sprint_ref(3)],
            sprint_added_at: HashMap::new(),
            epic_linked_at: None,
        };
        let mut future = sprint(3, "Pegasus 25:3", SprintState::Future, dt(2026, 2, 2), dt(2026, 2, 13));
        future.start_date = None;
        future.end_date = None;
        let sprints: HashMap<i64, Sprint> = [
            (1, sprint(1, "Pegasus 24:6", SprintState::Closed, dt(2025, 12, 1), dt(2025, 12, 12))),
            (3, future),
        ]
        .into_iter()
        .collect();
        let issue = attach_sprints(mapped, &sprints);
        assert_eq!(issue.current_sprint_id, Some(3));
        // Links stay chronological, the unstarted sprint last.
        let order: Vec<i64> = issue.sprints.iter().map(|l| l.sprint_id).collect();
        assert_eq!(order, vec![1, 3]);
    }

    #[test]
    fn maps_epic_with_carried_from_and_descoping() {
        let dto = issue_dto(
            json!({
                "summary": "Big Epic",
                "status": { "name": "In Progress", "statusCategory": { "key": "indeterminate" } },
                "assignee": { "displayName": "Kasun" },
                "customfield_10016": 40.0,
                "duedate": "2026-03-15",
                "fixVersions": [{ "name": "Increment 24" }, { "name": "Increment 25" }]
            }),
            None,
        );
        let fix_versions = ["fixVersions".to_string()];
        let epic = map_epic(&dto, &mapping(), &fix_versions, "Increment 25", &[], &statuses());
        assert_eq!(epic.owner.as_deref(), Some("Kasun"));
        assert_eq!(epic.sp, Some(40.0));
        assert_eq!(epic.end_date, Some(date(2026, 3, 15)));
        assert_eq!(epic.carried_from.as_deref(), Some("Increment 24"));

        // Planned with a custom version field: that one is read instead.
        let custom = issue_dto(
            json!({
                "summary": "Planned elsewhere",
                "fixVersions": [{ "name": "Increment 23" }],
                "customfield_22100": [{ "name": "Increment 24" }, { "name": "Increment 25" }]
            }),
            None,
        );
        let planned = ["customfield_22100".to_string()];
        let epic = map_epic(&custom, &mapping(), &planned, "Increment 25", &[], &statuses());
        assert_eq!(epic.carried_from.as_deref(), Some("Increment 24"));

        let done = DoneDefinition::default();
        assert!(done.is_descoping("Won't Do"));
        assert!(done.is_descoping("Duplicate"));
        assert!(!done.is_descoping("Fixed"));
    }

    #[test]
    fn carried_from_is_only_an_earlier_increment() {
        let earlier = vec!["Q4 Planning".to_string()];
        let from = |versions: &[&str]| carried_from(versions, "Increment 25", &earlier);
        // Release versions and later increments aren't "carried from".
        assert_eq!(from(&["v2.3.1", "Increment 25"]), None);
        assert_eq!(from(&["Increment 25", "Increment 26"]), None);
        // Same series, lower number; the earliest one is the origin.
        assert_eq!(from(&["Increment 24", "Increment 23", "Increment 25"]).as_deref(), Some("Increment 23"));
        // A configured earlier increment, whatever its name.
        assert_eq!(from(&["Q4 Planning", "Increment 25"]).as_deref(), Some("Q4 Planning"));
    }

    #[test]
    fn default_done_definition_descopes_wont_fix_and_friends() {
        // Regression: these used to count as delivered.
        let done = DoneDefinition::default();
        for r in ["Won't Fix", "Won’t fix", "Rejected", "Cancelled", "Declined", "Obsolete", "Incomplete"] {
            assert!(done.is_descoping(r), "{r}");
        }
        let custom = DoneDefinition { descoped_resolutions: vec!["Parked".into()], not_done_statuses: vec![] };
        assert!(custom.is_descoping("parked"));
        assert!(!custom.is_descoping("Won't Fix"));

        let dto = issue_dto(
            json!({
                "summary": "Not doing it",
                "status": { "name": "Done", "statusCategory": { "key": "done" } },
                "resolution": { "name": "Won't Fix" },
                "created": "2026-01-02T10:00:00.000+0000"
            }),
            None,
        );
        assert!(map_issue(&dto, "E-1", &mapping(), &statuses(), &[], &done).issue.descoped);
    }

    #[test]
    fn not_done_statuses_count_as_in_progress_now_and_in_history() {
        let dtos: Vec<StatusDto> = serde_json::from_value(json!([
            { "id": "3", "name": "In Progress", "statusCategory": { "key": "indeterminate" } },
            { "id": "20", "name": "Ready for Release", "statusCategory": { "key": "done" } },
            { "id": "10001", "name": "Done", "statusCategory": { "key": "done" } }
        ]))
        .unwrap();
        let statuses = build_status_categories(&dtos, &["ready for release".to_string()]);
        let dto = issue_dto(
            json!({
                "summary": "Awaiting release",
                "status": { "id": "20", "name": "Ready for Release", "statusCategory": { "key": "done" } },
                "created": "2026-01-02T10:00:00.000+0000"
            }),
            Some(json!({ "histories": [
                { "created": "2026-01-10T10:00:00.000+0000",
                  "items": [{ "field": "status", "from": "3", "to": "20" }] }
            ]})),
        );
        let m = map_issue(&dto, "E-1", &mapping(), &statuses, &[], &DoneDefinition::default());
        assert_eq!(m.issue.status_category, StatusCategory::InProgress);
        assert_eq!(m.issue.done_at, None);
        assert_eq!(m.issue.status_events[0].to, StatusCategory::InProgress);
    }

    #[test]
    fn reads_fallback_story_points_type_and_resolution_date() {
        let mut m = mapping();
        m.story_points = Some("customfield_10026".into());
        m.story_points_fallbacks = vec!["customfield_10016".into()];
        // Team-managed project: only the fallback field is filled.
        let dto = issue_dto(
            json!({
                "summary": "Story",
                "issuetype": { "name": "Story" },
                "status": { "name": "To Do", "statusCategory": { "key": "new" } },
                "created": "2026-01-02T10:00:00.000+0000",
                "customfield_10026": null,
                "customfield_10016": 5.0
            }),
            None,
        );
        let mapped = map_issue(&dto, "E-1", &m, &statuses(), &[], &DoneDefinition::default());
        assert_eq!(mapped.issue.sp, Some(5.0));
        assert_eq!(mapped.issue.issue_type, "Story");

        let epic_dto = issue_dto(
            json!({
                "summary": "Shipped epic",
                "status": { "id": "10001", "name": "Done", "statusCategory": { "key": "done" } },
                "resolutiondate": "2026-02-03T10:00:00.000+0000"
            }),
            None,
        );
        let epic = map_epic(&epic_dto, &m, &[], "Increment 25", &[], &statuses());
        assert_eq!(epic.status_category, StatusCategory::Done);
        assert_eq!(epic.resolved_at, Some(dt(2026, 2, 3) - Duration::hours(2)));
    }
}
