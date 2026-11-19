//! Deterministic, bounded fault rules are consumed only by matching outbound message types.

use serde::{Deserialize, Serialize};

use crate::{
    engine::EngineError,
    events::{EventBus, EventKind},
    model::{Db, MessageType},
    params::{Params, wa_id},
    state::AppState,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Sync,
    Async,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Fault {
    pub waba_id: Option<String>,
    pub id: String,
    pub recipient: Option<String>,
    pub message_type: MessageType,
    pub remaining: u32,
    pub code: u32,
    pub mode: Mode,
}

impl AppState {
    pub(crate) fn add_fault(&self, params: &Params) -> Result<Fault, EngineError> {
        let waba = params.string("waba_id")?.map(str::to_owned);
        let recipient = params
            .string("recipient")?
            .map(wa_id)
            .transpose()?
            .map(str::to_owned);
        let message_type = match params.string("message_type")?.unwrap_or("text") {
            "text" => MessageType::Text,
            "template" => MessageType::Template,
            "image" => MessageType::Image,
            "document" => MessageType::Document,
            "audio" => MessageType::Audio,
            "video" => MessageType::Video,
            "sticker" => MessageType::Sticker,
            "location" => MessageType::Location,
            "contacts" => MessageType::Contacts,
            "interactive" => MessageType::Interactive,
            "reaction" => MessageType::Reaction,
            _ => {
                return Err(EngineError::Invalid(
                    "Fault message_type must be a supported message type.",
                ));
            }
        };
        let count = match params.value("count") {
            None => 1,
            Some(value) => value.as_u64().ok_or(EngineError::Invalid(
                "Fault count must be a positive integer.",
            ))?,
        };
        let code = params
            .value("code")
            .and_then(serde_json::Value::as_u64)
            .ok_or(EngineError::Missing("A numeric error code is required."))?;
        if !(1..=1000).contains(&count) || !(1..=999_999).contains(&code) {
            return Err(EngineError::Invalid(
                "Fault count must be 1–1000 and error code 1–999999.",
            ));
        }
        let mode = match params.string("mode")?.unwrap_or("async") {
            "sync" => Mode::Sync,
            "async" => Mode::Async,
            _ => return Err(EngineError::Invalid("Fault mode must be sync or async.")),
        };
        self.mutate(|db, events| {
            if self.inner.shutdown.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            if waba.as_ref().is_some_and(|id| !db.wabas.contains_key(id)) {
                return Err(EngineError::Invalid("Unknown fault WABA."));
            }
            if db.faults.len() == 64 {
                return Err(EngineError::Capacity(
                    "Fault rule limit reached; remove a rule or reset the emulator.",
                ));
            }
            let rule = Fault {
                waba_id: waba,
                id: self.resource_id("fault"),
                recipient,
                message_type,
                remaining: u32::try_from(count)
                    .map_err(|_| EngineError::Invalid("Invalid fault count."))?,
                code: u32::try_from(code)
                    .map_err(|_| EngineError::Invalid("Invalid error code."))?,
                mode,
            };
            db.faults.push(rule.clone());
            events.publish(EventKind::FaultsChanged(db.faults.clone()));
            Ok(rule)
        })
    }

    pub(crate) fn remove_faults(
        &self,
        id: Option<&str>,
        waba: Option<&str>,
    ) -> Result<usize, EngineError> {
        self.mutate(|db, events| {
            if self.inner.shutdown.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            let before = db.faults.len();
            if waba.is_some_and(|id| !db.wabas.contains_key(id)) {
                return Err(EngineError::Invalid("Unknown WABA scope."));
            }
            db.faults.retain(|fault| {
                !(id.is_none_or(|id| fault.id == id)
                    && waba.is_none_or(|waba| fault.waba_id.as_deref() == Some(waba)))
            });
            let removed = before - db.faults.len();
            if id.is_some() && removed == 0 {
                return Err(EngineError::Invalid("Unknown fault rule."));
            }
            events.publish(EventKind::FaultsChanged(db.faults.clone()));
            Ok(removed)
        })
    }
}

/// The rule that failed a Graph request. Only the request log carries it, so the portal can
/// explain the failure; the Graph response itself stays exactly Meta-shaped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct FiredFault {
    /// `None` for an instance-wide rule.
    pub waba_id: Option<String>,
    pub id: String,
    pub message_type: MessageType,
    pub recipient: Option<String>,
}

/// Consumes one use of the first matching rule and returns its error code and identity.
pub(crate) fn consume(
    db: &mut Db,
    events: &mut EventBus,
    recipient: &str,
    waba: &str,
    message_type: MessageType,
    mode: Mode,
) -> Option<(u32, FiredFault)> {
    let rule = db.faults.iter_mut().find(|fault| {
        fault.waba_id.as_deref().is_none_or(|id| id == waba)
            && fault.remaining > 0
            && fault.mode == mode
            && fault.message_type == message_type
            && fault
                .recipient
                .as_deref()
                .is_none_or(|number| number == recipient)
    })?;
    rule.remaining -= 1;
    let fired = (
        rule.code,
        FiredFault {
            waba_id: rule.waba_id.clone(),
            id: rule.id.clone(),
            message_type: rule.message_type,
            recipient: rule.recipient.clone(),
        },
    );
    events.publish(EventKind::FaultsChanged(db.faults.clone()));
    Some(fired)
}
