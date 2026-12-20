//! Deterministic emulator resources; domain state contains no transport credentials.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

pub(crate) const APP_ID: &str = "1000000000000001";
pub(crate) const WABA_ID: &str = "1000000000000101";
pub(crate) const PHONE_ID: &str = "1000000000000201";
pub(crate) const CATALOG_ID: &str = "1000000000000301";

pub(crate) use palomar_domain::{accounts::PhoneNumber, sessions::Session};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Db {
    pub businesses: BTreeMap<String, crate::accounts::Business>,
    pub wabas: BTreeMap<String, crate::accounts::Waba>,
    pub catalogs: BTreeMap<String, crate::accounts::Catalog>,
    pub app_id: String,
    pub waba_id: String,
    pub catalog_id: String,
    /// Private portfolio contact knowledge; serialized separately in checkpoints.
    #[serde(skip)]
    pub contact_book: crate::contact_book::Books,
    #[serde(skip)]
    pub storage_configuration: BTreeMap<String, palomar_domain::storage::Region>,
    #[serde(skip)]
    pub identity: crate::identity::State,
    #[serde(skip)]
    pub usernames: BTreeMap<String, palomar_domain::usernames::State>,
    #[serde(skip)]
    pub portfolio_usage: crate::portfolio_usage::Store,
    #[serde(skip)]
    pub service_usage: crate::service_usage::Store,
    pub blocked_users: BTreeMap<String, BTreeSet<String>>,
    pub qr_codes: BTreeMap<String, crate::qr::QrCode>,
    pub phone_settings: BTreeMap<String, crate::phone::ManagedPhone>,
    pub phone_numbers: BTreeMap<String, PhoneNumber>,
    pub sessions: BTreeMap<String, Session>,
    pub templates: BTreeMap<String, crate::templates::Template>,
    /// Absent in checkpoints saved before template groups existed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub template_groups: BTreeMap<String, crate::template_groups::TemplateGroup>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub flows: BTreeMap<String, crate::flows::Flow>,
    #[serde(skip)]
    pub flow_keys: BTreeMap<String, String>,
    #[serde(skip)]
    pub flow_forms: BTreeMap<String, crate::flows::forms::Session>,
    pub media: BTreeMap<String, crate::media::Media>,
    pub messages: VecDeque<Message>,
    pub webhooks: VecDeque<crate::webhook::Webhook>,
    #[serde(skip_deserializing)]
    pub subscriptions: crate::subscriptions::Subscriptions,
    pub faults: Vec<crate::faults::Fault>,
    #[serde(skip)]
    pub windows: BTreeMap<(String, String), u64>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Vec::is_empty")]
    pub typing: Vec<crate::activity::Typing>,
    /// Call permissions by business phone number, then user; absent in older checkpoints.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub call_permissions:
        BTreeMap<String, BTreeMap<String, palomar_domain::call_permissions::Permissions>>,
    /// Live and recent calls; transient, see `crate::calls`.
    #[serde(
        default,
        skip_deserializing,
        skip_serializing_if = "VecDeque::is_empty"
    )]
    pub calls: VecDeque<palomar_domain::calls::Call>,
    /// Resumable Upload API handles; absent in checkpoints saved before they existed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub uploads: BTreeMap<String, crate::uploads::UploadedFile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NodeKind {
    App,
    Business,
    Waba,
    Phone,
    Catalog,
    Media,
    Template,
    TemplateGroup,
    Flow,
}

impl Db {
    pub fn seeded() -> Self {
        let phone = PhoneNumber {
            waba_id: WABA_ID.into(),
            id: PHONE_ID.into(),
            display_number: "+1 555-010-0001".into(),
            verified_name: "Emulator Business".into(),
        };
        Self {
            businesses: BTreeMap::from([(
                crate::accounts::BUSINESS_ID.into(),
                crate::accounts::Business {
                    id: crate::accounts::BUSINESS_ID.into(),
                    name: "Emulator Business".into(),
                },
            )]),
            wabas: BTreeMap::from([(
                WABA_ID.into(),
                crate::accounts::Waba {
                    id: WABA_ID.into(),
                    business_id: crate::accounts::BUSINESS_ID.into(),
                    name: "Emulator Business".into(),
                    catalog_id: Some(CATALOG_ID.into()),
                    timezone_id: None,
                },
            )]),
            catalogs: BTreeMap::from([(
                CATALOG_ID.into(),
                crate::accounts::Catalog {
                    id: CATALOG_ID.into(),
                    business_id: crate::accounts::BUSINESS_ID.into(),
                    name: "Emulator Catalog".into(),
                },
            )]),
            app_id: APP_ID.into(),
            waba_id: WABA_ID.into(),
            catalog_id: CATALOG_ID.into(),
            blocked_users: BTreeMap::from([(phone.id.clone(), BTreeSet::new())]),
            qr_codes: BTreeMap::new(),
            contact_book: BTreeMap::new(),
            storage_configuration: BTreeMap::new(),
            identity: crate::identity::State::default(),
            usernames: BTreeMap::new(),
            portfolio_usage: crate::portfolio_usage::Store::default(),
            service_usage: crate::service_usage::Store::default(),
            phone_settings: BTreeMap::from([(
                phone.id.clone(),
                crate::phone::ManagedPhone::default(),
            )]),
            phone_numbers: BTreeMap::from([(phone.id.clone(), phone)]),
            sessions: [("15551230001", "Ana"), ("15551230002", "Ben")]
                .into_iter()
                .map(|(id, name)| {
                    (
                        id.into(),
                        Session {
                            wa_id: id.into(),
                            name: name.into(),
                            online: true,
                        },
                    )
                })
                .collect(),
            templates: BTreeMap::new(),
            template_groups: BTreeMap::new(),
            flows: BTreeMap::new(),
            flow_keys: BTreeMap::new(),
            flow_forms: BTreeMap::new(),
            media: BTreeMap::new(),
            messages: VecDeque::new(),
            webhooks: VecDeque::new(),
            subscriptions: crate::subscriptions::Subscriptions::default(),
            faults: Vec::new(),
            windows: BTreeMap::new(),
            typing: Vec::new(),
            call_permissions: BTreeMap::new(),
            calls: VecDeque::new(),
            uploads: BTreeMap::new(),
        }
    }

    pub fn kind_of(&self, id: &str) -> Option<NodeKind> {
        if id == self.app_id {
            Some(NodeKind::App)
        } else if self.businesses.contains_key(id) {
            Some(NodeKind::Business)
        } else if self.wabas.contains_key(id) {
            Some(NodeKind::Waba)
        } else if self.phone_numbers.contains_key(id) {
            Some(NodeKind::Phone)
        } else if self.templates.contains_key(id) {
            Some(NodeKind::Template)
        } else if self.template_groups.contains_key(id) {
            Some(NodeKind::TemplateGroup)
        } else if self.flows.contains_key(id) {
            Some(NodeKind::Flow)
        } else if self.media.contains_key(id) {
            Some(NodeKind::Media)
        } else if self.catalogs.contains_key(id) {
            Some(NodeKind::Catalog)
        } else {
            None
        }
    }
}

pub(crate) use palomar_domain::messages::{
    DeliveryError, DeliveryErrorData, Direction, MessageStatus, MessageType,
};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(crate) enum MessageContent {
    Rich {
        body: String,
        rich: crate::rich_messages::RichContent,
    },
    /// Boxed: a rendered template is far larger than the other contents.
    Template {
        body: String,
        template: Box<crate::template_send::RenderedTemplate>,
    },
    Media {
        body: String,
        media: crate::media_send::SentMedia,
    },
    Flow {
        body: String,
        flow: Box<crate::flows::messaging::Sent>,
    },
    Text {
        body: String,
    },
}
impl MessageContent {
    /// The Flow a Flow message or a template's FLOW button opens.
    pub fn flow(&self) -> Option<&crate::flows::messaging::Sent> {
        match self {
            Self::Flow { flow, .. } => Some(flow),
            Self::Template { template, .. } => template.flow.as_deref(),
            _ => None,
        }
    }
    pub fn flow_mut(&mut self) -> Option<&mut crate::flows::messaging::Sent> {
        match self {
            Self::Flow { flow, .. } => Some(flow),
            Self::Template { template, .. } => template.flow.as_deref_mut(),
            _ => None,
        }
    }
    pub fn body(&self) -> &str {
        match self {
            Self::Text { body }
            | Self::Template { body, .. }
            | Self::Media { body, .. }
            | Self::Flow { body, .. }
            | Self::Rich { body, .. } => body,
        }
    }
    pub const fn kind(&self) -> MessageType {
        match self {
            Self::Rich { rich, .. } => rich.kind(),
            Self::Flow { .. } => MessageType::Interactive,
            Self::Text { .. } => MessageType::Text,
            Self::Template { .. } => MessageType::Template,
            Self::Media { media, .. } => media.kind.message_type(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Message {
    pub waba_id: String,
    pub id: String,
    pub phone_number_id: String,
    pub wa_id: String,
    pub direction: Direction,
    #[serde(flatten)]
    pub content: MessageContent,
    pub status: MessageStatus,
    /// Local observations; omitted means no journal was retained by an older writer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_journal: Option<palomar_domain::messages::history::Journal>,
    pub timestamp: String,
    pub error: Option<DeliveryError>,
    pub callback_data: Option<String>,
    /// Opaque expected identity supplied on the send; absent in older checkpoints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipient_identity_key_hash: Option<String>,
    pub reply_to: Option<String>,
    /// Status webhooks differ when a message was sent to a BSUID; absent in older checkpoints.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub to_user_id: bool,
    /// Sent through the Marketing Messages API, which Meta prices as `marketing_lite`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub marketing_lite: bool,
    #[serde(skip)]
    pub delivery_due: Option<tokio::time::Instant>,
    #[serde(skip)]
    pub read_due: Option<tokio::time::Instant>,
}

impl Message {
    pub(crate) fn record_status(
        &mut self,
        timestamp: u64,
        origin: palomar_domain::messages::history::Origin,
    ) -> Result<(), palomar_domain::validation::ValidationError> {
        use palomar_domain::messages::history::{Entry, Journal};
        let entry = Entry {
            status: self.status,
            timestamp,
            origin,
            error_code: self.error.as_ref().map(|error| error.code),
        };
        if let Some(journal) = &mut self.status_journal {
            journal.record(entry)
        } else {
            self.status_journal = Some(Journal::observed(entry)?);
            Ok(())
        }
    }
}
