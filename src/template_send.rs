//! Validate positional or named text parameters and render an immutable template snapshot at acceptance.

use serde::{Deserialize, Serialize};

use crate::{
    engine::EngineError,
    media_send::{MediaKind, SentMedia},
    model::{Db, Direction, MessageContent},
    template_components::{self, Button, Component, HeaderFormat, ParameterFormat},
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
    #[error("Business-scoped User ID (BSUID) recipients are not supported for this message.")]
    UserIdRecipient,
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
            // Meta gives the code and details; the title is Palomar's.
            Self::UserIdRecipient => (
                131_062,
                "BSUID recipient not supported",
                "Business-scoped User ID (BSUID) recipients are not supported for this message.",
            ),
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
/// Meta's examples use lowercase types; pinned Pywa sends `HEADER`, `BODY` and
/// uppercase button sub-types, which Meta accepts as well.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum SendComponent {
    #[serde(alias = "HEADER")]
    Header { parameters: Vec<HeaderParameter> },
    #[serde(alias = "BODY")]
    Body { parameters: Vec<TextParameter> },
    #[serde(alias = "BUTTON")]
    Button {
        sub_type: ButtonSubType,
        #[serde(deserialize_with = "button_index")]
        index: usize,
        #[serde(default)]
        parameters: Vec<ButtonParameter>,
    },
}
/// A header value: the same values as body text, or uploaded or linked media, or a
/// location. Both shapes carry a `type` tag, so trying each in turn is unambiguous.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum HeaderParameter {
    Text(TextParameter),
    Media(HeaderMedia),
}
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum HeaderMedia {
    Image {
        image: MediaReference,
    },
    Video {
        video: MediaReference,
    },
    Document {
        document: MediaReference,
    },
    Location {
        location: crate::rich_messages::Location,
    },
}
/// Exactly one of an uploaded media `id` or a public `link`. Pywa may add a
/// `filename`; it names documents and is ignored for images and videos.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MediaReference {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    link: Option<String>,
    #[serde(default)]
    filename: Option<String>,
}
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ButtonSubType {
    #[serde(alias = "QUICK_REPLY")]
    QuickReply,
    #[serde(alias = "URL")]
    Url,
    #[serde(alias = "COPY_CODE")]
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
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum TextParameter {
    Text {
        text: String,
        /// Required by NAMED templates and rejected by POSITIONAL ones.
        #[serde(default)]
        parameter_name: Option<String>,
    },
    Currency {
        currency: Currency,
        #[serde(default)]
        parameter_name: Option<String>,
    },
    DateTime {
        date_time: DateTime,
        #[serde(default)]
        parameter_name: Option<String>,
    },
}
/// Meta's localizable amount; `amount_1000` is the amount times 1000.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Currency {
    fallback_value: String,
    code: String,
    #[expect(
        dead_code,
        reason = "Validated by type; rendering uses fallback_value."
    )]
    amount_1000: i64,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DateTime {
    fallback_value: String,
}
impl TextParameter {
    /// The text to insert and the parameter's name. Palomar renders currency and
    /// date-time values as their `fallback_value`, as a client that cannot localize does.
    fn resolve(&self) -> Result<(&str, Option<&String>), EngineError> {
        match self {
            Self::Text {
                text,
                parameter_name,
            } => Ok((text, parameter_name.as_ref())),
            Self::Currency {
                currency,
                parameter_name,
            } => {
                if currency.code.len() != 3
                    || !currency.code.bytes().all(|byte| byte.is_ascii_uppercase())
                {
                    return Err(SendError::ParameterFormat(
                        "currency.code must be an ISO 4217 code such as USD.",
                    )
                    .into());
                }
                Ok((&currency.fallback_value, parameter_name.as_ref()))
            }
            Self::DateTime {
                date_time,
                parameter_name,
            } => Ok((&date_time.fallback_value, parameter_name.as_ref())),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RenderedTemplate {
    pub id: String,
    pub name: String,
    pub language: String,
    pub category: Category,
    pub header: Option<String>,
    /// A media or location header; absent for text headers and older messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_attachment: Option<HeaderAttachment>,
    pub footer: Option<String>,
    /// Absent for messages saved before template buttons existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<RenderedButton>,
    /// The template's custom TTL when the message was accepted; absent means the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_send_ttl_seconds: Option<i64>,
}
impl RenderedTemplate {
    /// Seconds after acceptance during which Meta keeps trying to deliver.
    pub(crate) fn ttl(&self, marketing_messages_api: bool) -> u64 {
        palomar_domain::templates::effective_ttl(
            self.category,
            self.message_send_ttl_seconds,
            marketing_messages_api,
        )
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum HeaderAttachment {
    /// Uploaded media resolved at acceptance, like a media message.
    Media { media: SentMedia },
    /// A public link, kept as sent and downloaded before the message is sent.
    Link {
        kind: MediaKind,
        link: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filename: Option<String>,
    },
    Location {
        location: crate::rich_messages::Location,
    },
}
/// A button as delivered; a quick reply keeps the payload its tap reports.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum RenderedButton {
    QuickReply {
        text: String,
        payload: String,
    },
    Url {
        text: String,
        url: String,
    },
    PhoneNumber {
        text: String,
        phone_number: String,
    },
    CopyCode {
        code: String,
    },
    /// An authentication template's copy code button, labelled by the template.
    Otp {
        text: String,
        code: String,
    },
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
            // Meta names no code for an archived template; 132001 covers templates
            // that are not approved.
            Status::Pending | Status::Rejected | Status::Archived => {
                return Err(SendError::Unavailable.into());
            }
        }
        if let Some(spec) = &template.authentication {
            return authentication(template, spec, self.components);
        }
        let (header_params, body_params, sent_buttons) = split(self.components)?;
        let (mut header, mut body, mut footer, mut buttons) = (None, None, None, Vec::new());
        let (mut has_header, mut header_attachment) = (false, None);
        for component in &template.components {
            match component {
                Component::Header { format, text, .. } => {
                    has_header = true;
                    let parameters = header_params.as_deref().unwrap_or_default();
                    if *format == HeaderFormat::Text {
                        header = Some(render(
                            text.as_deref().unwrap_or_default(),
                            template.parameter_format,
                            &text_parameters(parameters)?,
                            60,
                            "Header parameter count must match its template variables.",
                        )?);
                    } else {
                        header_attachment = Some(attachment(*format, parameters, db, phone)?);
                    }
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
        if !has_header && header_params.is_some() {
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
                header_attachment,
                footer,
                buttons,
                message_send_ttl_seconds: template.message_send_ttl_seconds,
            },
        })
    }
}

/// An authentication send carries the code twice, as Meta requires: as the one body
/// parameter and as the url button's parameter.
fn authentication(
    template: &crate::templates::Template,
    spec: &palomar_domain::templates::authentication::Authentication,
    components: Vec<SendComponent>,
) -> Result<MessageContent, EngineError> {
    use palomar_domain::templates::authentication as auth;
    const SHAPE: &str = "An authentication template takes the code as one body text parameter and again as the url button's text parameter at index 0.";
    let (header, body, buttons) = split(components)?;
    if header.is_some() {
        return Err(SendError::ParameterFormat("This template has no header component.").into());
    }
    let code = match body.as_deref() {
        Some(
            [
                TextParameter::Text {
                    text,
                    parameter_name: None,
                },
            ],
        ) => text,
        None | Some([]) => return Err(SendError::ParameterCount(SHAPE).into()),
        Some(_) => return Err(SendError::ParameterFormat(SHAPE).into()),
    };
    if !parameter_text(code) || code.chars().count() > auth::CODE_LIMIT {
        return Err(SendError::ParameterFormat(
            "The one-time password must contain 1 to 15 characters.",
        )
        .into());
    }
    match buttons.as_slice() {
        [] => return Err(SendError::ParameterCount(SHAPE).into()),
        [
            SentButton {
                sub_type: ButtonSubType::Url,
                index: 0,
                parameters,
            },
        ] if matches!(parameters.as_slice(), [ButtonParameter::Text { text, parameter_name: None }] if text == code) =>
            {}
        _ => return Err(SendError::ParameterFormat(SHAPE).into()),
    }
    let (body, footer, label) = spec.render(&template.language, code);
    Ok(MessageContent::Template {
        body,
        template: RenderedTemplate {
            id: template.id.clone(),
            name: template.name.clone(),
            language: template.language.clone(),
            category: template.category,
            header: None,
            header_attachment: None,
            footer,
            buttons: vec![
                RenderedButton::Otp {
                    text: label,
                    code: code.clone(),
                },
                // Meta's "I didn't request a code" button, reported as a button reply.
                RenderedButton::QuickReply {
                    text: auth::DID_NOT_REQUEST_TEXT.into(),
                    payload: auth::DID_NOT_REQUEST_PAYLOAD.into(),
                },
            ],
            message_send_ttl_seconds: template.message_send_ttl_seconds,
        },
    })
}

/// Separate header and body parameters from button components, rejecting repeats.
fn split(components: Vec<SendComponent>) -> Result<SplitComponents, EngineError> {
    let (mut header_params, mut body_params) = (None, None);
    let mut sent_buttons: Vec<SentButton> = Vec::new();
    for component in components {
        let repeated = match component {
            SendComponent::Header { parameters } => header_params.replace(parameters).is_some(),
            SendComponent::Body { parameters } => body_params.replace(parameters).is_some(),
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
        if repeated {
            return Err(
                SendError::ParameterFormat("Each send component may occur only once.").into(),
            );
        }
    }
    Ok((header_params, body_params, sent_buttons))
}
type SplitComponents = (
    Option<Vec<HeaderParameter>>,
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
                        && message.status.is_delivered()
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

/// Check send-time button components against the template and render every button.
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

fn text_parameters(parameters: &[HeaderParameter]) -> Result<Vec<TextParameter>, EngineError> {
    parameters
        .iter()
        .map(|parameter| match parameter {
            HeaderParameter::Text(parameter) => Ok(parameter.clone()),
            HeaderParameter::Media(_) => {
                Err(SendError::ParameterFormat("A TEXT header takes text parameters.").into())
            }
        })
        .collect()
}

/// A media or location header takes exactly one parameter of its own type.
fn attachment(
    format: HeaderFormat,
    parameters: &[HeaderParameter],
    db: &Db,
    phone: &str,
) -> Result<HeaderAttachment, EngineError> {
    let [parameter] = parameters else {
        return Err(SendError::ParameterCount(
            "A media or location header requires exactly one parameter.",
        )
        .into());
    };
    let (kind, reference) = match (format, parameter) {
        (HeaderFormat::Image, HeaderParameter::Media(HeaderMedia::Image { image })) => {
            (MediaKind::Image, image)
        }
        (HeaderFormat::Video, HeaderParameter::Media(HeaderMedia::Video { video })) => {
            (MediaKind::Video, video)
        }
        (HeaderFormat::Document, HeaderParameter::Media(HeaderMedia::Document { document })) => {
            (MediaKind::Document, document)
        }
        (HeaderFormat::Location, HeaderParameter::Media(HeaderMedia::Location { location })) => {
            if !location.is_valid() {
                return Err(SendError::ParameterFormat(
                    "Use valid latitude/longitude and location labels of 1 to 1000 characters.",
                )
                .into());
            }
            return Ok(HeaderAttachment::Location {
                location: location.clone(),
            });
        }
        _ => {
            return Err(SendError::ParameterFormat(
                "The header parameter type must match the template's header format.",
            )
            .into());
        }
    };
    let filename = reference
        .filename
        .as_deref()
        .filter(|_| kind == MediaKind::Document);
    match (&reference.id, &reference.link) {
        (Some(id), None) => Ok(HeaderAttachment::Media {
            media: crate::media_send::uploaded(db, phone, kind, id, filename)?,
        }),
        (None, Some(link)) => {
            let web =
                reqwest::Url::parse(link).is_ok_and(|url| matches!(url.scheme(), "http" | "https"));
            if !web || link.len() > 2048 {
                return Err(SendError::ParameterFormat(
                    "A media link must be an http or https URL of at most 2048 characters.",
                )
                .into());
            }
            Ok(HeaderAttachment::Link {
                kind,
                link: link.clone(),
                filename: filename.map(str::to_owned),
            })
        }
        _ => Err(SendError::ParameterFormat("Supply exactly one of id or link.").into()),
    }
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
    for parameter in parameters {
        let (text, parameter_name) = parameter.resolve()?;
        match (format, parameter_name) {
            (ParameterFormat::Positional, None) => values.push(("", text)),
            (ParameterFormat::Named, Some(name)) => {
                if values.iter().any(|(seen, _)| seen == name) {
                    return Err(SendError::ParameterFormat(
                        "Each parameter_name may occur only once per component.",
                    )
                    .into());
                }
                values.push((name.as_str(), text));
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
