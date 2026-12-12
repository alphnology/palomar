//! A bounded broadcast queue delivers ordered changes; snapshots recover missed history.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::{
    config::AuthMode,
    model::{Db, Message, Session},
    state::RequestLog,
    webhook::Webhook,
};

pub(crate) const EVENT_CAPACITY: usize = 128;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "The runtime settings JSON is flat and documented, and serde cannot flatten \
              grouped toggles under deny_unknown_fields; Settings::auto_read_delay interprets \
              the automatic-read pair."
)]
pub(crate) struct Settings {
    pub auth_mode: AuthMode,
    pub sent_delay_ms: u64,
    pub delivered_delay_ms: u64,
    pub auto_read: bool,
    pub auto_read_delay_ms: u64,
    pub enforce_window: bool,
    pub auto_create_sessions: bool,
    pub auto_review_templates: bool,
    pub template_review_delay_ms: u64,
    pub webhook_timeout_ms: u64,
    pub webhook_max_attempts: u32,
    pub webhook_retry_delay_ms: u64,
}

#[derive(Debug, Serialize)]
pub(crate) struct Snapshot {
    pub data: Db,
    pub settings: Settings,
    pub requests: Vec<RequestLog>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Event {
    pub id: u64,
    #[serde(flatten)]
    pub kind: EventKind,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub(crate) enum EventKind {
    Snapshot {
        state: Snapshot,
        missed_events: u64,
    },
    StateReset(Snapshot),
    BusinessChanged(crate::accounts::Business),
    BusinessDeleted(String),
    WabaChanged(crate::accounts::Waba),
    WabaDeleted(String),
    SettingsChanged(Settings),
    RequestRecorded(RequestLog),
    MessageChanged(Message),
    CallChanged(palomar_domain::calls::Call),
    TypingChanged {
        phone_number_id: String,
        wa_id: String,
        active: bool,
    },
    MediaStored(crate::media::Media),
    MediaDeleted(String),
    SessionChanged(Session),
    SessionDeleted(String),
    PhoneChanged(crate::phone::PhoneView),
    /// A business number's own fields changed, such as an approved display name.
    PhoneNumberChanged(crate::model::PhoneNumber),
    PhoneCreated {
        phone: crate::model::PhoneNumber,
        settings: crate::phone::PhoneView,
    },
    BlocklistChanged {
        phone_number_id: String,
        users: Vec<String>,
    },
    QrChanged(crate::qr::QrCode),
    QrDeleted(String),
    TemplateChanged(crate::templates::Template),
    TemplateDeleted(String),
    FlowChanged(crate::flows::Flow),
    FlowDeleted(String),
    WebhookRecorded(Webhook),
    WebhookUpdated(Webhook),
    SubscriptionsChanged(crate::subscriptions::SubscriptionView),
    FaultsChanged(Vec<crate::faults::Fault>),
}

#[derive(Debug)]
pub(crate) struct EventBus {
    pub sender: broadcast::Sender<Arc<Event>>,
    pub sequence: u64,
}

impl EventBus {
    pub fn new() -> Self {
        let (sender, _) = broadcast::channel(EVENT_CAPACITY);
        Self {
            sender,
            sequence: 0,
        }
    }

    pub fn publish(&mut self, kind: EventKind) {
        self.sequence += 1;
        // No receivers is expected when the emulator is used without a browser.
        let _ = self.sender.send(Arc::new(Event {
            id: self.sequence,
            kind,
        }));
    }
}

#[cfg(test)]
mod protocol_fixture;
