//! Validate positional text parameters and render an immutable template snapshot at acceptance.

use serde::{Deserialize, Serialize};

use crate::{
    engine::EngineError,
    model::{Db, MessageContent},
    template_components::{self, Component},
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
    Header { parameters: Vec<TextParameter> },
    Body { parameters: Vec<TextParameter> },
}
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum TextParameter {
    Text { text: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RenderedTemplate {
    pub id: String,
    pub name: String,
    pub language: String,
    pub category: Category,
    pub header: Option<String>,
    pub footer: Option<String>,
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
        let (mut header_params, mut body_params) = (None, None);
        for component in self.components {
            let slot = match &component {
                SendComponent::Header { .. } => &mut header_params,
                SendComponent::Body { .. } => &mut body_params,
            };
            if slot.is_some() {
                return Err(
                    SendError::ParameterFormat("Each send component may occur only once.").into(),
                );
            }
            let values = match component {
                SendComponent::Header { parameters } | SendComponent::Body { parameters } => {
                    parameters
                }
            };
            *slot = Some(
                values
                    .into_iter()
                    .map(|TextParameter::Text { text }| text)
                    .collect::<Vec<_>>(),
            );
        }
        let (mut header, mut body, mut footer) = (None, None, None);
        for component in &template.components {
            match component {
                Component::Header { text, .. } => {
                    header = Some(render(
                        text,
                        header_params.as_deref().unwrap_or_default(),
                        60,
                        "Header parameter count must match its template variables.",
                    )?);
                }
                Component::Body { text, .. } => {
                    body = Some(render(
                        text,
                        body_params.as_deref().unwrap_or_default(),
                        1024,
                        "Body parameter count must match its template variables.",
                    )?);
                }
                Component::Footer { text } => footer = Some(text.clone()),
            }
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
            },
        })
    }
}

fn render(
    text: &str,
    values: &[String],
    limit: usize,
    count_error: &'static str,
) -> Result<String, EngineError> {
    let count = template_components::parameters(text, 10)?;
    if count != values.len() {
        return Err(SendError::ParameterCount(count_error).into());
    }
    if values.iter().any(|value| {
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
        let (number, tail) = after.split_once("}}").ok_or(SendError::Unavailable)?;
        let index = number
            .parse::<usize>()
            .ok()
            .and_then(|number| number.checked_sub(1))
            .ok_or(SendError::Unavailable)?;
        result.push_str(
            values
                .get(index)
                .ok_or(SendError::ParameterCount(count_error))?,
        );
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
