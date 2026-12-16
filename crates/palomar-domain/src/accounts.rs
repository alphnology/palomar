//! Immutable ownership identities; application adapters own provisioning and removal.
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Business {
    pub id: String,
    pub name: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Waba {
    pub id: String,
    pub business_id: String,
    pub name: String,
    pub catalog_id: Option<String>,
    /// Unset until changed through `POST /{waba}`; reads report [`DEFAULT_TIMEZONE_ID`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone_id: Option<String>,
}

/// `TZ_AMERICA_LOS_ANGELES`, the value Palomar has always reported.
pub const DEFAULT_TIMEZONE_ID: &str = "1";
/// Highest real entry of Meta's timezone table; 0 is `TZ_UNKNOWN` and 592 is the
/// `TZ_NUM_TIMEZONES` count.
pub const MAX_TIMEZONE_ID: u16 = 591;

impl Waba {
    /// The account's timezone ID as Graph reads return it.
    #[must_use]
    pub fn timezone_id(&self) -> &str {
        self.timezone_id.as_deref().unwrap_or(DEFAULT_TIMEZONE_ID)
    }
}

/// Validate a `timezone_id` against Meta's table: a decimal ID from 1 to 591. Meta does
/// not document that the update checks the table; Palomar does.
///
/// # Errors
/// Anything other than a decimal ID in that range.
pub fn timezone_id(value: &str) -> Result<String, crate::validation::ValidationError> {
    value
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| value.parse::<u16>().ok())
        .flatten()
        .filter(|id| (1..=MAX_TIMEZONE_ID).contains(id))
        .map(|id| id.to_string())
        .ok_or(crate::validation::ValidationError(
            "timezone_id must be an ID from Meta's timezone table (1 to 591).",
        ))
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Catalog {
    pub id: String,
    pub business_id: String,
    pub name: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PhoneNumber {
    pub waba_id: String,
    pub id: String,
    #[serde(rename = "display_phone_number")]
    pub display_number: String,
    pub verified_name: String,
}
