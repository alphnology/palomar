//! Stop/resume rules and sourced notification values, independent of callback delivery.
//!
//! The adapter owns business/user scope, canonical identity resolution, persistence and signing.
//! Parent user IDs identify a notification; they are never preference application keys.

use crate::messages::{DeliveryError, DeliveryErrorData};
use serde::{Deserialize, Serialize};

pub const STOPPED_TITLE: &str = "Unable to deliver the message. This recipient has chosen to stop receiving marketing messages on WhatsApp from your business";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preference {
    Stop,
    Resume,
}
impl Preference {
    #[must_use]
    pub const fn detail(self) -> &'static str {
        match self {
            Self::Stop => "User requested to stop marketing messages",
            Self::Resume => "User requested to resume marketing messages",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    value: Preference,
    timestamp: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Preference time cannot move backwards.")]
    Clock,
    #[error("Notification identity is invalid or incomplete.")]
    Identity,
}
impl Record {
    #[must_use]
    pub const fn new(value: Preference, timestamp: u64) -> Self {
        Self { value, timestamp }
    }
    #[must_use]
    pub const fn value(&self) -> Preference {
        self.value
    }
    #[must_use]
    pub const fn timestamp(&self) -> u64 {
        self.timestamp
    }
    /// Repeated actions are a local idempotency policy, not new Meta notifications.
    /// # Errors
    /// Rejects a clock earlier than the retained record without changing it.
    pub fn change(&mut self, value: Preference, now: u64) -> Result<bool, Error> {
        if now < self.timestamp {
            return Err(Error::Clock);
        }
        if self.value == value {
            return Ok(false);
        }
        self.value = value;
        self.timestamp = now;
        Ok(true)
    }
    /// Call after accepting a send, and again before delivery, for marketing templates only.
    /// The adapter must not translate this asynchronous failure into a synchronous rejection.
    #[must_use]
    pub fn delivery_failure(&self, is_marketing_template: bool) -> Option<DeliveryError> {
        (is_marketing_template && self.value == Preference::Stop).then(|| DeliveryError {
            code: 131_050,
            title: STOPPED_TITLE.into(),
            message: STOPPED_TITLE.into(),
            error_data: DeliveryErrorData {
                details: STOPPED_TITLE.into(),
            },
        })
    }
    /// Build the preference object inside a `user_preferences` field value.
    /// Identity visibility is explicit fixture input, never inferred from a parent ID.
    /// # Errors
    /// Refuses impossible visibility combinations and invalid local identity bounds.
    pub fn notification<'a>(&self, identity: Identity<'a>) -> Result<Notification<'a>, Error> {
        identity.validate()?;
        Ok(Notification {
            wa_id: identity.wa_id,
            user_id: identity.user_id,
            parent_user_id: identity.parent_user_id,
            detail: self.value.detail(),
            category: "marketing_messages",
            value: self.value,
            timestamp: self.timestamp,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Identity<'a> {
    pub wa_id: Option<&'a str>,
    pub user_id: Option<&'a str>,
    pub parent_user_id: Option<&'a str>,
}
impl Identity<'_> {
    fn validate(self) -> Result<(), Error> {
        if self.wa_id.is_none() && self.user_id.is_none()
            || self.parent_user_id.is_some() && self.user_id.is_none()
            || self.wa_id.is_some_and(|id| {
                id.is_empty() || id.len() > 15 || !id.bytes().all(|b| b.is_ascii_digit())
            })
            || self.user_id.is_some_and(|id| !crate::bsuid::is_bsuid(id))
            || self.parent_user_id.is_some_and(|id| {
                id.split_once(".ENT.").is_none_or(|(country, value)| {
                    !crate::bsuid::is_bsuid(&format!("{country}.{value}"))
                })
            })
        {
            return Err(Error::Identity);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Notification<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    wa_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_user_id: Option<&'a str>,
    detail: &'static str,
    category: &'static str,
    value: Preference,
    timestamp: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_str, json, to_value};
    #[test]
    fn stop_and_resume_have_exact_fields_and_integer_time() {
        let mut record = Record::new(Preference::Stop, 100);
        let identity = Identity {
            wa_id: Some("15551234567"),
            user_id: None,
            parent_user_id: None,
        };
        assert_eq!(
            to_value(record.notification(identity).unwrap()).unwrap(),
            json!({
                "wa_id":"15551234567", "detail":"User requested to stop marketing messages",
                "category":"marketing_messages", "value":"stop", "timestamp":100
            })
        );
        assert!(!record.change(Preference::Stop, 110).unwrap());
        assert_eq!(record.timestamp(), 100);
        assert!(record.change(Preference::Resume, 120).unwrap());
        assert_eq!(
            to_value(record.notification(identity).unwrap()).unwrap(),
            json!({
                "wa_id":"15551234567", "detail":"User requested to resume marketing messages",
                "category":"marketing_messages", "value":"resume", "timestamp":120
            })
        );
    }
    #[test]
    fn hidden_phone_and_parent_are_identification_only() {
        let record = Record::new(Preference::Stop, 100);
        let event = to_value(
            record
                .notification(Identity {
                    wa_id: None,
                    user_id: Some("US.child1"),
                    parent_user_id: Some("US.ENT.parent1"),
                })
                .unwrap(),
        )
        .unwrap();
        assert!(event.get("wa_id").is_none());
        assert_eq!(event["user_id"], "US.child1");
        assert_eq!(event["parent_user_id"], "US.ENT.parent1");
        assert!(
            record
                .notification(Identity {
                    wa_id: Some("15551234567"),
                    user_id: None,
                    parent_user_id: Some("US.ENT.parent1")
                })
                .is_err()
        );
        assert!(
            record
                .notification(Identity {
                    wa_id: None,
                    user_id: None,
                    parent_user_id: Some("US.ENT.parent1")
                })
                .is_err()
        );
    }
    #[test]
    fn only_stopped_marketing_templates_fail_asynchronously() {
        let mut record = Record::new(Preference::Stop, 100);
        let failure = record.delivery_failure(true).unwrap();
        assert_eq!(failure.code, 131_050);
        assert_eq!(failure.title, STOPPED_TITLE);
        assert!(record.delivery_failure(false).is_none());
        record.change(Preference::Resume, 101).unwrap();
        assert!(record.delivery_failure(true).is_none());
    }
    #[test]
    fn persisted_records_reject_feedback_and_time_rewind() {
        assert!(from_str::<Record>(r#"{"value":"not_interested","timestamp":100}"#).is_err());
        assert!(
            from_str::<Record>(
                r#"{"value":"stop","timestamp":100,"parent_user_id":"US.ENT.parent"}"#
            )
            .is_err()
        );
        let mut record: Record = from_str(r#"{"value":"stop","timestamp":100}"#).unwrap();
        assert_eq!(record.change(Preference::Resume, 99), Err(Error::Clock));
        assert_eq!(record.value(), Preference::Stop);
        let restored: Record = serde_json::from_value(to_value(&record).unwrap()).unwrap();
        assert_eq!(record, restored);
    }
}
