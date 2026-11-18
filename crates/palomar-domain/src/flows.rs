//! Flow metadata and lifecycle rules are synchronous; adapters own JSON assets and transport.

use serde::{Deserialize, Serialize};

use crate::validation::ValidationError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    Draft,
    Published,
    Deprecated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Category {
    SignUp,
    SignIn,
    AppointmentBooking,
    LeadGeneration,
    ContactUs,
    CustomerSupport,
    Survey,
    Other,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Metadata {
    pub id: String,
    pub waba_id: String,
    pub name: String,
    pub categories: Vec<Category>,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint_uri: Option<String>,
}

/// # Errors
/// Rejects empty, oversized, or control-bearing names and empty/duplicate categories.
pub fn validate(name: &str, categories: &[Category]) -> Result<(), ValidationError> {
    if name.trim().is_empty() || name.chars().count() > 255 || name.chars().any(char::is_control) {
        return Err(ValidationError(
            "Flow names require 1 to 255 characters without control characters.",
        ));
    }
    let unique: std::collections::BTreeSet<_> = categories.iter().collect();
    if categories.is_empty() || categories.len() > 8 || unique.len() != categories.len() {
        return Err(ValidationError("Supply 1 to 8 distinct Flow categories."));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, thiserror::Error)]
pub enum LifecycleError {
    #[error("Only draft Flows can be edited.")]
    Update,
    #[error("Only a draft Flow with a valid JSON asset can be published.")]
    Publish,
    #[error("An endpoint Flow needs a public key on one of its WABA's phone numbers.")]
    PublishKey,
    #[error("Only published Flows can be deprecated.")]
    Deprecate,
    #[error("Only draft Flows can be deleted.")]
    Delete,
}

impl Status {
    /// # Errors
    /// Published and deprecated Flow assets are immutable.
    pub fn editable(self) -> Result<(), LifecycleError> {
        if self == Self::Draft {
            Ok(())
        } else {
            Err(LifecycleError::Update)
        }
    }
    /// # Errors
    /// Publishing requires a draft and a validated asset.
    pub fn publish(self, valid: bool) -> Result<Self, LifecycleError> {
        if self == Self::Draft && valid {
            Ok(Self::Published)
        } else {
            Err(LifecycleError::Publish)
        }
    }
    /// # Errors
    /// Only published Flows can be deprecated.
    pub fn deprecate(self) -> Result<Self, LifecycleError> {
        if self == Self::Published {
            Ok(Self::Deprecated)
        } else {
            Err(LifecycleError::Deprecate)
        }
    }
    /// # Errors
    /// Only drafts can be deleted.
    pub fn deletable(self) -> Result<(), LifecycleError> {
        if self == Self::Draft {
            Ok(())
        } else {
            Err(LifecycleError::Delete)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn published_flows_are_immutable_and_deprecation_is_terminal() {
        assert!(Status::Draft.publish(false).is_err());
        let published = Status::Draft.publish(true).unwrap();
        assert!(published.editable().is_err());
        assert!(published.deletable().is_err());
        assert!(published.publish(true).is_err());
        let deprecated = published.deprecate().unwrap();
        assert!(deprecated.deprecate().is_err());
        assert!(deprecated.publish(true).is_err());
        assert!(deprecated.deletable().is_err());
    }
}
