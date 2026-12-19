//! Bounded observations of local message states, not Meta history/analytics wire values.
//! Vector order is authoritative when a supplied wall clock moves backwards.
use super::{Direction, MessageStatus};
use crate::validation::ValidationError;
use serde::{Deserialize, Serialize};

/// The longest permitted lifecycle: accepted, sent, delivered, read, played.
pub const MAX_ENTRIES: usize = 5;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Transition,
    Recovery,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub status: MessageStatus,
    /// Unix seconds at observation, not an inferred provider/event timestamp.
    pub timestamp: u64,
    pub origin: Origin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<u32>,
}
impl Entry {
    fn valid(&self) -> bool {
        (self.status == MessageStatus::Failed || self.error_code.is_none())
            && (self.origin != Origin::Recovery
                || (self.status == MessageStatus::Failed && self.error_code == Some(131_000)))
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    /// False if observation began after creation (for example an older checkpoint).
    complete: bool,
    entries: Vec<Entry>,
}
impl Journal {
    #[must_use]
    pub fn started(direction: Direction, timestamp: u64) -> Self {
        let status = match direction {
            Direction::Outbound => MessageStatus::Accepted,
            Direction::Inbound => MessageStatus::Delivered,
        };
        Self {
            complete: true,
            entries: vec![Entry {
                status,
                timestamp,
                origin: Origin::Transition,
                error_code: None,
            }],
        }
    }
    /// Begin observation without fabricating any earlier states.
    /// # Errors
    /// Rejects inconsistent failure metadata or recovery records.
    pub fn observed(entry: Entry) -> Result<Self, ValidationError> {
        if !entry.valid() {
            return Err(ValidationError("Invalid status observation."));
        }
        Ok(Self {
            complete: false,
            entries: vec![entry],
        })
    }
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.complete
    }
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    /// Record one actual forward transition. Repeats leave the journal unchanged.
    /// # Errors
    /// Rejects invalid metadata, non-forward states and capacity overflow.
    pub fn record(&mut self, entry: Entry) -> Result<(), ValidationError> {
        if self.entries.len() >= MAX_ENTRIES
            || !entry.valid()
            || self
                .entries
                .last()
                .is_none_or(|last| !last.status.can_advance_to(entry.status))
        {
            return Err(ValidationError("Invalid or repeated status transition."));
        }
        self.entries.push(entry);
        Ok(())
    }
    /// Check restored observations against their owning message's state.
    /// # Errors
    /// Rejects oversized/empty histories, invalid edges, direction or terminal metadata.
    pub fn validate(
        &self,
        direction: Direction,
        current: MessageStatus,
        error_code: Option<u32>,
    ) -> Result<(), ValidationError> {
        let initial = match direction {
            Direction::Outbound => MessageStatus::Accepted,
            Direction::Inbound => MessageStatus::Delivered,
        };
        if self.entries.is_empty()
            || self.entries.len() > MAX_ENTRIES
            || self.entries.iter().any(|entry| !entry.valid())
            || self
                .entries
                .windows(2)
                .any(|pair| !pair[0].status.can_advance_to(pair[1].status))
            || (self.complete && self.entries[0].status != initial)
            || (direction == Direction::Inbound
                && self.entries.iter().any(|entry| {
                    !matches!(entry.status, MessageStatus::Delivered | MessageStatus::Read)
                }))
            || self
                .entries
                .last()
                .is_none_or(|last| last.status != current || last.error_code != error_code)
        {
            return Err(ValidationError(
                "Status journal is inconsistent with its message.",
            ));
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn entry(status: MessageStatus, timestamp: u64) -> Entry {
        Entry {
            status,
            timestamp,
            origin: Origin::Transition,
            error_code: None,
        }
    }
    #[test]
    fn full_lifecycle_is_bounded_and_repeats_do_not_mutate_it() {
        let mut journal = Journal::started(Direction::Outbound, 100);
        for status in [
            MessageStatus::Sent,
            MessageStatus::Delivered,
            MessageStatus::Read,
            MessageStatus::Played,
        ] {
            journal.record(entry(status, 101)).unwrap();
        }
        assert_eq!(journal.entries().len(), MAX_ENTRIES);
        let before = journal.clone();
        assert!(journal.record(entry(MessageStatus::Played, 102)).is_err());
        assert_eq!(journal, before);
        journal
            .validate(Direction::Outbound, MessageStatus::Played, None)
            .unwrap();
    }
    #[test]
    fn partial_history_preserves_observation_order_when_clock_regresses() {
        let mut journal = Journal::observed(entry(MessageStatus::Delivered, 100)).unwrap();
        journal.record(entry(MessageStatus::Read, 90)).unwrap();
        assert_eq!(
            journal
                .entries()
                .iter()
                .map(|entry| entry.timestamp)
                .collect::<Vec<_>>(),
            [100, 90]
        );
        journal
            .validate(Direction::Outbound, MessageStatus::Read, None)
            .unwrap();
    }
    #[test]
    fn malformed_restored_histories_fail_validation() {
        let mut journal = Journal::started(Direction::Outbound, 100);
        journal.entries.push(entry(MessageStatus::Read, 101));
        assert!(
            journal
                .validate(Direction::Outbound, MessageStatus::Read, None)
                .is_err()
        );
        let mut journal = Journal::started(Direction::Outbound, 100);
        journal.entries[0].origin = Origin::Recovery;
        assert!(
            journal
                .validate(Direction::Outbound, MessageStatus::Accepted, None)
                .is_err()
        );
        let journal = Journal::started(Direction::Inbound, 100);
        assert!(
            journal
                .validate(Direction::Outbound, MessageStatus::Delivered, None)
                .is_err()
        );
    }
}
