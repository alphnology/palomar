//! Bounded per-phone block lists commit atomically with live events.

use crate::{engine::EngineError, events::EventKind, state::AppState};

#[derive(Clone, Copy)]
pub(crate) enum BlockAction {
    Add,
    Remove,
}

impl AppState {
    pub(crate) fn change_blocks(
        &self,
        phone: &str,
        users: &[String],
        action: BlockAction,
    ) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            if self.inner.shutdown.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            if !db.phone_numbers.contains_key(phone) {
                return Err(EngineError::Invalid("Unknown business phone number."));
            }
            let list = db.blocked_users.entry(phone.into()).or_default();
            let mut updated = list.clone();
            match action {
                BlockAction::Add => updated.extend(users.iter().cloned()),
                BlockAction::Remove => updated.retain(|id| !users.contains(id)),
            }
            if updated.len() > 1024 {
                return Err(EngineError::Capacity(
                    "Block list limit reached; unblock users or reset state.",
                ));
            }
            *list = updated;
            events.publish(EventKind::BlocklistChanged {
                phone_number_id: phone.into(),
                users: list.iter().cloned().collect(),
            });
            if matches!(action, BlockAction::Add) {
                for user in users {
                    crate::activity::clear_typing(db, events, phone, user);
                }
            }
            Ok(())
        })
    }
}

pub(crate) fn is_blocked(db: &crate::model::Db, phone: &str, user: &str) -> bool {
    db.blocked_users
        .get(phone)
        .is_some_and(|users| users.contains(user))
}
