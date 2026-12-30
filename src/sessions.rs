//! Explicit simulator identities are bounded; deletion never abandons pending delivery work.

use crate::{
    engine::EngineError,
    events::EventKind,
    model::{Direction, MessageStatus, Session},
    params::Params,
    state::AppState,
};

pub(crate) const CAPACITY: usize = 1024;

fn name(value: &str) -> Result<String, EngineError> {
    palomar_domain::validation::session_name(value).map_err(Into::into)
}

impl AppState {
    pub(crate) fn create_session(&self, params: &Params) -> Result<Session, EngineError> {
        let recipient = crate::params::wa_id(params.required("wa_id")?)?;
        let name = name(params.required("name")?)?;
        let online = if params.contains("online") {
            params.boolean("online")?
        } else {
            true
        };
        self.mutate(|db, events| {
            self.ensure_running()?;
            if db.sessions.contains_key(recipient) {
                return Err(EngineError::Invalid(
                    "A session with this wa_id already exists.",
                ));
            }
            crate::users::validate(recipient)?;
            if db.sessions.len() >= CAPACITY {
                return Err(EngineError::Capacity(
                    "Session limit reached; delete an unused session.",
                ));
            }
            let session = Session {
                wa_id: recipient.into(),
                name,
                online,
            };
            db.sessions.insert(recipient.into(), session.clone());
            events.publish(EventKind::SessionChanged(session.clone()));
            Ok(session)
        })
    }

    pub(crate) fn rename_session(
        &self,
        recipient: &str,
        params: &Params,
    ) -> Result<Session, EngineError> {
        let name = name(params.required("name")?)?;
        self.mutate(|db, events| {
            self.ensure_running()?;
            let session = db
                .sessions
                .get_mut(recipient)
                .ok_or(EngineError::Invalid("Unknown simulated session."))?;
            session.name = name;
            let session = session.clone();
            events.publish(EventKind::SessionChanged(session.clone()));
            Ok(session)
        })
    }

    pub(crate) fn delete_session(&self, recipient: &str) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            if !db.sessions.contains_key(recipient) { return Err(EngineError::Invalid("Unknown simulated session.")); }
            if db.messages.iter().any(|message| message.wa_id == recipient && message.direction == Direction::Outbound && matches!(message.status, MessageStatus::Accepted | MessageStatus::Sent)) {
                return Err(EngineError::Invalid("Wait for pending messages to finish before deleting this session; bring offline users online to drain delivery."));
            }
            let phones: Vec<_> = db.typing.iter().filter(|entry| entry.wa_id == recipient).map(|entry| entry.phone_number_id.clone()).collect();
            for phone in phones { crate::activity::clear_typing(db, events, &phone, recipient); }
            for message in db.messages.iter_mut().filter(|message| message.wa_id == recipient) {
                message.read_due = None;
            }
            crate::identity::forget(db, recipient);
            db.sessions.remove(recipient);
            self.inner.preference_fixtures.lock().forget_recipient(recipient);
            db.windows.retain(|(_, user), _| user != recipient);
            events.publish(EventKind::SessionDeleted(recipient.into()));
            Ok(())
        })
    }
}
