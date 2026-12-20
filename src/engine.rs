//! Domain operations commit state and events together; bounded, cancellable tasks drive delays.

use std::{collections::BTreeSet, sync::Arc, time::Duration};

use parking_lot::Mutex;
use tokio::sync::Semaphore;
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{
    events::{EventBus, EventKind},
    model::{
        Db, DeliveryError, Direction, Message, MessageContent, MessageStatus, MessageType, Session,
    },
    state::AppState,
    webhook::{self, Webhook},
};

pub(crate) const MESSAGE_CAPACITY: usize = 1024;
const SESSION_CAPACITY: usize = crate::sessions::CAPACITY;
const MAX_IN_FLIGHT: usize = 256;
const WINDOW_SECONDS: u64 = 24 * 60 * 60;

#[derive(Clone, Debug, thiserror::Error)]
pub(crate) enum EngineError {
    /// A sync fault rule fired; the rule is logged for the portal, never sent to clients.
    #[error("Fault injected by emulator (code {0}).")]
    Injected(u32, Box<crate::faults::FiredFault>),
    #[error("{0}")]
    Missing(&'static str),
    #[error("{0}")]
    Invalid(&'static str),
    #[error(
        "Use a supported message type: text, template, uploaded-ID media, location, contacts, button/list/cta_url/location_request_message interactive messages, or reactions."
    )]
    UnsupportedType,
    #[error("{0}")]
    Template(#[from] crate::template_send::SendError),
    #[error("{0}")]
    Flow(#[from] palomar_domain::flows::LifecycleError),
    /// A draft Flow that cannot be published, with the specific reason.
    #[error("{0}")]
    FlowPublish(&'static str),
    /// A template with this name and language exists (code 100, subcode 2388024).
    #[error("A template with this name and language already exists.")]
    TemplateExists,
    /// Graph's generic invalid-parameter error (code 100), as opposed to the send-side 131009.
    #[error("{0}")]
    Parameter(&'static str),
    /// A Direct Send `category` outside Meta's documented values; Meta echoes the value.
    #[error("Param category must be one of {{AUTHENTICATION, SERVICE, UTILITY}}.")]
    CategoryValue(String),
    /// `/marketing_messages` accepts only approved MARKETING templates (code 134100).
    #[error("You're only able to send marketing messages on this API.")]
    MarketingOnly,
    #[error("Business phone number is not registered.")]
    NotRegistered,
    #[error("The user is blocked by this business number.")]
    Blocked,
    /// A documented Calling API error (codes 138000 to 138017).
    #[error("{}", .0.contract().3)]
    Calling(CallingCode),
    #[error("{0}")]
    Username(#[from] palomar_domain::usernames::Error),
    #[error("{0}")]
    Capacity(&'static str),
    /// Meta's per-number message throughput error (code 130429).
    #[error("{0}")]
    Throughput(&'static str),
    #[error("The emulator is shutting down.")]
    ShuttingDown,
    #[error("Webhook signing failed.")]
    Signing,
    /// An internal failure unrelated to client input, with a specific reason.
    #[error("{0}")]
    Internal(&'static str),
}

/// Calling API errors, with Meta's HTTP status, title, and description from the
/// Calling API troubleshooting reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CallingCode {
    /// `138000`: calling is not enabled on the business number.
    Disabled,
    /// `138006`: the user has not granted call permission.
    NoPermission,
    /// `138009`: the call permission request limit for this user is reached.
    RequestLimit,
    /// `138017`: the user already granted permanent call permission.
    PermanentPermission,
    /// `138001`: the callee is not a `WhatsApp` user Palomar simulates.
    Uncallable,
    /// `138003`: a call with the user is already in progress.
    Duplicate,
    /// `138012`: 100 business-initiated calls to the user connected in 24 hours.
    CallLimit,
}

impl CallingCode {
    pub(crate) const fn contract(
        self,
    ) -> (axum::http::StatusCode, u32, &'static str, &'static str) {
        use axum::http::StatusCode;
        match self {
            Self::Disabled => (
                StatusCode::UNAUTHORIZED,
                138_000,
                "Calling not enabled",
                "Calling APIs are not enabled for this phone number.",
            ),
            Self::NoPermission => (
                StatusCode::UNAUTHORIZED,
                138_006,
                "No approved call permission found",
                "No approved call permission from the recipient.",
            ),
            Self::RequestLimit => (
                StatusCode::BAD_REQUEST,
                138_009,
                "Call Permission Request Limit Hit",
                "Limit reached for call permission request sends for the given business and consumer pair.",
            ),
            Self::PermanentPermission => (
                StatusCode::BAD_REQUEST,
                138_017,
                "Call permission request can't be sent because a permanent permission already exists.",
                "Call permission request cannot be sent because a permanent permission has already been approved by the user for this business account phone number.",
            ),
            Self::Uncallable => (
                StatusCode::BAD_REQUEST,
                138_001,
                "Receiver Uncallable",
                "Receiver is unable to receive calls.",
            ),
            Self::Duplicate => (
                StatusCode::BAD_REQUEST,
                138_003,
                "Duplicate call",
                "A call is already ongoing with the receiver.",
            ),
            Self::CallLimit => (
                StatusCode::BAD_REQUEST,
                138_012,
                "Business Initiated Calls Limit Hit",
                "Limit reached for maximum business initiated calls allowed in 24 hours.",
            ),
        }
    }
}

impl From<palomar_domain::validation::ValidationError> for EngineError {
    fn from(error: palomar_domain::validation::ValidationError) -> Self {
        Self::Invalid(error.0)
    }
}

#[derive(Debug)]
pub(crate) struct Runtime {
    pub tasks: TaskTracker,
    pub permits: Arc<Semaphore>,
    pub epoch: Mutex<CancellationToken>,
    pub activity_started: std::sync::atomic::AtomicBool,
    pub activity_changed: tokio::sync::Notify,
    pub activity_epoch: Mutex<CancellationToken>,
}

impl Runtime {
    pub fn new(shutdown: &CancellationToken) -> Self {
        Self {
            tasks: TaskTracker::new(),
            permits: Arc::new(Semaphore::new(MAX_IN_FLIGHT)),
            epoch: Mutex::new(shutdown.child_token()),
            activity_started: std::sync::atomic::AtomicBool::new(false),
            activity_changed: tokio::sync::Notify::new(),
            activity_epoch: Mutex::new(shutdown.child_token()),
        }
    }
    pub fn reset(&self, shutdown: &CancellationToken) {
        let mut epoch = self.epoch.lock();
        epoch.cancel();
        *epoch = shutdown.child_token();
        let mut activity = self.activity_epoch.lock();
        activity.cancel();
        *activity = shutdown.child_token();
        self.activity_changed.notify_one();
    }
}

#[derive(Debug)]
pub(crate) struct Text {
    pub body: String,
    pub context: MessageContext,
}
#[derive(Debug)]
pub(crate) struct MessageContext {
    pub recipient_identity_key_hash: Option<String>,
    pub reply_to: Option<String>,
    pub callback_data: Option<String>,
    /// The business addressed the user by BSUID (`recipient`) rather than phone (`to`).
    pub to_user_id: bool,
    /// Sent through the Marketing Messages API (`/marketing_messages`).
    pub marketing_lite: bool,
}
#[derive(Debug)]
pub(crate) struct Outbound {
    pub content: Submission,
    pub context: MessageContext,
}
#[derive(Debug)]
pub(crate) enum Submission {
    Flow(Box<crate::flows::messaging::Send>),
    FlowCompletion(crate::flows::messaging::Completion),
    EndpointCompletion,
    /// A simulated tap on a `request_contact_info` button.
    ContactShare,
    Rich(crate::rich_messages::RichContent),
    Text(String),
    Template(crate::template_send::TemplateSend),
    Media(crate::media_send::MediaSend),
}
impl From<Text> for Outbound {
    fn from(text: Text) -> Self {
        Self {
            content: Submission::Text(text.body),
            context: text.context,
        }
    }
}
impl Submission {
    fn resolve(self, db: &Db, phone: &str) -> Result<MessageContent, EngineError> {
        match self {
            Self::Flow(send) => send.render(db, phone),
            Self::EndpointCompletion | Self::FlowCompletion(_) | Self::ContactShare => {
                Err(EngineError::Invalid(
                    "Flow completions and contact shares are simulator actions only.",
                ))
            }
            Self::Rich(rich) => {
                if let crate::rich_messages::RichContent::Interactive(interactive) = &rich {
                    interactive.check_media(db, phone)?;
                    interactive.check_catalog(db, phone)?;
                }
                Ok(rich.into_message())
            }
            Self::Text(body) => Ok(MessageContent::Text { body }),
            Self::Template(send) => send.render(db, phone),
            Self::Media(send) => send.resolve(db, phone),
        }
    }
}

impl AppState {
    pub(crate) fn outbound(
        &self,
        phone: &str,
        recipient: &str,
        input: Outbound,
    ) -> Result<Message, EngineError> {
        let permit = self
            .inner
            .engine
            .permits
            .clone()
            .try_acquire_owned()
            .map_err(|_| {
                EngineError::Throughput(
                    "Too many pending messages; retry after delivery progresses.",
                )
            })?;
        let (message, epoch) = self.mutate(|db, events| {
            self.ensure_running()?;
            self.expire_media(db, events);
            validate_phone(db, phone)?;
            validate_reply(db, input.context.reply_to.as_deref(), phone, recipient)?;
            if crate::contacts::is_blocked(db, phone, recipient) {
                return Err(EngineError::Blocked);
            }
            let content = input.content.resolve(db, phone)?;
            // Meta: authentication templates must be sent to a phone number.
            if input.context.to_user_id
                && matches!(&content, MessageContent::Template { template, .. }
                    if template.category == crate::templates::Category::Authentication)
            {
                return Err(crate::template_send::SendError::UserIdRecipient.into());
            }
            let permission_request = crate::call_permissions::is_request(&content);
            if permission_request {
                crate::call_permissions::check_request(db, phone, recipient, self.now())?;
            }
            // Meta's Direct Send page documents 138000 for a call button sent with calling
            // off; Palomar applies it to the standard send too.
            if crate::call_permissions::is_call_button(&content)
                && !crate::call_permissions::calling_enabled(db, phone)
            {
                return Err(EngineError::Calling(CallingCode::Disabled));
            }
            let contact = if input.context.to_user_id {
                None
            } else {
                crate::contact_book::prepare(db, db.phone_waba(phone)?, recipient)?
            };
            let eviction = ensure_room(db, &content)?;
            let waba = db.phone_waba(phone)?.to_owned();
            if let Some((code, rule)) = crate::faults::consume(
                db,
                events,
                recipient,
                &waba,
                content.kind(),
                crate::faults::Mode::Sync,
            ) {
                return Err(EngineError::Injected(code, Box::new(rule)));
            }
            if !db.sessions.contains_key(recipient) && self.settings().auto_create_sessions {
                crate::users::validate(recipient)?;
                if db.sessions.len() == SESSION_CAPACITY {
                    return Err(EngineError::Capacity(
                        "Session limit reached; reset the emulator.",
                    ));
                }
                let session = Session {
                    wa_id: recipient.into(),
                    name: format!("User {recipient}"),
                    online: true,
                };
                db.sessions.insert(recipient.into(), session.clone());
                events.publish(EventKind::SessionChanged(session));
            }
            let message = self.new_message(
                db.phone_waba(phone)?,
                phone,
                recipient,
                input.context,
                Direction::Outbound,
                content,
            );
            make_room(db, eviction);
            crate::contact_book::remember(db, contact);
            db.messages.push_back(message.clone());
            if permission_request {
                crate::call_permissions::permissions_mut(db, phone, recipient)
                    .record_request(message.id.clone(), self.now());
            }
            events.publish(EventKind::MessageChanged(message.clone()));
            // Meta dismisses typing once the business responds, whatever the reply's fate.
            crate::activity::clear_typing(db, events, phone, recipient);
            Ok((message, self.inner.engine.epoch.lock().clone()))
        })?;
        self.spawn_lifecycle(&message, permit, epoch);
        Ok(message)
    }

    /// Run an accepted message's lifecycle: linked media downloads, then sent, then
    /// delivered, each cancelled by a reset or shutdown.
    fn spawn_lifecycle(
        &self,
        message: &Message,
        permit: tokio::sync::OwnedSemaphorePermit,
        epoch: CancellationToken,
    ) {
        let state = self.clone();
        let message_id = message.id.clone();
        let links = crate::media_links::pending(&message.content);
        // Set the deadline before spawning; scheduling latency must not add an extra delay.
        let sent_at =
            self.inner.scheduler.now() + Duration::from_millis(self.settings().sent_delay_ms);
        let job = self.inner.scheduler.job();
        let sleeping = self.inner.scheduler.cancellable(sent_at, &epoch);
        self.inner.engine.tasks.spawn(async move {
            let _job = job;
            let _permit = permit;
            // Linked media downloads during the send delay, as Meta fetches it before sending.
            let downloads = async {
                let mut results = Vec::with_capacity(links.len());
                for (kind, link) in &links {
                    results.push(crate::media_links::fetch(link, *kind).await);
                }
                results
            };
            let (results, tick) = tokio::select! {
                biased;
                () = epoch.cancelled() => return,
                result = async { tokio::join!(downloads, sleeping) } => result,
            };
            let Ok(sent_tick) = tick else {
                return;
            };
            if !results.is_empty() {
                match state.apply_downloads(&message_id, &epoch, results) {
                    Ok(true) => {}
                    Ok(false) => return,
                    Err(error) => {
                        tracing::error!(%error, "media download result failed");
                        return;
                    }
                }
            }
            match state.evaluate(&message_id, &epoch) {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => {
                    tracing::error!(%error, "message evaluation failed");
                    return;
                }
            }
            let deliver_at = state
                .inner
                .db
                .read()
                .messages
                .iter()
                .find(|message| message.id == message_id)
                .and_then(|message| message.delivery_due);
            let Some(deliver_at) = deliver_at else {
                return;
            };
            let sleeping = state.inner.scheduler.cancellable(deliver_at, &epoch);
            drop(sent_tick);
            let _delivery_tick = tokio::select! {
                biased;
                () = epoch.cancelled() => return,
                tick = sleeping => match tick { Ok(tick) => tick, Err(_) => return },
            };
            if let Err(error) = state.finish_delivery(&message_id, &epoch) {
                tracing::error!(%error, "message lifecycle failed");
            }
        });
    }

    /// Record linked media downloads: the first failure fails the message with Meta's
    /// `131053`; success fills in a media message's type, hash and size.
    fn apply_downloads(
        &self,
        id: &str,
        epoch: &CancellationToken,
        results: Vec<Result<crate::media_links::Fetched, String>>,
    ) -> Result<bool, EngineError> {
        self.mutate(|db, events| {
            if epoch.is_cancelled() {
                return Ok(false);
            }
            let Some(index) = db.messages.iter().position(|message| message.id == id) else {
                return Ok(false);
            };
            let mut fetched = Vec::with_capacity(results.len());
            for result in results {
                match result {
                    Ok(file) => fetched.push(file),
                    Err(details) => {
                        let error = crate::media_links::upload_error(details);
                        self.transition(db, events, id, MessageStatus::Failed, Some(error))?;
                        return Ok(false);
                    }
                }
            }
            if let (MessageContent::Media { media, .. }, Some(file)) =
                (&mut db.messages[index].content, fetched.into_iter().next())
            {
                media.mime_type = file.mime_type;
                media.sha256 = file.sha256;
                media.file_size = file.file_size;
                events.publish(EventKind::MessageChanged(db.messages[index].clone()));
            }
            Ok(true)
        })
    }

    fn evaluate(&self, id: &str, epoch: &CancellationToken) -> Result<bool, EngineError> {
        self.mutate(|db, events| {
            if epoch.is_cancelled() {
                return Ok(false);
            }
            let Some(message) = db.messages.iter().find(|message| message.id == id).cloned() else {
                return Ok(false);
            };
            let failure =
                if let Some(error) = crate::identity::mismatch(db, &message) { Some(error) }
                else if crate::contacts::is_blocked(db, &message.phone_number_id, &message.wa_id) {
                    Some(DeliveryError::blocked())
                } else if let Some((code, _)) = crate::faults::consume(
                    db,
                    events,
                    &message.wa_id,
                    &message.waba_id,
                    message.content.kind(),
                    crate::faults::Mode::Async,
                ) {
                    Some(DeliveryError::injected(code))
                } else if !db.sessions.contains_key(&message.wa_id) {
                    Some(DeliveryError::undeliverable())
                } else if matches!(&message.content, MessageContent::Rich { rich: crate::rich_messages::RichContent::Reaction(reaction), .. } if !reaction.valid_target(db, &message.phone_number_id, &message.wa_id, self.now())) {
                    Some(DeliveryError::invalid_reaction())
                } else if self.settings().enforce_window
                    && message.content.kind() != MessageType::Template
                    && db
                        .windows
                        .get(&(message.phone_number_id.clone(), message.wa_id.clone()))
                        .is_none_or(|last| self.now().saturating_sub(*last) >= WINDOW_SECONDS)
                {
                    Some(DeliveryError::window_closed())
                } else {
                    None
                };
            if let Some(error) = failure {
                self.transition(db, events, id, MessageStatus::Failed, Some(error))?;
                return Ok(false);
            }
            self.transition(db, events, id, MessageStatus::Sent, None)?;
            Ok(true)
        })
    }

    fn finish_delivery(&self, id: &str, epoch: &CancellationToken) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            if epoch.is_cancelled() {
                return Ok(());
            }
            deliver_if_ready(self, db, events, id)
        })
    }

    pub(crate) fn set_online(&self, recipient: &str, online: bool) -> Result<Session, EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            let session = db
                .sessions
                .get_mut(recipient)
                .ok_or(EngineError::Invalid("Unknown simulated session."))?;
            session.online = online;
            let session = session.clone();
            events.publish(EventKind::SessionChanged(session.clone()));
            if online {
                let queued: Vec<_> = db
                    .messages
                    .iter()
                    .filter(|message| {
                        message.wa_id == recipient
                            && message.status == MessageStatus::Sent
                            && message.direction == Direction::Outbound
                    })
                    .map(|message| message.id.clone())
                    .collect();
                for id in queued {
                    deliver_if_ready(self, db, events, &id)?;
                }
            }
            self.wake_activity();
            Ok(session)
        })
    }

    pub(crate) fn inbound(
        &self,
        phone: &str,
        recipient: &str,
        input: Outbound,
    ) -> Result<Message, EngineError> {
        self.inbound_at(phone, recipient, input, None)
    }

    pub(crate) fn inbound_at(
        &self,
        phone: &str,
        recipient: &str,
        input: Outbound,
        timestamp: Option<u64>,
    ) -> Result<Message, EngineError> {
        self.mutate(|db, events| {
            let timestamp = timestamp.unwrap_or_else(|| self.now());
            if timestamp > self.now() || self.now().saturating_sub(timestamp) > 30 * 86_400 {
                return Err(EngineError::Invalid("timestamp must be within the past 30 days and not in the future."));
            }
            self.ensure_running()?;
            self.expire_media(db, events);
            validate_phone(db, phone)?;
            require_online(
                db,
                recipient,
                "The simulated user must exist and be online to send a message.",
            )?;
            validate_reply(db, input.context.reply_to.as_deref(), phone, recipient)?;
            if let Submission::Rich(crate::rich_messages::RichContent::Reply(reply)) =
                &input.content
            {
                reply.validate(db, phone, recipient, input.context.reply_to.as_deref())?;
            }
            if let Submission::Rich(crate::rich_messages::RichContent::Button(reply)) =
                &input.content
            {
                reply.validate(db, phone, recipient, input.context.reply_to.as_deref())?;
            }
            if let Submission::Rich(crate::rich_messages::RichContent::Reaction(reaction)) = &input.content
                && !reaction.valid_target(db, phone, recipient, self.now()) {
                    return Err(EngineError::Invalid("Reaction target must be a retained, delivered message in this conversation within 30 days, and cannot be another reaction."));
                }
            // Meta's sample contacts webhook for a tap carries no context, so the request is
            // checked here and not quoted.
            let mut input = input;
            if matches!(input.content, Submission::ContactShare) {
                crate::interactive::check_contact_request(
                    db,
                    phone,
                    recipient,
                    input.context.reply_to.take().as_deref(),
                )?;
            }
            // Either completion consumes its invitation, so a Flow is submitted at most once.
            let flow_parent=matches!(&input.content,Submission::EndpointCompletion|Submission::FlowCompletion(_)).then(||input.context.reply_to.clone()).flatten();
            // A call permission answer updates the user's permissions once accepted.
            let permissions = match &mut input.content {
                Submission::Rich(crate::rich_messages::RichContent::Reply(
                    crate::interactive::Reply::CallPermissionReply {
                        call_permission_reply,
                    },
                )) => Some(crate::call_permissions::answer(
                    db,
                    phone,
                    recipient,
                    call_permission_reply,
                    input.context.reply_to.as_deref(),
                    timestamp,
                )?),
                _ => None,
            };
            let content = match input.content {
                Submission::EndpointCompletion=>crate::flows::forms::completion(db,flow_parent.as_deref().ok_or(EngineError::Invalid("Flow invitation is required."))?,phone,recipient)?,
                Submission::FlowCompletion(completion) => completion.render(db,phone,recipient,input.context.reply_to.as_deref())?,
                Submission::ContactShare => crate::rich_messages::RichContent::ContactShare(
                    crate::rich_messages::ContactShare { wa_id: recipient.to_owned() },
                )
                .into_message(),
                content => content.resolve(db,phone)?,
            };
            let contact = crate::contact_book::incoming(db, phone, recipient)?;
            let eviction = ensure_room(db, &content)?;
            if let Some(permissions) = permissions {
                *crate::call_permissions::permissions_mut(db, phone, recipient) = permissions;
            }
            let mut message =
                self.new_message(db.phone_waba(phone)?, phone, recipient, input.context, Direction::Inbound, content);
            message.timestamp = timestamp.to_string();
            if crate::contacts::is_blocked(db, phone, recipient) {
                if let Some(id)=&flow_parent {crate::flows::forms::consume(db,events,id);}
                make_room(db, eviction);
                db.messages.push_back(message.clone());
                events.publish(EventKind::MessageChanged(message.clone()));
                return Ok(message);
            }
            // Meta's inbound media webhooks carry the download URL next to the media ID.
            let media_url = match &message.content {
                MessageContent::Media { media, .. } => Some(
                    self.media_url(&media.id)
                        .map_err(|_| EngineError::Invalid("Media is not available."))?,
                ),
                _ => None,
            };
            let value = webhook::inbound_value(db, &message, media_url.as_deref());
            let webhook = self.capture(db, &message.timestamp, &value)?;
            crate::contact_book::remember(db, contact);
            // The window runs from the customer's newest message, so a backdated
            // inbound never moves an existing anchor backwards.
            let anchor = db
                .windows
                .entry((phone.into(), recipient.into()))
                .or_insert(timestamp);
            *anchor = (*anchor).max(timestamp);
            if let Some(id)=&flow_parent {crate::flows::forms::consume(db,events,id);}
            make_room(db, eviction);
            db.messages.push_back(message.clone());
            events.publish(EventKind::MessageChanged(message.clone()));
            self.record_webhook(db, events, webhook);
            Ok(message)
        })
    }

    /// A simulated user plays a business voice message. Meta reports `played` once, the
    /// first time, after `read`; playing a delivered message reads it first. Returns
    /// whether a `played` status was emitted.
    pub(crate) fn play_outbound(
        &self,
        phone: &str,
        recipient: &str,
        id: &str,
    ) -> Result<bool, EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            validate_phone(db, phone)?;
            require_online(
                db,
                recipient,
                "The simulated user must exist and be online to play messages.",
            )?;
            let message = db
                .messages
                .iter()
                .find(|message| {
                    message.id == id
                        && message.phone_number_id == phone
                        && message.wa_id == recipient
                        && message.direction == Direction::Outbound
                })
                .ok_or(EngineError::Invalid(
                    "Play a business message sent to this user.",
                ))?;
            if !matches!(&message.content, MessageContent::Media { media, .. } if media.voice) {
                return Err(EngineError::Invalid("Only voice messages can be played."));
            }
            match message.status {
                MessageStatus::Played => Ok(false),
                MessageStatus::Delivered => {
                    self.transition(db, events, id, MessageStatus::Read, None)?;
                    self.transition(db, events, id, MessageStatus::Played, None)?;
                    Ok(true)
                }
                MessageStatus::Read => {
                    self.transition(db, events, id, MessageStatus::Played, None)?;
                    Ok(true)
                }
                _ => Err(EngineError::Invalid(
                    "A voice message can be played once it is delivered.",
                )),
            }
        })
    }

    pub(crate) fn read_outbound(&self, phone: &str, recipient: &str) -> Result<usize, EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            validate_phone(db, phone)?;
            require_online(
                db,
                recipient,
                "The simulated user must exist and be online to read messages.",
            )?;
            let unread: Vec<_> = db
                .messages
                .iter()
                .filter(|message| {
                    message.phone_number_id == phone
                        && message.wa_id == recipient
                        && message.direction == Direction::Outbound
                        && message.status == MessageStatus::Delivered
                })
                .map(|message| message.id.clone())
                .collect();
            for id in &unread {
                self.transition(db, events, id, MessageStatus::Read, None)?;
            }
            self.wake_activity();
            Ok(unread.len())
        })
    }

    fn new_message(
        &self,
        waba: &str,
        phone: &str,
        recipient: &str,
        metadata: MessageContext,
        direction: Direction,
        content: MessageContent,
    ) -> Message {
        let timestamp = self.now();
        Message {
            waba_id: waba.into(),
            id: self.message_id(),
            phone_number_id: phone.into(),
            wa_id: recipient.into(),
            direction,
            content,
            status: if direction == Direction::Outbound {
                MessageStatus::Accepted
            } else {
                MessageStatus::Delivered
            },
            timestamp: timestamp.to_string(),
            status_journal: Some(palomar_domain::messages::history::Journal::started(
                direction, timestamp,
            )),
            error: None,
            callback_data: metadata.callback_data,
            recipient_identity_key_hash: metadata.recipient_identity_key_hash,
            reply_to: metadata.reply_to,
            to_user_id: metadata.to_user_id,
            marketing_lite: metadata.marketing_lite,
            delivery_due: None,
            read_due: None,
        }
    }

    pub(crate) fn transition(
        &self,
        db: &mut Db,
        events: &mut EventBus,
        id: &str,
        next: MessageStatus,
        error: Option<DeliveryError>,
    ) -> Result<(), EngineError> {
        let Some(index) = db.messages.iter().position(|message| message.id == id) else {
            return Ok(());
        };
        let mut message = db.messages[index].clone();
        if !message.status.transition_to(next) {
            return Ok(());
        }
        message.error = error;
        if next == MessageStatus::Sent {
            message.delivery_due = Some(
                self.inner.scheduler.now()
                    + Duration::from_millis(self.settings().delivered_delay_ms),
            );
        }
        if next == MessageStatus::Delivered {
            if let Some(delay) = self.settings().auto_read_delay() {
                message.read_due = Some(self.inner.scheduler.now() + delay);
                self.wake_activity();
            }
        } else if matches!(
            next,
            MessageStatus::Read | MessageStatus::Played | MessageStatus::Failed
        ) {
            message.read_due = None;
        }
        let observed_at = self.now();
        message
            .record_status(
                observed_at,
                palomar_domain::messages::history::Origin::Transition,
            )
            .map_err(|_| EngineError::Internal("Message status journal is inconsistent."))?;
        let timestamp = observed_at.to_string();
        let webhook = self.capture(
            db,
            &timestamp,
            &webhook::status_value(db, &message, &timestamp),
        )?;
        db.messages[index] = message.clone();
        if next == MessageStatus::Delivered {
            crate::portfolio_usage::observe(db, &message, observed_at);
            crate::service_usage::observe(db, &message, observed_at);
        }
        events.publish(EventKind::MessageChanged(message));
        self.record_webhook(db, events, webhook);
        Ok(())
    }

    fn capture(
        &self,
        db: &Db,
        timestamp: &str,
        value: &serde_json::Value,
    ) -> Result<Webhook, EngineError> {
        Webhook::capture(
            self.resource_id("webhook"),
            timestamp.into(),
            db.phone_waba(
                value["metadata"]["phone_number_id"]
                    .as_str()
                    .ok_or(EngineError::Invalid("Missing message phone metadata."))?,
            )?,
            value,
            self.inner.config.app_secret(),
        )
    }

    pub(crate) fn ensure_running(&self) -> Result<(), EngineError> {
        if self.inner.shutdown.is_cancelled() {
            Err(EngineError::ShuttingDown)
        } else {
            Ok(())
        }
    }
}

fn deliver_if_ready(
    state: &AppState,
    db: &mut Db,
    events: &mut EventBus,
    id: &str,
) -> Result<(), EngineError> {
    if let Some(error) = db
        .messages
        .iter()
        .find(|message| {
            message.id == id
                && message.status == MessageStatus::Sent
                && !ttl_exceeded(message, state.now())
        })
        .and_then(|message| crate::identity::mismatch(db, message))
    {
        return state.transition(db, events, id, MessageStatus::Failed, Some(error));
    }
    let blocked = db
        .messages
        .iter()
        .find(|message| message.id == id)
        .is_some_and(|message| {
            message.status == MessageStatus::Sent
                && message.direction == Direction::Outbound
                && crate::contacts::is_blocked(db, &message.phone_number_id, &message.wa_id)
        });
    if blocked {
        return state.transition(
            db,
            events,
            id,
            MessageStatus::Failed,
            Some(DeliveryError::blocked()),
        );
    }
    let invalid_reaction = db.messages.iter().find(|message| message.id == id).is_some_and(|message| {
        message.status == MessageStatus::Sent && matches!(&message.content, MessageContent::Rich { rich: crate::rich_messages::RichContent::Reaction(reaction), .. } if !reaction.valid_target(db, &message.phone_number_id, &message.wa_id, state.now()))
    });
    if invalid_reaction {
        return state.transition(
            db,
            events,
            id,
            MessageStatus::Failed,
            Some(DeliveryError::invalid_reaction()),
        );
    }
    let ready = db
        .messages
        .iter()
        .find(|message| message.id == id)
        .is_some_and(|message| {
            message.direction == Direction::Outbound
                && message.status == MessageStatus::Sent
                && !ttl_exceeded(message, state.now())
                && message
                    .delivery_due
                    .is_some_and(|due| state.inner.scheduler.now() >= due)
                && db
                    .sessions
                    .get(&message.wa_id)
                    .is_some_and(|session| session.online)
        });
    if ready {
        state.transition(db, events, id, MessageStatus::Delivered, None)?;
    }
    Ok(())
}

/// Meta drops a template message it cannot deliver within its TTL, with no webhook; the
/// message stays `sent`.
fn ttl_exceeded(message: &Message, now: u64) -> bool {
    let MessageContent::Template { template, .. } = &message.content else {
        return false;
    };
    message
        .timestamp
        .parse::<u64>()
        .is_ok_and(|accepted| now >= accepted.saturating_add(template.ttl(message.marketing_lite)))
}

/// A pending reaction still needs its target for asynchronous validation. Protect
/// the new reaction's target too, before the message is inserted into history.
fn reaction_target(content: &MessageContent) -> Option<&str> {
    match content {
        MessageContent::Rich {
            rich: crate::rich_messages::RichContent::Reaction(reaction),
            ..
        } => Some(&reaction.message_id),
        _ => None,
    }
}

/// Choose an eviction before side effects; pending reactions pin their targets.
/// The UI reducer mirrors this rule when consuming a new-message event.
fn ensure_room(db: &Db, incoming: &MessageContent) -> Result<Option<usize>, EngineError> {
    if db.messages.len() < MESSAGE_CAPACITY {
        return Ok(None);
    }
    let protected: BTreeSet<_> = db
        .messages
        .iter()
        .filter(|message| {
            matches!(
                message.status,
                MessageStatus::Accepted | MessageStatus::Sent
            )
        })
        .filter_map(|message| reaction_target(&message.content))
        .chain(reaction_target(incoming))
        .collect();
    db.messages.iter().position(|message| {
        (message.status.is_delivered() || message.status == MessageStatus::Failed)
            && !protected.contains(message.id.as_str())
    }).map(Some).ok_or(EngineError::Throughput(
        "Retained messages are pending or needed by pending reactions; retry after delivery progresses.",
    ))
}

/// Apply the eviction selected in the same mutation, after validation succeeds.
fn make_room(db: &mut Db, eviction: Option<usize>) {
    if let Some(index) = eviction {
        db.messages.remove(index);
    }
}

/// Simulated-user actions need an existing, online session; `details` names the action.
fn require_online(db: &Db, recipient: &str, details: &'static str) -> Result<(), EngineError> {
    if db
        .sessions
        .get(recipient)
        .is_some_and(|session| session.online)
    {
        Ok(())
    } else {
        Err(EngineError::Invalid(details))
    }
}

pub(crate) fn validate_phone(db: &Db, phone: &str) -> Result<(), EngineError> {
    if db.phone_numbers.contains_key(phone) {
        if db
            .phone_settings
            .get(phone)
            .is_some_and(|phone| phone.registration() == crate::phone::Registration::Registered)
        {
            Ok(())
        } else {
            Err(EngineError::NotRegistered)
        }
    } else {
        Err(EngineError::Invalid("Unknown business phone number."))
    }
}

fn validate_reply(
    db: &Db,
    reply: Option<&str>,
    phone: &str,
    recipient: &str,
) -> Result<(), EngineError> {
    if reply.is_some_and(|id| {
        !db.messages.iter().any(|message| {
            message.id == id && message.phone_number_id == phone && message.wa_id == recipient
        })
    }) {
        return Err(EngineError::Invalid(
            "Reply context must reference a message in the same conversation.",
        ));
    }
    Ok(())
}
