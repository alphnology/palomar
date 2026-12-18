//! Internal welcome-sequence values and lifecycle rules, with no Graph adapter.
//!
//! Meta documents these content fields and forbids changing/deleting a sequence
//! linked to an active ad. The application must supply ownership, IDs and a local
//! storage budget. This module intentionally chooses no Graph error codes, response
//! envelopes, content requirements, pagination, name limits or ordering contract.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Known sequence content. Optionality here preserves partial stored values; it is
/// not a statement about what a future Graph request must contain.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Content {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autofill_message: Option<AutofillMessage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ice_breakers: Option<Vec<IceBreaker>>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutofillMessage {
    pub content: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IceBreaker {
    pub title: String,
}

/// A stored record, including its immutable account owner. This serialization is
/// an internal representation, not a Graph read response.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sequence {
    pub waba_id: String,
    pub sequence_id: String,
    pub name: String,
    pub content: Content,
    pub is_used_in_ad: bool,
}

/// Domain outcomes deliberately have no HTTP or Graph error mapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Sequence storage budget reached.")]
    Capacity,
    #[error("Sequence ID already exists.")]
    Duplicate,
    #[error("Sequence is not owned by this account.")]
    NotFound,
    #[error("A sequence linked to an active ad cannot be changed or deleted.")]
    InUse,
}

/// Bounded records. A caller chooses the emulator budget; it is not a Meta limit.
#[derive(Clone, Debug)]
pub struct Store {
    capacity: usize,
    entries: BTreeMap<String, Sequence>,
}
impl Store {
    #[must_use]
    pub const fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: BTreeMap::new(),
        }
    }

    /// Insert a caller-identified record without replacing another owner or ID.
    /// # Errors
    /// Returns Duplicate or Capacity without modifying the store.
    pub fn create(&mut self, record: Sequence) -> Result<(), Error> {
        if self.entries.contains_key(&record.sequence_id) {
            return Err(Error::Duplicate);
        }
        if self.entries.len() >= self.capacity {
            return Err(Error::Capacity);
        }
        self.entries.insert(record.sequence_id.clone(), record);
        Ok(())
    }

    #[must_use]
    pub fn get(&self, waba: &str, id: &str) -> Option<&Sequence> {
        self.entries.get(id).filter(|record| record.waba_id == waba)
    }

    /// Iterate this owner's records. A future adapter must define wire pagination.
    pub fn records<'a>(&'a self, waba: &'a str) -> impl Iterator<Item = &'a Sequence> {
        self.entries
            .values()
            .filter(move |record| record.waba_id == waba)
    }

    /// Replace only supplied fields; preserve ownership, ID and ad usage.
    /// # Errors
    /// Returns `NotFound` for a missing/foreign ID, or `InUse` for an active-ad record.
    pub fn update(
        &mut self,
        waba: &str,
        id: &str,
        name: Option<String>,
        content: Option<Content>,
    ) -> Result<(), Error> {
        let record = self
            .entries
            .get_mut(id)
            .filter(|record| record.waba_id == waba)
            .ok_or(Error::NotFound)?;
        if record.is_used_in_ad {
            return Err(Error::InUse);
        }
        if let Some(name) = name {
            record.name = name;
        }
        if let Some(content) = content {
            record.content = content;
        }
        Ok(())
    }

    /// Remove an owned, unused record, releasing its storage slot.
    /// # Errors
    /// Returns `NotFound` for missing/foreign IDs or `InUse` for active-ad records.
    pub fn delete(&mut self, waba: &str, id: &str) -> Result<Sequence, Error> {
        let record = self.get(waba, id).ok_or(Error::NotFound)?;
        if record.is_used_in_ad {
            return Err(Error::InUse);
        }
        self.entries.remove(id).ok_or(Error::NotFound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn record(waba: &str, id: &str) -> Sequence {
        Sequence {
            waba_id: waba.into(),
            sequence_id: id.into(),
            name: "Welcome".into(),
            content: Content {
                text: Some("Hello".into()),
                autofill_message: Some(AutofillMessage {
                    content: "Tell me more".into(),
                }),
                ice_breakers: Some(vec![IceBreaker {
                    title: "Hours".into(),
                }]),
            },
            is_used_in_ad: false,
        }
    }
    #[test]
    fn foreign_ids_cannot_be_read_updated_or_deleted() {
        let mut store = Store::new(4);
        let original = record("one", "1");
        store.create(original.clone()).unwrap();
        assert!(store.get("two", "1").is_none());
        assert_eq!(store.records("two").count(), 0);
        assert_eq!(
            store.update("two", "1", Some("wrong".into()), None),
            Err(Error::NotFound)
        );
        assert_eq!(store.delete("two", "1"), Err(Error::NotFound));
        assert_eq!(store.get("one", "1"), Some(&original));
    }
    #[test]
    fn updates_preserve_unspecified_fields_at_capacity_and_delete_releases_budget() {
        let mut store = Store::new(1);
        let original = record("one", "1");
        store.create(original.clone()).unwrap();
        assert_eq!(store.create(record("two", "2")), Err(Error::Capacity));
        assert_eq!(store.create(record("two", "1")), Err(Error::Duplicate));
        store
            .update("one", "1", Some("New name".into()), None)
            .unwrap();
        assert_eq!(store.get("one", "1").unwrap().content, original.content);
        let content = Content {
            text: Some("Changed".into()),
            ..Content::default()
        };
        store
            .update("one", "1", None, Some(content.clone()))
            .unwrap();
        assert_eq!(store.get("one", "1").unwrap().name, "New name");
        assert_eq!(store.get("one", "1").unwrap().content, content);
        store.delete("one", "1").unwrap();
        store.create(record("two", "2")).unwrap();
        assert_eq!(store.records("one").count(), 0);
        assert_eq!(store.records("two").count(), 1);
    }
    #[test]
    fn active_ad_sequences_are_immutable_but_readable() {
        let mut store = Store::new(1);
        let mut linked = record("one", "1");
        linked.is_used_in_ad = true;
        store.create(linked.clone()).unwrap();
        assert_eq!(
            store.update("one", "1", Some("Changed".into()), None),
            Err(Error::InUse)
        );
        assert_eq!(store.delete("one", "1"), Err(Error::InUse));
        assert_eq!(store.get("one", "1"), Some(&linked));
    }
    #[test]
    fn internal_record_round_trip_preserves_unicode_and_content() {
        let mut record = record("one", "1");
        record.name = "Bienvenid@s 雪".into();
        let encoded = serde_json::to_string(&record).unwrap();
        assert_eq!(serde_json::from_str::<Sequence>(&encoded).unwrap(), record);
        let mut zero = Store::new(0);
        assert_eq!(zero.create(record), Err(Error::Capacity));
    }
}
