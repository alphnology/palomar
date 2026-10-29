//! A typed text-only component subset rejects unsupported formats instead of preserving opaque JSON.

use crate::validation::ValidationError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
pub enum Component {
    Header {
        format: TextFormat,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        example: Option<HeaderExample>,
    },
    Body {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        example: Option<BodyExample>,
    },
    Footer {
        text: String,
    },
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TextFormat {
    Text,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HeaderExample {
    pub header_text: Vec<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BodyExample {
    pub body_text: Vec<Vec<String>>,
}

/// Validate the supported text-template component set.
///
/// # Errors
/// Rejects unsupported, duplicate, missing, oversized, or malformed components/examples.
pub fn validate(components: &[Component]) -> Result<(), ValidationError> {
    if !(1..=3).contains(&components.len()) {
        return Err(invalid(
            "Supply one BODY, optionally a TEXT HEADER and FOOTER.",
        ));
    }
    let mut seen = BTreeSet::new();
    for component in components {
        let (kind, text, limit, max_params) = match component {
            Component::Header { text, .. } => ("HEADER", text, 60, 1),
            Component::Body { text, .. } => ("BODY", text, 1024, 10),
            Component::Footer { text } => ("FOOTER", text, 60, 0),
        };
        if !seen.insert(kind) {
            return Err(invalid("Each template component type may occur only once."));
        }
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
        let count = parameters(text, max_params)?;
        match component {
            Component::Header { example, .. } => {
                if count > 0 && example.is_none() {
                    return Err(invalid("A variable header requires example.header_text."));
                }
                if let Some(example) = example {
                    validate_examples(&example.header_text, count)?;
                }
            }
            Component::Body { example, .. } => {
                if count > 0 && example.is_none() {
                    return Err(invalid("A variable body requires example.body_text."));
                }
                if let Some(example) = example {
                    if !(1..=10).contains(&example.body_text.len()) {
                        return Err(invalid("Supply 1 to 10 body example rows."));
                    }
                    for row in &example.body_text {
                        validate_examples(row, count)?;
                    }
                }
            }
            Component::Footer { .. } => {}
        }
    }
    if !seen.contains("BODY") {
        return Err(invalid("A BODY component is required."));
    }
    Ok(())
}

fn validate_examples(values: &[String], count: usize) -> Result<(), ValidationError> {
    if count == 0
        || values.len() != count
        || values.iter().any(|value| {
            value.trim().is_empty()
                || value.chars().count() > 256
                || value.chars().any(char::is_control)
        })
    {
        return Err(invalid(
            "Example values must match the variable count and contain 1 to 256 characters.",
        ));
    }
    Ok(())
}

// Numbered placeholders are parsed once; no regex, recursion, named parameters, or arbitrary expressions.
/// Count consecutive numbered placeholders without expanding expressions.
///
/// # Errors
/// Rejects malformed, nonconsecutive, or excessive placeholder indices.
pub fn parameters(text: &str, max: usize) -> Result<usize, ValidationError> {
    let mut rest = text;
    let mut seen = BTreeSet::new();
    while let Some(index) = rest.find(['{', '}']) {
        rest = &rest[index..];
        let inner = rest
            .strip_prefix("{{")
            .and_then(|value| value.split_once("}}"));
        let Some((number, tail)) = inner else {
            return Err(invalid("Variables must use numbered {{1}} placeholders."));
        };
        if number.is_empty()
            || number.starts_with('0')
            || !number.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(invalid("Variables must use numbered {{1}} placeholders."));
        }
        let number = number
            .parse::<usize>()
            .ok()
            .filter(|number| (1..=max).contains(number))
            .ok_or(invalid("Too many variables for this component."))?;
        seen.insert(number);
        rest = tail;
    }
    if seen.iter().copied().ne(1..=seen.len()) {
        return Err(invalid(
            "Variable numbers must be consecutive starting at {{1}}.",
        ));
    }
    Ok(seen.len())
}
fn invalid(message: &'static str) -> ValidationError {
    ValidationError(message)
}
