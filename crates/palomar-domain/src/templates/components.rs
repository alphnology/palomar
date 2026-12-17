//! A typed text component subset rejects unsupported formats instead of preserving opaque JSON.
//! Placeholders are parsed once; no regex, recursion, or arbitrary expressions.

use crate::validation::ValidationError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub mod booking;
mod catalog;
pub use catalog::CARD_BODY_LIMIT;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
/// Meta's examples spell component types in either case; storage is uppercase.
pub enum Component {
    /// Only `TEXT` headers have text; media headers carry an upload handle example.
    #[serde(alias = "header")]
    Header {
        format: HeaderFormat,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        example: Option<HeaderExample>,
    },
    #[serde(alias = "body")]
    Body {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        example: Option<BodyExample>,
    },
    #[serde(alias = "footer")]
    Footer { text: String },
    #[serde(alias = "buttons")]
    Buttons { buttons: Vec<Button> },
    /// Asks the user for permission to call; Meta spells the type in lowercase.
    #[serde(rename = "call_permission_request", alias = "CALL_PERMISSION_REQUEST")]
    CallPermissionRequest {},
    /// The offer heading of a limited-time offer template.
    #[serde(rename = "limited_time_offer", alias = "LIMITED_TIME_OFFER")]
    LimitedTimeOffer {
        limited_time_offer: LimitedTimeOffer,
    },
    /// Media or product cards shown side by side under the body.
    #[serde(alias = "carousel")]
    Carousel { cards: Vec<Card> },
}
/// A carousel card: a header, an optional body (media cards only) and buttons.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub components: Vec<Component>,
}
/// Meta: `text` of at most 16 characters; `has_expiration` shows the expiration timer.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LimitedTimeOffer {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_expiration: Option<bool>,
}
impl LimitedTimeOffer {
    #[must_use]
    pub fn expires(&self) -> bool {
        self.has_expiration == Some(true)
    }
}
/// Template buttons Meta documents for utility and marketing templates.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
pub enum Button {
    #[serde(alias = "quick_reply")]
    QuickReply { text: String },
    /// `example` holds the one sample value required when `url` ends in a variable.
    #[serde(alias = "url")]
    Url {
        text: String,
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        example: Option<Vec<String>>,
    },
    #[serde(alias = "phone_number")]
    PhoneNumber { text: String, phone_number: String },
    /// The code to copy is supplied when sending; `example` is its sample.
    #[serde(alias = "copy_code")]
    CopyCode { example: String },
    /// Opens a Flow. Creation takes exactly one of `flow_id`, `flow_name` or
    /// `flow_json`; the stored template keeps only the resolved `flow_id`.
    #[serde(alias = "flow")]
    Flow {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        flow_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        flow_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        flow_json: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        flow_action: Option<FlowAction>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        navigate_screen: Option<String>,
    },
    /// Calls the business; Meta's label defaults to "Call Now".
    #[serde(alias = "voice_call")]
    VoiceCall {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ttl_minutes: Option<u32>,
    },
    /// Shares the user's phone number; Meta documents no label or other field.
    #[serde(alias = "request_contact_info")]
    RequestContactInfo {},
    /// Opens the business's catalog; the send may pick the thumbnail product.
    #[serde(alias = "catalog")]
    Catalog { text: String },
    /// Opens the products the send lists in sections.
    #[serde(alias = "mpm")]
    Mpm { text: String },
    /// Opens the product of a PRODUCT header or product card.
    #[serde(alias = "spm")]
    Spm { text: String },
    #[serde(alias = "booking_status")]
    BookingStatus {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        booking_url: Option<booking::Url>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        booking_management_url: Option<booking::Url>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        notes: Option<booking::Notes>,
    },
}
/// Meta's Flow button actions; `navigate` is the default.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FlowAction {
    #[default]
    Navigate,
    DataExchange,
}
/// Meta's default label for a call button.
pub const VOICE_CALL_LABEL: &str = "Call Now";
/// Meta: a call button's creation `ttl_minutes` is 1440 (1 day) to 43200 (30 days).
pub const VOICE_CALL_TTL_MINUTES: std::ops::RangeInclusive<u32> = 1440..=43_200;
/// Meta: limited-time offer bodies hold at most 600 characters.
pub const OFFER_BODY_LIMIT: usize = 600;
/// Meta: an offer's code holds at most 15 characters.
pub const OFFER_CODE_LIMIT: usize = 15;
impl Button {
    #[must_use]
    pub const fn is_quick_reply(&self) -> bool {
        matches!(self, Self::QuickReply { .. })
    }
    /// Catalog, multi-product and single-product buttons open the business's catalog.
    #[must_use]
    pub const fn opens_catalog(&self) -> bool {
        matches!(
            self,
            Self::Catalog { .. } | Self::Mpm { .. } | Self::Spm { .. }
        )
    }
}
/// Header formats Meta documents for utility and marketing templates. `GIF` is
/// limited to the Marketing Messages API and is not accepted.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HeaderFormat {
    #[serde(alias = "text")]
    Text,
    #[serde(alias = "image")]
    Image,
    #[serde(alias = "video")]
    Video,
    #[serde(alias = "document")]
    Document,
    #[serde(alias = "location")]
    Location,
    /// A catalog product chosen when sending: single-product templates and product cards.
    #[serde(alias = "product")]
    Product,
}
/// Meta's template `parameter_format`; omitted means positional.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ParameterFormat {
    #[default]
    Positional,
    Named,
}
/// Exactly one field is set, matching the template's parameter format.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HeaderExample {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_text: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_text_named_params: Option<Vec<NamedExample>>,
    /// One Resumable Upload API handle, for media headers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_handle: Option<Vec<String>>,
}
/// Exactly one field is set, matching the template's parameter format.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BodyExample {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_text: Option<Vec<Vec<String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_text_named_params: Option<Vec<NamedExample>>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NamedExample {
    pub param_name: String,
    pub example: String,
}

/// Validate the supported text-template component set.
///
/// # Errors
/// Rejects unsupported, duplicate, missing, oversized, or malformed components/examples.
pub fn validate(format: ParameterFormat, components: &[Component]) -> Result<(), ValidationError> {
    if !(1..=5).contains(&components.len()) {
        return Err(invalid(
            "Supply one BODY, optionally a HEADER, FOOTER, and BUTTONS.",
        ));
    }
    let offer = components
        .iter()
        .any(|c| matches!(c, Component::LimitedTimeOffer { .. }));
    let body_limit = if offer {
        OFFER_BODY_LIMIT
    } else if catalog::single_product(components) {
        catalog::SINGLE_PRODUCT_BODY_LIMIT
    } else {
        1024
    };
    let mut seen = BTreeSet::new();
    for component in components {
        let (kind, text, limit, max_params) = match component {
            Component::Carousel { cards } => {
                if !seen.insert("CAROUSEL") {
                    return Err(invalid("Each template component type may occur only once."));
                }
                catalog::validate_cards(format, cards)?;
                continue;
            }
            Component::Buttons { buttons } => {
                if !seen.insert("BUTTONS") {
                    return Err(invalid("Each template component type may occur only once."));
                }
                validate_buttons(format, buttons, offer)?;
                continue;
            }
            Component::CallPermissionRequest {} => {
                if !seen.insert("CALL_PERMISSION_REQUEST") {
                    return Err(invalid("Each template component type may occur only once."));
                }
                continue;
            }
            Component::LimitedTimeOffer { limited_time_offer } => {
                if !seen.insert("LIMITED_TIME_OFFER") {
                    return Err(invalid("Each template component type may occur only once."));
                }
                if !bounded(&limited_time_offer.text, 16) {
                    return Err(invalid(
                        "limited_time_offer.text contains 1 to 16 characters.",
                    ));
                }
                continue;
            }
            Component::Header {
                format,
                text,
                example,
            } if *format != HeaderFormat::Text => {
                if !seen.insert("HEADER") {
                    return Err(invalid("Each template component type may occur only once."));
                }
                media_header(*format, text.as_deref(), example.as_ref())?;
                continue;
            }
            Component::Header { text, .. } => (
                "HEADER",
                text.as_ref()
                    .ok_or(invalid("A TEXT header requires text."))?,
                60,
                1,
            ),
            Component::Body { text, .. } => ("BODY", text, body_limit, 10),
            Component::Footer { text } => ("FOOTER", text, 60, 0),
        };
        if !seen.insert(kind) {
            return Err(invalid("Each template component type may occur only once."));
        }
        checked_text(text, limit)?;
        let variables = variables(text, format, max_params)?;
        match component {
            Component::Header { example, .. } => {
                header_examples(format, &variables, example.as_ref())?;
            }
            Component::Body { example, .. } => {
                body_examples(format, &variables, example.as_ref())?;
            }
            Component::Footer { .. }
            | Component::Buttons { .. }
            | Component::CallPermissionRequest {}
            | Component::LimitedTimeOffer { .. }
            | Component::Carousel { .. } => {}
        }
    }
    if !seen.contains("BODY") {
        return Err(invalid("A BODY component is required."));
    }
    combinations(components, &seen, offer)?;
    catalog::combinations(components, &seen)?;
    booking::combinations(components)
}

/// Component text is not blank, fits its limit, and holds no control characters other
/// than line breaks and tabs.
fn checked_text(text: &str, limit: usize) -> Result<(), ValidationError> {
    if text.trim().is_empty()
        || text.chars().count() > limit
        || text
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t'))
    {
        return Err(invalid(
            "Component text is empty, exceeds its limit, or contains control characters.",
        ));
    }
    Ok(())
}

/// Rules for components that limit what else a template may contain.
fn combinations(
    components: &[Component],
    seen: &BTreeSet<&str>,
    offer: bool,
) -> Result<(), ValidationError> {
    // Meta: a call permission request "cannot be combined with other interactive
    // components"; its examples add only a header and a footer.
    if seen.contains("CALL_PERMISSION_REQUEST")
        && (seen.contains("BUTTONS") || seen.contains("LIMITED_TIME_OFFER"))
    {
        return Err(invalid(
            "A call_permission_request cannot be combined with buttons or other interactive components.",
        ));
    }
    if offer {
        let media_header = components.iter().all(|component| {
            !matches!(component, Component::Header { format, .. }
                if !matches!(format, HeaderFormat::Image | HeaderFormat::Video))
        });
        if seen.contains("FOOTER") || !media_header {
            return Err(invalid(
                "A limited-time offer template takes no footer and only an IMAGE or VIDEO header.",
            ));
        }
    }
    Ok(())
}

/// Category rules for components Meta limits to some categories: limited-time offers
/// are MARKETING only; call permission requests and contact-info buttons are
/// MARKETING or UTILITY, the only categories with free components.
///
/// # Errors
/// Rejects a limited-time offer outside MARKETING.
pub fn validate_category(
    category: super::Category,
    components: &[Component],
) -> Result<(), ValidationError> {
    let offer = components
        .iter()
        .any(|component| matches!(component, Component::LimitedTimeOffer { .. }));
    if offer && category != super::Category::Marketing {
        return Err(invalid("Limited-time offer templates must be MARKETING."));
    }
    if catalog::uses_catalog(components) && category != super::Category::Marketing {
        return Err(invalid(
            "Catalog, product and carousel templates must be MARKETING.",
        ));
    }
    if booking::present(components) && category != super::Category::Utility {
        return Err(invalid("Booking appointment templates must be UTILITY."));
    }
    Ok(())
}

/// Whether every Flow button names a stored Flow by ID only, as templates keep them.
#[must_use]
pub fn flows_resolved(components: &[Component]) -> bool {
    flow_buttons(components).all(|button| {
        matches!(
            button,
            Button::Flow {
                flow_id: Some(_),
                flow_name: None,
                flow_json: None,
                ..
            }
        )
    })
}

/// The template's Flow buttons, in order.
pub fn flow_buttons(components: &[Component]) -> impl Iterator<Item = &Button> {
    components
        .iter()
        .filter_map(|component| match component {
            Component::Buttons { buttons } => Some(buttons.iter()),
            _ => None,
        })
        .flatten()
        .filter(|button| matches!(button, Button::Flow { .. }))
}

/// Meta's limits: 10 buttons, at most two URL, one phone-number and one copy-code
/// button, with quick replies grouped before or after all other buttons. Meta gives
/// no per-type limit for Flow, voice call or contact information buttons.
fn validate_buttons(
    format: ParameterFormat,
    buttons: &[Button],
    offer: bool,
) -> Result<(), ValidationError> {
    let count = |kind: fn(&Button) -> bool| buttons.iter().filter(|button| kind(button)).count();
    if buttons.len() != 1
        && buttons
            .iter()
            .any(|button| matches!(button, Button::BookingStatus { .. }))
    {
        return Err(invalid(
            "BOOKING_STATUS must be the template's only button; its label is View details.",
        ));
    }
    if buttons.len() > 1 && buttons.iter().any(Button::opens_catalog) {
        return Err(invalid(
            "A CATALOG, MPM or SPM button must be the template's only button.",
        ));
    }
    if !(1..=10).contains(&buttons.len())
        || count(|button| matches!(button, Button::Url { .. })) > 2
        || count(|button| matches!(button, Button::PhoneNumber { .. })) > 1
        || count(|button| matches!(button, Button::CopyCode { .. })) > 1
    {
        return Err(invalid(
            "Supply 1 to 10 buttons with at most two URL, one PHONE_NUMBER, and one COPY_CODE button.",
        ));
    }
    // Meta documents no FLOW button limit; a message keeps one frozen Flow in Palomar.
    if count(|button| matches!(button, Button::Flow { .. })) > 1 {
        return Err(invalid("Palomar supports one FLOW button per template."));
    }
    if buttons
        .windows(2)
        .filter(|pair| pair[0].is_quick_reply() != pair[1].is_quick_reply())
        .count()
        > 1
    {
        return Err(invalid(
            "Group QUICK_REPLY buttons together, before or after the other buttons.",
        ));
    }
    buttons
        .iter()
        .try_for_each(|button| validate_button(format, button, offer))
}

fn validate_button(
    format: ParameterFormat,
    button: &Button,
    offer: bool,
) -> Result<(), ValidationError> {
    match button {
        Button::QuickReply { text }
        | Button::Catalog { text }
        | Button::Mpm { text }
        | Button::Spm { text } => label(text)?,
        Button::Url { text, url, example } => {
            label(text)?;
            if !bounded(url, 2000) || url.chars().any(char::is_whitespace) {
                return Err(invalid(
                    "A button URL contains 1 to 2000 characters without spaces.",
                ));
            }
            let variables = variables(url, format, 1)?;
            if !variables.is_empty() && !url.ends_with("}}") {
                return Err(invalid(
                    "A URL button variable must be at the end of the URL.",
                ));
            }
            match (variables.len(), example) {
                (0, None) => {}
                (1, Some(values)) if values.len() == 1 && bounded(&values[0], 2000) => {}
                _ => {
                    return Err(invalid(
                        "A URL ending in a variable requires one example value; a fixed URL takes none.",
                    ));
                }
            }
        }
        Button::PhoneNumber { text, phone_number } => {
            label(text)?;
            if !bounded(phone_number, 20) || phone_number.chars().any(char::is_whitespace) {
                return Err(invalid(
                    "A button phone number contains 1 to 20 characters without spaces.",
                ));
            }
        }
        Button::CopyCode { example } => {
            if !bounded(example, if offer { OFFER_CODE_LIMIT } else { 20 }) {
                return Err(invalid(
                    "A COPY_CODE example contains 1 to 20 characters, or 15 in a limited-time offer.",
                ));
            }
        }
        Button::Flow {
            text,
            flow_id,
            flow_name,
            flow_json,
            navigate_screen,
            ..
        } => {
            label(text)?;
            let sources = [flow_id, flow_name, flow_json]
                .iter()
                .filter(|source| source.is_some())
                .count();
            if sources != 1
                || flow_id.as_deref().is_some_and(|id| !bounded(id, 64))
                || flow_name.as_deref().is_some_and(|name| !bounded(name, 200))
                || flow_json
                    .as_deref()
                    .is_some_and(|json| json.trim().is_empty())
            {
                return Err(invalid(
                    "A FLOW button takes exactly one of flow_id, flow_name or flow_json.",
                ));
            }
            if navigate_screen
                .as_deref()
                .is_some_and(|screen| !bounded(screen, 200))
            {
                return Err(invalid("navigate_screen must name a Flow screen."));
            }
        }
        Button::VoiceCall { text, ttl_minutes } => {
            if text.as_deref().is_some_and(|text| !bounded(text, 20))
                || ttl_minutes.is_some_and(|ttl| !VOICE_CALL_TTL_MINUTES.contains(&ttl))
            {
                return Err(invalid(
                    "A VOICE_CALL button's text holds at most 20 characters and its ttl_minutes is 1440 to 43200.",
                ));
            }
        }
        Button::RequestContactInfo {} => {}
        Button::BookingStatus {
            booking_url,
            booking_management_url,
            notes,
        } => {
            booking::validate_options(
                booking_url.as_ref(),
                booking_management_url.as_ref(),
                notes.as_ref(),
            )?;
        }
    }
    Ok(())
}

fn label(text: &str) -> Result<(), ValidationError> {
    if bounded(text, 25) {
        Ok(())
    } else {
        Err(invalid("Button labels contain 1 to 25 characters."))
    }
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

/// Media headers take one upload handle and no text; location headers take neither.
fn media_header(
    format: HeaderFormat,
    text: Option<&str>,
    example: Option<&HeaderExample>,
) -> Result<(), ValidationError> {
    if text.is_some() {
        return Err(invalid("Only TEXT headers have text."));
    }
    let handle = example.map(|example| {
        (
            example.header_handle.as_deref(),
            example.header_text.is_none() && example.header_text_named_params.is_none(),
        )
    });
    match (format, handle) {
        (HeaderFormat::Location | HeaderFormat::Product, None) => Ok(()),
        (HeaderFormat::Product, Some(_)) => Err(invalid("PRODUCT headers take no example.")),
        (
            HeaderFormat::Image | HeaderFormat::Video | HeaderFormat::Document,
            Some((Some([handle]), true)),
        ) if !handle.trim().is_empty() && handle.len() <= 512 => Ok(()),
        (HeaderFormat::Location, Some(_)) => Err(invalid("LOCATION headers take no example.")),
        _ => Err(invalid(
            "IMAGE, VIDEO, and DOCUMENT headers require example.header_handle with one upload handle.",
        )),
    }
}

/// Upload handles media headers were created with, including carousel card headers,
/// for checking against stored uploads.
#[must_use]
pub fn header_handles(components: &[Component]) -> Vec<(HeaderFormat, &str)> {
    components
        .iter()
        .flat_map(|component| match component {
            Component::Carousel { cards } => cards
                .iter()
                .flat_map(|card| header_handles(&card.components))
                .collect(),
            Component::Header {
                format,
                example:
                    Some(HeaderExample {
                        header_handle: Some(handles),
                        ..
                    }),
                ..
            } => handles
                .first()
                .map(|handle| (*format, handle.as_str()))
                .into_iter()
                .collect(),
            _ => Vec::new(),
        })
        .collect()
}

fn header_examples(
    format: ParameterFormat,
    variables: &[String],
    example: Option<&HeaderExample>,
) -> Result<(), ValidationError> {
    let Some(example) = example else {
        return if variables.is_empty() {
            Ok(())
        } else {
            Err(invalid("A variable header requires an example."))
        };
    };
    match (
        format,
        &example.header_text,
        &example.header_text_named_params,
    ) {
        (ParameterFormat::Positional, Some(values), None) if example.header_handle.is_none() => {
            positional_examples(values, variables.len())
        }
        (ParameterFormat::Named, None, Some(values)) if example.header_handle.is_none() => {
            named_examples(values, variables)
        }
        _ => Err(invalid(
            "Header examples use header_text for POSITIONAL and header_text_named_params for NAMED templates.",
        )),
    }
}

fn body_examples(
    format: ParameterFormat,
    variables: &[String],
    example: Option<&BodyExample>,
) -> Result<(), ValidationError> {
    let Some(example) = example else {
        return if variables.is_empty() {
            Ok(())
        } else {
            Err(invalid("A variable body requires an example."))
        };
    };
    match (format, &example.body_text, &example.body_text_named_params) {
        (ParameterFormat::Positional, Some(rows), None) => {
            if !(1..=10).contains(&rows.len()) {
                return Err(invalid("Supply 1 to 10 body example rows."));
            }
            rows.iter()
                .try_for_each(|row| positional_examples(row, variables.len()))
        }
        (ParameterFormat::Named, None, Some(values)) => named_examples(values, variables),
        _ => Err(invalid(
            "Body examples use body_text for POSITIONAL and body_text_named_params for NAMED templates.",
        )),
    }
}

fn positional_examples(values: &[String], count: usize) -> Result<(), ValidationError> {
    if count == 0 || values.len() != count || !values.iter().all(|value| example_value(value)) {
        return Err(invalid(
            "Example values must match the variable count and contain 1 to 256 characters.",
        ));
    }
    Ok(())
}

/// Named examples may appear in any order but must name each variable exactly once.
fn named_examples(values: &[NamedExample], variables: &[String]) -> Result<(), ValidationError> {
    let names: BTreeSet<_> = values
        .iter()
        .map(|value| value.param_name.as_str())
        .collect();
    if variables.is_empty()
        || names.len() != values.len()
        || names != variables.iter().map(String::as_str).collect()
        || !values.iter().all(|value| example_value(&value.example))
    {
        return Err(invalid(
            "Named examples must name each variable once and contain 1 to 256 characters.",
        ));
    }
    Ok(())
}

fn example_value(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 256 && !value.chars().any(char::is_control)
}

/// List a component's variables in order of first appearance without expanding them:
/// positional texts yield `"1"`..`"n"`, named texts yield their names.
///
/// # Errors
/// Rejects placeholders of the other format, malformed or excessive placeholders,
/// nonconsecutive positions, and repeated names.
pub fn variables(
    text: &str,
    format: ParameterFormat,
    max: usize,
) -> Result<Vec<String>, ValidationError> {
    let malformed = match format {
        ParameterFormat::Positional => "Variables must use numbered {{1}} placeholders.",
        ParameterFormat::Named => {
            "Variables must use named placeholders of lowercase letters and underscores."
        }
    };
    let mut rest = text;
    let mut numbers = BTreeSet::new();
    let mut names: Vec<String> = Vec::new();
    while let Some(index) = rest.find(['{', '}']) {
        rest = &rest[index..];
        let Some((token, tail)) = rest
            .strip_prefix("{{")
            .and_then(|value| value.split_once("}}"))
        else {
            return Err(invalid(malformed));
        };
        match format {
            ParameterFormat::Positional => {
                if token.is_empty()
                    || token.starts_with('0')
                    || !token.bytes().all(|byte| byte.is_ascii_digit())
                {
                    return Err(invalid(malformed));
                }
                let number = token
                    .parse::<usize>()
                    .ok()
                    .filter(|number| (1..=max).contains(number))
                    .ok_or(invalid("Too many variables for this component."))?;
                numbers.insert(number);
            }
            ParameterFormat::Named => {
                if token.is_empty()
                    || !token
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
                {
                    return Err(invalid(malformed));
                }
                if names.iter().any(|name| name == token) {
                    return Err(invalid(
                        "Named variables must be unique within a component.",
                    ));
                }
                if names.len() == max {
                    return Err(invalid("Too many variables for this component."));
                }
                names.push(token.into());
            }
        }
        rest = tail;
    }
    if format == ParameterFormat::Named {
        return Ok(names);
    }
    if numbers.iter().copied().ne(1..=numbers.len()) {
        return Err(invalid(
            "Variable numbers must be consecutive starting at {{1}}.",
        ));
    }
    Ok((1..=numbers.len())
        .map(|number| number.to_string())
        .collect())
}
fn invalid(message: &'static str) -> ValidationError {
    ValidationError(message)
}
