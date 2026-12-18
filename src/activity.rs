//! Transient chat activity uses one tracked scheduler, bounded by retained conversations/messages.
//! Deadlines use monotonic time and are never restored from checkpoints.

use std::{sync::atomic::Ordering, time::Duration};

use serde::Serialize;
use tokio::time::Instant;

use crate::{
    engine::EngineError,
    events::{EventBus, EventKind},
    model::{Db, Direction, MessageStatus},
    state::AppState,
};

/// Live-only: `Db` never deserializes typing, so a checkpoint cannot revive it.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Typing {
    pub phone_number_id: String,
    pub wa_id: String,
    #[serde(skip)]
    deadline: Instant,
}

/// Meta's `typing_indicator` types; text is the only one it documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TypingIndicator {
    Text,
}

/// Mirrored by the UI snapshot validator (`ui/src/lib/protocol/validators.ts`).
pub(crate) const TYPING_CAPACITY: usize = 4096;

/// Meta documents no typing errors, so a full table drops the indicator nearest to
/// expiring instead of failing a valid request.
fn evict_soonest_typing(db: &mut Db, events: &mut EventBus) {
    if let Some(entry) = db.typing.iter().min_by_key(|entry| entry.deadline) {
        let (phone, user) = (entry.phone_number_id.clone(), entry.wa_id.clone());
        clear_typing(db, events, &phone, &user);
    }
}

pub(crate) fn clear_typing(db: &mut Db, events: &mut EventBus, phone: &str, user: &str) {
    let before = db.typing.len();
    db.typing
        .retain(|entry| entry.phone_number_id != phone || entry.wa_id != user);
    if db.typing.len() != before {
        events.publish(EventKind::TypingChanged {
            phone_number_id: phone.into(),
            wa_id: user.into(),
            active: false,
        });
    }
}

impl AppState {
    pub(crate) fn read_inbound(
        &self,
        phone: &str,
        id: &str,
        indicator: Option<TypingIndicator>,
    ) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            super::engine::validate_phone(db, phone)?;
            let index = db
                .messages
                .iter()
                .position(|message| {
                    message.id == id
                        && message.phone_number_id == phone
                        && message.direction == Direction::Inbound
                })
                .ok_or(EngineError::Invalid(
                    "Unknown inbound message for this business number.",
                ))?;
            let recipient = db.messages[index].wa_id.clone();
            // Meta documents no typing errors: the read still applies, but a deleted or
            // blocked user has no chat in which to show the indicator.
            let indicator = indicator.filter(|_| {
                db.sessions.contains_key(&recipient)
                    && !crate::contacts::is_blocked(db, phone, &recipient)
            });
            // Validation completes before read receipts or typing state change.
            let observed_at = self.now();
            let updates = db
                .messages
                .iter()
                .enumerate()
                .take(index + 1)
                .filter(|(_, message)| {
                    message.direction == Direction::Inbound
                        && message.phone_number_id == phone
                        && message.wa_id == recipient
                        && message.status == MessageStatus::Delivered
                })
                .map(|(index, message)| {
                    let mut message = message.clone();
                    message.status = MessageStatus::Read;
                    message
                        .record_status(
                            observed_at,
                            palomar_domain::messages::history::Origin::Transition,
                        )
                        .map_err(|_| {
                            EngineError::Internal("Message status journal is inconsistent.")
                        })?;
                    Ok((index, message))
                })
                .collect::<Result<Vec<_>, EngineError>>()?;
            for (index, message) in updates {
                db.messages[index] = message.clone();
                events.publish(EventKind::MessageChanged(message));
            }
            if indicator.is_some() {
                let deadline = self.inner.scheduler.now() + Duration::from_secs(25);
                if let Some(entry) = db
                    .typing
                    .iter_mut()
                    .find(|entry| entry.phone_number_id == phone && entry.wa_id == recipient)
                {
                    entry.deadline = deadline;
                } else {
                    if db.typing.len() >= TYPING_CAPACITY {
                        evict_soonest_typing(db, events);
                    }
                    db.typing.push(Typing {
                        phone_number_id: phone.into(),
                        wa_id: recipient.clone(),
                        deadline,
                    });
                }
                events.publish(EventKind::TypingChanged {
                    phone_number_id: phone.into(),
                    wa_id: recipient,
                    active: true,
                });
                self.wake_activity();
            }
            Ok(())
        })
    }

    pub(crate) fn wake_activity(&self) {
        {
            let mut epoch = self.inner.engine.activity_epoch.lock();
            epoch.cancel();
            *epoch = self.inner.shutdown.child_token();
        }
        if !self
            .inner
            .engine
            .activity_started
            .swap(true, Ordering::Relaxed)
        {
            let state = self.clone();
            let job = self.inner.scheduler.job();
            self.inner.engine.tasks.spawn(async move {
                let _job = job;
                state.activity_loop().await;
            });
            return;
        }
        self.inner.engine.activity_changed.notify_one();
    }

    /// Runs due activity and returns the next deadline from the same pass, so the
    /// loop and its sleep can never disagree about which reads are eligible.
    /// Neither typing nor deadlines are checkpointed; reads persist via their webhooks.
    fn run_due_activity(&self, db: &mut Db, events: &mut EventBus) -> Option<Instant> {
        let now = self.inner.scheduler.now();
        let expired: Vec<_> = db
            .typing
            .iter()
            .filter(|entry| entry.deadline <= now)
            .map(|entry| (entry.phone_number_id.clone(), entry.wa_id.clone()))
            .collect();
        for (phone, user) in expired {
            clear_typing(db, events, &phone, &user);
        }
        let mut next = db.typing.iter().map(|entry| entry.deadline).min();
        let mut ready = Vec::new();
        for message in &db.messages {
            let Some(due) = message.read_due.filter(|_| {
                message.direction == Direction::Outbound
                    && message.status == MessageStatus::Delivered
                    && db
                        .sessions
                        .get(&message.wa_id)
                        .is_some_and(|user| user.online)
            }) else {
                continue;
            };
            if due <= now {
                ready.push(message.id.clone());
            } else {
                next = Some(next.map_or(due, |next| next.min(due)));
            }
        }
        for id in ready {
            if let Err(error) = self.transition(db, events, &id, MessageStatus::Read, None) {
                // A past deadline left in place would wake this loop immediately, forever.
                if let Some(message) = db.messages.iter_mut().find(|m| m.id == id) {
                    message.read_due = None;
                }
                tracing::error!(%error, "automatic read failed");
            }
        }
        next
    }

    async fn activity_loop(&self) {
        let mut wake = None;
        loop {
            let changed = self.inner.engine.activity_changed.notified();
            let epoch = self.inner.engine.activity_epoch.lock().clone();
            let deadline = self.locked(|db, events| {
                if self.inner.shutdown.is_cancelled() {
                    return None;
                }
                self.run_due_activity(db, events)
            });
            let sleeping =
                deadline.map(|deadline| self.inner.scheduler.cancellable(deadline, &epoch));
            drop(wake.take());
            let idle = deadline.is_none().then(|| self.inner.scheduler.park());
            tokio::select! {
                biased;
                () = self.inner.shutdown.cancelled() => return,
                () = changed => {},
                tick = async {
                    if let Some(sleeping) = sleeping { sleeping.await }
                    else { std::future::pending().await }
                } => match tick {
                    Ok(tick) => wake = Some(tick),
                    Err(crate::scheduler::Error::Cancelled) => {},
                    Err(_) => {
                        let _park = self.inner.scheduler.park();
                        tokio::select! {
                            biased;
                            () = self.inner.shutdown.cancelled() => return,
                            () = self.inner.engine.activity_changed.notified() => {},
                        }
                    }
                },
            }
            drop(idle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_typing_table_drops_the_indicator_nearest_to_expiring() {
        let mut db = Db::seeded();
        let mut events = EventBus::new();
        let mut receiver = events.sender.subscribe();
        let now = Instant::now();
        for (user, seconds) in [("1", 20), ("2", 5), ("3", 10)] {
            db.typing.push(Typing {
                phone_number_id: "phone".into(),
                wa_id: user.into(),
                deadline: now + Duration::from_secs(seconds),
            });
        }
        evict_soonest_typing(&mut db, &mut events);
        let users: Vec<_> = db.typing.iter().map(|entry| entry.wa_id.as_str()).collect();
        assert_eq!(users, ["1", "3"]);
        let event = receiver.try_recv().unwrap();
        assert!(matches!(
            &event.kind,
            EventKind::TypingChanged { wa_id, active: false, .. } if wa_id == "2"
        ));
    }
}
