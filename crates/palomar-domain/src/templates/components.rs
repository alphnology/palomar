//! A typed text component subset rejects unsupported formats instead of preserving opaque JSON.
//! Placeholders are parsed once; no regex, recursion, or arbitrary expressions.

use crate::validation::ValidationError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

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
}
impl Button {
    #[must_use]
    pub const fn is_quick_reply(&self) -> bool {
        matches!(self, Self::QuickReply { .. })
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
    if !(1..=4).contains(&components.len()) {
        return Err(invalid(
            "Supply one BODY, optionally a TEXT HEADER, FOOTER, and BUTTONS.",
        ));
    }
    let mut seen = BTreeSet::new();
    for component in components {
        let (kind, text, limit, max_params) = match component {
            Component::Buttons { buttons } => {
                if !seen.insert("BUTTONS") {
                    return Err(invalid("Each template component type may occur only once."));
                }
                validate_buttons(format, buttons)?;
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
        let variables = variables(text, format, max_params)?;
        match component {
            Component::Header { example, .. } => {
                header_examples(format, &variables, example.as_ref())?;
            }
            Component::Body { example, .. } => {
                body_examples(format, &variables, example.as_ref())?;
            }
            Component::Footer { .. } | Component::Buttons { .. } => {}
        }
    }
    if !seen.contains("BODY") {
        return Err(invalid("A BODY component is required."));
    }
    Ok(())
}

/// Meta's limits: 10 buttons, at most two URL, one phone-number and one copy-code
/// button, with quick replies grouped before or after all other buttons.
fn validate_buttons(format: ParameterFormat, buttons: &[Button]) -> Result<(), ValidationError> {
    let count = |kind: fn(&Button) -> bool| buttons.iter().filter(|button| kind(button)).count();
    if !(1..=10).contains(&buttons.len())
        || count(|button| matches!(button, Button::Url { .. })) > 2
        || count(|button| matches!(button, Button::PhoneNumber { .. })) > 1
        || count(|button| matches!(button, Button::CopyCode { .. })) > 1
    {
        return Err(invalid(
            "Supply 1 to 10 buttons with at most two URL, one PHONE_NUMBER, and one COPY_CODE button.",
        ));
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
    for button in buttons {
        match button {
            Button::QuickReply { text } => label(text)?,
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
                if !bounded(example, 20) {
                    return Err(invalid("A COPY_CODE example contains 1 to 20 characters."));
                }
            }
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
        (HeaderFormat::Location, None) => Ok(()),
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

/// Upload handle a media header was created with, for checking against stored uploads.
#[must_use]
pub fn header_handle(components: &[Component]) -> Option<(HeaderFormat, &str)> {
    components.iter().find_map(|component| match component {
        Component::Header {
            format,
            example:
                Some(HeaderExample {
                    header_handle: Some(handles),
                    ..
                }),
            ..
        } => handles.first().map(|handle| (*format, handle.as_str())),
        _ => None,
    })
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
