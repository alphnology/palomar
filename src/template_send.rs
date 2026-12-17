//! Validate positional or named text parameters and render an immutable template snapshot at acceptance.

use palomar_domain::templates::components::booking;
use serde::{Deserialize, Serialize};

mod catalog;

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
    Header {
        #[serde(default)]
        parameters: Vec<HeaderParameter>,
    },
    #[serde(alias = "BODY")]
    Body {
        #[serde(default)]
        parameters: Vec<TextParameter>,
    },
    #[serde(alias = "BUTTON")]
    Button {
        sub_type: ButtonSubType,
        /// Meta's call button example omits it; every other button needs it.
        #[serde(default, deserialize_with = "button_index")]
        index: Option<usize>,
        #[serde(default)]
        parameters: Vec<ButtonParameter>,
    },
    #[serde(alias = "LIMITED_TIME_OFFER")]
    LimitedTimeOffer { parameters: Vec<OfferParameter> },
    #[serde(alias = "TAP_TARGET_CONFIGURATION")]
    TapTargetConfiguration { parameters: Vec<TapTargetParameter> },
    /// Each card's header, body and button values.
    #[serde(alias = "CAROUSEL")]
    Carousel { cards: Vec<SentCard> },
}
/// Meta: `card_index` is the card's zero-based position in the carousel.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SentCard {
    card_index: usize,
    #[serde(default)]
    components: Vec<SendComponent>,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum OfferParameter {
    LimitedTimeOffer { limited_time_offer: OfferExpiration },
}
/// Meta: the offer code's expiration as a UNIX timestamp in milliseconds.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OfferExpiration {
    expiration_time_ms: i64,
}
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum TapTargetParameter {
    TapTargetConfiguration {
        tap_target_configuration: Vec<TapTarget>,
    },
}
/// Meta requires both; it gives no length limit for either.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct TapTarget {
    pub url: String,
    pub title: String,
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
    /// A catalog product: single-product headers and product card headers.
    Product {
        product: ProductReference,
    },
}
/// Meta requires both identifiers; the catalog must be the one linked to the account.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProductReference {
    pub product_retailer_id: String,
    pub catalog_id: String,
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
    #[serde(alias = "FLOW")]
    Flow,
    #[serde(alias = "VOICE_CALL")]
    VoiceCall,
    #[serde(alias = "CATALOG")]
    Catalog,
    #[serde(alias = "MPM")]
    Mpm,
    #[serde(alias = "BOOKING_STATUS")]
    BookingStatus,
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
    /// A Flow button's token and first-screen data, or a catalog or multi-product
    /// button's products.
    Action {
        action: ActionParameters,
    },
    /// A call button's lifetime, overriding the template's.
    TtlMinutes {
        ttl_minutes: i64,
    },
}
/// Meta: a Flow button's `flow_token` (default "unused") and `flow_action_data`; a
/// catalog button's `thumbnail_product_retailer_id`; a multi-product button's thumbnail
/// and `sections`. Each button checks that it got only its own fields.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionParameters {
    #[serde(default)]
    booking_status: Option<Box<booking::Request>>,
    #[serde(default)]
    flow_token: Option<String>,
    #[serde(default)]
    flow_action_data: Option<serde_json::Value>,
    #[serde(default)]
    thumbnail_product_retailer_id: Option<String>,
    #[serde(default)]
    sections: Option<Vec<crate::interactive::ProductSection>>,
}
/// Meta's examples give the zero-based index as both `"0"` and `1`.
fn button_index<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<usize>, D::Error> {
    match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Number(number) => number.as_u64().and_then(|n| usize::try_from(n).ok()),
        serde_json::Value::String(text) => text.parse().ok(),
        _ => None,
    }
    .map(Some)
    .ok_or_else(|| serde::de::Error::custom("Button index must be a non-negative integer."))
}
struct SentButton {
    sub_type: ButtonSubType,
    index: Option<usize>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limited_time_offer: Option<RenderedOffer>,
    /// Turns the message into a tappable link with a custom title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tap_target_configuration: Option<Vec<TapTarget>>,
    /// The user may grant or decline permission to call, as with the interactive message.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub call_permission_request: bool,
    /// The Flow a FLOW button opens, frozen at acceptance like a Flow message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<Box<crate::flows::messaging::Sent>>,
    /// Media or product cards, in `card_index` order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carousel: Option<Vec<RenderedCard>>,
}
/// A carousel card as delivered.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RenderedCard {
    pub card_index: usize,
    pub header: HeaderAttachment,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<RenderedButton>,
}
/// A limited-time offer's heading and, when sent, its code's expiration.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct RenderedOffer {
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_expiration: bool,
    pub expiration_time_ms: i64,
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
    Media {
        media: SentMedia,
    },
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
    Product {
        product: ProductReference,
    },
}
/// A button as delivered; a quick reply keeps the payload its tap reports.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum RenderedButton {
    BookingStatus {
        text: String,
        booking: Box<booking::Details>,
    },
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
    /// Opens the message's Flow.
    Flow {
        text: String,
    },
    /// Calls the business until `ttl_minutes` after delivery; a tap reports `payload`
    /// as the call's `cta_payload`.
    VoiceCall {
        text: String,
        ttl_minutes: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        payload: Option<String>,
    },
    /// Shares the user's phone number.
    RequestContactInfo,
    /// Opens the catalog, showing the chosen product, else the catalog's first one.
    Catalog {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thumbnail_product_retailer_id: Option<String>,
    },
    /// Opens the listed products.
    Mpm {
        text: String,
        thumbnail_product_retailer_id: String,
        sections: Vec<crate::interactive::ProductSection>,
    },
    /// Opens the product of the header or card.
    Spm {
        text: String,
    },
}
/// Meta: a call button lasts 10080 minutes (7 days) unless the send overrides it.
pub(crate) const VOICE_CALL_DEFAULT_TTL_MINUTES: u32 = 10_080;
/// Meta: a sent call button's `ttl_minutes` is 1 to 43200.
const VOICE_CALL_SEND_TTL: std::ops::RangeInclusive<i64> = 1..=43_200;
/// Meta: a call button's `payload` holds at most 512 characters.
const VOICE_CALL_PAYLOAD_LIMIT: usize = 512;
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
        let mut sent = split(self.components)?;
        let mut rendered = RenderedTemplate::of(template);
        let mut body = None;
        let mut has_header = false;
        let mut header_format = None;
        for component in &template.components {
            match component {
                Component::Header { format, text, .. } => {
                    has_header = true;
                    header_format = Some(*format);
                    let parameters = sent.header.as_deref().unwrap_or_default();
                    if *format == HeaderFormat::Text {
                        rendered.header = Some(render(
                            text.as_deref().unwrap_or_default(),
                            template.parameter_format,
                            &text_parameters(parameters)?,
                            60,
                            "Header parameter count must match its template variables.",
                        )?);
                    } else {
                        rendered.header_attachment =
                            Some(attachment(*format, parameters, db, phone)?);
                    }
                }
                Component::Body { text, .. } => {
                    body = Some(render(
                        text,
                        template.parameter_format,
                        sent.body.as_deref().unwrap_or_default(),
                        1024,
                        "Body parameter count must match its template variables.",
                    )?);
                }
                Component::Footer { text } => rendered.footer = Some(text.clone()),
                Component::Buttons { buttons: defined } => {
                    let (buttons, flow) =
                        render_buttons(template, defined, &sent.buttons, db, phone)?;
                    rendered.buttons = buttons;
                    rendered.flow = flow.map(Box::new);
                }
                Component::CallPermissionRequest {} => rendered.call_permission_request = true,
                Component::LimitedTimeOffer { limited_time_offer } => {
                    rendered.limited_time_offer =
                        Some(offer(limited_time_offer, sent.offer.as_deref())?);
                }
                Component::Carousel { cards } => {
                    rendered.carousel = Some(catalog::cards(
                        template,
                        cards,
                        sent.carousel.take(),
                        db,
                        phone,
                    )?);
                }
            }
        }
        finish(&mut rendered, sent, has_header, header_format)?;
        catalog::check_catalog(db, phone, &rendered)?;
        let body = body.ok_or(SendError::Unavailable)?;
        Ok(MessageContent::Template {
            body,
            template: Box::new(rendered),
        })
    }
}

/// Checks send components the template has no place for, and applies a tap target.
fn finish(
    rendered: &mut RenderedTemplate,
    sent: Split,
    has_header: bool,
    header_format: Option<HeaderFormat>,
) -> Result<(), EngineError> {
    if rendered.buttons.is_empty() && !sent.buttons.is_empty() {
        return Err(SendError::ParameterFormat("This template has no buttons.").into());
    }
    if !has_header && sent.header.is_some() {
        return Err(SendError::ParameterFormat("This template has no header component.").into());
    }
    if sent.carousel.is_some() {
        return Err(SendError::ParameterFormat("This template has no carousel component.").into());
    }
    if rendered.limited_time_offer.is_none() && sent.offer.is_some() {
        return Err(SendError::ParameterFormat(
            "This template has no limited_time_offer component.",
        )
        .into());
    }
    if let Some(parameters) = sent.tap_target {
        // Meta: tap targets work with image, text and header-less templates.
        if header_format
            .is_some_and(|format| !matches!(format, HeaderFormat::Text | HeaderFormat::Image))
        {
            return Err(SendError::ParameterFormat(
                "tap_target_configuration works only with image, text and header-less templates.",
            )
            .into());
        }
        rendered.tap_target_configuration = Some(tap_targets(parameters)?);
    }
    Ok(())
}

impl RenderedTemplate {
    /// Media links to download before sending: the header's and each card header's.
    pub(crate) fn header_links(&self) -> Vec<(MediaKind, String)> {
        self.header_attachment
            .iter()
            .chain(self.carousel.iter().flatten().map(|card| &card.header))
            .filter_map(|header| match header {
                HeaderAttachment::Link { kind, link, .. } => Some((*kind, link.clone())),
                _ => None,
            })
            .collect()
    }
    /// The template's identity with nothing rendered yet.
    fn of(template: &crate::templates::Template) -> Self {
        Self {
            id: template.id.clone(),
            name: template.name.clone(),
            language: template.language.clone(),
            category: template.category,
            header: None,
            header_attachment: None,
            footer: None,
            buttons: Vec::new(),
            message_send_ttl_seconds: template.message_send_ttl_seconds,
            limited_time_offer: None,
            tap_target_configuration: None,
            call_permission_request: false,
            flow: None,
            carousel: None,
        }
    }
}

/// Meta requires the offer's expiration when sending, as a UNIX time in milliseconds.
fn offer(
    defined: &palomar_domain::templates::components::LimitedTimeOffer,
    parameters: Option<&[OfferParameter]>,
) -> Result<RenderedOffer, EngineError> {
    match parameters {
        Some(
            [
                OfferParameter::LimitedTimeOffer {
                    limited_time_offer: OfferExpiration { expiration_time_ms },
                },
            ],
        ) if *expiration_time_ms > 0 => Ok(RenderedOffer {
            text: defined.text.clone(),
            has_expiration: defined.expires(),
            expiration_time_ms: *expiration_time_ms,
        }),
        None => Err(SendError::ParameterCount(
            "A limited-time offer template requires its limited_time_offer expiration_time_ms when sending.",
        )
        .into()),
        Some(_) => Err(SendError::ParameterFormat(
            "limited_time_offer takes one parameter with a positive expiration_time_ms.",
        )
        .into()),
    }
}

/// Meta requires a `url` and a `title` in each entry and documents no other limit.
fn tap_targets(parameters: Vec<TapTargetParameter>) -> Result<Vec<TapTarget>, EngineError> {
    const SHAPE: &str = "tap_target_configuration takes one parameter listing entries with an http or https url and a title.";
    let mut parameters = parameters.into_iter();
    let (
        Some(TapTargetParameter::TapTargetConfiguration {
            tap_target_configuration: targets,
        }),
        None,
    ) = (parameters.next(), parameters.next())
    else {
        return Err(SendError::ParameterFormat(SHAPE).into());
    };
    let valid = |target: &TapTarget| {
        parameter_text(&target.title)
            && target.url.len() <= 2048
            && reqwest::Url::parse(&target.url)
                .is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
    };
    if targets.is_empty() || !targets.iter().all(valid) {
        return Err(SendError::ParameterFormat(SHAPE).into());
    }
    Ok(targets)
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
    let Split {
        header,
        body,
        buttons,
        offer,
        tap_target,
        carousel,
    } = split(components)?;
    if header.is_some() || offer.is_some() || tap_target.is_some() || carousel.is_some() {
        return Err(SendError::ParameterFormat(
            "An authentication template takes only body and url button parameters.",
        )
        .into());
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
                index: Some(0),
                parameters,
            },
        ] if matches!(parameters.as_slice(), [ButtonParameter::Text { text, parameter_name: None }] if text == code) =>
            {}
        _ => return Err(SendError::ParameterFormat(SHAPE).into()),
    }
    let (body, footer, label) = spec.render(&template.language, code);
    Ok(MessageContent::Template {
        body,
        template: Box::new(RenderedTemplate {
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
            ..RenderedTemplate::of(template)
        }),
    })
}

/// Separate the send components by kind, rejecting repeats.
fn split(components: Vec<SendComponent>) -> Result<Split, EngineError> {
    let mut split = Split::default();
    for component in components {
        let repeated = match component {
            SendComponent::Header { parameters } => split.header.replace(parameters).is_some(),
            SendComponent::Body { parameters } => split.body.replace(parameters).is_some(),
            SendComponent::LimitedTimeOffer { parameters } => {
                split.offer.replace(parameters).is_some()
            }
            SendComponent::TapTargetConfiguration { parameters } => {
                split.tap_target.replace(parameters).is_some()
            }
            SendComponent::Carousel { cards } => split.carousel.replace(cards).is_some(),
            SendComponent::Button {
                sub_type,
                index,
                parameters,
            } => {
                // Two buttons without an index both name the template's call button.
                if split.buttons.iter().any(|sent| {
                    sent.index == index && (index.is_some() || sent.sub_type == sub_type)
                }) {
                    return Err(SendError::ParameterFormat(
                        "Each button index may occur only once.",
                    )
                    .into());
                }
                split.buttons.push(SentButton {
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
    Ok(split)
}
#[derive(Default)]
struct Split {
    header: Option<Vec<HeaderParameter>>,
    body: Option<Vec<TextParameter>>,
    buttons: Vec<SentButton>,
    offer: Option<Vec<OfferParameter>>,
    tap_target: Option<Vec<TapTargetParameter>>,
    carousel: Option<Vec<SentCard>>,
}

impl ButtonReply {
    pub(crate) fn parse(params: &crate::params::Params) -> Result<Self, EngineError> {
        let value = params
            .object("button")?
            .ok_or(EngineError::Missing("button is required."))?;
        serde_json::from_value(serde_json::Value::Object(value)).map_err(|_| {
            EngineError::Invalid("Use button with the payload and text of a quick-reply button.")
        })
    }
    /// A tap must answer a delivered template message, or media carousel, offering that
    /// exact quick reply. `WhatsApp` reports a carousel card's quick-reply tap in this same
    /// `button` shape (payload = the button's id, text = its title), observed on a real
    /// number in December 2026; Meta's carousel page documents no reply webhook.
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
                MessageContent::Template { template, .. } => Some(
                    template.buttons.iter()
                        .chain(template.carousel.iter().flatten().flat_map(|card| &card.buttons))
                        .filter_map(|button| match button {
                            RenderedButton::QuickReply { text, payload } => Some((payload.as_str(), text.as_str())),
                            _ => None,
                        }).collect::<Vec<_>>()
                ),
                MessageContent::Rich {
                    rich: crate::rich_messages::RichContent::Interactive(interactive), ..
                } => interactive.carousel_quick_replies(),
                _ => None,
            })
            .ok_or(EngineError::Invalid(
                "A button reply must reference a retained, delivered template message or media carousel in this conversation.",
            ))?;
        if buttons
            .iter()
            .any(|(payload, text)| *text == self.text && *payload == self.payload)
        {
            Ok(())
        } else {
            Err(EngineError::Invalid(
                "The reply does not match a quick-reply button of the referenced message.",
            ))
        }
    }
}

/// Check send-time button components against the template and render every button,
/// with the Flow a FLOW button opens.
fn render_buttons(
    template: &crate::templates::Template,
    defined: &[Button],
    sent: &[SentButton],
    db: &Db,
    phone: &str,
) -> Result<(Vec<RenderedButton>, Option<crate::flows::messaging::Sent>), EngineError> {
    let resolved = resolve_indexes(defined, sent)?;
    let offer = template
        .components
        .iter()
        .any(|component| matches!(component, Component::LimitedTimeOffer { .. }));
    let mut flow = None;
    let buttons = defined
        .iter()
        .enumerate()
        .map(|(index, button)| {
            let parameters = resolved
                .iter()
                .find(|(sent, _)| *sent == index)
                .map(|(_, parameters)| *parameters);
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
                Button::Url { text, url, .. } => RenderedButton::Url {
                    text: text.clone(),
                    url: render(
                        url,
                        template.parameter_format,
                        &url_parameters(parameters.unwrap_or_default())?,
                        2000,
                        "URL button parameter count must match its variable.",
                    )?,
                },
                Button::PhoneNumber { text, phone_number } => RenderedButton::PhoneNumber {
                    text: text.clone(),
                    phone_number: phone_number.clone(),
                },
                Button::CopyCode { .. } => RenderedButton::CopyCode {
                    code: coupon_code(parameters, offer)?,
                },
                Button::Flow { text, .. } => {
                    flow = Some(flow_button(button, parameters, db, phone)?);
                    RenderedButton::Flow { text: text.clone() }
                }
                Button::VoiceCall { text, ttl_minutes } => {
                    let (ttl, payload) = voice_call(parameters.unwrap_or_default())?;
                    RenderedButton::VoiceCall {
                        text: text
                            .clone()
                            .unwrap_or_else(|| template_components::VOICE_CALL_LABEL.into()),
                        ttl_minutes: ttl
                            .or(*ttl_minutes)
                            .unwrap_or(VOICE_CALL_DEFAULT_TTL_MINUTES),
                        payload,
                    }
                }
                Button::RequestContactInfo {} => RenderedButton::RequestContactInfo,
                Button::Catalog { text } => RenderedButton::Catalog {
                    text: text.clone(),
                    thumbnail_product_retailer_id: catalog::thumbnail(parameters)?,
                },
                Button::Mpm { text } => catalog::multi_product(text, parameters)?,
                Button::Spm { text } => RenderedButton::Spm { text: text.clone() },
                Button::BookingStatus { booking_url, booking_management_url, notes } => {
                    booking_button(parameters, booking_url.as_ref(), booking_management_url.as_ref(), notes.as_ref())?
                },
            })
        })
        .collect::<Result<Vec<_>, EngineError>>()?;
    Ok((buttons, flow))
}

/// Each sent button's template index. Meta's call button example gives no index: it
/// names the template's call button.
fn resolve_indexes<'a>(
    defined: &[Button],
    sent: &'a [SentButton],
) -> Result<Vec<(usize, &'a [ButtonParameter])>, EngineError> {
    const MISMATCH: &str = "Each button component needs the index and sub_type of a template button that takes parameters.";
    let mut resolved: Vec<(usize, &[ButtonParameter])> = Vec::with_capacity(sent.len());
    for button in sent {
        let index = button
            .index
            .or_else(|| {
                (button.sub_type == ButtonSubType::VoiceCall).then(|| {
                    defined
                        .iter()
                        .position(|defined| matches!(defined, Button::VoiceCall { .. }))
                })?
            })
            .ok_or(SendError::ParameterFormat(MISMATCH))?;
        let matches = match defined.get(index) {
            Some(Button::QuickReply { .. }) => button.sub_type == ButtonSubType::QuickReply,
            Some(Button::Url { .. }) => button.sub_type == ButtonSubType::Url,
            Some(Button::CopyCode { .. }) => button.sub_type == ButtonSubType::CopyCode,
            Some(Button::Flow { .. }) => button.sub_type == ButtonSubType::Flow,
            Some(Button::VoiceCall { .. }) => button.sub_type == ButtonSubType::VoiceCall,
            Some(Button::Catalog { .. }) => button.sub_type == ButtonSubType::Catalog,
            Some(Button::Mpm { .. }) => button.sub_type == ButtonSubType::Mpm,
            Some(Button::BookingStatus { .. }) => button.sub_type == ButtonSubType::BookingStatus,
            Some(
                Button::PhoneNumber { .. } | Button::RequestContactInfo {} | Button::Spm { .. },
            )
            | None => false,
        };
        if !matches {
            return Err(SendError::ParameterFormat(MISMATCH).into());
        }
        if resolved.iter().any(|(seen, _)| *seen == index) {
            return Err(
                SendError::ParameterFormat("Each button index may occur only once.").into(),
            );
        }
        resolved.push((index, button.parameters.as_slice()));
    }
    Ok(resolved)
}

/// Resolve the mandatory booking action into an immutable details button.
fn booking_button(
    parameters: Option<&[ButtonParameter]>,
    url: Option<&booking::Url>,
    management: Option<&booking::Url>,
    notes: Option<&booking::Notes>,
) -> Result<RenderedButton, EngineError> {
    const SHAPE: &str =
        "A booking_status button requires one action.booking_status with appointment details only.";
    let Some([ButtonParameter::Action { action }]) = parameters else {
        return Err(SendError::ParameterCount(SHAPE).into());
    };
    if action.flow_token.is_some()
        || action.flow_action_data.is_some()
        || action.thumbnail_product_retailer_id.is_some()
        || action.sections.is_some()
    {
        return Err(SendError::ParameterFormat(SHAPE).into());
    }
    let request = action
        .booking_status
        .as_ref()
        .ok_or(SendError::ParameterFormat(SHAPE))?;
    let details = request
        .resolve(url, management, notes)
        .map_err(|error| SendError::ParameterFormat(error.0))?;
    Ok(RenderedButton::BookingStatus {
        text: "View details".into(),
        booking: Box::new(details),
    })
}

/// The Flow a FLOW button opens, with the send's optional `action` parameter.
fn flow_button(
    button: &Button,
    parameters: Option<&[ButtonParameter]>,
    db: &Db,
    phone: &str,
) -> Result<crate::flows::messaging::Sent, EngineError> {
    let Button::Flow {
        text,
        flow_id,
        flow_action,
        navigate_screen,
        ..
    } = button
    else {
        return Err(SendError::Unavailable.into());
    };
    let action = match parameters {
        None => ActionParameters::default(),
        Some([ButtonParameter::Action { action }])
            if action.thumbnail_product_retailer_id.is_none()
                && action.sections.is_none()
                && action.booking_status.is_none() =>
        {
            ActionParameters {
                flow_token: action.flow_token.clone(),
                flow_action_data: action.flow_action_data.clone(),
                ..ActionParameters::default()
            }
        }
        Some(_) => {
            return Err(
                SendError::ParameterFormat("A flow button takes one action parameter.").into(),
            );
        }
    };
    crate::flows::messaging::template_flow(
        db,
        phone,
        &crate::flows::messaging::TemplateFlow {
            flow_id: flow_id.as_deref().unwrap_or_default(),
            cta: text,
            data_exchange: *flow_action
                == Some(palomar_domain::templates::components::FlowAction::DataExchange),
            screen: navigate_screen.as_deref(),
            token: action.flow_token,
            data: action.flow_action_data,
        },
    )
}

fn url_parameters(parameters: &[ButtonParameter]) -> Result<Vec<TextParameter>, EngineError> {
    parameters
        .iter()
        .map(|parameter| match parameter {
            ButtonParameter::Text {
                text,
                parameter_name,
            } => Ok(TextParameter::Text {
                text: text.clone(),
                parameter_name: parameter_name.clone(),
            }),
            _ => Err(SendError::ParameterFormat("A url button takes a text parameter.").into()),
        })
        .collect()
}

/// Meta: a copy code holds at most 20 characters, or 15 in a limited-time offer.
fn coupon_code(parameters: Option<&[ButtonParameter]>, offer: bool) -> Result<String, EngineError> {
    let limit = if offer {
        template_components::OFFER_CODE_LIMIT
    } else {
        20
    };
    match parameters {
        Some([ButtonParameter::CouponCode { coupon_code }])
            if parameter_text(coupon_code) && coupon_code.chars().count() <= limit =>
        {
            Ok(coupon_code.clone())
        }
        Some(_) => Err(SendError::ParameterFormat(
            "A copy_code button takes one coupon_code of 1 to 20 characters, or 15 in a limited-time offer.",
        )
        .into()),
        None => Err(SendError::ParameterCount(
            "A COPY_CODE button requires its coupon_code when sending.",
        )
        .into()),
    }
}

/// A call button's optional `ttl_minutes` (1 to 43200) and `payload` (at most 512
/// characters), each at most once.
fn voice_call(
    parameters: &[ButtonParameter],
) -> Result<(Option<u32>, Option<String>), EngineError> {
    const SHAPE: &str = "A voice_call button takes at most one ttl_minutes of 1 to 43200 and one payload of 1 to 512 characters.";
    let (mut ttl, mut payload) = (None, None);
    for parameter in parameters {
        let repeated = match parameter {
            ButtonParameter::TtlMinutes { ttl_minutes }
                if VOICE_CALL_SEND_TTL.contains(ttl_minutes) =>
            {
                ttl.replace(
                    u32::try_from(*ttl_minutes).map_err(|_| SendError::ParameterFormat(SHAPE))?,
                )
                .is_some()
            }
            ButtonParameter::Payload { payload: value }
                if !value.trim().is_empty()
                    && value.chars().count() <= VOICE_CALL_PAYLOAD_LIMIT
                    && !value.chars().any(char::is_control) =>
            {
                payload.replace(value.clone()).is_some()
            }
            _ => true,
        };
        if repeated {
            return Err(SendError::ParameterFormat(SHAPE).into());
        }
    }
    Ok((ttl, payload))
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
            "A media, location or product header requires exactly one parameter.",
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
        (HeaderFormat::Product, HeaderParameter::Media(HeaderMedia::Product { product })) => {
            if !parameter_text(&product.product_retailer_id) || !parameter_text(&product.catalog_id)
            {
                return Err(SendError::ParameterFormat(
                    "A product header needs product_retailer_id and catalog_id.",
                )
                .into());
            }
            return Ok(HeaderAttachment::Product {
                product: product.clone(),
            });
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
