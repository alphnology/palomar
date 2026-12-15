//! Button/list choices are immutable snapshots; simulator replies must match a delivered choice.
//! CTA URL and location request messages follow Meta's documented subsets.

use crate::{
    engine::EngineError,
    model::{Db, Direction, MessageContent},
    params::Params,
    rich_messages::RichContent,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Choice {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Text {
    pub text: String,
}
/// A text header, or for CTA URL messages an image, video, or document header.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Header {
    pub r#type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<HeaderMedia>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<HeaderMedia>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<HeaderMedia>,
}
/// Meta documents a public `link`; SDKs such as Pywa also send an uploaded `id`.
/// Links are kept as sent and never fetched.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HeaderMedia {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CtaName {
    CtaUrl,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LocationName {
    SendLocation,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CallPermissionName {
    CallPermissionRequest,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CtaParameters {
    pub display_text: String,
    pub url: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Button {
    pub r#type: String,
    pub reply: Choice,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Section {
    pub title: Option<String>,
    pub rows: Vec<Choice>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(crate) enum Action {
    Buttons {
        buttons: Vec<Button>,
    },
    List {
        button: String,
        sections: Vec<Section>,
    },
    CtaUrl {
        name: CtaName,
        parameters: CtaParameters,
    },
    SendLocation {
        name: LocationName,
    },
    CallPermission {
        name: CallPermissionName,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Interactive {
    pub r#type: String,
    /// Required except for `call_permission_request`, whose body is optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Text>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<Box<Header>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footer: Option<Text>,
    pub action: Action,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[allow(
    clippy::enum_variant_names,
    reason = "Variants mirror Meta's reply type names: button_reply, list_reply, call_permission_reply."
)]
pub(crate) enum Reply {
    ButtonReply {
        button_reply: Choice,
    },
    ListReply {
        list_reply: Choice,
    },
    CallPermissionReply {
        call_permission_reply: PermissionReply,
    },
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PermissionResponse {
    Accept,
    Reject,
}
/// `call_permission_reply` as Meta's webhook carries it. Simulated users send only
/// `response` and, when accepting, `is_permanent`; Palomar adds the expiry and source.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct PermissionReply {
    pub response: PermissionResponse,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_permanent: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiration_timestamp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_source: Option<String>,
}
impl PermissionReply {
    pub const fn answer(&self) -> palomar_domain::call_permissions::Answer {
        use palomar_domain::call_permissions::Answer;
        match (self.response, self.is_permanent) {
            (PermissionResponse::Accept, permanent) => Answer::Accept {
                permanent: matches!(permanent, Some(true)),
            },
            (PermissionResponse::Reject, _) => Answer::Reject,
        }
    }
    /// The chat text of the reply.
    pub const fn summary(&self) -> &'static str {
        match (self.response, self.is_permanent) {
            (PermissionResponse::Accept, Some(true)) => "Always allow calls",
            (PermissionResponse::Accept, _) => "Allow calls for 7 days",
            (PermissionResponse::Reject, _) => "Don't allow calls",
        }
    }
}
/// Graph decodes a JSON-encoded string `action`, which clients such as Chatwoot send, for every
/// interactive type (button, list, flow, ...).
pub(crate) fn decode_string_action(
    interactive: &mut serde_json::Map<String, serde_json::Value>,
) -> Result<(), EngineError> {
    if let Some(serde_json::Value::String(action)) = interactive.get("action") {
        let action = serde_json::from_str(action)
            .map_err(|_| EngineError::Invalid("Expected a JSON object parameter."))?;
        interactive.insert("action".into(), action);
    }
    Ok(())
}
fn label(value: &str, maximum: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= maximum
        && !value.chars().any(char::is_control)
}

impl Interactive {
    pub fn parse(params: &Params) -> Result<Self, EngineError> {
        let mut value = params
            .object("interactive")?
            .ok_or(EngineError::Missing("interactive is required."))?;
        decode_string_action(&mut value)?;
        let value: Self = serde_json::from_value(serde_json::Value::Object(value)).map_err(|_| EngineError::Invalid("Use a button, list, cta_url, location_request_message, or call_permission_request interactive message with a matching action."))?;
        value.validate()?;
        Ok(value)
    }
    fn validate(&self) -> Result<(), EngineError> {
        let optional_body = self.r#type == "call_permission_request";
        let body = self.body.as_ref().map(|body| body.text.as_str());
        if body.is_none_or(|body| {
            body.trim().is_empty()
                || body.chars().count() > 1024
                || body
                    .chars()
                    .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t'))
        }) && !(optional_body && body.is_none())
            || self
                .header
                .as_ref()
                .is_some_and(|header| !self.valid_header(header))
            || self
                .footer
                .as_ref()
                .is_some_and(|footer| !label(&footer.text, 60))
        {
            return Err(EngineError::Invalid(
                "Interactive body requires 1–1024 characters; optional text header/footer require 1–60 characters.",
            ));
        }
        if let Some(result) = self.validate_fixed_action() {
            return result;
        }
        let choices = self.choices();
        let mut ids = BTreeSet::new();
        if choices.is_empty()
            || choices.len() > 10
            || choices.iter().any(|choice| {
                !label(&choice.id, if self.r#type == "button" { 256 } else { 200 })
                    || !label(&choice.title, if self.r#type == "button" { 20 } else { 24 })
                    || !ids.insert(&choice.id)
                    || choice
                        .description
                        .as_ref()
                        .is_some_and(|description| !label(description, 72))
            })
        {
            return Err(EngineError::Invalid(
                "Interactive choices require unique bounded IDs/titles; list descriptions support up to 72 characters.",
            ));
        }
        let valid = match &self.action {
            Action::Buttons { buttons } => {
                self.r#type == "button"
                    && buttons.len() <= 3
                    && buttons.iter().all(|button| {
                        button.r#type == "reply" && button.reply.description.is_none()
                    })
            }
            Action::CtaUrl { .. } | Action::SendLocation { .. } | Action::CallPermission { .. } => {
                false
            }
            Action::List { button, sections } => {
                self.r#type == "list"
                    && label(button, 20)
                    && !sections.is_empty()
                    && sections.len() <= 10
                    && sections.iter().all(|section| {
                        !section.rows.is_empty()
                            && (sections.len() == 1 || section.title.is_some())
                            && section.title.as_ref().is_none_or(|title| label(title, 24))
                    })
            }
        };
        if !valid {
            return Err(EngineError::Invalid(
                "Use 1–3 reply buttons or a list of 1–10 rows in nonempty sections; multiple sections require titles.",
            ));
        }
        Ok(())
    }
    /// Types with one fixed action (CTA URL, location request, call permission request);
    /// `None` for button and list messages.
    fn validate_fixed_action(&self) -> Option<Result<(), EngineError>> {
        match (self.r#type.as_str(), &self.action) {
            ("cta_url", Action::CtaUrl { parameters, .. }) => {
                let web = reqwest::Url::parse(&parameters.url)
                    .is_ok_and(|url| matches!(url.scheme(), "http" | "https"));
                Some(
                    if label(&parameters.display_text, 20) && web && parameters.url.len() <= 2048 {
                        Ok(())
                    } else {
                        Err(EngineError::Invalid(
                            "A cta_url button needs display_text of 1–20 characters and an http(s) url.",
                        ))
                    },
                )
            }
            // Meta documents only a body and the send_location action.
            ("location_request_message", Action::SendLocation { .. }) => {
                Some(if self.header.is_none() && self.footer.is_none() {
                    Ok(())
                } else {
                    Err(EngineError::Invalid(
                        "A location_request_message has only a body and the send_location action.",
                    ))
                })
            }
            // Meta documents a body and the fixed call_permission_request action only.
            ("call_permission_request", Action::CallPermission { .. }) => {
                Some(if self.header.is_none() && self.footer.is_none() {
                    Ok(())
                } else {
                    Err(EngineError::Invalid(
                        "A call_permission_request has only an optional body and the call_permission_request action.",
                    ))
                })
            }
            ("cta_url" | "location_request_message" | "call_permission_request", _) => {
                Some(Err(EngineError::Invalid(
                    "cta_url needs the cta_url action, location_request_message needs send_location, and call_permission_request needs call_permission_request.",
                )))
            }
            _ => None,
        }
    }
    /// Button and list headers are text; CTA URL headers may also carry one media asset.
    fn valid_header(&self, header: &Header) -> bool {
        let media = [&header.image, &header.video, &header.document];
        let attached = media.iter().filter(|media| media.is_some()).count();
        match header.r#type.as_str() {
            "text" => attached == 0 && header.text.as_deref().is_some_and(|text| label(text, 60)),
            kind @ ("image" | "video" | "document") if self.r#type == "cta_url" => {
                let asset = match kind {
                    "image" => &header.image,
                    "video" => &header.video,
                    _ => &header.document,
                };
                header.text.is_none()
                    && attached == 1
                    && asset
                        .as_ref()
                        .is_some_and(|asset| match (&asset.id, &asset.link) {
                            (Some(id), None) => !id.is_empty(),
                            (None, Some(link)) => {
                                link.len() <= 2048
                                    && reqwest::Url::parse(link)
                                        .is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
                            }
                            _ => false,
                        })
            }
            _ => false,
        }
    }
    /// An uploaded header media ID must belong to the sending number and suit the header.
    pub fn check_media(&self, db: &Db, phone: &str) -> Result<(), EngineError> {
        let Some(header) = &self.header else {
            return Ok(());
        };
        for (kind, asset) in [
            (crate::media_send::MediaKind::Image, &header.image),
            (crate::media_send::MediaKind::Video, &header.video),
            (crate::media_send::MediaKind::Document, &header.document),
        ] {
            if let Some(id) = asset.as_ref().and_then(|asset| asset.id.as_deref()) {
                crate::media_send::uploaded(db, phone, kind, id, None)?;
            }
        }
        Ok(())
    }
    /// Header media sent by link, which must download before the message is sent.
    pub fn header_links(&self) -> Vec<(crate::media_send::MediaKind, String)> {
        let Some(header) = &self.header else {
            return Vec::new();
        };
        [
            (crate::media_send::MediaKind::Image, &header.image),
            (crate::media_send::MediaKind::Video, &header.video),
            (crate::media_send::MediaKind::Document, &header.document),
        ]
        .into_iter()
        .filter_map(|(kind, asset)| {
            asset
                .as_ref()
                .and_then(|asset| asset.link.clone())
                .map(|link| (kind, link))
        })
        .collect()
    }
    pub fn choices(&self) -> Vec<&Choice> {
        match &self.action {
            Action::Buttons { buttons } => buttons.iter().map(|button| &button.reply).collect(),
            Action::List { sections, .. } => {
                sections.iter().flat_map(|section| &section.rows).collect()
            }
            Action::CtaUrl { .. } | Action::SendLocation { .. } | Action::CallPermission { .. } => {
                Vec::new()
            }
        }
    }
}
impl Reply {
    pub fn parse(params: &Params) -> Result<Self, EngineError> {
        let value = params
            .object("interactive")?
            .ok_or(EngineError::Missing("interactive reply is required."))?;
        let reply: Self = serde_json::from_value(serde_json::Value::Object(value)).map_err(|_| EngineError::Invalid("Use button_reply/list_reply with the exact choice ID, title, and optional list description, or call_permission_reply with response and optional is_permanent."))?;
        if let Self::CallPermissionReply {
            call_permission_reply: reply,
        } = &reply
            && (reply.expiration_timestamp.is_some()
                || reply.response_source.is_some()
                || (reply.response == PermissionResponse::Reject && reply.is_permanent.is_some()))
        {
            return Err(EngineError::Invalid(
                "A call_permission_reply sends response, and is_permanent only when accepting; Palomar adds the expiry and source.",
            ));
        }
        Ok(reply)
    }
    pub const fn choice(&self) -> Option<&Choice> {
        match self {
            Self::ButtonReply { button_reply } => Some(button_reply),
            Self::ListReply { list_reply } => Some(list_reply),
            Self::CallPermissionReply { .. } => None,
        }
    }
    /// The chat text of the reply.
    pub fn summary(&self) -> String {
        match self {
            Self::CallPermissionReply {
                call_permission_reply,
            } => call_permission_reply.summary().to_owned(),
            Self::ButtonReply {
                button_reply: choice,
            }
            | Self::ListReply { list_reply: choice } => choice.title.clone(),
        }
    }
    pub fn validate(
        &self,
        db: &Db,
        phone: &str,
        recipient: &str,
        target: Option<&str>,
    ) -> Result<(), EngineError> {
        let message = target.and_then(|target| {
            db.messages.iter().find(|message| {
                message.id == target
                    && message.phone_number_id == phone
                    && message.wa_id == recipient
                    && message.direction == Direction::Outbound
                    && message.status.is_delivered()
            })
        });
        // A permission decision from the business profile carries no context.
        if matches!(self, Self::CallPermissionReply { .. }) && target.is_none() {
            return Ok(());
        }
        let Some(crate::model::Message {
            content:
                MessageContent::Rich {
                    rich: RichContent::Interactive(interactive),
                    ..
                },
            ..
        }) = message
        else {
            return Err(EngineError::Invalid(
                "Reply context must identify a retained, delivered interactive message in this conversation.",
            ));
        };
        if let Self::CallPermissionReply { .. } = self {
            return if interactive.r#type == "call_permission_request" {
                Ok(())
            } else {
                Err(EngineError::Invalid(
                    "A call_permission_reply must answer a call_permission_request.",
                ))
            };
        }
        let matches_type = matches!(
            (self, interactive.r#type.as_str()),
            (Self::ButtonReply { .. }, "button") | (Self::ListReply { .. }, "list")
        );
        if !matches_type
            || !self
                .choice()
                .is_some_and(|choice| interactive.choices().contains(&choice))
        {
            return Err(EngineError::Invalid(
                "The reply does not match a choice from the referenced interactive message.",
            ));
        }
        Ok(())
    }
}
