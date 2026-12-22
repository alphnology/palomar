//! Capture exactly the UTF-8 bytes covered by the signature, even without an HTTP callback.

use std::collections::BTreeMap;

use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;

use crate::{
    engine::EngineError,
    model::{Db, Direction, Message, MessageContent, MessageStatus},
};

pub(crate) const WEBHOOK_CAPACITY: usize = 256;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Webhook {
    pub waba_id: String,
    pub id: String,
    pub timestamp: String,
    pub status: CaptureStatus,
    pub headers: BTreeMap<String, String>,
    pub body: String,
    pub endpoint: Option<String>,
    pub attempts: Vec<Attempt>,
    pub total_attempts: u64,
    /// Local delivery choices, excluded from signed callback bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario: Option<crate::scenarios::Plan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<crate::webhook_console::TestEvent>,
    /// Which subscription a `not_subscribed` capture lacks; absent for other statuses and in
    /// checkpoints saved before it existed. Emulator diagnostics, never sent to a callback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_subscription: Option<MissingSubscription>,
    #[serde(skip)]
    pub destination: Option<crate::subscriptions::Endpoint>,
    #[serde(skip)]
    pub phone: String,
    #[serde(skip)]
    pub field: WebhookField,
}

/// The two levels Meta requires before it delivers: the WABA subscribes the app
/// (`POST /{waba}/subscribed_apps`) and the app subscribes the capture's field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MissingSubscription {
    /// The WABA has not subscribed the app.
    pub waba: bool,
    /// The app field the capture needs, when the app has not subscribed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CaptureStatus {
    NoEndpoint,
    NotSubscribed,
    Pending,
    Sending,
    Retrying,
    Delivered,
    Failed,
    QueueFull,
    Dropped,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Attempt {
    pub endpoint: String,
    pub number: u64,
    pub timestamp: String,
    pub duration_ms: u64,
    /// Zero-based copy index, present only for an injected scenario.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_copy: Option<u8>,
    pub status_code: Option<u16>,
    pub error: Option<crate::transport::TransportError>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) enum WebhookField {
    #[default]
    Messages,
    TemplateStatus,
    TemplateQuality,
    TemplateComponents,
    TemplateCategory,
    AccountUpdate,
    AccountReview,
    AccountAlert,
    PhoneQuality,
    NameUpdate,
    Calls,
    Flows,
    UserPreferences,
    SmbEcho,
    SmbStateSync,
    History,
}
impl WebhookField {
    /// Only fields with implemented payload builders are accepted as captures.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "messages" => Some(Self::Messages),
            "message_template_status_update" => Some(Self::TemplateStatus),
            "message_template_quality_update" => Some(Self::TemplateQuality),
            "message_template_components_update" => Some(Self::TemplateComponents),
            "template_category_update" => Some(Self::TemplateCategory),
            "account_update" => Some(Self::AccountUpdate),
            "account_review_update" => Some(Self::AccountReview),
            "account_alerts" => Some(Self::AccountAlert),
            "phone_number_quality_update" => Some(Self::PhoneQuality),
            "phone_number_name_update" => Some(Self::NameUpdate),
            "calls" => Some(Self::Calls),
            "flows" => Some(Self::Flows),
            "user_preferences" => Some(Self::UserPreferences),
            "smb_message_echoes" => Some(Self::SmbEcho),
            "smb_app_state_sync" => Some(Self::SmbStateSync),
            "history" => Some(Self::History),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Messages => "messages",
            Self::TemplateStatus => "message_template_status_update",
            Self::TemplateQuality => "message_template_quality_update",
            Self::TemplateComponents => "message_template_components_update",
            Self::TemplateCategory => "template_category_update",
            Self::AccountUpdate => "account_update",
            Self::AccountReview => "account_review_update",
            Self::AccountAlert => "account_alerts",
            Self::PhoneQuality => "phone_number_quality_update",
            Self::NameUpdate => "phone_number_name_update",
            Self::Calls => "calls",
            Self::Flows => "flows",
            Self::UserPreferences => "user_preferences",
            Self::SmbEcho => "smb_message_echoes",
            Self::SmbStateSync => "smb_app_state_sync",
            Self::History => "history",
        }
    }
}

impl Webhook {
    /// Override-capable captures use phone, WABA, then app callbacks.
    /// Management notifications use the app callback.
    pub fn endpoint(
        &self,
        subscriptions: &crate::subscriptions::Subscriptions,
    ) -> Option<crate::subscriptions::Endpoint> {
        match self.field {
            WebhookField::Messages
            | WebhookField::Calls
            | WebhookField::SmbEcho
            | WebhookField::SmbStateSync
            | WebhookField::History => subscriptions.endpoint(&self.phone, &self.waba_id),
            WebhookField::TemplateStatus
            | WebhookField::TemplateQuality
            | WebhookField::TemplateComponents
            | WebhookField::TemplateCategory
            | WebhookField::AccountUpdate
            | WebhookField::AccountReview
            | WebhookField::AccountAlert
            | WebhookField::PhoneQuality
            | WebhookField::NameUpdate
            | WebhookField::Flows
            | WebhookField::UserPreferences => subscriptions.app.clone(),
        }
    }

    pub fn capture(
        id: String,
        timestamp: String,
        waba_id: &str,
        value: &Value,
        secret: &str,
    ) -> Result<Self, EngineError> {
        Self::capture_field(
            id,
            timestamp,
            waba_id,
            WebhookField::Messages,
            value,
            secret,
        )
    }

    pub fn capture_field(
        id: String,
        timestamp: String,
        waba_id: &str,
        field: WebhookField,
        value: &Value,
        secret: &str,
    ) -> Result<Self, EngineError> {
        let mut envelope = json!({"object": "whatsapp_business_account", "entry": [{"id": waba_id, "changes": [{"field": field.as_str(), "value": value}]}]});
        if !matches!(
            field,
            WebhookField::Messages
                | WebhookField::UserPreferences
                | WebhookField::SmbEcho
                | WebhookField::SmbStateSync
                | WebhookField::History
        ) {
            envelope["entry"][0]["time"] = json!(
                timestamp
                    .parse::<u64>()
                    .map_err(|_| EngineError::Internal("Webhook timestamp is invalid."))?
            );
        }
        let body = envelope.to_string();
        let signature = signature(&body, secret)?;
        Ok(Self {
            waba_id: waba_id.into(),
            id,
            timestamp,
            status: CaptureStatus::NoEndpoint,
            headers: BTreeMap::from([
                ("X-Hub-Signature-256".into(), signature),
                ("User-Agent".into(), "facebookexternalua".into()),
                ("Content-Type".into(), "application/json".into()),
            ]),
            body,
            endpoint: None,
            attempts: Vec::new(),
            total_attempts: 0,
            scenario: None,
            test: None,
            missing_subscription: None,
            destination: None,
            field,
            phone: value["metadata"]["phone_number_id"]
                .as_str()
                .unwrap_or_default()
                .into(),
        })
    }
}

/// Meta's BSUID rules: failed statuses omit `contacts`, and carry `recipient_user_id` only
/// when the message was sent to the BSUID. Simulated users have no usernames, so their
/// phone number is always shared.
pub(crate) fn status_value(db: &Db, message: &Message, timestamp: &str) -> Value {
    let user_id = db.user_id(&message.waba_id, &message.wa_id);
    let failed = message.status == MessageStatus::Failed;
    let mut status = json!({"id": message.id, "recipient_id": message.wa_id, "status": message.status, "timestamp": timestamp});
    if let Some(user_id) = user_id.as_ref().filter(|_| !failed || message.to_user_id) {
        status["recipient_user_id"] = json!(user_id);
    }
    if let Some(hash) = crate::identity::webhook_hash(db, &message.phone_number_id, &message.wa_id)
    {
        status["recipient_identity_key_hash"] = json!(hash);
    }
    if let Some(callback) = &message.callback_data {
        status["biz_opaque_callback_data"] = json!(callback);
    }
    if let Some(error) = &message.error {
        status["errors"] = json!([error]);
    }
    // Meta prices a message once: on `sent`, and on one of `delivered` or `read`.
    if matches!(
        message.status,
        MessageStatus::Sent | MessageStatus::Delivered
    ) {
        status["pricing"] = pricing(message);
    }
    let mut value = json!({"messaging_product": "whatsapp", "metadata": metadata(db, &message.phone_number_id), "statuses": [status]});
    if !failed {
        value["contacts"] = json!([contact(db, message, user_id)]);
    }
    value
}

/// Meta's per-message pricing (PMP). Templates are billed by category; anything else can
/// only be sent inside the customer service window, which the emulator treats as free.
/// v24.0+ omits the `conversation` object outside free entry point windows.
fn pricing(message: &Message) -> Value {
    use crate::templates::Category;
    let MessageContent::Template { template, .. } = &message.content else {
        return json!({"billable": false, "pricing_model": "PMP", "type": "free_customer_service", "category": "service"});
    };
    let category = match template.category {
        Category::Marketing if message.marketing_lite => "marketing_lite",
        Category::Marketing => "marketing",
        Category::Utility => "utility",
        Category::Authentication => "authentication",
    };
    json!({"billable": true, "pricing_model": "PMP", "type": "regular", "category": category})
}

fn contact(db: &Db, message: &Message, user_id: Option<String>) -> Value {
    let name = db
        .sessions
        .get(&message.wa_id)
        .map_or("Simulated user", |session| session.name.as_str());
    let mut contact = json!({"profile": {"name": name}, "wa_id": message.wa_id});
    if let Some(hash) = crate::identity::webhook_hash(db, &message.phone_number_id, &message.wa_id)
    {
        contact["identity_key_hash"] = json!(hash);
    }
    if let Some(user_id) = user_id {
        contact["user_id"] = json!(user_id);
    }
    contact
}

/// Render an inbound message's webhook value. `media_url` is the signed download URL of
/// an inbound media message, which Meta sends as `url` next to the media ID.
pub(crate) fn inbound_value(db: &Db, message: &Message, media_url: Option<&str>) -> Value {
    let user_id = db.user_id(&message.waba_id, &message.wa_id);
    let mut inbound = json!({"from": message.wa_id, "id": message.id, "timestamp": message.timestamp, "type": "text", "text": {"body": message.content.body()}});
    if let Some(user_id) = &user_id {
        inbound["from_user_id"] = json!(user_id);
    }
    if let MessageContent::Rich { rich, .. } = &message.content {
        let (kind, value) = match rich {
            crate::rich_messages::RichContent::Contacts(contacts) => {
                ("contacts", crate::rich_messages::shared_contacts(contacts))
            }
            rich => rich.webhook(),
        };
        if let Some(object) = inbound.as_object_mut() {
            object.remove("text");
        }
        inbound["type"] = json!(kind);
        inbound[kind] = value;
    }
    if let MessageContent::Media { body, media } = &message.content {
        let key = media.kind.as_str();
        if let Some(object) = inbound.as_object_mut() {
            object.remove("text");
        }
        inbound["type"] = json!(key);
        let mut attachment =
            json!({"id": media.id, "mime_type": media.mime_type, "sha256": media.sha256});
        if !body.is_empty() {
            attachment["caption"] = json!(body);
        }
        if media.kind == crate::media_send::MediaKind::Document {
            attachment["filename"] = json!(media.filename);
        }
        if media.kind == crate::media_send::MediaKind::Sticker {
            attachment["animated"] = json!(false);
        }
        // Meta's audio webhook template lists `voice` without an "only included if" note.
        if media.kind == crate::media_send::MediaKind::Audio {
            attachment["voice"] = json!(media.voice);
        }
        if let Some(url) = media_url {
            attachment["url"] = json!(url);
        }
        inbound[key] = attachment;
    }
    if let Some(reply) = &message.reply_to {
        let from = db
            .messages
            .iter()
            .find(|parent| {
                parent.id == *reply
                    && parent.phone_number_id == message.phone_number_id
                    && parent.wa_id == message.wa_id
            })
            .filter(|parent| parent.direction == Direction::Inbound)
            .map_or_else(
                || business_number(db, &message.phone_number_id),
                |parent| parent.wa_id.clone(),
            );
        inbound["context"] = json!({"from": from, "id": reply});
    }
    json!({"messaging_product": "whatsapp", "metadata": metadata(db, &message.phone_number_id), "contacts": [contact(db, message, user_id)], "messages": [inbound]})
}

pub(crate) fn metadata(db: &Db, phone_id: &str) -> Value {
    let display = business_number(db, phone_id);
    json!({"display_phone_number": display, "phone_number_id": phone_id})
}

fn business_number(db: &Db, phone_id: &str) -> String {
    db.phone_numbers
        .get(phone_id)
        .map_or_else(String::new, |phone| {
            phone
                .display_number
                .chars()
                .filter(char::is_ascii_digit)
                .collect()
        })
}

/// Sign the exact UTF-8 HTTP body for callbacks and encrypted Flow exchanges.
pub(crate) fn signature(body: &str, secret: &str) -> Result<String, EngineError> {
    let mut signer =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).map_err(|_| EngineError::Signing)?;
    signer.update(body.as_bytes());
    Ok(format!("sha256={:x}", signer.finalize().into_bytes()))
}
