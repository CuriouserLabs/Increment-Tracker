//! Raw Jira wire types (deserialization only). Issue `fields` stay a
//! `serde_json::Value` because story points / sprint / epic link are
//! instance-specific custom fields resolved at runtime.

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MyselfDto {
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub email_address: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProjectDto {
    pub id: String,
    pub key: String,
    pub name: String,
}

/// Wrapper returned by Cloud's `/project/search`.
#[derive(Debug, Deserialize)]
pub struct ProjectSearchDto {
    #[serde(default)]
    pub values: Vec<ProjectDto>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FieldSchemaDto {
    #[serde(default)]
    pub custom: Option<String>,
    #[serde(default, rename = "type")]
    pub field_type: Option<String>,
    /// What an array field holds, e.g. "version".
    #[serde(default)]
    pub items: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FieldDto {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub schema: Option<FieldSchemaDto>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ResolutionDto {
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusCategoryDto {
    pub key: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusDto {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub status_category: Option<StatusCategoryDto>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HistoryItemDto {
    pub field: String,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default, rename = "fromString")]
    pub from_string: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default, rename = "toString")]
    pub to_string: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HistoryDto {
    pub created: String,
    #[serde(default)]
    pub items: Vec<HistoryItemDto>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangelogDto {
    #[serde(default)]
    pub histories: Vec<HistoryDto>,
    /// Total history entries; Cloud embeds at most a page of them in search
    /// results, so `histories` can be shorter than this.
    #[serde(default)]
    pub total: Option<i64>,
}

impl ChangelogDto {
    pub fn is_truncated(&self) -> bool {
        self.total
            .map(|t| t > self.histories.len() as i64)
            .unwrap_or(false)
    }
}

/// Cloud `/issue/{key}/changelog` page.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangelogPageDto {
    #[serde(default)]
    pub values: Vec<HistoryDto>,
    #[serde(default)]
    pub total: Option<i64>,
    #[serde(default)]
    pub is_last: Option<bool>,
}

/// `/issue/{key}/editmeta`: the fields this account may edit on the issue,
/// keyed by field id. Empty without the Edit Issues permission.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EditMetaDto {
    #[serde(default)]
    pub fields: std::collections::HashMap<String, EditFieldDto>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EditFieldDto {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub schema: Option<FieldSchemaDto>,
}

impl EditFieldDto {
    /// The value Jira expects for a date in this field: a plain date for
    /// date pickers (Target start/end, Due date), midnight UTC for
    /// date-time fields.
    pub fn date_value(&self, date: chrono::NaiveDate) -> String {
        match self.schema.as_ref().and_then(|s| s.field_type.as_deref()) {
            Some("datetime") => format!("{date}T00:00:00.000+0000"),
            _ => date.to_string(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct IssueDto {
    pub key: String,
    pub fields: serde_json::Value,
    #[serde(default)]
    pub changelog: Option<ChangelogDto>,
}

/// Data Center / classic `/rest/api/2/search` page.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResponseDto {
    #[serde(default)]
    pub start_at: i64,
    #[serde(default)]
    pub max_results: i64,
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub issues: Vec<IssueDto>,
}

/// Cloud `/rest/api/3/search/approximate-count` response.
#[derive(Debug, Deserialize)]
pub struct ApproximateCountDto {
    pub count: i64,
}

/// Cloud `/rest/api/3/search/jql` page (token-based pagination).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPageDto {
    #[serde(default)]
    pub issues: Vec<IssueDto>,
    #[serde(default)]
    pub next_page_token: Option<String>,
    #[serde(default)]
    pub is_last: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BoardDto {
    pub id: i64,
    pub name: String,
}

/// Agile API page of boards.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardPageDto {
    #[serde(default)]
    pub values: Vec<BoardDto>,
    #[serde(default)]
    pub is_last: Option<bool>,
}

/// Agile API page of a board's sprints.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SprintPageDto {
    #[serde(default)]
    pub values: Vec<SprintDto>,
    #[serde(default)]
    pub is_last: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SprintDto {
    pub id: i64,
    pub name: String,
    pub state: String,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub end_date: Option<String>,
    #[serde(default)]
    pub complete_date: Option<String>,
    #[serde(default)]
    pub origin_board_id: Option<i64>,
}
