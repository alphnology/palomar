//! Template definitions and text component validation; reviews and scheduling belong to the caller.
pub mod components;
use components::{Component, ParameterFormat};
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Category {
    Marketing,
    Utility,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    Pending,
    Approved,
    Rejected,
    Paused,
    Disabled,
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
    #[serde(skip)]
    pub revision: u64,
}
