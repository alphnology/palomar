//! Sending catalog, multi-product and carousel templates.
//!
//! Media card carousels send exactly the cards the template defines; product card
//! carousels define two cards and send 2 to 10 (Palomar's choice of minimum, matching
//! the free-form product carousel, since Meta gives none). Products must come from the
//! catalog linked to the sender's account; Palomar keeps no inventory, so product
//! retailer IDs are not checked.

use super::{
    ButtonParameter, Db, EngineError, HeaderAttachment, HeaderFormat, RenderedButton, RenderedCard,
    RenderedTemplate, SendError, SentCard, Split, attachment, render, render_buttons, split,
};
use crate::interactive::ProductSection;
use palomar_domain::templates::components::{CARD_BODY_LIMIT, Card, Component};

/// Meta: a product card carousel sends up to 10 cards.
const PRODUCT_CARDS: std::ops::RangeInclusive<usize> = 2..=10;
/// Meta: a multi-product template lists up to 30 products in up to 10 sections, with
/// section titles of at most 24 characters.
const MPM_SECTIONS: usize = 10;
const MPM_PRODUCTS: usize = 30;
const SECTION_TITLE_LIMIT: usize = 24;

/// Render every sent card against the template's cards.
pub(super) fn cards(
    template: &crate::templates::Template,
    defined: &[Card],
    sent: Option<Vec<SentCard>>,
    db: &Db,
    phone: &str,
) -> Result<Vec<RenderedCard>, EngineError> {
    let product = defined.first().is_some_and(|card| {
        card.components.iter().any(|component| {
            matches!(
                component,
                Component::Header {
                    format: HeaderFormat::Product,
                    ..
                }
            )
        })
    });
    let count = |sent: &[SentCard]| {
        if product {
            PRODUCT_CARDS.contains(&sent.len())
        } else {
            sent.len() == defined.len()
        }
    };
    let mut sent = match sent {
        Some(sent) if count(&sent) => sent,
        _ if product => {
            return Err(
                SendError::ParameterCount("A product card carousel sends 2 to 10 cards.").into(),
            );
        }
        _ => {
            return Err(SendError::ParameterCount(
                "A media card carousel sends exactly the cards its template defines.",
            )
            .into());
        }
    };
    sent.sort_by_key(|card| card.card_index);
    if sent
        .iter()
        .enumerate()
        .any(|(position, card)| card.card_index != position)
    {
        return Err(SendError::ParameterFormat(
            "card_index values must number the cards from 0, each once.",
        )
        .into());
    }
    sent.into_iter()
        .map(|card| {
            // Product cards all share the first card's components.
            let layout = if product {
                &defined[0]
            } else {
                &defined[card.card_index]
            };
            render_card(template, layout, card, db, phone)
        })
        .collect()
}

fn render_card(
    template: &crate::templates::Template,
    layout: &Card,
    card: SentCard,
    db: &Db,
    phone: &str,
) -> Result<RenderedCard, EngineError> {
    let Split {
        header,
        body,
        buttons,
        offer: None,
        tap_target: None,
        carousel: None,
    } = split(card.components)?
    else {
        return Err(SendError::ParameterFormat(
            "A card takes only header, body and button components.",
        )
        .into());
    };
    let (mut card_header, mut card_body, mut card_buttons) = (None, None, Vec::new());
    let (mut has_body, mut has_buttons) = (false, false);
    for component in &layout.components {
        match component {
            Component::Header { format, .. } => {
                let parameters = header.as_deref().ok_or(SendError::ParameterCount(
                    "Each card requires its header parameter.",
                ))?;
                card_header = Some(attachment(*format, parameters, db, phone)?);
            }
            Component::Body { text, .. } => {
                has_body = true;
                card_body = Some(render(
                    text,
                    template.parameter_format,
                    body.as_deref().unwrap_or_default(),
                    CARD_BODY_LIMIT,
                    "Card body parameter count must match its template variables.",
                )?);
            }
            Component::Buttons { buttons: defined } => {
                has_buttons = true;
                card_buttons = render_buttons(template, defined, &buttons, db, phone)?.0;
            }
            _ => {}
        }
    }
    let mismatch =
        SendError::ParameterFormat("A card's components must match the template's card.");
    if (!has_body && body.is_some()) || (!has_buttons && !buttons.is_empty()) {
        return Err(mismatch.into());
    }
    Ok(RenderedCard {
        card_index: card.card_index,
        header: card_header.ok_or(mismatch)?,
        body: card_body,
        buttons: card_buttons,
    })
}

/// A catalog button's optional thumbnail product.
pub(super) fn thumbnail(
    parameters: Option<&[ButtonParameter]>,
) -> Result<Option<String>, EngineError> {
    match parameters {
        None => Ok(None),
        Some([ButtonParameter::Action { action }])
            if action.flow_token.is_none()
                && action.booking_status.is_none()
                && action.flow_action_data.is_none()
                && action.sections.is_none()
                && action
                    .thumbnail_product_retailer_id
                    .as_deref()
                    .is_none_or(super::parameter_text) =>
        {
            Ok(action.thumbnail_product_retailer_id.clone())
        }
        Some(_) => Err(SendError::ParameterFormat(
            "A catalog button takes one action parameter with an optional thumbnail_product_retailer_id.",
        )
        .into()),
    }
}

/// A multi-product button's thumbnail and sections: up to 10 sections and 30 products,
/// each section titled when there is more than one, as in a free-form product list.
pub(super) fn multi_product(
    text: &str,
    parameters: Option<&[ButtonParameter]>,
) -> Result<RenderedButton, EngineError> {
    const SHAPE: &str = "An mpm button takes one action parameter with thumbnail_product_retailer_id and 1 to 10 sections holding at most 30 products; with more than one section each needs a title of up to 24 characters.";
    let Some([ButtonParameter::Action { action }]) = parameters else {
        return Err(match parameters {
            None => SendError::ParameterCount(SHAPE),
            Some(_) => SendError::ParameterFormat(SHAPE),
        }
        .into());
    };
    let (Some(thumbnail), Some(sections), None, None, None) = (
        &action.thumbnail_product_retailer_id,
        &action.sections,
        &action.flow_token,
        &action.flow_action_data,
        &action.booking_status,
    ) else {
        return Err(SendError::ParameterFormat(SHAPE).into());
    };
    let products: usize = sections
        .iter()
        .map(|section| section.product_items.len())
        .sum();
    let valid = super::parameter_text(thumbnail)
        && (1..=MPM_SECTIONS).contains(&sections.len())
        && products <= MPM_PRODUCTS
        && sections
            .iter()
            .all(|section| valid_section(section, sections.len()));
    if !valid {
        return Err(SendError::ParameterFormat(SHAPE).into());
    }
    Ok(RenderedButton::Mpm {
        text: text.into(),
        thumbnail_product_retailer_id: thumbnail.clone(),
        sections: sections.clone(),
    })
}

fn valid_section(section: &ProductSection, count: usize) -> bool {
    !section.product_items.is_empty()
        && (count == 1 || section.title.is_some())
        && section.title.as_deref().is_none_or(|title| {
            super::parameter_text(title) && title.chars().count() <= SECTION_TITLE_LIMIT
        })
        && section
            .product_items
            .iter()
            .all(|item| super::parameter_text(&item.product_retailer_id))
}

/// Catalog, product and product card templates need the catalog connected to the
/// sender's business account, as the free-form catalog and product messages do.
pub(super) fn check_catalog(
    db: &Db,
    phone: &str,
    rendered: &RenderedTemplate,
) -> Result<(), EngineError> {
    let headers = rendered
        .header_attachment
        .iter()
        .chain(rendered.carousel.iter().flatten().map(|card| &card.header));
    let products: Vec<&str> = headers
        .filter_map(|header| match header {
            HeaderAttachment::Product { product } => Some(product.catalog_id.as_str()),
            _ => None,
        })
        .collect();
    let buttons = rendered.buttons.iter().any(|button| {
        matches!(
            button,
            RenderedButton::Catalog { .. }
                | RenderedButton::Mpm { .. }
                | RenderedButton::Spm { .. }
        )
    });
    if products.is_empty() && !buttons {
        return Ok(());
    }
    let linked = db
        .phone_waba(phone)
        .ok()
        .and_then(|waba| db.wabas.get(waba))
        .and_then(|waba| waba.catalog_id.as_deref());
    if linked.is_none() || products.iter().any(|catalog| Some(*catalog) != linked) {
        return Err(EngineError::Invalid(
            "catalog_id must be the catalog connected to this WhatsApp Business Account.",
        ));
    }
    Ok(())
}
