//! Owned Coexistence lifecycle and once-per-onboarding sync jobs, without guessed Graph errors.

use serde::{Deserialize, Serialize};

pub const SYNC_WINDOW_SECONDS: u64 = 24 * 60 * 60;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owner {
    pub business_id: String,
    pub waba_id: String,
    pub phone_number_id: String,
}
impl Owner {
    fn valid(&self) -> bool {
        [&self.business_id, &self.waba_id, &self.phone_number_id]
            .into_iter()
            .all(|id| valid_id(id))
    }
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eligibility {
    Confirmed,
    Unavailable,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HistoryConsent {
    Shared,
    Declined,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncKind {
    Contacts,
    History,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Connection {
    Connected,
    Disconnected,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failure {
    HistoryNotShared,
    Offboarded,
    Recovery,
    LocalFixtureFailure,
}
impl Failure {
    /// Only the documented history-refusal error has a native code; local failures do not.
    #[must_use]
    pub const fn native_code(self) -> Option<u32> {
        match self {
            Self::HistoryNotShared => Some(2_593_109),
            _ => None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SyncState {
    NotRequested,
    Pending { request_id: String },
    Succeeded { request_id: String },
    Failed { request_id: String, reason: Failure },
}
impl SyncState {
    fn request_id(&self) -> Option<&str> {
        match self {
            Self::NotRequested => None,
            Self::Pending { request_id }
            | Self::Succeeded { request_id }
            | Self::Failed { request_id, .. } => Some(request_id),
        }
    }
    fn cancel(&mut self, reason: Failure) {
        if let Self::Pending { request_id } = self {
            *self = Self::Failed {
                request_id: request_id.clone(),
                reason,
            };
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    owner: Owner,
    connection: Connection,
    consent: HistoryConsent,
    onboarded_at: u64,
    deadline: u64,
    generation: u64,
    last_time: u64,
    contacts: SyncState,
    history: SyncState,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    state: Record,
}
#[derive(Clone, Debug)]
pub struct Number {
    state: Record,
}
#[derive(Clone, Debug)]
pub struct Ticket {
    owner: Owner,
    generation: u64,
    kind: SyncKind,
    request_id: String,
}
impl Ticket {
    #[must_use]
    pub fn request_id(&self) -> &str {
        &self.request_id
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Invalid or foreign local owner.")]
    Owner,
    #[error("Eligibility must be confirmed by the fixture.")]
    Eligibility,
    #[error("Invalid or rewound lifecycle clock.")]
    Clock,
    #[error("Number is not connected.")]
    Disconnected,
    #[error("Number is already connected.")]
    AlreadyConnected,
    #[error("Synchronization window closed.")]
    WindowClosed,
    #[error("Synchronization already requested for this onboarding.")]
    AlreadyRequested,
    #[error("Invalid local request identifier.")]
    RequestId,
    #[error("Stale or foreign synchronization job.")]
    StaleJob,
    #[error("Synchronization is not pending.")]
    NotPending,
    #[error("Invalid persisted lifecycle state.")]
    Snapshot,
}
impl Number {
    /// Eligibility is explicit fixture input, never inferred from competitor policy constants.
    /// # Errors
    /// Returns local typed validation failures, not Meta Graph response contracts.
    pub fn onboard(
        owner: Owner,
        eligibility: Eligibility,
        consent: HistoryConsent,
        now: u64,
    ) -> Result<Self, Error> {
        if !owner.valid() {
            return Err(Error::Owner);
        }
        if eligibility != Eligibility::Confirmed {
            return Err(Error::Eligibility);
        }
        let deadline = now.checked_add(SYNC_WINDOW_SECONDS).ok_or(Error::Clock)?;
        Ok(Self {
            state: Record {
                owner,
                connection: Connection::Connected,
                consent,
                onboarded_at: now,
                deadline,
                generation: 1,
                last_time: now,
                contacts: SyncState::NotRequested,
                history: SyncState::NotRequested,
            },
        })
    }
    fn observe(&mut self, now: u64) -> Result<(), Error> {
        if now < self.state.last_time {
            return Err(Error::Clock);
        }
        self.state.last_time = now;
        Ok(())
    }
    fn slot(&self, kind: SyncKind) -> &SyncState {
        match kind {
            SyncKind::Contacts => &self.state.contacts,
            SyncKind::History => &self.state.history,
        }
    }
    fn slot_mut(&mut self, kind: SyncKind) -> &mut SyncState {
        match kind {
            SyncKind::Contacts => &mut self.state.contacts,
            SyncKind::History => &mut self.state.history,
        }
    }
    #[must_use]
    pub fn owner(&self) -> &Owner {
        &self.state.owner
    }
    #[must_use]
    pub const fn connection(&self) -> Connection {
        self.state.connection
    }
    #[must_use]
    pub fn sync_state(&self, kind: SyncKind) -> &SyncState {
        self.slot(kind)
    }
    /// Accept each sync type once within the documented 24-hour initiation window.
    /// History refusal is an accepted job followed by the documented history error, not an API rejection.
    /// # Errors
    /// Refuses unavailable, late, duplicate or invalid local requests without replacing a job.
    pub fn request_sync(
        &mut self,
        kind: SyncKind,
        request_id: String,
        now: u64,
    ) -> Result<Ticket, Error> {
        if self.state.connection != Connection::Connected {
            return Err(Error::Disconnected);
        }
        if !valid_id(&request_id) {
            return Err(Error::RequestId);
        }
        if now < self.state.last_time {
            return Err(Error::Clock);
        }
        if now >= self.state.deadline {
            return Err(Error::WindowClosed);
        }
        if !matches!(self.slot(kind), SyncState::NotRequested) {
            return Err(Error::AlreadyRequested);
        }
        self.observe(now)?;
        *self.slot_mut(kind) =
            if kind == SyncKind::History && self.state.consent == HistoryConsent::Declined {
                SyncState::Failed {
                    request_id: request_id.clone(),
                    reason: Failure::HistoryNotShared,
                }
            } else {
                SyncState::Pending {
                    request_id: request_id.clone(),
                }
            };
        Ok(Ticket {
            owner: self.state.owner.clone(),
            generation: self.state.generation,
            kind,
            request_id,
        })
    }
    fn pending(&self, ticket: &Ticket) -> Result<(), Error> {
        if ticket.owner != self.state.owner || ticket.generation != self.state.generation {
            return Err(Error::StaleJob);
        }
        if self.state.connection != Connection::Connected {
            return Err(Error::Disconnected);
        }
        match self.slot(ticket.kind) {
            SyncState::Pending { request_id } if request_id == &ticket.request_id => Ok(()),
            _ => Err(Error::NotPending),
        }
    }
    /// # Errors
    /// Old-generation, foreign, completed and cancelled jobs cannot complete again.
    pub fn complete(&mut self, ticket: &Ticket, now: u64) -> Result<(), Error> {
        self.pending(ticket)?;
        self.observe(now)?;
        *self.slot_mut(ticket.kind) = SyncState::Succeeded {
            request_id: ticket.request_id.clone(),
        };
        Ok(())
    }
    /// # Errors
    /// Only the current pending job can record a local fixture failure.
    pub fn fail(&mut self, ticket: &Ticket, now: u64) -> Result<(), Error> {
        self.pending(ticket)?;
        self.observe(now)?;
        *self.slot_mut(ticket.kind) = SyncState::Failed {
            request_id: ticket.request_id.clone(),
            reason: Failure::LocalFixtureFailure,
        };
        Ok(())
    }
    /// # Errors
    /// Rejects clock rewind; offboarding is idempotent and cancels outstanding jobs.
    pub fn offboard(&mut self, now: u64) -> Result<(), Error> {
        self.observe(now)?;
        self.state.connection = Connection::Disconnected;
        self.state.contacts.cancel(Failure::Offboarded);
        self.state.history.cancel(Failure::Offboarded);
        Ok(())
    }
    /// # Errors
    /// Reconnection requires a disconnected number and a newly confirmed eligibility fixture.
    pub fn reconnect(
        &mut self,
        eligibility: Eligibility,
        consent: HistoryConsent,
        now: u64,
    ) -> Result<(), Error> {
        if self.state.connection != Connection::Disconnected {
            return Err(Error::AlreadyConnected);
        }
        if eligibility != Eligibility::Confirmed {
            return Err(Error::Eligibility);
        }
        let generation = self
            .state
            .generation
            .checked_add(1)
            .ok_or(Error::Snapshot)?;
        let deadline = now.checked_add(SYNC_WINDOW_SECONDS).ok_or(Error::Clock)?;
        self.observe(now)?;
        self.state.connection = Connection::Connected;
        self.state.consent = consent;
        self.state.onboarded_at = now;
        self.state.deadline = deadline;
        self.state.generation = generation;
        self.state.contacts = SyncState::NotRequested;
        self.state.history = SyncState::NotRequested;
        Ok(())
    }
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            state: self.state.clone(),
        }
    }
    /// Validate scoped persistence and cancel interrupted jobs rather than replaying them.
    /// # Errors
    /// Rejects foreign/corrupt state and time travel. The application verifies the expected owner's resources.
    pub fn restore(snapshot: Snapshot, expected_owner: &Owner, now: u64) -> Result<Self, Error> {
        let mut state = snapshot.state;
        if &state.owner != expected_owner || !state.owner.valid() {
            return Err(Error::Owner);
        }
        if state.generation == 0
            || state.onboarded_at.checked_add(SYNC_WINDOW_SECONDS) != Some(state.deadline)
            || state.last_time < state.onboarded_at
        {
            return Err(Error::Snapshot);
        }
        for slot in [&state.contacts, &state.history] {
            if slot.request_id().is_some_and(|id| !valid_id(id)) {
                return Err(Error::Snapshot);
            }
            if state.connection == Connection::Disconnected
                && matches!(slot, SyncState::Pending { .. })
            {
                return Err(Error::Snapshot);
            }
        }
        if matches!(
            state.contacts,
            SyncState::Failed {
                reason: Failure::HistoryNotShared,
                ..
            }
        ) || state.consent == HistoryConsent::Shared
            && matches!(
                state.history,
                SyncState::Failed {
                    reason: Failure::HistoryNotShared,
                    ..
                }
            )
        {
            return Err(Error::Snapshot);
        }
        if state.consent == HistoryConsent::Declined
            && !matches!(
                state.history,
                SyncState::NotRequested
                    | SyncState::Failed {
                        reason: Failure::HistoryNotShared,
                        ..
                    }
            )
        {
            return Err(Error::Snapshot);
        }
        if now < state.last_time {
            return Err(Error::Clock);
        }
        state.contacts.cancel(Failure::Recovery);
        state.history.cancel(Failure::Recovery);
        state.generation = state.generation.checked_add(1).ok_or(Error::Snapshot)?;
        state.last_time = now;
        Ok(Self { state })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_rejects_history_consent_errors_on_contacts_or_shared_history() {
        for kind in [SyncKind::Contacts, SyncKind::History] {
            let mut snapshot = fixture(HistoryConsent::Shared).snapshot();
            let slot = match kind {
                SyncKind::Contacts => &mut snapshot.state.contacts,
                SyncKind::History => &mut snapshot.state.history,
            };
            *slot = SyncState::Failed {
                request_id: "job".into(),
                reason: Failure::HistoryNotShared,
            };
            assert_eq!(
                Number::restore(snapshot, &owner(), 101).unwrap_err(),
                Error::Snapshot
            );
        }
    }
    fn owner() -> Owner {
        Owner {
            business_id: "business".into(),
            waba_id: "messaging-account".into(),
            phone_number_id: "phone".into(),
        }
    }
    fn fixture(consent: HistoryConsent) -> Number {
        Number::onboard(owner(), Eligibility::Confirmed, consent, 100).unwrap()
    }
    #[test]
    fn sync_is_once_per_type_and_can_complete_after_the_initiation_window() {
        let mut number = fixture(HistoryConsent::Shared);
        let contacts = number
            .request_sync(SyncKind::Contacts, "contacts".into(), 101)
            .unwrap();
        number
            .complete(&contacts, 100 + SYNC_WINDOW_SECONDS)
            .unwrap();
        assert!(matches!(
            number.sync_state(SyncKind::Contacts),
            SyncState::Succeeded { .. }
        ));
        let mut fresh = fixture(HistoryConsent::Shared);
        let ticket = fresh
            .request_sync(SyncKind::History, "history".into(), 101)
            .unwrap();
        fresh.complete(&ticket, 102).unwrap();
        assert_eq!(
            fresh
                .request_sync(SyncKind::History, "again".into(), 103)
                .unwrap_err(),
            Error::AlreadyRequested
        );
    }
    #[test]
    fn history_refusal_accepts_a_request_and_reports_only_the_sourced_error() {
        let mut number = fixture(HistoryConsent::Declined);
        number
            .request_sync(SyncKind::History, "history".into(), 101)
            .unwrap();
        assert_eq!(
            number.sync_state(SyncKind::History),
            &SyncState::Failed {
                request_id: "history".into(),
                reason: Failure::HistoryNotShared
            }
        );
        assert_eq!(Failure::HistoryNotShared.native_code(), Some(2_593_109));
        assert_eq!(Failure::Recovery.native_code(), None);
        number
            .request_sync(SyncKind::Contacts, "contacts".into(), 102)
            .unwrap();
    }
    #[test]
    fn the_24_hour_boundary_and_clock_rewind_are_exact() {
        let mut number = fixture(HistoryConsent::Shared);
        assert_eq!(
            number
                .request_sync(SyncKind::Contacts, "x".into(), 99)
                .unwrap_err(),
            Error::Clock
        );
        number
            .request_sync(
                SyncKind::Contacts,
                "x".into(),
                100 + SYNC_WINDOW_SECONDS - 1,
            )
            .unwrap();
        assert_eq!(
            number
                .request_sync(SyncKind::History, "y".into(), 100 + SYNC_WINDOW_SECONDS)
                .unwrap_err(),
            Error::WindowClosed
        );
    }
    #[test]
    fn offboard_reconnect_cancels_old_jobs_and_starts_a_new_owned_window() {
        let mut number = fixture(HistoryConsent::Shared);
        let old = number
            .request_sync(SyncKind::Contacts, "first".into(), 101)
            .unwrap();
        number.offboard(102).unwrap();
        assert!(matches!(
            number.sync_state(SyncKind::Contacts),
            SyncState::Failed {
                reason: Failure::Offboarded,
                ..
            }
        ));
        assert_eq!(
            number
                .request_sync(SyncKind::History, "x".into(), 103)
                .unwrap_err(),
            Error::Disconnected
        );
        number
            .reconnect(Eligibility::Confirmed, HistoryConsent::Shared, 104)
            .unwrap();
        let new = number
            .request_sync(SyncKind::Contacts, "second".into(), 105)
            .unwrap();
        assert_eq!(number.complete(&old, 106), Err(Error::StaleJob));
        number.complete(&new, 106).unwrap();
    }
    #[test]
    fn foreign_jobs_cannot_mutate_another_phone_even_with_the_same_request_id() {
        let mut first = fixture(HistoryConsent::Shared);
        let mut second_owner = owner();
        second_owner.phone_number_id = "other".into();
        let mut second = Number::onboard(
            second_owner,
            Eligibility::Confirmed,
            HistoryConsent::Shared,
            100,
        )
        .unwrap();
        let ticket = first
            .request_sync(SyncKind::History, "same".into(), 101)
            .unwrap();
        second
            .request_sync(SyncKind::History, "same".into(), 101)
            .unwrap();
        assert_eq!(second.complete(&ticket, 102), Err(Error::StaleJob));
    }
    #[test]
    fn restart_preserves_once_only_requests_but_does_not_resume_pending_jobs() {
        let mut number = fixture(HistoryConsent::Shared);
        let old = number
            .request_sync(SyncKind::Contacts, "pending".into(), 101)
            .unwrap();
        let encoded = serde_json::to_vec(&number.snapshot()).unwrap();
        let mut restored =
            Number::restore(serde_json::from_slice(&encoded).unwrap(), &owner(), 102).unwrap();
        assert!(matches!(
            restored.sync_state(SyncKind::Contacts),
            SyncState::Failed {
                reason: Failure::Recovery,
                ..
            }
        ));
        assert_eq!(
            restored
                .request_sync(SyncKind::Contacts, "again".into(), 103)
                .unwrap_err(),
            Error::AlreadyRequested
        );
        assert_eq!(restored.complete(&old, 103), Err(Error::StaleJob));
    }
    #[test]
    fn ownership_eligibility_and_corrupt_snapshot_are_rejected() {
        assert_eq!(
            Number::onboard(
                owner(),
                Eligibility::Unavailable,
                HistoryConsent::Shared,
                100
            )
            .unwrap_err(),
            Error::Eligibility
        );
        let mut value = serde_json::to_value(fixture(HistoryConsent::Shared).snapshot()).unwrap();
        value["state"]["deadline"] = 101.into();
        assert_eq!(
            Number::restore(serde_json::from_value(value).unwrap(), &owner(), 102).unwrap_err(),
            Error::Snapshot
        );
        let mut foreign = owner();
        foreign.business_id = "foreign".into();
        assert_eq!(
            Number::restore(fixture(HistoryConsent::Shared).snapshot(), &foreign, 102).unwrap_err(),
            Error::Owner
        );
    }
}
