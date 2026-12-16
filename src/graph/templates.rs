//! Template Graph operations preserve Paloma's filters, field selection, and deletion shapes.

use crate::{
    engine::EngineError,
    params::Params,
    state::AppState,
    template_components::{self, Component, ParameterFormat},
    templates::{Category, Draft, Patch, Status, Template},
};
use axum::http::Method;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

pub(super) fn dispatch(
    state: &AppState,
    version: &str,
    id: &str,
    is_node: bool,
    action: Option<&str>,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    match (is_node, method) {
        (true, &Method::POST) if action == Some("unpause") => {
            state.unpause_template(id)?;
            Ok(json!({"success":true}))
        }
        (false, &Method::POST) if matches!(action, Some("archive" | "unarchive")) => {
            state.archive_templates(id, &hsm_ids(params)?, action == Some("archive"))
        }
        _ if action.is_some() => Err(EngineError::Invalid("Unsupported template operation.")),
        (false, &Method::POST) => create(state, id, params),
        (false, &Method::GET) => list(state, version, id, params),
        (false, &Method::DELETE) => {
            state.delete_templates(
                id,
                name(params.required("name")?)?,
                params.string("hsm_id")?,
            )?;
            Ok(json!({"success":true}))
        }
        (true, &Method::GET) => {
            let db = state.inner.db.read();
            let template = db
                .templates
                .get(id)
                .ok_or(EngineError::Invalid("Unknown template."))?;
            selected(template, params.fields())
        }
        (true, &Method::POST) => {
            if params.value("name").is_some()
                || params.value("language").is_some()
                || params.value("status").is_some()
            {
                return Err(EngineError::Invalid(
                    "Template name, language, and status cannot be edited through Graph.",
                ));
            }
            unsupported(params)?;
            let category = params.string("category")?.map(category).transpose()?;
            let current = state
                .inner
                .db
                .read()
                .templates
                .get(id)
                .map(|template| template.category)
                .ok_or(EngineError::Invalid("Unknown template."))?;
            if category.is_some_and(|category| {
                category != current
                    && (category == Category::Authentication || current == Category::Authentication)
            }) {
                return Err(EngineError::Invalid(
                    "Moving a template into or out of AUTHENTICATION is not implemented.",
                ));
            }
            if current == Category::Authentication {
                return edit_authentication(state, id, params);
            }
            let parameter_format = parameter_format(params)?;
            let components = components(params, false)?;
            let message_send_ttl_seconds = ttl(params)?;
            if category.is_none()
                && parameter_format.is_none()
                && components.is_none()
                && message_send_ttl_seconds.is_none()
            {
                return Err(EngineError::Missing(
                    "Supply category, parameter_format, components, or message_send_ttl_seconds to edit a template.",
                ));
            }
            state.edit_template(
                id,
                Patch {
                    category,
                    parameter_format,
                    components,
                    authentication: None,
                    message_send_ttl_seconds,
                },
            )?;
            Ok(json!({"success":true}))
        }
        _ => Err(EngineError::Invalid("Unsupported template operation.")),
    }
}

/// Meta allows up to 100 template IDs per archive or unarchive request. An empty, missing
/// or longer list is code 100; Meta documents no error for it.
fn hsm_ids(params: &Params) -> Result<Vec<String>, EngineError> {
    const ERROR: &str = "hsm_ids must be an array of 1 to 100 template IDs.";
    let value = params
        .value("hsm_ids")
        .ok_or(EngineError::Parameter(ERROR))?;
    let items: Vec<Value> = decode(value).map_err(|_| EngineError::Parameter(ERROR))?;
    if items.is_empty() || items.len() > 100 {
        return Err(EngineError::Parameter(ERROR));
    }
    items
        .into_iter()
        .map(|item| match item {
            Value::String(id) if !id.is_empty() => Ok(id),
            Value::Number(id) if id.is_u64() => Ok(id.to_string()),
            _ => Err(EngineError::Parameter(ERROR)),
        })
        .collect()
}
/// `POST /{waba}/message_templates`.
fn create(state: &AppState, id: &str, params: &Params) -> Result<Value, EngineError> {
    let category = category(params.required("category")?)?;
    let (parameter_format, components, authentication) = if category == Category::Authentication {
        // The one code parameter is positional; the text is preset.
        let spec = super::authentication::components(params, false)?;
        (ParameterFormat::Positional, Vec::new(), Some(spec))
    } else {
        let format = parameter_format(params)?.unwrap_or_default();
        let components =
            components(params, true)?.ok_or(EngineError::Missing("components is required."))?;
        template_components::validate(format, &components)?;
        (format, components, None)
    };
    let draft = Draft {
        name: name(params.required("name")?)?.into(),
        language: language(params.required("language")?)?.into(),
        category,
        parameter_format,
        components,
        authentication,
        message_send_ttl_seconds: ttl(params)?,
    };
    unsupported(params)?;
    let template = state.create_template(id, draft)?;
    Ok(json!({"id":template.id,"status":template.status,"category":template.category}))
}
/// Edits an authentication template: its components and TTL, as on creation.
fn edit_authentication(state: &AppState, id: &str, params: &Params) -> Result<Value, EngineError> {
    if params.value("parameter_format").is_some() {
        return Err(EngineError::Parameter(
            "Authentication templates have no parameter_format to edit.",
        ));
    }
    let authentication = params
        .value("components")
        .map(|_| super::authentication::components(params, false))
        .transpose()?;
    let message_send_ttl_seconds = ttl(params)?;
    if authentication.is_none() && message_send_ttl_seconds.is_none() {
        return Err(EngineError::Missing(
            "Supply components or message_send_ttl_seconds to edit an authentication template.",
        ));
    }
    state.edit_template(
        id,
        Patch {
            category: None,
            parameter_format: None,
            components: None,
            authentication,
            message_send_ttl_seconds,
        },
    )?;
    Ok(json!({"success":true}))
}
/// Meta's docs show both `NAMED` and `named`; the stored form is uppercase.
fn parameter_format(params: &Params) -> Result<Option<ParameterFormat>, EngineError> {
    params
        .string("parameter_format")?
        .map(|format| match format {
            "POSITIONAL" | "positional" => Ok(ParameterFormat::Positional),
            "NAMED" | "named" => Ok(ParameterFormat::Named),
            _ => Err(EngineError::Invalid(
                "parameter_format must be NAMED or POSITIONAL.",
            )),
        })
        .transpose()
}
/// An integer, or its decimal text in a URL-encoded body.
pub(super) fn ttl(params: &Params) -> Result<Option<i64>, EngineError> {
    params
        .value("message_send_ttl_seconds")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_i64()
                .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
                .ok_or(EngineError::Parameter(
                    "message_send_ttl_seconds must be an integer.",
                ))
        })
        .transpose()
}
fn unsupported(params: &Params) -> Result<(), EngineError> {
    if params.value("allow_category_change").is_some() && params.boolean("allow_category_change")? {
        return Err(EngineError::Invalid(
            "Automatic template category reassignment is not implemented.",
        ));
    }
    Ok(())
}
fn components(params: &Params, required: bool) -> Result<Option<Vec<Component>>, EngineError> {
    let Some(value) = params.value("components") else {
        return if required {
            Err(EngineError::Missing("components is required."))
        } else {
            Ok(None)
        };
    };
    decode::<Vec<Component>>(value).map(Some).map_err(|_|EngineError::Invalid("components must contain BODY text with optional TEXT HEADER, FOOTER, and BUTTONS; media headers, or the documented button types."))
}
pub(super) fn decode<T: DeserializeOwned>(value: &Value) -> Result<T, serde_json::Error> {
    if let Some(text) = value.as_str() {
        serde_json::from_str(text)
    } else {
        serde_json::from_value(value.clone())
    }
}
pub(super) fn name(value: &str) -> Result<&str, EngineError> {
    if value.is_empty()
        || value.len() > 512
        || !value
            .bytes()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'_')
    {
        return Err(EngineError::Parameter(
            "Template names must contain 1 to 512 lowercase ASCII letters, digits, or underscores.",
        ));
    }
    Ok(value)
}
pub(super) fn language(value: &str) -> Result<&str, EngineError> {
    let (base, region) = value
        .split_once('_')
        .map_or((value, None), |(base, region)| (base, Some(region)));
    if !(2..=3).contains(&base.len())
        || !base.bytes().all(|ch| ch.is_ascii_lowercase())
        || region.is_some_and(|region| {
            region.len() != 2 || !region.bytes().all(|ch| ch.is_ascii_uppercase())
        })
    {
        return Err(EngineError::Parameter(
            "language must be a locale such as en or en_US.",
        ));
    }
    Ok(value)
}
pub(super) fn category(value: &str) -> Result<Category, EngineError> {
    match value {
        // Meta's fundamentals examples use lowercase categories.
        "MARKETING" | "marketing" => Ok(Category::Marketing),
        "UTILITY" | "utility" => Ok(Category::Utility),
        // A valid Meta category the emulator cannot build yet.
        "AUTHENTICATION" | "authentication" => Ok(Category::Authentication),
        _ => Err(EngineError::Parameter(
            "category must be MARKETING, UTILITY, or AUTHENTICATION.",
        )),
    }
}

/// Message template fields Palomar does not model; as on Graph, requesting a valid
/// field that has no value omits it. The list follows the fields pinned Pywa requests.
const UNSET_FIELDS: [&str; 8] = [
    "message_send_ttl_seconds",
    "correct_category",
    "previous_category",
    "library_template_name",
    "quality_score",
    "cta_url_link_tracking_opted_out",
    "sub_category",
    "degrees_of_freedom_spec",
];

pub(super) fn selected(template: &Template, fields: Option<&str>) -> Result<Value, EngineError> {
    let mut value = json!(template);
    if let Some(object) = value.as_object_mut() {
        object.remove("waba_id");
        object.remove("previous_status");
        if let Some(spec) = object.remove("authentication") {
            let spec = serde_json::from_value(spec)
                .map_err(|_| EngineError::Invalid("Template fields unavailable."))?;
            object.insert(
                "components".into(),
                super::authentication::read_back(template, &spec),
            );
        }
        // Meta reports an unrejected template's reason as NONE rather than null.
        if object.get("rejected_reason").is_some_and(Value::is_null) {
            object.insert("rejected_reason".into(), json!("NONE"));
        }
    }
    if let Some(fields) = fields {
        let fields = fields.split(',').map(str::trim).collect::<Vec<_>>();
        let object = value
            .as_object_mut()
            .ok_or(EngineError::Invalid("Template fields unavailable."))?;
        if fields
            .iter()
            .any(|field| !object.contains_key(*field) && !UNSET_FIELDS.contains(field))
        {
            return Err(EngineError::Invalid("Unknown template field requested."));
        }
        object.retain(|key, _| key == "id" || fields.contains(&key.as_str()));
    }
    Ok(value)
}

fn list(
    state: &AppState,
    version: &str,
    waba: &str,
    params: &Params,
) -> Result<Value, EngineError> {
    if params.value("before").is_some() {
        return Err(EngineError::Invalid(
            "Backward template pagination is not implemented; use after.",
        ));
    }
    let name = params.string("name")?;
    let language = params.string("language")?;
    let category = params.string("category")?.map(category).transpose()?;
    let status = params
        .string("status")?
        .map(|value| {
            serde_json::from_value::<Status>(json!(value))
                .map_err(|_| EngineError::Invalid("Unknown template status filter."))
        })
        .transpose()?;
    let limit = params
        .value("limit")
        .map(|value| {
            value
                .as_u64()
                .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
                .filter(|value| (1..=100).contains(value))
                .ok_or(EngineError::Invalid("limit must be between 1 and 100."))
        })
        .transpose()?
        .unwrap_or(25);
    let after = params.string("after")?.map(parse_cursor).transpose()?;
    let db = state.inner.db.read();
    let candidates = db
        .templates
        .values()
        .filter(|item| {
            item.waba_id == waba
                && name.is_none_or(|name| item.name.contains(name))
                && language.is_none_or(|language| item.language == language)
                && category.is_none_or(|category| item.category == category)
                && status.is_none_or(|status| item.status == status)
        })
        .collect::<Vec<_>>();
    let items = candidates
        .iter()
        .copied()
        .filter(|item| after.is_none_or(|after| item.id.as_str() > after))
        .take(usize::try_from(limit).map_err(|_| EngineError::Invalid("Invalid page size."))?)
        .collect::<Vec<_>>();
    let data = items
        .iter()
        .map(|item| selected(item, params.fields()))
        .collect::<Result<Vec<_>, _>>()?;
    let mut result = json!({"data":data});
    if let (Some(first), Some(last)) = (items.first(), items.last()) {
        result["paging"] = json!({"cursors":{"before":cursor(&first.id),"after":cursor(&last.id)}});
        if candidates.iter().any(|item| item.id > last.id) {
            let mut url = reqwest::Url::parse(&format!(
                "{}/{version}/{waba}/message_templates",
                state.inner.config.base_url()
            ))
            .map_err(|_| EngineError::Invalid("Invalid pagination origin."))?;
            {
                let mut pairs = url.query_pairs_mut();
                pairs
                    .append_pair("after", &cursor(&last.id))
                    .append_pair("limit", &limit.to_string());
                for key in ["name", "language", "category", "status", "fields"] {
                    if let Some(value) = params.string(key)? {
                        pairs.append_pair(key, value);
                    }
                }
            }
            result["paging"]["next"] = json!(url.as_str());
        }
    }
    Ok(result)
}
pub(super) fn cursor(id: &str) -> String {
    format!("palomar-template-{id}")
}
fn parse_cursor(value: &str) -> Result<&str, EngineError> {
    value
        .strip_prefix("palomar-template-")
        .filter(|id| id.len() == 16 && id.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or(EngineError::Invalid("Invalid template pagination cursor."))
}
