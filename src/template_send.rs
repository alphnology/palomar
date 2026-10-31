//! Validate positional or named text parameters and render an immutable template snapshot at acceptance.

use serde::{Deserialize, Serialize};

use crate::{
    engine::EngineError,
    model::{Db, Direction, MessageContent, MessageStatus},
    template_components::{self, Button, Component, ParameterFormat},
    templates::{Category, Status},
};

#[derive(Clone, Copy, Debug, thiserror::Error)]
pub(crate) enum SendError {
    #[error("Template name/language does not exist or is not approved.")]
    Unavailable,
    #[error("Template is paused.")]
    Paused,
    #[error("Template is disabled.")]
    Disabled,
    #[error("{0}")]
    ParameterCount(&'static str),
    #[error("{0}")]
    ParameterFormat(&'static str),
    #[error("Rendered template text exceeds its supported limit.")]
    TooLong,
}
impl SendError {
    pub fn contract(self) -> (u32, &'static str, &'static str) {
        match self {
            Self::Unavailable => (
                132_001,
                "Template unavailable",
                "Use an APPROVED template with the exact name and language code.",
            ),
            Self::Paused => (
                132_015,
                "Template paused",
                "Approve the paused template before sending.",
            ),
            Self::Disabled => (
                132_016,
                "Template disabled",
                "Approve the disabled template before sending.",
            ),
            Self::ParameterCount(details) => {
                (132_000, "Template parameter count mismatch", details)
            }
            Self::ParameterFormat(details) => {
                (132_012, "Template parameter format mismatch", details)
            }
            Self::TooLong => (
                132_005,
                "Template text too long",
                "Rendered headers must fit 60 characters and bodies must fit 1024 characters.",
            ),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TemplateSend {
    name: String,
    language: Language,
    #[serde(default)]
    components: Vec<SendComponent>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Language {
    code: String,
    #[serde(default)]
    policy: Option<String>,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum SendComponent {
    Header {
        parameters: Vec<TextParameter>,
    },
    Body {
        parameters: Vec<TextParameter>,
    },
    Button {
        sub_type: ButtonSubType,
        #[serde(deserialize_with = "button_index")]
        index: usize,
        #[serde(default)]
        parameters: Vec<ButtonParameter>,
    },
}
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ButtonSubType {
    QuickReply,
    Url,
    CopyCode,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum ButtonParameter {
    Text {
        text: String,
        #[serde(default)]
        parameter_name: Option<String>,
    },
    Payload {
        payload: String,
    },
    CouponCode {
        coupon_code: String,
    },
}
/// Meta's examples give the zero-based index as both `"0"` and `1`.
fn button_index<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<usize, D::Error> {
    match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Number(number) => number.as_u64().and_then(|n| usize::try_from(n).ok()),
        serde_json::Value::String(text) => text.parse().ok(),
        _ => None,
    }
    .ok_or_else(|| serde::de::Error::custom("Button index must be a non-negative integer."))
}
struct SentButton {
    sub_type: ButtonSubType,
    index: usize,
    parameters: Vec<ButtonParameter>,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum TextParameter {
    Text {
        text: String,
        /// Required by NAMED templates and rejected by POSITIONAL ones.
        #[serde(default)]
        parameter_name: Option<String>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RenderedTemplate {
    pub id: String,
    pub name: String,
    pub language: String,
    pub category: Category,
    pub header: Option<String>,
    pub footer: Option<String>,
    /// Absent for messages saved before template buttons existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<RenderedButton>,
}
/// A button as delivered; a quick reply keeps the payload its tap reports.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum RenderedButton {
    QuickReply { text: String, payload: String },
    Url { text: String, url: String },
    PhoneNumber { text: String, phone_number: String },
    CopyCode { code: String },
}
/// A simulated user's tap on a template quick-reply button, as Meta reports it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ButtonReply {
    pub payload: String,
    pub text: String,
}

impl TemplateSend {
    pub(crate) fn render(self, db: &Db, phone: &str) -> Result<MessageContent, EngineError> {
        if self
            .language
            .policy
            .as_deref()
            .is_some_and(|policy| policy != "deterministic")
        {
            return Err(SendError::ParameterFormat(
                "Only deterministic language selection is supported.",
            )
            .into());
        }
        let waba = db.phone_waba(phone)?;
        let template = db
            .templates
            .values()
            .find(|item| {
                item.waba_id == waba
                    && item.name == self.name
                    && item.language == self.language.code
            })
            .ok_or(SendError::Unavailable)?;
        match template.status {
            Status::Approved => {}
            Status::Paused => return Err(SendError::Paused.into()),
            Status::Disabled => return Err(SendError::Disabled.into()),
            Status::Pending | Status::Rejected => return Err(SendError::Unavailable.into()),
        }
        let (header_params, body_params, sent_buttons) = split(self.components)?;
        let (mut header, mut body, mut footer, mut buttons) = (None, None, None, Vec::new());
        for component in &template.components {
            match component {
                Component::Header { text, .. } => {
                    header = Some(render(
                        text,
                        template.parameter_format,
                        header_params.as_deref().unwrap_or_default(),
                        60,
                        "Header parameter count must match its template variables.",
                    )?);
                }
                Component::Body { text, .. } => {
                    body = Some(render(
                        text,
                        template.parameter_format,
                        body_params.as_deref().unwrap_or_default(),
                        1024,
                        "Body parameter count must match its template variables.",
                    )?);
                }
                Component::Footer { text } => footer = Some(text.clone()),
                Component::Buttons { buttons: defined } => {
                    buttons = render_buttons(template.parameter_format, defined, &sent_buttons)?;
                }
            }
        }
        if buttons.is_empty() && !sent_buttons.is_empty() {
            return Err(SendError::ParameterFormat("This template has no buttons.").into());
        }
        if header.is_none() && header_params.is_some() {
            return Err(
                SendError::ParameterFormat("This template has no header component.").into(),
            );
        }
        let body = body.ok_or(SendError::Unavailable)?;
        Ok(MessageContent::Template {
            body,
            template: RenderedTemplate {
                id: template.id.clone(),
                name: template.name.clone(),
                language: template.language.clone(),
                category: template.category,
                header,
                footer,
                buttons,
            },
        })
    }
}

/// Check send-time button components against the template and render every button.
/// Separate header/body text parameters from button components, rejecting repeats.
fn split(components: Vec<SendComponent>) -> Result<SplitComponents, EngineError> {
    let (mut header_params, mut body_params) = (None, None);
    let mut sent_buttons: Vec<SentButton> = Vec::new();
    for component in components {
        let (slot, values) = match component {
            SendComponent::Header { parameters } => (&mut header_params, parameters),
            SendComponent::Body { parameters } => (&mut body_params, parameters),
            SendComponent::Button {
                sub_type,
                index,
                parameters,
            } => {
                if sent_buttons.iter().any(|sent| sent.index == index) {
                    return Err(SendError::ParameterFormat(
                        "Each button index may occur only once.",
                    )
                    .into());
                }
                sent_buttons.push(SentButton {
                    sub_type,
                    index,
                    parameters,
                });
                continue;
            }
        };
        if slot.is_some() {
            return Err(
                SendError::ParameterFormat("Each send component may occur only once.").into(),
            );
        }
        *slot = Some(values);
    }
    Ok((header_params, body_params, sent_buttons))
}
type SplitComponents = (
    Option<Vec<TextParameter>>,
    Option<Vec<TextParameter>>,
    Vec<SentButton>,
);

impl ButtonReply {
    pub(crate) fn parse(params: &crate::params::Params) -> Result<Self, EngineError> {
        let value = params
            .object("button")?
            .ok_or(EngineError::Missing("button is required."))?;
        serde_json::from_value(serde_json::Value::Object(value)).map_err(|_| {
            EngineError::Invalid("Use button with the payload and text of a quick-reply button.")
        })
    }
    /// A tap must answer a delivered template message offering that exact quick reply.
    pub(crate) fn validate(
        &self,
        db: &Db,
        phone: &str,
        recipient: &str,
        target: Option<&str>,
    ) -> Result<(), EngineError> {
        let buttons = target
            .and_then(|target| {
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
            })
            .and_then(|message| match &message.content {
                MessageContent::Template { template, .. } => Some(&template.buttons),
                _ => None,
            })
            .ok_or(EngineError::Invalid(
                "A button reply must reference a retained, delivered template message in this conversation.",
            ))?;
        if buttons.iter().any(|button| {
            matches!(button, RenderedButton::QuickReply { text, payload }
                if *text == self.text && *payload == self.payload)
        }) {
            Ok(())
        } else {
            Err(EngineError::Invalid(
                "The reply does not match a quick-reply button of the referenced template message.",
            ))
        }
    }
}

fn render_buttons(
    format: ParameterFormat,
    defined: &[Button],
    sent: &[SentButton],
) -> Result<Vec<RenderedButton>, EngineError> {
    for button in sent {
        let matches = match defined.get(button.index) {
            Some(Button::QuickReply { .. }) => button.sub_type == ButtonSubType::QuickReply,
            Some(Button::Url { .. }) => button.sub_type == ButtonSubType::Url,
            Some(Button::CopyCode { .. }) => button.sub_type == ButtonSubType::CopyCode,
            Some(Button::PhoneNumber { .. }) | None => false,
        };
        if !matches {
            return Err(SendError::ParameterFormat(
                "Each button component needs the index and sub_type of a template button that takes parameters.",
            )
            .into());
        }
    }
    defined
        .iter()
        .enumerate()
        .map(|(index, button)| {
            let parameters = sent
                .iter()
                .find(|sent| sent.index == index)
                .map(|sent| sent.parameters.as_slice());
            Ok(match button {
                Button::QuickReply { text } => RenderedButton::QuickReply {
                    text: text.clone(),
                    payload: match parameters {
                        None => text.clone(),
                        Some([ButtonParameter::Payload { payload }]) if parameter_text(payload) => {
                            payload.clone()
                        }
                        Some(_) => {
                            return Err(SendError::ParameterFormat(
                                "A quick_reply button takes one payload parameter of 1 to 1024 characters.",
                            )
                            .into());
                        }
                    },
                },
                Button::Url { text, url, .. } => {
                    let values = parameters
                        .unwrap_or_default()
                        .iter()
                        .map(|parameter| match parameter {
                            ButtonParameter::Text {
                                text,
                                parameter_name,
                            } => Ok(TextParameter::Text {
                                text: text.clone(),
                                parameter_name: parameter_name.clone(),
                            }),
                            _ => Err(SendError::ParameterFormat(
                                "A url button takes a text parameter.",
                            )),
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    RenderedButton::Url {
                        text: text.clone(),
                        url: render(
                            url,
                            format,
                            &values,
                            2000,
                            "URL button parameter count must match its variable.",
                        )?,
                    }
                }
                Button::PhoneNumber { text, phone_number } => RenderedButton::PhoneNumber {
                    text: text.clone(),
                    phone_number: phone_number.clone(),
                },
                Button::CopyCode { .. } => match parameters {
                    Some([ButtonParameter::CouponCode { coupon_code }])
                        if parameter_text(coupon_code) && coupon_code.chars().count() <= 20 =>
                    {
                        RenderedButton::CopyCode {
                            code: coupon_code.clone(),
                        }
                    }
                    Some(_) => {
                        return Err(SendError::ParameterFormat(
                            "A copy_code button takes one coupon_code of 1 to 20 characters.",
                        )
                        .into());
                    }
                    None => {
                        return Err(SendError::ParameterCount(
                            "A COPY_CODE button requires its coupon_code when sending.",
                        )
                        .into());
                    }
                },
            })
        })
        .collect()
}

fn parameter_text(value: &str) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= 1024
        && !value.chars().any(char::is_control)
}

fn render(
    text: &str,
    format: ParameterFormat,
    parameters: &[TextParameter],
    limit: usize,
    count_error: &'static str,
) -> Result<String, EngineError> {
    let variables = template_components::variables(text, format, 10)?;
    if variables.len() != parameters.len() {
        return Err(SendError::ParameterCount(count_error).into());
    }
    let mut values = Vec::with_capacity(parameters.len());
    for TextParameter::Text {
        text,
        parameter_name,
    } in parameters
    {
        match (format, parameter_name) {
            (ParameterFormat::Positional, None) => values.push(("", text.as_str())),
            (ParameterFormat::Named, Some(name)) => {
                if values.iter().any(|(seen, _)| seen == name) {
                    return Err(SendError::ParameterFormat(
                        "Each parameter_name may occur only once per component.",
                    )
                    .into());
                }
                values.push((name.as_str(), text.as_str()));
            }
            (ParameterFormat::Positional, Some(_)) => {
                return Err(SendError::ParameterFormat(
                    "POSITIONAL templates take parameters without parameter_name.",
                )
                .into());
            }
            (ParameterFormat::Named, None) => {
                return Err(SendError::ParameterFormat(
                    "NAMED templates require parameter_name on every parameter.",
                )
                .into());
            }
        }
    }
    if format == ParameterFormat::Named
        && values
            .iter()
            .any(|(name, _)| !variables.iter().any(|variable| variable == name))
    {
        return Err(SendError::ParameterFormat(
            "Every parameter_name must match a variable in its template component.",
        )
        .into());
    }
    if values.iter().any(|(_, value)| {
        value.trim().is_empty()
            || value.chars().count() > 1024
            || value.chars().any(char::is_control)
    }) {
        return Err(SendError::ParameterFormat(
            "Text parameters must contain 1 to 1024 characters without control characters.",
        )
        .into());
    }
    let mut result = String::new();
    let mut rest = text;
    // Walk the source once: inserted values are literal and are never expanded again.
    while let Some((prefix, after)) = rest.split_once("{{") {
        result.push_str(prefix);
        let (token, tail) = after.split_once("}}").ok_or(SendError::Unavailable)?;
        let value = match format {
            ParameterFormat::Positional => token
                .parse::<usize>()
                .ok()
                .and_then(|number| number.checked_sub(1))
                .and_then(|index| values.get(index)),
            ParameterFormat::Named => values.iter().find(|(name, _)| *name == token),
        }
        .ok_or(SendError::ParameterCount(count_error))?;
        result.push_str(value.1);
        if result.chars().count() > limit {
            return Err(SendError::TooLong.into());
        }
        rest = tail;
    }
    result.push_str(rest);
    if result.chars().count() > limit {
        return Err(SendError::TooLong.into());
    }
    Ok(result)
}
