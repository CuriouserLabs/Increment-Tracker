//! Application-wide error type. Every Tauri command returns `AppResult<T>`;
//! errors serialize to a user-meaningful message string for the frontend.

use serde::{Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("Network error talking to Jira: {0}")]
    Http(#[from] reqwest::Error),

    #[error("Jira API error ({status}): {message}")]
    Jira { status: u16, message: String },

    #[error("Local database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("Credential store error: {0}")]
    Keychain(String),

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Sync cancelled; nothing was changed.")]
    Cancelled,

    #[error("{0}")]
    Other(String),
}

impl AppError {
    pub fn jira(status: u16, message: impl Into<String>) -> Self {
        AppError::Jira {
            status,
            message: message.into(),
        }
    }

    /// True when the error indicates the endpoint does not exist on this
    /// deployment (used to fall back between Data Center and Cloud APIs).
    pub fn is_endpoint_missing(&self) -> bool {
        matches!(
            self,
            AppError::Jira { status, .. } if matches!(status, 404 | 405 | 410)
        )
    }

    pub fn is_unauthorized(&self) -> bool {
        matches!(self, AppError::Jira { status, .. } if matches!(status, 401 | 403))
    }

    /// What the user can do about it, when there's something obvious.
    pub fn hint(&self) -> Option<&'static str> {
        match self {
            AppError::Jira { status: 401, .. } => Some(
                "Jira didn't accept the credentials; the personal access token may have expired. Update it in Settings → Connection.",
            ),
            AppError::Jira { status: 403, .. } => Some(
                "This Jira account can't see that. Check its project permissions, or use a token from an account that can browse the projects.",
            ),
            AppError::Jira { status: 400, .. } => Some(
                "Jira rejected the query. Check the increment's JQL with Preview in Settings → Increments, and the epic-children clause under Advanced.",
            ),
            AppError::Jira { status: 429, .. } => Some("Jira is rate-limiting requests. Wait a minute, then sync again."),
            AppError::Jira { status, .. } if *status >= 500 => {
                Some("Jira had a server error. Try again later; if it keeps happening, ask your Jira admin.")
            }
            AppError::Http(e) if e.is_timeout() => {
                Some("Jira took too long to answer. Check the VPN or proxy, then sync again.")
            }
            AppError::Http(e) if e.is_connect() => Some(
                "Couldn't reach Jira. Check the base URL in Settings → Connection and that you're on the VPN.",
            ),
            AppError::Keychain(_) => Some("Re-enter the personal access token in Settings → Connection."),
            _ => None,
        }
    }

    /// The message shown in the app: what went wrong, then what to do.
    pub fn user_message(&self) -> String {
        let what = self.to_string();
        match self.hint() {
            Some(hint) if what.trim_end().ends_with(['.', '!', '?']) => format!("{} {hint}", what.trim_end()),
            Some(hint) => format!("{}. {hint}", what.trim_end()),
            None => what,
        }
    }
}

impl From<keyring::Error> for AppError {
    fn from(e: keyring::Error) -> Self {
        AppError::Keychain(e.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::Other(format!("Serialization error: {e}"))
    }
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.user_message())
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_say_what_to_do() {
        let expired = AppError::jira(401, "Unauthorized");
        assert!(expired.user_message().starts_with("Jira API error (401): Unauthorized. Jira didn't accept"));
        assert!(AppError::jira(403, "No access.").user_message().starts_with("Jira API error (403): No access. This Jira"));
        assert!(AppError::jira(400, "bad JQL").user_message().contains("Preview"));
        assert_eq!(AppError::Config("x".into()).user_message(), "Configuration error: x");
    }
}
