//! The field an increment's epics are planned with. Teams tag epics with
//! Jira's Fix Version or with a custom version field such as "Planned Fix
//! Version", and the increment's JQL names the one in use. When the sprints'
//! work belongs to epics the JQL misses, the version field that names the
//! increment on those epics tells the user what the JQL should look at.

use regex::{NoExpand, Regex};
use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;

use super::dto::{FieldDto, IssueDto};

/// Jira's own Fix Version field.
pub const FIX_VERSIONS: &str = "fixVersions";

/// A field that holds versions: Fix Version or a custom version picker.
/// Affects Version is left out, as it never holds a plan.
#[derive(Debug, Clone, PartialEq)]
pub struct VersionField {
    pub id: String,
    pub name: String,
    /// How JQL refers to the field.
    pub jql: String,
}

impl VersionField {
    /// Matches the field's references in a JQL query: its quoted name,
    /// `cf[N]` or its id. Unquoted names aren't matched, since a one-word
    /// name could equally be part of a value.
    fn pattern(&self) -> Regex {
        let source = if self.id == FIX_VERSIONS {
            r#"(?i)\bfixversions?\b|["']fix ?version(s|/s)?["']"#.to_string()
        } else {
            let name = regex::escape(&self.name);
            let mut alternatives = vec![format!(r#""{name}""#), format!("'{name}'"), format!(r"\b{}\b", regex::escape(&self.id))];
            if let Some(n) = self.id.strip_prefix("customfield_") {
                alternatives.push(format!(r"\bcf\[{n}\]"));
            }
            format!("(?i){}", alternatives.join("|"))
        };
        Regex::new(&source).expect("escaped field pattern")
    }
}

/// The version fields among Jira's fields.
pub fn version_fields(fields: &[FieldDto]) -> Vec<VersionField> {
    fields
        .iter()
        .filter(|f| f.id != "versions" && holds_versions(f))
        .map(|f| {
            let shared_name = fields.iter().filter(|g| g.name.eq_ignore_ascii_case(&f.name)).count() > 1;
            let jql = match f.id.strip_prefix("customfield_") {
                None if f.id == FIX_VERSIONS => "fixVersion".to_string(),
                Some(n) if shared_name || f.name.contains('"') => format!("cf[{n}]"),
                _ => format!("\"{}\"", f.name),
            };
            VersionField {
                id: f.id.clone(),
                name: f.name.clone(),
                jql,
            }
        })
        .collect()
}

fn holds_versions(f: &FieldDto) -> bool {
    f.schema.as_ref().is_some_and(|s| match s.field_type.as_deref() {
        Some("version") => true,
        Some("array") => s.items.as_deref() == Some("version"),
        _ => false,
    })
}

/// The version fields `jql` refers to.
fn named_fields<'a>(jql: &str, fields: &'a [VersionField]) -> Vec<&'a VersionField> {
    fields.iter().filter(|f| f.pattern().is_match(jql)).collect()
}

/// The ids of the version fields the increment plans with: those its JQL
/// names, else Fix Version.
pub fn plan_fields(jql: &str, fields: &[VersionField]) -> Vec<String> {
    let named: Vec<String> = named_fields(jql, fields).into_iter().map(|f| f.id.clone()).collect();
    if named.is_empty() {
        vec![FIX_VERSIONS.to_string()]
    } else {
        named
    }
}

/// The version names a field holds on an issue, one version or a list.
pub fn version_names<'a>(fields: &'a Value, id: &str) -> Vec<&'a str> {
    match fields.get(id) {
        Some(Value::Array(versions)) => versions.iter().filter_map(|v| v.get("name")?.as_str()).collect(),
        Some(v) => v.get("name").and_then(Value::as_str).into_iter().collect(),
        None => Vec::new(),
    }
}

/// Why the increment's query misses epics the team works on, and the fix.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlanHint {
    /// The version field that names the increment on the missed epics.
    pub field: String,
    /// The query already looks at that field, so something else leaves the
    /// epics out, such as their project.
    pub field_in_query: bool,
    /// The JQL clause that picks them up, e.g. `"Planned Fix Version" = "Increment 26"`.
    pub clause: String,
    /// The missed epics that name the increment, by key.
    pub epics: Vec<String>,
    /// The increment's query with that field in place of the one it uses;
    /// `None` when there's nothing to swap.
    pub suggested_jql: Option<String>,
    /// How many epics the suggested query matches; only the preview counts.
    pub suggested_epics: Option<u32>,
}

/// The version field naming `increment_name` on most of `missed`: epics
/// with work in the increment's sprints that its query doesn't match.
/// `None` when none of them names the increment anywhere.
pub fn plan_hint(jql: &str, increment_name: &str, missed: &[IssueDto], fields: &[VersionField]) -> Option<PlanHint> {
    let named = named_fields(jql, fields);
    let names_increment = |epic: &IssueDto, f: &VersionField| {
        version_names(&epic.fields, &f.id)
            .iter()
            .any(|v| v.trim().eq_ignore_ascii_case(increment_name.trim()))
    };
    let (field, epics) = fields
        .iter()
        .map(|f| {
            let epics: Vec<String> = missed.iter().filter(|e| names_increment(e, f)).map(|e| e.key.clone()).collect();
            (f, epics)
        })
        .filter(|(_, epics)| !epics.is_empty())
        // Most epics wins; on a tie, a field the query already looks at,
        // since swapping to the other wouldn't pick up more.
        .max_by_key(|(f, epics)| (epics.len(), named.contains(f)))?;
    let field_in_query = named.contains(&field);
    let suggested_jql = if field_in_query {
        None
    } else {
        let mut swapped = jql.to_string();
        for from in plan_fields(jql, fields).iter().filter_map(|id| fields.iter().find(|f| &f.id == id)) {
            swapped = from.pattern().replace_all(&swapped, NoExpand(&field.jql)).into_owned();
        }
        (swapped != jql).then_some(swapped)
    };
    Some(PlanHint {
        field: field.name.clone(),
        field_in_query,
        clause: format!("{} = \"{}\"", field.jql, increment_name),
        epics,
        suggested_jql,
        suggested_epics: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn jira_fields() -> Vec<FieldDto> {
        serde_json::from_value(json!([
            { "id": "fixVersions", "name": "Fix Version/s", "schema": { "type": "array", "items": "version", "system": "fixVersions" } },
            { "id": "versions", "name": "Affects Version/s", "schema": { "type": "array", "items": "version", "system": "versions" } },
            { "id": "customfield_22100", "name": "Planned Fix Version", "schema": { "type": "array", "items": "version", "custom": "com.atlassian.jira.plugin.system.customfieldtypes:multiversion" } },
            { "id": "customfield_22300", "name": "Target Release", "schema": { "type": "version", "custom": "com.atlassian.jira.plugin.system.customfieldtypes:version" } },
            { "id": "customfield_22400", "name": "Target Release", "schema": { "type": "string" } },
            { "id": "summary", "name": "Summary", "schema": { "type": "string" } }
        ]))
        .unwrap()
    }

    fn epic(key: &str, fields: Value) -> IssueDto {
        serde_json::from_value(json!({ "key": key, "fields": fields })).unwrap()
    }

    #[test]
    fn finds_fix_version_and_custom_version_pickers() {
        let fields = version_fields(&jira_fields());
        let refs: Vec<(&str, &str)> = fields.iter().map(|f| (f.id.as_str(), f.jql.as_str())).collect();
        assert_eq!(
            refs,
            vec![
                ("fixVersions", "fixVersion"),
                ("customfield_22100", "\"Planned Fix Version\""),
                // Another field shares the name, so JQL needs the id.
                ("customfield_22300", "cf[22300]"),
            ]
        );
    }

    #[test]
    fn the_plan_field_is_the_one_the_query_names() {
        let fields = version_fields(&jira_fields());
        assert_eq!(plan_fields(r#"project = CA AND fixVersion = "Increment 26""#, &fields), vec!["fixVersions"]);
        assert_eq!(
            plan_fields(r#"project = CA AND "planned fix version" = "Increment 26""#, &fields),
            vec!["customfield_22100"]
        );
        assert_eq!(plan_fields(r#"cf[22100] = "Increment 26""#, &fields), vec!["customfield_22100"]);
        // Nothing named: Fix Version, as before.
        assert_eq!(plan_fields("labels = inc26", &fields), vec!["fixVersions"]);
        assert_eq!(plan_fields("labels = inc26", &[]), vec!["fixVersions"]);
    }

    #[test]
    fn version_names_reads_lists_and_single_versions() {
        let f = json!({
            "fixVersions": [{ "name": "Increment 25" }, { "name": "Increment 26" }],
            "customfield_22300": { "name": "COSMIC 6.1.0" },
            "customfield_22100": null
        });
        assert_eq!(version_names(&f, "fixVersions"), vec!["Increment 25", "Increment 26"]);
        assert_eq!(version_names(&f, "customfield_22300"), vec!["COSMIC 6.1.0"]);
        assert!(version_names(&f, "customfield_22100").is_empty());
        assert!(version_names(&f, "customfield_99999").is_empty());
    }

    #[test]
    fn suggests_the_field_the_missed_epics_are_planned_with() {
        let fields = version_fields(&jira_fields());
        let jql = r#"project in (BILL, CA) AND fixVersion = "Increment 26""#;
        let missed = vec![
            epic("CA-3807", json!({ "customfield_22100": [{ "name": "Increment 26" }] })),
            epic("CA-3652", json!({ "customfield_22100": [{ "name": "Increment 25" }, { "name": "increment 26" }] })),
            epic("BILL-24", json!({ "customfield_22100": [{ "name": "COSMIC 6.1.0" }] })),
        ];
        let hint = plan_hint(jql, "Increment 26", &missed, &fields).unwrap();
        assert_eq!(hint.field, "Planned Fix Version");
        assert!(!hint.field_in_query);
        assert_eq!(hint.epics, vec!["CA-3807", "CA-3652"]);
        assert_eq!(hint.clause, r#""Planned Fix Version" = "Increment 26""#);
        assert_eq!(
            hint.suggested_jql.as_deref(),
            Some(r#"project in (BILL, CA) AND "Planned Fix Version" = "Increment 26""#)
        );
    }

    #[test]
    fn a_field_the_query_already_uses_gets_no_swap() {
        let fields = version_fields(&jira_fields());
        // Tagged right, but in a project the query leaves out.
        let missed = vec![epic("SCA-206", json!({ "fixVersions": [{ "name": "Increment 26" }] }))];
        let hint = plan_hint(r#"project = CA AND fixVersion = "Increment 26""#, "Increment 26", &missed, &fields).unwrap();
        assert!(hint.field_in_query);
        assert_eq!(hint.suggested_jql, None);
    }

    #[test]
    fn a_query_without_a_version_field_gets_the_clause_but_no_swap() {
        let fields = version_fields(&jira_fields());
        let missed = vec![epic("CA-1", json!({ "fixVersions": [{ "name": "Increment 26" }] }))];
        let hint = plan_hint("project = CA AND labels = inc26", "Increment 26", &missed, &fields).unwrap();
        assert!(!hint.field_in_query);
        assert_eq!(hint.clause, r#"fixVersion = "Increment 26""#);
        assert_eq!(hint.suggested_jql, None);
    }

    #[test]
    fn no_hint_when_no_missed_epic_names_the_increment() {
        let fields = version_fields(&jira_fields());
        let missed = vec![epic("RF-2549", json!({ "customfield_22100": [{ "name": "COSMIC 6.1.0" }] }))];
        assert_eq!(plan_hint(r#"fixVersion = "Increment 26""#, "Increment 26", &missed, &fields), None);
    }
}
