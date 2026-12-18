//! Verified system-message values, independent of user migration or HTTP.
//! Parent BSUID enrollment and identity alias lifetime require separate models.

use crate::{
    bsuid,
    validation::{self, ValidationError},
};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Notice {
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<String>,
    system: Change,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type")]
enum Change {
    #[serde(rename = "user_changed_number")]
    Number {
        body: String,
        wa_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        user_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        previous_user_id: Option<String>,
    },
    #[serde(rename = "user_changed_user_id")]
    UserId {
        body: String,
        user_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        previous_user_id: Option<String>,
    },
}

fn validate_ids(previous: Option<&str>, current: Option<&str>) -> Result<(), ValidationError> {
    if previous
        .into_iter()
        .chain(current)
        .any(|id| !bsuid::is_bsuid(id))
        || previous.is_some_and(|id| Some(id) == current)
        || (previous.is_some() && current.is_none())
    {
        return Err(ValidationError(
            "System changes require valid, distinct current and previous BSUIDs.",
        ));
    }
    Ok(())
}

impl Notice {
    /// An English reference sample for a change whose new number can be shared.
    /// # Errors
    /// Rejects invalid/unchanged numbers, invalid names and inconsistent BSUIDs.
    pub fn number(
        previous: &str,
        current: &str,
        name: &str,
        previous_id: Option<&str>,
        current_id: Option<&str>,
    ) -> Result<Self, ValidationError> {
        let previous = validation::wa_id(previous)?;
        let current = validation::wa_id(current)?;
        if previous == current {
            return Err(ValidationError("The user's number has not changed."));
        }
        let name = validation::session_name(name)?;
        validate_ids(previous_id, current_id)?;
        Ok(Self {
            from: Some(previous.into()),
            system: Change::Number {
                body: format!("User {name} changed from {previous} to {current}"),
                wa_id: current.into(),
                user_id: current_id.map(str::to_owned),
                previous_user_id: previous_id.map(str::to_owned),
            },
        })
    }

    /// A change without a shareable phone number. No hidden phone is retained.
    /// # Errors
    /// Rejects malformed or unchanged BSUIDs.
    pub fn user_id(previous: Option<&str>, current: &str) -> Result<Self, ValidationError> {
        validate_ids(previous, Some(current))?;
        let body = previous.map_or_else(
            || "User changed their business-scoped user ID".into(),
            |previous| format!("User changed from {previous} to {current}"),
        );
        Ok(Self {
            from: None,
            system: Change::UserId {
                body,
                user_id: current.into(),
                previous_user_id: previous.map(str::to_owned),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn reference_examples_preserve_the_two_distinct_privacy_shapes() {
        let before = "US.10230984751029384756";
        let after = "US.13491208655302741918";
        assert_eq!(
            serde_json::to_value(
                Notice::number(
                    "16505551234",
                    "12195555358",
                    "Sheena Nelson",
                    Some(before),
                    Some(after)
                )
                .unwrap()
            )
            .unwrap(),
            json!({
                "from":"16505551234","system":{"body":"User Sheena Nelson changed from 16505551234 to 12195555358","wa_id":"12195555358","type":"user_changed_number","user_id":after,"previous_user_id":before}
            })
        );
        let hidden = serde_json::to_value(Notice::user_id(Some(before), after).unwrap()).unwrap();
        assert_eq!(
            hidden,
            json!({"system":{"body":format!("User changed from {before} to {after}"),"type":"user_changed_user_id","user_id":after,"previous_user_id":before}})
        );
        assert!(hidden.get("from").is_none());
        assert!(hidden["system"].get("wa_id").is_none());
        assert!(
            serde_json::to_value(Notice::user_id(None, after).unwrap()).unwrap()["system"]
                .get("previous_user_id")
                .is_none()
        );
    }
    #[test]
    fn invalid_identity_values_are_rejected_before_rendering() {
        for id in ["US.ENT.123", "US.", "not-a-bsuid"] {
            assert!(Notice::user_id(None, id).is_err());
        }
        assert!(Notice::user_id(Some("US.123"), "US.123").is_err());
        assert!(Notice::number("15551230001", "15551230001", "Test", None, None).is_err());
        assert!(
            Notice::number("15551230001", "15551230002", "Test", Some("US.123"), None).is_err()
        );
    }
}
