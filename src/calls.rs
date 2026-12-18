//! Live calls between simulated users and business numbers, signaling only.
//!
//! Calls are transient like typing indicators: they appear in snapshots and events but
//! are not restored from a checkpoint, because a restored call would have lost its ring
//! timer and the business's WebRTC peer. A reset cancels pending ring timers.

use std::time::Duration;

use palomar_domain::{
    call_permissions::START_CALL_LIMIT,
    calls::{Action, Call, CallError, Direction, EndReason, Ending, RING_TIMEOUT_SECONDS, State},
};

use crate::{
    call_webhooks::{
        Caller, automatic_permission_reply, business_connect, call_status, terminate, user_connect,
    },
    engine::{CallingCode, EngineError, validate_phone},
    events::{EventBus, EventKind},
    model::Db,
    state::AppState,
    webhook::{Webhook, WebhookField},
};

/// Ended calls kept for the simulator and the activity log; active calls are never evicted.
const RETAINED_CALLS: usize = 100;

/// Meta sends a business-initiated call's `connect` once the call is set up, after the
/// API response; Chatwoot ignores a `connect` for a call it has not stored yet.
const CONNECT_DELAY: Duration = Duration::from_secs(1);

impl AppState {
    /// A simulated user calls a business number: Meta sends `connect` with the user's SDP
    /// offer and the call rings until answered, ended or timed out. A call placed from a
    /// call button names that message and carries its payload as `cta_payload`.
    pub(crate) fn start_user_call(
        &self,
        phone: &str,
        wa_id: &str,
        button: Option<&str>,
    ) -> Result<Call, EngineError> {
        let call = self.mutate(|db, events| {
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
            if !crate::call_permissions::calling_enabled(db, phone) {
                return Err(EngineError::Invalid(
                    "Calling is not enabled on this business number.",
                ));
            }
            if crate::contacts::is_blocked(db, phone, wa_id) {
                return Err(EngineError::Invalid(
                    "This business number has blocked the simulated user.",
                ));
            }
            if db
                .calls
                .iter()
                .any(|call| call.active() && call.phone_number_id == phone && call.wa_id == wa_id)
            {
                return Err(EngineError::Invalid(
                    "This user already has a call with this business number.",
                ));
            }
            let cta_payload = button
                .map(|id| {
                    crate::call_permissions::tapped_call_button(db, phone, wa_id, id, self.now())
                })
                .transpose()?
                .flatten();
            let mut call = Call::user_initiated(
                self.resource_id("wacid.palomar"),
                phone.into(),
                wa_id.into(),
                self.now(),
            );
            call.cta_payload = cta_payload;
            let waba = db.phone_waba(phone)?.to_owned();
            let contact = crate::contact_book::prepare(db, &waba, wa_id)?;
            let caller = Caller { wa_id, name: &name };
            let value = user_connect(
                db,
                &waba,
                phone,
                &caller,
                (&call.id, call.cta_payload.as_deref()),
                &call.created_at.to_string(),
            );
            let webhook = self.call_webhook(&waba, call.created_at, &value)?;
            let callback = self.callback_permission(db, &waba, &call, &caller)?;
            crate::contact_book::remember(db, contact);
            store(db, events, call.clone());
            self.record_webhook(db, events, webhook);
            if let Some(callback) = callback {
                self.record_webhook(db, events, callback);
            }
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
            if !crate::call_permissions::calling_enabled(db, phone) {
                return Err(EngineError::Calling(CallingCode::Disabled));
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
            let answered = call.start_time.is_none();
            let ending = call
                .act(action, now)
                .map_err(|CallError(details)| EngineError::Parameter(details))?;
            // A connected call resets the user's call permission request limits.
            if answered && call.start_time.is_some() {
                crate::call_permissions::permissions_mut(db, phone, &call.wa_id).connected_call();
            }
            self.finish(db, events, call, ending.as_ref())
        })
    }

    /// The simulated user hangs up, ringing or answered.
    pub(crate) fn hang_up_call(&self, call_id: &str) -> Result<Call, EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            let mut call = find(db, call_id)?;
            let ending = call
                .hang_up(self.now())
                .map_err(|CallError(details)| EngineError::Invalid(details))?;
            self.finish(db, events, call.clone(), Some(&ending))?;
            Ok(call)
        })
    }

    /// The business calls a user with `connect`: the user must be a `WhatsApp` user who
    /// granted call permission, within the daily connected-call limit, and not already on
    /// a call with the number. Their phone rings until answered, declined, terminated or
    /// timed out.
    pub(crate) fn start_business_call(
        &self,
        phone: &str,
        wa_id: &str,
        to_user_id: bool,
        callback_data: Option<String>,
    ) -> Result<Call, EngineError> {
        let call =
            self.mutate(|db, events| {
                self.ensure_running()?;
                validate_phone(db, phone)?;
                let now = self.now();
                if !crate::call_permissions::calling_enabled(db, phone) {
                    return Err(EngineError::Calling(CallingCode::Disabled));
                }
                if !db.sessions.contains_key(wa_id) {
                    return Err(EngineError::Calling(CallingCode::Uncallable));
                }
                let permissions = crate::call_permissions::permissions(db, phone, wa_id);
                if permissions.is_none_or(|permissions| permissions.active(now).is_none()) {
                    return Err(EngineError::Calling(CallingCode::NoPermission));
                }
                if permissions.is_some_and(|permissions| {
                    permissions.start_call_usage(now) >= START_CALL_LIMIT
                }) {
                    return Err(EngineError::Calling(CallingCode::CallLimit));
                }
                if db.calls.iter().any(|call| {
                    call.active() && call.phone_number_id == phone && call.wa_id == wa_id
                }) {
                    return Err(EngineError::Calling(CallingCode::Duplicate));
                }
                let contact = if to_user_id {
                    None
                } else {
                    crate::contact_book::prepare(db, db.phone_waba(phone)?, wa_id)?
                };
                let call = Call::business_initiated(
                    self.resource_id("wacid.palomar"),
                    phone.into(),
                    wa_id.into(),
                    now,
                    callback_data,
                );
                crate::contact_book::remember(db, contact);
                store(db, events, call.clone());
                Ok(call)
            })?;
        self.spawn_business_connect(call.id.clone());
        self.spawn_ring_timeout(call.id.clone());
        Ok(call)
    }

    /// The simulated user answers a business-initiated call: Meta reports `ACCEPTED`.
    pub(crate) fn answer_call(&self, call_id: &str) -> Result<Call, EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            let mut call = find(db, call_id)?;
            let now = self.now();
            call.answer(now)
                .map_err(|CallError(details)| EngineError::Invalid(details))?;
            crate::call_permissions::permissions_mut(db, &call.phone_number_id, &call.wa_id)
                .business_call_answered(now);
            let webhook = self.status_webhook(db, &call, "ACCEPTED", now)?;
            store(db, events, call.clone());
            self.record_webhook(db, events, webhook);
            Ok(call)
        })
    }

    /// With callback permission enabled, a user's call grants the business a temporary
    /// call permission, announced as an automatic `call_permission_reply` whose context
    /// is the call. A permanent permission in force is kept and nothing is sent.
    fn callback_permission(
        &self,
        db: &mut Db,
        waba: &str,
        call: &Call,
        caller: &Caller<'_>,
    ) -> Result<Option<Webhook>, EngineError> {
        let enabled = db
            .phone_settings
            .get(&call.phone_number_id)
            .is_some_and(|settings| {
                settings.calling().callback_permission_status
                    == palomar_domain::calling::Status::Enabled
            });
        if !enabled {
            return Ok(None);
        }
        let Some(expires_at) =
            crate::call_permissions::permissions_mut(db, &call.phone_number_id, &call.wa_id)
                .callback(call.created_at)
        else {
            return Ok(None);
        };
        let value = automatic_permission_reply(
            db,
            waba,
            &call.phone_number_id,
            caller,
            (&self.message_id(), call.created_at),
            Some((&call.id, expires_at)),
        );
        self.message_webhook(waba, call.created_at, &value)
            .map(Some)
    }

    /// Sends a business-initiated call's `connect` with the user's SDP answer, and
    /// `RINGING` when the user is online to hear it, unless the call already ended.
    fn spawn_business_connect(&self, call_id: String) {
        let state = self.clone();
        let epoch = self.inner.engine.epoch.lock().clone();
        let due = self.inner.scheduler.now() + CONNECT_DELAY;
        let job = self.inner.scheduler.job();
        let sleeping = self.inner.scheduler.cancellable(due, &epoch);
        self.inner.engine.tasks.spawn(async move {
            let _job = job;
            let _tick = tokio::select! {
                biased;
                () = epoch.cancelled() => return,
                tick = sleeping => match tick { Ok(tick) => tick, Err(_) => return },
            };
            let result = state.mutate(|db, events| -> Result<(), EngineError> {
                let Some(call) = db.calls.iter().find(|call| call.id == call_id).cloned() else {
                    return Ok(());
                };
                if !call.active() {
                    return Ok(());
                }
                let now = state.now();
                let waba = db.phone_waba(&call.phone_number_id)?.to_owned();
                let name = user_name(db, &call.wa_id);
                let callee = Caller {
                    wa_id: &call.wa_id,
                    name: &name,
                };
                let value = business_connect(
                    db,
                    &waba,
                    &call.phone_number_id,
                    &callee,
                    &call.id,
                    now,
                    call.biz_opaque_callback_data.as_deref(),
                );
                let connect = state.call_webhook(&waba, now, &value)?;
                let online = db
                    .sessions
                    .get(&call.wa_id)
                    .is_some_and(|session| session.online);
                let ringing = (online && call.state == State::Ringing)
                    .then(|| state.status_webhook(db, &call, "RINGING", now))
                    .transpose()?;
                state.record_webhook(db, events, connect);
                if let Some(ringing) = ringing {
                    state.record_webhook(db, events, ringing);
                }
                Ok(())
            });
            if let Err(error) = result {
                tracing::error!(%error, "business call connect failed");
            }
        });
    }

    fn spawn_ring_timeout(&self, call_id: String) {
        let state = self.clone();
        let epoch = self.inner.engine.epoch.lock().clone();
        let due = self.inner.scheduler.now() + Duration::from_secs(RING_TIMEOUT_SECONDS);
        let job = self.inner.scheduler.job();
        let sleeping = self.inner.scheduler.cancellable(due, &epoch);
        self.inner.engine.tasks.spawn(async move {
            let _job = job;
            let _tick = tokio::select! {
                biased;
                () = epoch.cancelled() => return,
                tick = sleeping => match tick { Ok(tick) => tick, Err(_) => return },
            };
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

    /// Stores the call's new state and, when it ended, sends `terminate`: after
    /// `REJECTED` when the user declined a business-initiated call, and before an
    /// automatic revocation when it was the 4th unanswered business-initiated call in a row.
    fn finish(
        &self,
        db: &mut Db,
        events: &mut EventBus,
        call: Call,
        ending: Option<&Ending>,
    ) -> Result<(), EngineError> {
        let Some(ending) = ending else {
            store(db, events, call);
            return Ok(());
        };
        let waba = db.phone_waba(&call.phone_number_id)?.to_owned();
        let name = user_name(db, &call.wa_id);
        let user = Caller {
            wa_id: &call.wa_id,
            name: &name,
        };
        let mut webhooks = Vec::new();
        if call.end_reason == Some(EndReason::UserDeclined) {
            webhooks.push(self.status_webhook(db, &call, "REJECTED", ending.timestamp)?);
        }
        let value = terminate(
            db,
            &waba,
            &call.phone_number_id,
            &user,
            (&call.id, call.direction),
            ending,
        );
        webhooks.push(self.call_webhook(&waba, ending.timestamp, &value)?);
        if call.unanswered()
            && crate::call_permissions::permissions_mut(db, &call.phone_number_id, &call.wa_id)
                .business_call_unanswered()
        {
            let value = automatic_permission_reply(
                db,
                &waba,
                &call.phone_number_id,
                &user,
                (&self.message_id(), ending.timestamp),
                None,
            );
            webhooks.push(self.message_webhook(&waba, ending.timestamp, &value)?);
        }
        store(db, events, call);
        for webhook in webhooks {
            self.record_webhook(db, events, webhook);
        }
        Ok(())
    }

    fn status_webhook(
        &self,
        db: &Db,
        call: &Call,
        status: &str,
        timestamp: u64,
    ) -> Result<Webhook, EngineError> {
        debug_assert_eq!(call.direction, Direction::BusinessInitiated);
        let waba = db.phone_waba(&call.phone_number_id)?;
        let value = call_status(
            db,
            waba,
            &call.phone_number_id,
            (&call.id, &call.wa_id),
            status,
            timestamp,
            call.biz_opaque_callback_data.as_deref(),
        );
        self.call_webhook(waba, timestamp, &value)
    }

    fn message_webhook(
        &self,
        waba: &str,
        timestamp: u64,
        value: &serde_json::Value,
    ) -> Result<Webhook, EngineError> {
        Webhook::capture(
            self.resource_id("webhook"),
            timestamp.to_string(),
            waba,
            value,
            self.inner.config.app_secret(),
        )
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

fn find(db: &Db, call_id: &str) -> Result<Call, EngineError> {
    db.calls
        .iter()
        .find(|call| call.id == call_id)
        .cloned()
        .ok_or(EngineError::Invalid("Unknown call."))
}

fn user_name(db: &Db, wa_id: &str) -> String {
    db.sessions
        .get(wa_id)
        .map_or_else(|| wa_id.to_owned(), |session| session.name.clone())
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
