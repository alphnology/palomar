//! Button/list choices are immutable snapshots; simulator replies must match a delivered choice.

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
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Header {
    pub r#type: String,
    pub text: String,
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
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Interactive {
    pub r#type: String,
    pub body: Text,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<Header>,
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
        let value = params
            .object("interactive")?
            .ok_or(EngineError::Missing("interactive is required."))?;
        let value: Self = serde_json::from_value(serde_json::Value::Object(value)).map_err(|_| EngineError::Invalid("Use a button/list interactive message with text body/header/footer and a matching action."))?;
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
                .is_some_and(|header| header.r#type != "text" || !label(&header.text, 60))
            || self
                .footer
                .as_ref()
                .is_some_and(|footer| !label(&footer.text, 60))
        {
            return Err(EngineError::Invalid(
                "Interactive body requires 1–1024 characters; optional text header/footer require 1–60 characters.",
            ));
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
    pub fn choices(&self) -> Vec<&Choice> {
        match &self.action {
            Action::Buttons { buttons } => buttons.iter().map(|button| &button.reply).collect(),
            Action::List { sections, .. } => {
                sections.iter().flat_map(|section| &section.rows).collect()
            }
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
