//! Button/list choices are immutable snapshots; simulator replies must match a delivered choice.
//! CTA URL and location request messages follow Meta's documented subsets.

use crate::{
    engine::EngineError,
    model::{Db, Direction, MessageContent, MessageStatus},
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
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Interactive {
    pub r#type: String,
    pub body: Text,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<Box<Header>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footer: Option<Text>,
    pub action: Action,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Reply {
    ButtonReply { button_reply: Choice },
    ListReply { list_reply: Choice },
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
        // Graph decodes a JSON-encoded string `action`, which clients such as Chatwoot send.
        if let Some(serde_json::Value::String(action)) = value.get("action") {
            let action = serde_json::from_str(action)
                .map_err(|_| EngineError::Invalid("Expected a JSON object parameter."))?;
            value.insert("action".into(), action);
        }
        let value: Self = serde_json::from_value(serde_json::Value::Object(value)).map_err(|_| EngineError::Invalid("Use a button, list, cta_url, or location_request_message interactive message with a matching action."))?;
        value.validate()?;
        Ok(value)
    }
    fn validate(&self) -> Result<(), EngineError> {
        if self.body.text.trim().is_empty()
            || self.body.text.chars().count() > 1024
            || self
                .body
                .text
                .chars()
                .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t'))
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
        match (self.r#type.as_str(), &self.action) {
            ("cta_url", Action::CtaUrl { parameters, .. }) => {
                let web = reqwest::Url::parse(&parameters.url)
                    .is_ok_and(|url| matches!(url.scheme(), "http" | "https"));
                return if label(&parameters.display_text, 20) && web && parameters.url.len() <= 2048
                {
                    Ok(())
                } else {
                    Err(EngineError::Invalid(
                        "A cta_url button needs display_text of 1–20 characters and an http(s) url.",
                    ))
                };
            }
            // Meta documents only a body and the send_location action.
            ("location_request_message", Action::SendLocation { .. }) => {
                return if self.header.is_none() && self.footer.is_none() {
                    Ok(())
                } else {
                    Err(EngineError::Invalid(
                        "A location_request_message has only a body and the send_location action.",
                    ))
                };
            }
            ("cta_url" | "location_request_message", _) => {
                return Err(EngineError::Invalid(
                    "cta_url needs the cta_url action; location_request_message needs send_location.",
                ));
            }
            _ => {}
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
            Action::CtaUrl { .. } | Action::SendLocation { .. } => false,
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
            Action::CtaUrl { .. } | Action::SendLocation { .. } => Vec::new(),
        }
    }
}
impl Reply {
    pub fn parse(params: &Params) -> Result<Self, EngineError> {
        let value = params
            .object("interactive")?
            .ok_or(EngineError::Missing("interactive reply is required."))?;
        serde_json::from_value(serde_json::Value::Object(value)).map_err(|_| EngineError::Invalid("Use button_reply/list_reply with the exact choice ID, title, and optional list description."))
    }
    pub const fn choice(&self) -> &Choice {
        match self {
            Self::ButtonReply { button_reply } => button_reply,
            Self::ListReply { list_reply } => list_reply,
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
                    && matches!(
                        message.status,
                        MessageStatus::Delivered | MessageStatus::Read
                    )
            })
        });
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
        let matches_type = matches!(
            (self, interactive.r#type.as_str()),
            (Self::ButtonReply { .. }, "button") | (Self::ListReply { .. }, "list")
        );
        if !matches_type || !interactive.choices().contains(&self.choice()) {
            return Err(EngineError::Invalid(
                "The reply does not match a choice from the referenced interactive message.",
            ));
        }
        Ok(())
    }
}
