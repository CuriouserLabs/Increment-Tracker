//! Custom-field discovery. Story Points, Epic Link and Sprint are
//! instance-specific custom fields (`customfield_NNNNN`); we match them by
//! well-known names and let the user override the mapping in Settings.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::dto::FieldDto;

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FieldMapping {
    pub story_points: Option<String>,
    /// Further story-point fields, read in order when `story_points` is
    /// empty — Cloud company- and team-managed projects use different ones.
    #[serde(default)]
    pub story_points_fallbacks: Vec<String>,
    pub epic_link: Option<String>,
    pub sprint: Option<String>,
    pub epic_start: Option<String>,
    pub epic_end: Option<String>,
}

impl FieldMapping {
    pub fn is_usable(&self) -> bool {
        self.story_points.is_some() && self.sprint.is_some()
    }

    /// Every story-point field, in the order they're read.
    pub fn story_point_fields(&self) -> impl Iterator<Item = &String> {
        self.story_points.iter().chain(&self.story_points_fallbacks)
    }
}

/// Candidate names in priority order, lowercase.
const STORY_POINT_NAMES: &[&str] = &["story points", "story point estimate"];
// Not "Parent Link": in Advanced Roadmaps that links an epic to its
// initiative, not a story to its epic.
const EPIC_LINK_NAMES: &[&str] = &["epic link"];
const SPRINT_NAMES: &[&str] = &["sprint"];
const EPIC_START_NAMES: &[&str] = &["start date", "target start"];
const EPIC_END_NAMES: &[&str] = &["target end"];

pub fn discover(fields: &[FieldDto]) -> FieldMapping {
    let mut story_points = find_all(fields, STORY_POINT_NAMES).into_iter();
    FieldMapping {
        story_points: story_points.next(),
        story_points_fallbacks: story_points.collect(),
        epic_link: find(fields, EPIC_LINK_NAMES),
        sprint: find(fields, SPRINT_NAMES),
        epic_start: find(fields, EPIC_START_NAMES),
        // Standard duedate works as epic end everywhere; a custom "Target end"
        // wins when present.
        epic_end: find(fields, EPIC_END_NAMES).or(Some("duedate".to_string())),
    }
}

fn find(fields: &[FieldDto], names: &[&str]) -> Option<String> {
    find_all(fields, names).into_iter().next()
}

/// Every custom field matching any of `names`, in priority order.
fn find_all(fields: &[FieldDto], names: &[&str]) -> Vec<String> {
    names
        .iter()
        .flat_map(|wanted| {
            fields
                .iter()
                .filter(move |f| f.name.to_lowercase() == *wanted && f.id.starts_with("customfield_"))
        })
        .map(|f| f.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(id: &str, name: &str) -> FieldDto {
        serde_json::from_value(serde_json::json!({ "id": id, "name": name })).unwrap()
    }

    #[test]
    fn discovers_common_fields() {
        let fields = vec![
            field("customfield_10016", "Story Points"),
            field("customfield_10014", "Epic Link"),
            field("customfield_10020", "Sprint"),
            field("summary", "Summary"),
        ];
        let m = discover(&fields);
        assert_eq!(m.story_points.as_deref(), Some("customfield_10016"));
        assert_eq!(m.epic_link.as_deref(), Some("customfield_10014"));
        assert_eq!(m.sprint.as_deref(), Some("customfield_10020"));
        assert_eq!(m.epic_end.as_deref(), Some("duedate"));
        assert!(m.is_usable());
    }

    #[test]
    fn every_story_point_field_is_kept_in_priority_order() {
        // Cloud: company-managed "Story Points" + team-managed "Story point estimate".
        let fields = vec![
            field("customfield_10016", "Story point estimate"),
            field("customfield_10026", "Story Points"),
            field("customfield_10020", "Sprint"),
        ];
        let m = discover(&fields);
        assert_eq!(m.story_points.as_deref(), Some("customfield_10026"));
        assert_eq!(m.story_points_fallbacks, vec!["customfield_10016".to_string()]);
        let all: Vec<&String> = m.story_point_fields().collect();
        assert_eq!(all, vec!["customfield_10026", "customfield_10016"]);
    }

    #[test]
    fn parent_link_is_not_an_epic_link() {
        let fields = vec![field("customfield_12000", "Parent Link")];
        assert_eq!(discover(&fields).epic_link, None);
    }

    #[test]
    fn ignores_non_custom_fields_with_matching_names() {
        let fields = vec![field("sprint", "Sprint")];
        let m = discover(&fields);
        assert_eq!(m.sprint, None);
        assert!(!m.is_usable());
    }
}
