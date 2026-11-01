//! Flow JSON validation is a documented structural subset, not Meta's full schema validator.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::engine::EngineError;

const POINTER_PATH_LIMIT: usize = 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct ValidationError {
    pub error: String,
    pub error_type: String,
    pub message: String,
    pub line_start: usize,
    pub line_end: usize,
    pub column_start: usize,
    pub column_end: usize,
    pub pointers: Vec<Pointer>,
}

/// Meta's location of an error in the definition; structural errors know only the path.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Pointer {
    pub line_start: usize,
    pub line_end: usize,
    pub column_start: usize,
    pub column_end: usize,
    pub path: String,
}

fn error(message: &str, path: Option<String>) -> ValidationError {
    ValidationError {
        error: "INVALID_PROPERTY_VALUE".into(),
        error_type: "FLOW_JSON_ERROR".into(),
        message: message.into(),
        line_start: 0,
        line_end: 0,
        column_start: 0,
        column_end: 0,
        pointers: path
            .filter(|path| path.len() <= POINTER_PATH_LIMIT)
            .map(|path| Pointer {
                line_start: 0,
                line_end: 0,
                column_start: 0,
                column_end: 0,
                path,
            })
            .into_iter()
            .collect(),
    }
}

pub(crate) fn validate(asset: &str) -> Result<Vec<ValidationError>, EngineError> {
    if asset.len() > super::ASSET_LIMIT {
        return Err(EngineError::Invalid(
            "Flow JSON exceeds the 256 KiB emulator limit.",
        ));
    }
    let value: Value = match serde_json::from_str(asset) {
        Ok(value) => value,
        Err(failure) => {
            let mut error = error("Flow JSON must be valid JSON.", None);
            error.line_start = failure.line();
            error.line_end = failure.line();
            error.column_start = failure.column();
            error.column_end = failure.column();
            return Ok(vec![error]);
        }
    };
    let mut errors = Vec::new();
    let version = value
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !version.split_once('.').is_some_and(|(major, minor)| {
        !major.is_empty()
            && !minor.is_empty()
            && major.len() <= 2
            && minor.len() <= 2
            && major
                .bytes()
                .chain(minor.bytes())
                .all(|c| c.is_ascii_digit())
    }) {
        errors.push(error(
            "version must be a version string such as 7.3.",
            Some("version".into()),
        ));
    }
    let Some(screens) = value
        .get("screens")
        .and_then(Value::as_array)
        .filter(|s| !s.is_empty() && s.len() <= 100)
    else {
        errors.push(error(
            "screens must contain 1 to 100 screen objects (emulator bound).",
            Some("screens".into()),
        ));
        return Ok(errors);
    };
    let mut ids = BTreeSet::new();
    let mut terminal = false;
    for (index, screen) in screens.iter().enumerate() {
        let id = screen.get("id").and_then(Value::as_str).unwrap_or_default();
        if id.is_empty()
            || id.len() > 80
            || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || !ids.insert(id)
        {
            errors.push(error(
                "Screen IDs must be unique, nonempty letters, digits, or underscores, at most 80 bytes (emulator bound).",
                Some(format!("screens[{index}].id")),
            ));
        }
        if screen.get("terminal").is_some_and(|v| !v.is_boolean()) {
            errors.push(error(
                "terminal must be a boolean.",
                Some(format!("screens[{index}].terminal")),
            ));
        }
        terminal |= screen.get("terminal").and_then(Value::as_bool) == Some(true);
        let layout = &screen["layout"];
        if layout["type"] != "SingleColumnLayout"
            || !layout["children"]
                .as_array()
                .is_some_and(|c| !c.is_empty() && c.len() <= 50)
        {
            errors.push(error(
                "Every screen needs a SingleColumnLayout with 1 to 50 children (emulator bound).",
                Some(format!("screens[{index}].layout")),
            ));
        }
    }
    if !terminal {
        errors.push(error(
            "At least one screen must have terminal: true.",
            Some("screens".into()),
        ));
    }
    let mut budget = 4097;
    validate_nodes(&value, Some(""), &ids, &mut budget, &mut errors);
    if budget == 0 {
        errors.push(error(
            "Flow JSON exceeds the 4096-node emulator bound.",
            None,
        ));
    }
    errors.truncate(100);
    Ok(errors)
}

fn validate_nodes(
    value: &Value,
    path: Option<&str>,
    ids: &BTreeSet<&str>,
    budget: &mut usize,
    errors: &mut Vec<ValidationError>,
) {
    if *budget == 0 {
        return;
    }
    *budget -= 1;
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                // Once a prefix is too long, keep its location unknown rather
                // than cloning it for every descendant and retained error.
                let path = path.and_then(|parent| {
                    let separator = if parent.is_empty() { "" } else { "." };
                    (parent.len() + separator.len() + key.len() <= POINTER_PATH_LIMIT)
                        .then(|| format!("{parent}{separator}{key}"))
                });
                if key.ends_with("-action")
                    && errors.len() < 100
                    && child.get("name").and_then(Value::as_str) == Some("navigate")
                    && !child.get("next").is_some_and(|next| {
                        next["type"] == "screen"
                            && next["name"].as_str().is_some_and(|id| ids.contains(id))
                    })
                {
                    errors.push(error(
                        "Navigate actions must name a screen in this Flow.",
                        path.as_ref().map(|path| format!("{path}.next")),
                    ));
                }
                validate_nodes(child, path.as_deref(), ids, budget, errors);
            }
        }
        Value::Array(values) => {
            for (index, child) in values.iter().enumerate() {
                let path = path
                    .map(|path| format!("{path}[{index}]"))
                    .filter(|path| path.len() <= POINTER_PATH_LIMIT);
                validate_nodes(child, path.as_deref(), ids, budget, errors);
            }
        }
        _ => {}
    }
}

pub(crate) fn uses_exchange(value: &Value) -> bool {
    match value {
        Value::Object(object) => object.iter().any(|(key, child)| {
            (key.ends_with("-action")
                && child.get("name").and_then(Value::as_str) == Some("data_exchange"))
                || uses_exchange(child)
        }),
        Value::Array(values) => values.iter().any(uses_exchange),
        _ => false,
    }
}
