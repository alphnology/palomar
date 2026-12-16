//! Template definitions and text component validation; reviews and scheduling belong to the caller.
pub mod authentication;
pub mod components;
use components::{Component, ParameterFormat};
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Category {
    Marketing,
    Utility,
    Authentication,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    Pending,
    Approved,
    Rejected,
    Paused,
    Disabled,
    /// Archived by the business; it cannot be sent until unarchived.
    Archived,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Template {
    pub waba_id: String,
    pub id: String,
    pub name: String,
    pub language: String,
    pub category: Category,
    /// Absent in templates saved before named parameters existed.
    #[serde(default)]
    pub parameter_format: ParameterFormat,
    pub status: Status,
    pub components: Vec<Component>,
    pub rejected_reason: Option<std::borrow::Cow<'static, str>>,
    /// The status an archived template returns to when unarchived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_status: Option<Status>,
    /// Set only for `AUTHENTICATION` templates, whose `components` are then empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authentication: Option<authentication::Authentication>,
    /// A custom time-to-live; absent means the category's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_send_ttl_seconds: Option<i64>,
    #[serde(skip)]
    pub revision: u64,
}

/// Meta's default TTL for utility and marketing templates: 30 days. It is also what `-1`
/// sets for utility and authentication templates.
pub const DEFAULT_TTL_SECONDS: u64 = 30 * 24 * 60 * 60;
/// Meta's default TTL for authentication templates: 10 minutes.
pub const AUTHENTICATION_TTL_SECONDS: u64 = 10 * 60;

/// Whether `seconds` is a `message_send_ttl_seconds` Meta's time-to-live guide allows for
/// `category`: utility 30 to 43200 or -1, marketing 43200 to 2592000, authentication
/// 30 to 900 or -1.
#[must_use]
pub fn ttl_allowed(category: Category, seconds: i64) -> bool {
    match category {
        Category::Authentication => seconds == -1 || (30..=900).contains(&seconds),
        Category::Utility => seconds == -1 || (30..=43_200).contains(&seconds),
        Category::Marketing => (43_200..=2_592_000).contains(&seconds),
    }
}

/// How long Meta keeps trying to deliver a template message. Meta's guide applies a
/// custom marketing TTL only to the Marketing Messages API, so a marketing template sent
/// through Cloud API keeps the default.
#[must_use]
pub fn effective_ttl(category: Category, custom: Option<i64>, marketing_messages_api: bool) -> u64 {
    let custom = match category {
        Category::Utility | Category::Authentication => custom,
        Category::Marketing => custom.filter(|_| marketing_messages_api),
    };
    match custom {
        Some(seconds) if seconds > 0 => seconds.unsigned_abs(),
        None if category == Category::Authentication => AUTHENTICATION_TTL_SECONDS,
        // `-1` sets 30 days, the default for the other categories.
        _ => DEFAULT_TTL_SECONDS,
    }
}
