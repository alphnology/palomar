//! Catalog, single-product (SPM), multi-product (MPM) and carousel templates.
//!
//! Meta's pages give each family's components; where they are silent, Palomar keeps
//! to the documented shapes: a carousel template is a body and a carousel, and a
//! CATALOG, MPM or SPM button is the template's only button.

use super::{
    BTreeSet, Button, Card, Component, HeaderFormat, ParameterFormat, ValidationError,
    body_examples, checked_text, invalid, media_header, validate_button, variables,
};

/// Meta: a media card's body text holds at most 160 characters.
pub const CARD_BODY_LIMIT: usize = 160;
/// Meta: a single-product template's body holds at most 160 characters.
pub(super) const SINGLE_PRODUCT_BODY_LIMIT: usize = 160;
/// Meta: a media card carousel defines 2 to 10 cards and sends exactly that many.
const MEDIA_CARDS: std::ops::RangeInclusive<usize> = 2..=10;
/// Meta: a product card carousel defines exactly two cards.
const PRODUCT_CARDS: usize = 2;

/// What every card of one carousel must share.
#[derive(PartialEq, Eq)]
struct Shape {
    header: HeaderFormat,
    body: bool,
    buttons: Vec<std::mem::Discriminant<Button>>,
}

/// Meta: media cards have an IMAGE or VIDEO header, an optional body (all cards or
/// none) and up to two quick-reply, URL or phone-number buttons; product cards have a
/// PRODUCT header and one SPM or URL button. All cards have the same components.
pub(super) fn validate_cards(
    format: ParameterFormat,
    cards: &[Card],
) -> Result<(), ValidationError> {
    let shapes = cards
        .iter()
        .map(|card| shape(format, card))
        .collect::<Result<Vec<_>, _>>()?;
    let Some(first) = shapes.first() else {
        return Err(invalid("A carousel needs cards."));
    };
    if shapes.iter().any(|shape| shape != first) {
        return Err(invalid("All carousel cards must have the same components."));
    }
    let buttons = cards[0]
        .components
        .iter()
        .find_map(|component| match component {
            Component::Buttons { buttons } => Some(buttons.as_slice()),
            _ => None,
        })
        .unwrap_or_default();
    if first.header == HeaderFormat::Product {
        if cards.len() != PRODUCT_CARDS {
            return Err(invalid(
                "A product card carousel template defines exactly two cards.",
            ));
        }
        if first.body || !matches!(buttons, [Button::Spm { .. } | Button::Url { .. }]) {
            return Err(invalid(
                "Product cards take no body and one SPM or URL button.",
            ));
        }
        return Ok(());
    }
    if !MEDIA_CARDS.contains(&cards.len()) {
        return Err(invalid(
            "A media card carousel template defines 2 to 10 cards.",
        ));
    }
    if buttons.len() > 2
        || !buttons.iter().all(|button| {
            matches!(
                button,
                Button::QuickReply { .. } | Button::Url { .. } | Button::PhoneNumber { .. }
            )
        })
    {
        return Err(invalid(
            "Media cards have up to two QUICK_REPLY, URL or PHONE_NUMBER buttons.",
        ));
    }
    Ok(())
}

fn shape(format: ParameterFormat, card: &Card) -> Result<Shape, ValidationError> {
    let mut header = None;
    let mut body = false;
    let mut buttons = None;
    for component in &card.components {
        match component {
            Component::Header {
                format:
                    header_format @ (HeaderFormat::Image | HeaderFormat::Video | HeaderFormat::Product),
                text,
                example,
            } if header.is_none() => {
                media_header(*header_format, text.as_deref(), example.as_ref())?;
                header = Some(*header_format);
            }
            Component::Body { text, example } if !body => {
                checked_text(text, CARD_BODY_LIMIT)?;
                body_examples(format, &variables(text, format, 10)?, example.as_ref())?;
                body = true;
            }
            Component::Buttons { buttons: defined } if buttons.is_none() => {
                if defined.is_empty() {
                    return Err(invalid("A card's BUTTONS component needs buttons."));
                }
                for button in defined {
                    validate_button(format, button, false)?;
                }
                buttons = Some(defined.iter().map(std::mem::discriminant).collect());
            }
            _ => {
                return Err(invalid(
                    "A card has one IMAGE, VIDEO or PRODUCT header, an optional BODY and BUTTONS.",
                ));
            }
        }
    }
    Ok(Shape {
        header: header.ok_or(invalid(
            "Each card needs an IMAGE, VIDEO or PRODUCT header.",
        ))?,
        body,
        buttons: buttons.unwrap_or_default(),
    })
}

/// Meta's documented shapes for each family.
pub(super) fn combinations(
    components: &[Component],
    seen: &BTreeSet<&str>,
) -> Result<(), ValidationError> {
    if seen.contains("CAROUSEL")
        && seen
            .iter()
            .any(|kind| !matches!(*kind, "BODY" | "CAROUSEL"))
    {
        return Err(invalid(
            "A carousel template has only a BODY and a CAROUSEL component.",
        ));
    }
    let header = components.iter().find_map(|component| match component {
        Component::Header { format, .. } => Some(*format),
        _ => None,
    });
    let button = components
        .iter()
        .filter_map(|component| match component {
            Component::Buttons { buttons } => buttons.first(),
            _ => None,
        })
        .find(|button| button.opens_catalog());
    match (header, button) {
        (Some(HeaderFormat::Product), Some(Button::Spm { .. })) => Ok(()),
        (Some(HeaderFormat::Product), _) | (_, Some(Button::Spm { .. })) => Err(invalid(
            "A single-product template has a PRODUCT header and one SPM button.",
        )),
        (header, Some(Button::Mpm { .. })) if header != Some(HeaderFormat::Text) => Err(invalid(
            "A multi-product template has a TEXT header and one MPM button.",
        )),
        (Some(_), Some(Button::Catalog { .. })) => {
            Err(invalid("A catalog template takes no header."))
        }
        _ => Ok(()),
    }
}

/// Whether a template is a single-product template, whose body is shorter.
pub(super) fn single_product(components: &[Component]) -> bool {
    components.iter().any(|component| {
        matches!(component, Component::Buttons { buttons } if buttons.iter().any(|button| matches!(button, Button::Spm { .. })))
    })
}

/// Whether a template shows catalog products or cards, which Meta allows only in
/// MARKETING templates.
pub(super) fn uses_catalog(components: &[Component]) -> bool {
    components.iter().any(|component| match component {
        Component::Carousel { .. } => true,
        Component::Header { format, .. } => *format == HeaderFormat::Product,
        Component::Buttons { buttons } => buttons.iter().any(Button::opens_catalog),
        _ => false,
    })
}
