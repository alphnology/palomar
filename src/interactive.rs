//! Button/list choices are immutable snapshots; simulator replies must match a delivered choice.
//! CTA URL, location request, voice call, address, contact request, carousel, product,
//! product list and catalog messages follow Meta's documented subsets: a part a message's
//! page does not show is refused.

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
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum VoiceCallName {
    VoiceCall,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AddressName {
    AddressMessage,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ContactInfoName {
    RequestContactInfo,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CatalogName {
    CatalogMessage,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CatalogParameters {
    pub thumbnail_product_retailer_id: String,
}
/// A multi-product section: a title (required with more than one section) and products.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProductSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub product_items: Vec<ProductItem>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProductItem {
    pub product_retailer_id: String,
}
/// The optional `voice_call` parameters; the app shows `Call Now` and keeps the button
/// for 7 days when they are omitted, so Palomar stores only what was sent.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VoiceCallParameters {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_minutes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<String>,
}
/// The address form's fields, all India-only on Meta's page.
pub(crate) const ADDRESS_FIELDS: [&str; 11] = [
    "name",
    "phone_number",
    "in_pin_code",
    "house_number",
    "floor_number",
    "tower_number",
    "building_name",
    "address",
    "landmark_area",
    "city",
    "state",
];
pub(crate) type AddressValues = std::collections::BTreeMap<String, String>;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SavedAddress {
    pub id: String,
    pub value: AddressValues,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AddressParameters {
    /// Mandatory; Meta answers a missing country with a validation error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<AddressValues>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_addresses: Option<Vec<SavedAddress>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_errors: Option<AddressValues>,
}
/// A carousel card: a media card with a URL or quick-reply buttons, or a catalog product.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Card {
    CtaUrl {
        card_index: u32,
        header: Box<Header>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<Text>,
        action: CardAction,
    },
    Product {
        card_index: u32,
        action: ProductRef,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(crate) enum CardAction {
    Url {
        name: CtaName,
        parameters: CtaParameters,
    },
    QuickReplies {
        buttons: Vec<QuickReplyButton>,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct QuickReplyButton {
    pub r#type: String,
    pub quick_reply: Choice,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProductRef {
    pub product_retailer_id: String,
    pub catalog_id: String,
}
impl Card {
    const fn index(&self) -> u32 {
        match self {
            Self::CtaUrl { card_index, .. } | Self::Product { card_index, .. } => *card_index,
        }
    }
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
    VoiceCall {
        name: VoiceCallName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parameters: Option<VoiceCallParameters>,
    },
    Address {
        name: AddressName,
        parameters: AddressParameters,
    },
    RequestContactInfo {
        name: ContactInfoName,
    },
    Carousel {
        cards: Vec<Card>,
    },
    Product {
        catalog_id: String,
        product_retailer_id: String,
    },
    ProductList {
        catalog_id: String,
        sections: Vec<ProductSection>,
    },
    Catalog {
        name: CatalogName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parameters: Option<CatalogParameters>,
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
    /// A media carousel's quick replies as (id, title), or `None` for any other message.
    pub(crate) fn carousel_quick_replies(&self) -> Option<Vec<(&str, &str)>> {
        let Action::Carousel { cards } = &self.action else {
            return None;
        };
        Some(
            cards
                .iter()
                .filter_map(|card| match card {
                    Card::CtaUrl {
                        action: CardAction::QuickReplies { buttons },
                        ..
                    } => Some(buttons),
                    _ => None,
                })
                .flatten()
                .map(|button| {
                    (
                        button.quick_reply.id.as_str(),
                        button.quick_reply.title.as_str(),
                    )
                })
                .collect(),
        )
    }
    pub fn parse(params: &Params) -> Result<Self, EngineError> {
        let mut value = params
            .object("interactive")?
            .ok_or(EngineError::Missing("interactive is required."))?;
        decode_string_action(&mut value)?;
        let value: Self = serde_json::from_value(serde_json::Value::Object(value)).map_err(|_| EngineError::Invalid("Use a button, list, cta_url, location_request_message, call_permission_request, voice_call, address_message, request_contact_info, carousel, product, product_list, or catalog_message interactive message with a matching action."))?;
        value.validate()?;
        Ok(value)
    }
    fn validate(&self) -> Result<(), EngineError> {
        // Meta's reference makes the body optional for product messages too.
        let optional_body = matches!(self.r#type.as_str(), "call_permission_request" | "product");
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
            Action::CtaUrl { .. }
            | Action::SendLocation { .. }
            | Action::CallPermission { .. }
            | Action::VoiceCall { .. }
            | Action::Address { .. }
            | Action::RequestContactInfo { .. }
            | Action::Carousel { .. }
            | Action::Product { .. }
            | Action::ProductList { .. }
            | Action::Catalog { .. } => false,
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
            ("voice_call", Action::VoiceCall { parameters, .. }) => {
                Some(self.validate_voice_call(parameters.as_ref()))
            }
            ("address_message", Action::Address { parameters, .. }) => {
                Some(validate_address(parameters))
            }
            // Meta's sample has only a body and the fixed action; the button is not
            // customizable.
            ("request_contact_info", Action::RequestContactInfo { .. }) => {
                Some(if self.header.is_none() && self.footer.is_none() {
                    Ok(())
                } else {
                    Err(EngineError::Invalid(
                        "A request_contact_info message has only a body and the request_contact_info action.",
                    ))
                })
            }
            ("carousel", Action::Carousel { cards }) => Some(self.validate_carousel(cards)),
            ("product", Action::Product { .. }) => Some(self.validate_product()),
            (
                "product_list",
                Action::ProductList {
                    catalog_id,
                    sections,
                },
            ) => Some(self.validate_product_list(catalog_id, sections)),
            ("catalog_message", Action::Catalog { parameters, .. }) => {
                Some(self.validate_catalog(parameters.as_ref()))
            }
            (
                "cta_url"
                | "location_request_message"
                | "call_permission_request"
                | "voice_call"
                | "address_message"
                | "request_contact_info"
                | "carousel"
                | "product"
                | "product_list"
                | "catalog_message",
                _,
            ) => Some(Err(EngineError::Invalid(
                "cta_url, location_request_message, call_permission_request, voice_call, address_message, request_contact_info, and catalog_message need the action of the same name (send_location for location requests); carousel needs cards, product needs catalog_id and product_retailer_id, and product_list needs catalog_id and sections.",
            ))),
            _ => None,
        }
    }
    /// Meta's Calling page shows a body and the `voice_call` action only. An out-of-range
    /// `ttl_minutes` is HTTP 400 code 100, as the Direct Send page documents for the same
    /// button.
    fn validate_voice_call(
        &self,
        parameters: Option<&VoiceCallParameters>,
    ) -> Result<(), EngineError> {
        if self.header.is_some() || self.footer.is_some() {
            return Err(EngineError::Invalid(
                "A voice_call message has only a body and the voice_call action.",
            ));
        }
        let parameters = parameters.cloned().unwrap_or_default();
        if parameters
            .ttl_minutes
            .is_some_and(|ttl| !(1..=43_200).contains(&ttl))
        {
            return Err(EngineError::Parameter(
                "ttl_minutes must be between 1 and 43200.",
            ));
        }
        if parameters
            .display_text
            .as_deref()
            .is_some_and(|text| !label(text, 20))
            || parameters
                .payload
                .as_deref()
                .is_some_and(|payload| payload.chars().count() > 512)
        {
            return Err(EngineError::Invalid(
                "voice_call display_text takes 1–20 characters and payload at most 512.",
            ));
        }
        Ok(())
    }
    /// Message body required, no message header or footer, 2–10 cards with unique
    /// indexes 0–9, and one card kind per message (each Meta page shows only its own).
    fn validate_carousel(&self, cards: &[Card]) -> Result<(), EngineError> {
        let mut indexes = BTreeSet::new();
        let shape = (2..=10).contains(&cards.len())
            && cards
                .iter()
                .all(|card| card.index() <= 9 && indexes.insert(card.index()));
        if self.header.is_some() || self.footer.is_some() || !shape {
            return Err(EngineError::Invalid(
                "A carousel has a body and 2–10 cards with unique card_index values 0–9, and no header or footer.",
            ));
        }
        match &cards[0] {
            Card::Product { action, .. } => {
                let same = cards.iter().all(|card| {
                    matches!(card, Card::Product { action: product, .. }
                        if !product.product_retailer_id.trim().is_empty()
                            && product.catalog_id == action.catalog_id)
                });
                if !same || action.catalog_id.trim().is_empty() {
                    return Err(EngineError::Invalid(
                        "Product cards need a product_retailer_id and the same catalog_id on every card.",
                    ));
                }
            }
            Card::CtaUrl { action: first, .. } => {
                let kind = |action: &CardAction| match action {
                    CardAction::Url { .. } => None,
                    CardAction::QuickReplies { buttons } => Some(buttons.len()),
                };
                let valid = cards.iter().all(|card| match card {
                    Card::CtaUrl {
                        header,
                        body,
                        action,
                        ..
                    } => {
                        kind(action) == kind(first)
                            && card_header(header)
                            && body.as_ref().is_none_or(|body| card_body(&body.text))
                            && card_action(action)
                    }
                    Card::Product { .. } => false,
                });
                if !valid {
                    return Err(EngineError::Invalid(
                        "Media cards need an image or video header link, an optional body of up to 160 characters and 2 line breaks, and one URL button or the same number of quick-reply buttons on every card.",
                    ));
                }
            }
        }
        Ok(())
    }
    /// Meta: no header, an optional body and footer, and both identifiers.
    fn validate_product(&self) -> Result<(), EngineError> {
        let Action::Product {
            catalog_id,
            product_retailer_id,
        } = &self.action
        else {
            return Ok(());
        };
        if self.header.is_none()
            && !catalog_id.trim().is_empty()
            && !product_retailer_id.trim().is_empty()
        {
            Ok(())
        } else {
            Err(EngineError::Invalid(
                "A product message takes no header and needs catalog_id and product_retailer_id.",
            ))
        }
    }
    /// Meta: a body, an optional footer, no header, and an optional thumbnail product.
    fn validate_catalog(&self, parameters: Option<&CatalogParameters>) -> Result<(), EngineError> {
        if self.header.is_none()
            && parameters.is_none_or(|parameters| {
                !parameters.thumbnail_product_retailer_id.trim().is_empty()
            })
        {
            Ok(())
        } else {
            Err(EngineError::Invalid(
                "A catalog_message takes no header, and thumbnail_product_retailer_id must not be empty.",
            ))
        }
    }
    /// Meta: a text header, a body, and 1 or more sections holding at most 30 products in
    /// all, each section titled (at most 24 characters) when there is more than one.
    fn validate_product_list(
        &self,
        catalog_id: &str,
        sections: &[ProductSection],
    ) -> Result<(), EngineError> {
        let items: usize = sections
            .iter()
            .map(|section| section.product_items.len())
            .sum();
        let valid = self
            .header
            .as_ref()
            .is_some_and(|header| header.r#type == "text")
            && !catalog_id.trim().is_empty()
            && !sections.is_empty()
            && items <= 30
            && sections.iter().all(|section| {
                !section.product_items.is_empty()
                    && (sections.len() == 1 || section.title.is_some())
                    && section.title.as_ref().is_none_or(|title| label(title, 24))
                    && section
                        .product_items
                        .iter()
                        .all(|item| !item.product_retailer_id.trim().is_empty())
            });
        if valid {
            Ok(())
        } else {
            Err(EngineError::Invalid(
                "A product_list needs a text header, a body, and sections of products (at most 30 in all); with more than one section each needs a title of up to 24 characters.",
            ))
        }
    }
    /// Product, product list, catalog and product carousel messages need the catalog
    /// connected to the sender's business account. Product retailer IDs are not checked,
    /// as Palomar keeps no inventory.
    pub fn check_catalog(&self, db: &Db, phone: &str) -> Result<(), EngineError> {
        let linked = db
            .phone_waba(phone)
            .ok()
            .and_then(|waba| db.wabas.get(waba))
            .and_then(|waba| waba.catalog_id.as_deref());
        let unlinked = match &self.action {
            Action::Carousel { cards } => cards.iter().any(|card| {
                matches!(card, Card::Product { action, .. } if Some(action.catalog_id.as_str()) != linked)
            }),
            Action::Product { catalog_id, .. } | Action::ProductList { catalog_id, .. } => {
                Some(catalog_id.as_str()) != linked
            }
            Action::Catalog { .. } => linked.is_none(),
            _ => false,
        };
        if unlinked {
            return Err(EngineError::Invalid(
                "catalog_id must be the catalog connected to this WhatsApp Business Account.",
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
            // Reply buttons and CTA URL messages take a media header; lists take text only.
            kind @ ("image" | "video" | "document")
                if matches!(self.r#type.as_str(), "cta_url" | "button") =>
            {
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
    /// Header media sent by link, including carousel card headers, which must download
    /// before the message is sent.
    pub fn header_links(&self) -> Vec<(crate::media_send::MediaKind, String)> {
        let cards = match &self.action {
            Action::Carousel { cards } => cards
                .iter()
                .filter_map(|card| match card {
                    Card::CtaUrl { header, .. } => Some(header.as_ref()),
                    Card::Product { .. } => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        self.header
            .as_deref()
            .into_iter()
            .chain(cards)
            .flat_map(|header| {
                [
                    (crate::media_send::MediaKind::Image, &header.image),
                    (crate::media_send::MediaKind::Video, &header.video),
                    (crate::media_send::MediaKind::Document, &header.document),
                ]
            })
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
            Action::CtaUrl { .. }
            | Action::SendLocation { .. }
            | Action::CallPermission { .. }
            | Action::VoiceCall { .. }
            | Action::Address { .. }
            | Action::RequestContactInfo { .. }
            | Action::Carousel { .. }
            | Action::Product { .. }
            | Action::ProductList { .. }
            | Action::Catalog { .. } => Vec::new(),
        }
    }
}
/// A contact share must answer a delivered `request_contact_info` message in this
/// conversation.
pub(crate) fn check_contact_request(
    db: &Db,
    phone: &str,
    recipient: &str,
    target: Option<&str>,
) -> Result<(), EngineError> {
    let requested = target.is_some_and(|target| {
        db.messages.iter().any(|message| {
            message.id == target
                && message.phone_number_id == phone
                && message.wa_id == recipient
                && message.direction == Direction::Outbound
                && message.status.is_delivered()
                && match &message.content {
                    MessageContent::Rich {
                        rich: RichContent::Interactive(Interactive { action, .. }),
                        ..
                    } => matches!(action, Action::RequestContactInfo { .. }),
                    // A template's REQUEST_CONTACT_INFO button shares the same way.
                    MessageContent::Template { template, .. } => template
                        .buttons
                        .contains(&crate::template_send::RenderedButton::RequestContactInfo),
                    _ => false,
                }
        })
    });
    if requested {
        Ok(())
    } else {
        Err(EngineError::Invalid(
            "share_contact_info must answer a retained, delivered request_contact_info message or template button in this conversation.",
        ))
    }
}
fn web_link(link: &str) -> bool {
    link.len() <= crate::media_links::MAX_LINK_CHARS
        && reqwest::Url::parse(link).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
}
/// Meta shows card headers as an `image` or `video` with a public `link` only.
fn card_header(header: &Header) -> bool {
    let asset = match header.r#type.as_str() {
        "image" if header.video.is_none() => &header.image,
        "video" if header.image.is_none() => &header.video,
        _ => return false,
    };
    header.text.is_none()
        && header.document.is_none()
        && asset
            .as_ref()
            .is_some_and(|asset| asset.id.is_none() && asset.link.as_deref().is_some_and(web_link))
}
fn card_body(text: &str) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= 160
        && text.matches('\n').count() <= 2
        && !text.chars().any(|ch| ch.is_control() && ch != '\n')
}
fn card_action(action: &CardAction) -> bool {
    match action {
        CardAction::Url { parameters, .. } => {
            label(&parameters.display_text, 20) && web_link(&parameters.url)
        }
        CardAction::QuickReplies { buttons } => {
            let mut ids = BTreeSet::new();
            !buttons.is_empty()
                && buttons.iter().all(|button| {
                    button.r#type == "quick_reply"
                        && button.quick_reply.description.is_none()
                        && label(&button.quick_reply.id, 256)
                        && label(&button.quick_reply.title, 20)
                        && ids.insert(&button.quick_reply.id)
                })
        }
    }
}
/// Meta requires `country` and names eleven India-only form fields; `in_pin_code` takes
/// at most 6 characters. Values may be empty, as Meta's saved-address sample shows.
fn validate_address(parameters: &AddressParameters) -> Result<(), EngineError> {
    if parameters
        .country
        .as_deref()
        .is_none_or(|country| country.trim().is_empty())
    {
        return Err(EngineError::Invalid(
            "address_message parameters require country.",
        ));
    }
    let fields = |values: &AddressValues, messages: bool| {
        values.iter().all(|(key, value)| {
            ADDRESS_FIELDS.contains(&key.as_str())
                && (messages || key != "in_pin_code" || value.chars().count() <= 6)
                && (!messages || !value.trim().is_empty())
        })
    };
    let valid = parameters
        .values
        .as_ref()
        .is_none_or(|values| fields(values, false))
        && parameters
            .validation_errors
            .as_ref()
            .is_none_or(|errors| fields(errors, true))
        && parameters.saved_addresses.as_ref().is_none_or(|saved| {
            let mut ids = BTreeSet::new();
            saved.iter().all(|address| {
                !address.id.trim().is_empty()
                    && ids.insert(&address.id)
                    && fields(&address.value, false)
            })
        });
    if valid {
        Ok(())
    } else {
        Err(EngineError::Invalid(
            "Address values, saved_addresses and validation_errors use Meta's address field names; in_pin_code takes at most 6 characters.",
        ))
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
        // A call permission request template is answered like the interactive request.
        if let Some(crate::model::Message {
            content: MessageContent::Template { template, .. },
            ..
        }) = message
            && matches!(self, Self::CallPermissionReply { .. })
        {
            return if template.call_permission_request {
                Ok(())
            } else {
                Err(EngineError::Invalid(
                    "A call_permission_reply must answer a call_permission_request.",
                ))
            };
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
