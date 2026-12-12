//! Live calls between simulated users and business numbers, signaling only.
//!
//! Calls are transient like typing indicators: they appear in snapshots and events but
//! are not restored from a checkpoint, because a restored call would have lost its ring
//! timer and the business's WebRTC peer. A reset cancels pending ring timers.

use std::time::Duration;

use palomar_domain::calls::{Action, Call, CallError, Ending, RING_TIMEOUT_SECONDS};

use crate::{
    call_webhooks::{Caller, user_connect, user_terminate},
    engine::{EngineError, validate_phone},
    events::{EventBus, EventKind},
    model::Db,
    state::AppState,
    webhook::{Webhook, WebhookField},
};

/// Ended calls kept for the simulator and the activity log; active calls are never evicted.
const RETAINED_CALLS: usize = 100;

impl AppState {
    /// A simulated user calls a business number: Meta sends `connect` with the user's SDP
    /// offer and the call rings until answered, ended or timed out.
    pub(crate) fn start_user_call(&self, phone: &str, wa_id: &str) -> Result<Call, EngineError> {
        let call =
            self.mutate(|db, events| {
                self.ensure_running()?;
                validate_phone(db, phone)?;
                let name = db
                    .sessions
                    .get(wa_id)
                    .filter(|session| session.online)
                    .map(|session| session.name.clone())
                    .ok_or(EngineError::Invalid(
                        "The simulated user must exist and be online to call.",
                    ))?;
                if !calling_enabled(db, phone) {
                    return Err(EngineError::Invalid(
                        "Calling is not enabled on this business number.",
                    ));
                }
                if crate::contacts::is_blocked(db, phone, wa_id) {
                    return Err(EngineError::Invalid(
                        "This business number has blocked the simulated user.",
                    ));
                }
                if db.calls.iter().any(|call| {
                    call.active() && call.phone_number_id == phone && call.wa_id == wa_id
                }) {
                    return Err(EngineError::Invalid(
                        "This user already has a call with this business number.",
                    ));
                }
                let call = Call::user_initiated(
                    self.resource_id("wacid.palomar"),
                    phone.into(),
                    wa_id.into(),
                    self.now(),
                );
                let waba = db.phone_waba(phone)?.to_owned();
                let caller = Caller { wa_id, name: &name };
                let value = user_connect(
                    db,
                    &waba,
                    phone,
                    &caller,
                    &call.id,
                    &call.created_at.to_string(),
                );
                let webhook = self.call_webhook(&waba, call.created_at, &value)?;
                store(db, events, call.clone());
                self.record_webhook(db, events, webhook);
                Ok(call)
            })?;
        self.spawn_ring_timeout(call.id.clone());
        Ok(call)
    }

    /// A business action from `POST /{phone}/calls`.
    pub(crate) fn act_on_call(
        &self,
        phone: &str,
        call_id: &str,
        action: Action,
    ) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            validate_phone(db, phone)?;
            if !calling_enabled(db, phone) {
                return Err(EngineError::CallingDisabled);
            }
            let now = self.now();
            let mut call = db
                .calls
                .iter()
                .find(|call| call.id == call_id && call.phone_number_id == phone)
                .cloned()
                .ok_or(EngineError::Parameter(
                    "call_id is not a call of this business phone number.",
                ))?;
            let ending = call
                .act(action, now)
                .map_err(|CallError(details)| EngineError::Parameter(details))?;
            self.finish(db, events, call, ending.as_ref())
        })
    }

    /// The simulated user hangs up, ringing or answered.
    pub(crate) fn hang_up_call(&self, call_id: &str) -> Result<Call, EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            let mut call = db
                .calls
                .iter()
                .find(|call| call.id == call_id)
                .cloned()
                .ok_or(EngineError::Invalid("Unknown call."))?;
            let ending = call
                .hang_up(self.now())
                .map_err(|CallError(details)| EngineError::Invalid(details))?;
            self.finish(db, events, call.clone(), Some(&ending))?;
            Ok(call)
        })
    }

    fn spawn_ring_timeout(&self, call_id: String) {
        let state = self.clone();
        let epoch = self.inner.engine.epoch.lock().clone();
        let due = tokio::time::Instant::now() + Duration::from_secs(RING_TIMEOUT_SECONDS);
        self.inner.engine.tasks.spawn(async move {
            tokio::select! {
                biased;
                () = epoch.cancelled() => return,
                () = tokio::time::sleep_until(due) => {}
            }
            let result = state.mutate(|db, events| {
                let Some(mut call) = db.calls.iter().find(|call| call.id == call_id).cloned()
                else {
                    return Ok(());
                };
                let Some(ending) = call.ring_timeout(state.now()) else {
                    return Ok(());
                };
                state.finish(db, events, call, Some(&ending))
            });
            if let Err(error) = result {
                tracing::error!(%error, "call ring timeout failed");
            }
        });
    }

    /// Stores the call's new state and, when it ended, sends `terminate`.
    fn finish(
        &self,
        db: &mut Db,
        events: &mut EventBus,
        call: Call,
        ending: Option<&Ending>,
    ) -> Result<(), EngineError> {
        let webhook = match ending {
            Some(ending) => {
                let waba = db.phone_waba(&call.phone_number_id)?.to_owned();
                let name = db
                    .sessions
                    .get(&call.wa_id)
                    .map_or_else(|| call.wa_id.clone(), |session| session.name.clone());
                let caller = Caller {
                    wa_id: &call.wa_id,
                    name: &name,
                };
                let value =
                    user_terminate(db, &waba, &call.phone_number_id, &caller, &call.id, ending);
                Some(self.call_webhook(&waba, ending.timestamp, &value)?)
            }
            None => None,
        };
        store(db, events, call);
        if let Some(webhook) = webhook {
            self.record_webhook(db, events, webhook);
        }
        Ok(())
    }

    fn call_webhook(
        &self,
        waba: &str,
        timestamp: u64,
        value: &serde_json::Value,
    ) -> Result<Webhook, EngineError> {
        Webhook::capture_field(
            self.resource_id("webhook"),
            timestamp.to_string(),
            waba,
            WebhookField::Calls,
            value,
            self.inner.config.app_secret(),
        )
    }
}

fn calling_enabled(db: &Db, phone: &str) -> bool {
    db.phone_settings
        .get(phone)
        .is_some_and(|settings| settings.calling().enabled())
}

/// Replaces or appends the call and evicts the oldest ended calls past the bound.
fn store(db: &mut Db, events: &mut EventBus, call: Call) {
    match db.calls.iter_mut().find(|stored| stored.id == call.id) {
        Some(stored) => *stored = call.clone(),
        None => db.calls.push_back(call.clone()),
    }
    while db.calls.len() > RETAINED_CALLS {
        let Some(index) = db.calls.iter().position(|call| !call.active()) else {
            break;
        };
        db.calls.remove(index);
    }
    events.publish(EventKind::CallChanged(call));
}
