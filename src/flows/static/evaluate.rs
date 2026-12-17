//! Deterministic reference substitution and form validation shared by send and completion.

use super::{
    Action, Definition, Node, Screen, bounded, check_data, flatten, invalid, is_input, name,
};
use crate::engine::EngineError;
use serde::Deserialize;
use serde_json::{Map, Value, json};

fn reference(value: &str) -> Result<Option<(&str, &str)>, EngineError> {
    if !value.contains("${") {
        return Ok(None);
    }
    let (scope, field) = value
        .strip_prefix("${")
        .and_then(|s| s.strip_suffix('}'))
        .and_then(|s| s.split_once('.'))
        .ok_or_else(invalid)?;
    if !matches!(scope, "data" | "form") || !name(field) {
        return Err(invalid());
    }
    Ok(Some((scope, field)))
}
fn expressions(value: &Value) -> Result<(), EngineError> {
    match value {
        Value::String(s) => {
            reference(s)?;
        }
        Value::Array(a) => {
            for v in a {
                expressions(v)?;
            }
        }
        Value::Object(o) => {
            for v in o.values() {
                expressions(v)?;
            }
        }
        _ => {}
    }
    Ok(())
}
fn data_only(value: &Value) -> Result<(), EngineError> {
    match value {
        Value::String(s) if reference(s)?.is_some_and(|(scope, _)| scope == "form") => {
            return Err(invalid());
        }
        Value::Array(a) => {
            for v in a {
                data_only(v)?;
            }
        }
        Value::Object(o) => {
            for v in o.values() {
                data_only(v)?;
            }
        }
        _ => {}
    }
    Ok(())
}
pub(crate) fn resolve(
    value: &Value,
    data: &Map<String, Value>,
    form: &Map<String, Value>,
) -> Result<Value, EngineError> {
    Ok(match value {
        Value::String(s) => match reference(s)? {
            Some((scope, field)) => (if scope == "data" { data } else { form })
                .get(field)
                .cloned()
                .ok_or(EngineError::Invalid(
                    "Flow reference has no supplied value.",
                ))?,
            None => value.clone(),
        },
        Value::Array(values) => Value::Array(
            values
                .iter()
                .map(|v| resolve(v, data, form))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(values) => Value::Object(
            values
                .iter()
                .map(|(k, v)| Ok((k.clone(), resolve(v, data, form)?)))
                .collect::<Result<_, EngineError>>()?,
        ),
        _ => value.clone(),
    })
}
/// Meta's character limit for a component's `text` or `label` (components reference).
/// `TextCaption`'s 409 is the value Meta's table prints.
fn text_limit(kind: &str) -> usize {
    match kind {
        "TextHeading" | "TextSubheading" => 80,
        "TextBody" => 4096,
        "TextCaption" => 409,
        "TextInput" | "TextArea" | "Dropdown" => 20,
        "RadioButtonsGroup" | "CheckboxGroup" => 30,
        "DatePicker" => 40,
        "OptIn" => 120,
        "Footer" => 35,
        _ => 0,
    }
}
/// Whether a node's text or label resolves to text `WhatsApp` can show. Text bound
/// to data may come out empty: `WhatsApp` then shows nothing.
fn shows_text(
    node: &Node,
    data: &Map<String, Value>,
    form: &Map<String, Value>,
) -> Result<bool, EngineError> {
    let Some(text) = node.text.as_ref().or(node.label.as_ref()) else {
        return Ok(true);
    };
    let value = resolve(text, data, form)?;
    let Some(value) = value.as_str() else {
        return Ok(false);
    };
    let bound = text.as_str().is_some_and(|s| s.starts_with("${"));
    let text_node = matches!(
        node.r#type.as_str(),
        "TextHeading" | "TextSubheading" | "TextBody" | "TextCaption"
    );
    Ok((bound && text_node && value.is_empty()) || bounded(value, text_limit(&node.r#type)))
}
/// The answer length: Meta's defaults are 80 for `TextInput` and 600 for `TextArea`.
fn answer_limit(node: &Node) -> usize {
    if node.r#type == "TextArea" {
        node.max_length.unwrap_or(600)
    } else {
        node.max_chars.unwrap_or(80)
    }
}
/// Meta documents no maximum for `max-chars`/`max-length`; this bounds stored answers.
const ANSWER_BOUND: usize = 4096;
/// Meta's option counts: `Dropdown` up to 200 (without images), choice groups up to 20.
fn option_limit(kind: &str) -> usize {
    if kind == "Dropdown" { 200 } else { 20 }
}
fn allowed_properties(kind: &str) -> Result<&'static [&'static str], EngineError> {
    Ok(match kind {
        "TextHeading" | "TextSubheading" | "TextBody" | "TextCaption" => &["type", "text"],
        "Form" => &["type", "name", "children"],
        "TextInput" => &[
            "type",
            "name",
            "label",
            "required",
            "init-value",
            "input-type",
            "min-chars",
            "max-chars",
        ],
        // Meta lists no `min-chars` for TextArea.
        "TextArea" => &[
            "type",
            "name",
            "label",
            "required",
            "init-value",
            "max-length",
        ],
        "Dropdown" | "RadioButtonsGroup" => &[
            "type",
            "name",
            "label",
            "required",
            "init-value",
            "data-source",
        ],
        "CheckboxGroup" => &[
            "type",
            "name",
            "label",
            "required",
            "init-value",
            "data-source",
            "min-selected-items",
            "max-selected-items",
        ],
        "OptIn" => &["type", "name", "label", "required", "init-value"],
        "DatePicker" => &[
            "type",
            "name",
            "label",
            "required",
            "init-value",
            "min-date",
            "max-date",
        ],
        "Footer" => &["type", "label", "on-click-action"],
        _ => return Err(invalid()),
    })
}
pub(super) fn validate_node(node: &Node) -> Result<(), EngineError> {
    for value in [&node.text, &node.label, &node.data_source, &node.init_value]
        .into_iter()
        .flatten()
    {
        data_only(value)?;
    }
    let allowed = allowed_properties(&node.r#type)?;
    let value = serde_json::to_value(node).map_err(|_| invalid())?;
    if value
        .as_object()
        .ok_or_else(invalid)?
        .keys()
        .any(|k| !allowed.contains(&k.as_str()))
    {
        return Err(invalid());
    }
    expressions(&value)?;
    if is_input(node) && node.name.as_deref().is_none_or(|s| !name(s)) {
        return Err(invalid());
    }
    if node.r#type.starts_with("Text") && !is_input(node) {
        if node.text.as_ref().is_none_or(|v| !v.is_string()) {
            return Err(invalid());
        }
    } else if node.r#type != "Form" && node.label.as_ref().is_none_or(|v| !v.is_string()) {
        return Err(invalid());
    }
    if node.r#type == "Footer" && node.on_click_action.is_none() {
        return Err(invalid());
    }
    if matches!(
        node.r#type.as_str(),
        "Dropdown" | "RadioButtonsGroup" | "CheckboxGroup"
    ) && node.data_source.is_none()
    {
        return Err(invalid());
    }
    if [node.max_chars, node.max_length]
        .iter()
        .any(|n| n.is_some_and(|n| n == 0 || n > ANSWER_BOUND))
        || node.min_chars.unwrap_or(0) > answer_limit(node)
        || node.max_selected_items.is_some_and(|n| n > 20)
        || node.min_selected_items.unwrap_or(0) > node.max_selected_items.unwrap_or(20)
        || node
            .input_type
            .as_deref()
            .is_some_and(|s| !matches!(s, "text" | "email" | "phone" | "number" | "password"))
        || [&node.min_date, &node.max_date]
            .iter()
            .any(|v| v.as_deref().is_some_and(|s| !date(s)))
        || node
            .min_date
            .as_ref()
            .zip(node.max_date.as_ref())
            .is_some_and(|(min, max)| min > max)
    {
        return Err(invalid());
    }
    Ok(())
}
pub(crate) fn prepare(screen: &Screen, data: &Map<String, Value>) -> Result<(), EngineError> {
    check_data(&Value::Object(data.clone()))?;
    let form = initial_form(screen, data)?;
    for node in flatten(&screen.layout.children) {
        if !shows_text(node, data, &form)? {
            return Err(invalid());
        }
        if is_input(node) {
            let mut initial = node.clone();
            initial.required = None;
            initial.min_chars = None;
            initial.min_selected_items = None;
            validate_value(
                &initial,
                data,
                form.get(node.name.as_ref().ok_or_else(invalid)?)
                    .ok_or_else(invalid)?,
            )?;
        }
    }
    Ok(())
}
fn initial_form(
    screen: &Screen,
    data: &Map<String, Value>,
) -> Result<Map<String, Value>, EngineError> {
    let mut form = Map::new();
    for node in flatten(&screen.layout.children)
        .into_iter()
        .filter(|n| is_input(n))
    {
        let value = match &node.init_value {
            Some(value) => resolve(value, data, &Map::new())?,
            None => match node.r#type.as_str() {
                "CheckboxGroup" => json!([]),
                "OptIn" => json!(false),
                _ => json!(""),
            },
        };
        form.insert(node.name.clone().ok_or_else(invalid)?, value);
    }
    Ok(form)
}
pub(crate) fn options(node: &Node, data: &Map<String, Value>) -> Result<Vec<String>, EngineError> {
    let value = resolve(
        node.data_source.as_ref().ok_or_else(invalid)?,
        data,
        &Map::new(),
    )?;
    let rows = value
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= option_limit(&node.r#type))
        .ok_or_else(invalid)?;
    let mut ids = Vec::new();
    let mut selectable = Vec::new();
    for row in rows {
        let properties = row.as_object().ok_or_else(invalid)?;
        if properties.keys().any(|key| {
            !matches!(
                key.as_str(),
                "id" | "title" | "description" | "metadata" | "enabled"
            )
        }) || [("description", 300), ("metadata", 20)]
            .iter()
            .any(|(key, max)| {
                properties
                    .get(*key)
                    .is_some_and(|v| !v.as_str().is_some_and(|s| bounded(s, *max)))
            })
            || properties.get("enabled").is_some_and(|v| !v.is_boolean())
        {
            return Err(invalid());
        }
        let id = row["id"]
            .as_str()
            .filter(|s| bounded(s, 80))
            .ok_or_else(invalid)?;
        if !row["title"].as_str().is_some_and(|s| bounded(s, 30)) || ids.iter().any(|s| s == id) {
            return Err(invalid());
        }
        ids.push(id.to_owned());
        if row["enabled"] != false {
            selectable.push(id.to_owned());
        }
    }
    Ok(selectable)
}
fn validate_form(
    screen: &Screen,
    data: &Map<String, Value>,
    form: &Map<String, Value>,
) -> Result<(), EngineError> {
    check_data(&Value::Object(data.clone()))?;
    check_data(&Value::Object(form.clone()))?;
    let nodes = flatten(&screen.layout.children);
    if form.keys().any(|key| {
        !nodes
            .iter()
            .any(|n| n.name.as_ref() == Some(key) && is_input(n))
    }) {
        return Err(invalid());
    }
    for node in nodes {
        if !shows_text(node, data, form)? {
            return Err(invalid());
        }
        if is_input(node) {
            validate_value(
                node,
                data,
                form.get(node.name.as_ref().ok_or_else(invalid)?)
                    .ok_or_else(invalid)?,
            )?;
        }
    }
    Ok(())
}
fn validate_value(
    node: &Node,
    data: &Map<String, Value>,
    value: &Value,
) -> Result<(), EngineError> {
    let required = node.required == Some(true);
    let valid = match node.r#type.as_str() {
        "OptIn" => value.as_bool().is_some_and(|v| !required || v),
        "CheckboxGroup" => {
            let choices = options(node, data)?;
            value.as_array().is_some_and(|values| {
                let unique: std::collections::BTreeSet<_> =
                    values.iter().filter_map(Value::as_str).collect();
                unique.len() == values.len()
                    && values.len()
                        >= node
                            .min_selected_items
                            .unwrap_or(0)
                            .max(usize::from(required))
                    && values.len() <= node.max_selected_items.unwrap_or(20)
                    && unique.iter().all(|s| choices.iter().any(|id| id == s))
            })
        }
        "Dropdown" | "RadioButtonsGroup" => {
            let choices = options(node, data)?;
            value
                .as_str()
                .is_some_and(|s| (!required && s.is_empty()) || choices.iter().any(|id| id == s))
        }
        "DatePicker" => value.as_str().is_some_and(|s| {
            (!required && s.is_empty())
                || (date(s)
                    && node.min_date.as_deref().is_none_or(|min| s >= min)
                    && node.max_date.as_deref().is_none_or(|max| s <= max))
        }),
        _ => value.as_str().is_some_and(|s| {
            let length = s.chars().count();
            // A blank answer leaves an optional field unanswered; `bounded` would
            // reject whitespace-only text, so it is checked only for its limits.
            if !required && s.trim().is_empty() {
                return length <= answer_limit(node)
                    && !s.chars().any(|c| c.is_control() && c != '\n');
            }
            bounded(s, answer_limit(node))
                && length >= node.min_chars.unwrap_or(0)
                && match node.input_type.as_deref() {
                    Some("number") => s.parse::<f64>().is_ok_and(f64::is_finite),
                    Some("email") => s.split_once('@').is_some_and(|(a, b)| {
                        !a.is_empty() && !b.is_empty() && !s.chars().any(char::is_whitespace)
                    }),
                    _ => true,
                }
        }),
    };
    if valid {
        Ok(())
    } else {
        Err(EngineError::Invalid(
            "Flow field value is missing, invalid, or outside its declared limits.",
        ))
    }
}
fn date(value: &str) -> bool {
    if value.len() != 10 || value.as_bytes()[4] != b'-' || value.as_bytes()[7] != b'-' {
        return false;
    }
    let parse = |a: usize, b: usize| {
        value
            .get(a..b)
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse::<u32>().ok())
    };
    let (Some(y), Some(m), Some(d)) = (parse(0, 4), parse(5, 7), parse(8, 10)) else {
        return false;
    };
    let max = match m {
        4 | 6 | 9 | 11 => 30,
        2 => {
            if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) {
                29
            } else {
                28
            }
        }
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    };
    y > 0 && d > 0 && d <= max
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Step {
    pub screen: String,
    pub form: Map<String, Value>,
}
pub(crate) fn complete(
    definition: &Definition,
    start: &str,
    initial: &Map<String, Value>,
    steps: &[Step],
) -> Result<Map<String, Value>, EngineError> {
    if steps.is_empty() || steps.len() > 32 {
        return Err(invalid());
    }
    let mut current = start;
    let mut data = initial.clone();
    for (index, step) in steps.iter().enumerate() {
        if step.screen != current {
            return Err(EngineError::Invalid(
                "Flow completion does not follow its offered screens.",
            ));
        }
        let screen = definition.screen(current)?;
        let mut form = initial_form(screen, &data)?;
        form.extend(step.form.clone());
        validate_form(screen, &data, &form)?;
        let footer = flatten(&screen.layout.children)
            .into_iter()
            .find(|n| n.r#type == "Footer")
            .ok_or_else(invalid)?;
        match footer.on_click_action.as_ref().ok_or_else(invalid)? {
            Action::Navigate { next, payload } => {
                data = resolve(&Value::Object(payload.clone()), &data, &form)?
                    .as_object()
                    .cloned()
                    .ok_or_else(invalid)?;
                check_data(&Value::Object(data.clone()))?;
                current = &next.name;
            }
            Action::Complete { payload } if index + 1 == steps.len() => {
                let response = resolve(&Value::Object(payload.clone()), &data, &form)?;
                check_data(&response)?;
                return response.as_object().cloned().ok_or_else(invalid);
            }
            Action::Complete { .. } | Action::DataExchange { .. } => return Err(invalid()),
        }
    }
    Err(EngineError::Invalid(
        "Flow completion must reach a terminal complete action.",
    ))
}

/// Validate defaults and submitted fields before deriving a single Footer action.
pub(crate) fn step_action(
    screen: &Screen,
    data: &Map<String, Value>,
    submitted: &Map<String, Value>,
) -> Result<Action, EngineError> {
    let mut form = initial_form(screen, data)?;
    form.extend(submitted.clone());
    validate_form(screen, data, &form)?;
    let footer = flatten(&screen.layout.children)
        .into_iter()
        .find(|n| n.r#type == "Footer")
        .ok_or_else(invalid)?;
    let resolved = |payload: &Map<String, Value>| -> Result<Map<String, Value>, EngineError> {
        let value = resolve(&Value::Object(payload.clone()), data, &form)?;
        check_data(&value)?;
        value.as_object().cloned().ok_or_else(invalid)
    };
    match footer.on_click_action.as_ref().ok_or_else(invalid)? {
        Action::Navigate { next, payload } => Ok(Action::Navigate {
            next: next.clone(),
            payload: resolved(payload)?,
        }),
        Action::Complete { payload } => Ok(Action::Complete {
            payload: resolved(payload)?,
        }),
        Action::DataExchange { payload } => Ok(Action::DataExchange {
            payload: resolved(payload)?,
        }),
    }
}
