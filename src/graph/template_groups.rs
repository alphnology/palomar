//! Template group Graph operations, following Meta's template groups guide.

use axum::http::Method;
use serde_json::{Value, json};

use crate::{
    engine::EngineError,
    params::Params,
    state::AppState,
    template_groups::{GroupPatch, TemplateGroup},
};

/// `POST /{waba}/template_groups`. Meta documents no reading of the edge.
pub(super) fn create(
    state: &AppState,
    waba: &str,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    if method != Method::POST {
        return Err(EngineError::Invalid(
            "Unsupported template group operation.",
        ));
    }
    let templates = ids(params, "whatsapp_business_templates")?.ok_or(EngineError::Parameter(
        "whatsapp_business_templates must list at least one template ID.",
    ))?;
    let group = state.create_template_group(
        waba,
        params.required("name")?.to_owned(),
        params.string("description")?.map(str::to_owned),
        templates,
    )?;
    Ok(json!({"id":group.id}))
}

pub(super) fn node(
    state: &AppState,
    id: &str,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    match *method {
        Method::GET => read(state, id, params),
        Method::POST => {
            state.edit_template_group(
                id,
                GroupPatch {
                    name: params.string("name")?.map(str::to_owned),
                    description: params.string("description")?.map(str::to_owned),
                    add: ids(params, "add_templates")?.unwrap_or_default(),
                    remove: ids(params, "remove_templates")?.unwrap_or_default(),
                },
            )?;
            Ok(json!({"success":true}))
        }
        Method::DELETE => {
            state.delete_template_group(id)?;
            Ok(json!({"success":true}))
        }
        _ => Err(EngineError::Invalid(
            "Unsupported template group operation.",
        )),
    }
}

/// Template IDs as Meta's integers, or their decimal strings; a form body sends the
/// array as JSON text.
fn ids(params: &Params, key: &'static str) -> Result<Option<Vec<String>>, EngineError> {
    const ERROR: &str = "Template ID lists must be arrays of template IDs.";
    let Some(value) = params.value(key) else {
        return Ok(None);
    };
    let items: Vec<Value> = match value {
        Value::String(text) => {
            serde_json::from_str(text).map_err(|_| EngineError::Parameter(ERROR))?
        }
        Value::Array(items) => items.clone(),
        _ => return Err(EngineError::Parameter(ERROR)),
    };
    items
        .into_iter()
        .map(|item| match item {
            Value::Number(id) if id.is_u64() => Ok(id.to_string()),
            Value::String(id) if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()) => {
                Ok(id)
            }
            _ => Err(EngineError::Parameter(ERROR)),
        })
        .collect::<Result<_, _>>()
        .map(Some)
}

const FIELDS: [&str; 7] = [
    "name",
    "description",
    "creation_time",
    "update_time",
    "whatsapp_business_account",
    "whatsapp_business_templates",
    "id",
];

fn read(state: &AppState, id: &str, params: &Params) -> Result<Value, EngineError> {
    let db = state.inner.db.read();
    let group: &TemplateGroup = db
        .template_groups
        .get(id)
        .ok_or(EngineError::Invalid("Unknown template group."))?;
    let waba = db
        .wabas
        .get(&group.waba_id)
        .ok_or(EngineError::Invalid("Unknown business account."))?;
    // Meta's sample also shows the account's currency, which Palomar does not model.
    let details = super::nodes::waba_details(&db, &waba.id, &waba.name);
    let account: serde_json::Map<String, Value> =
        ["id", "name", "timezone_id", "message_template_namespace"]
            .into_iter()
            .filter_map(|key| {
                details
                    .get(key)
                    .map(|value| (key.to_owned(), value.clone()))
            })
            .collect();
    let templates = group
        .templates
        .iter()
        .filter_map(|template| db.templates.get(template))
        .map(|template| super::templates::selected(template, None))
        .collect::<Result<Vec<_>, _>>()?;
    let mut members = json!({"data":templates});
    if let (Some(first), Some(last)) = (group.templates.first(), group.templates.last()) {
        members["paging"] = json!({"cursors":{"before":super::templates::cursor(first),"after":super::templates::cursor(last)}});
    }
    let mut value = json!({
        "name": group.name,
        "creation_time": super::flows::timestamp(group.created_at),
        "update_time": super::flows::timestamp(group.updated_at),
        "whatsapp_business_account": account,
        "whatsapp_business_templates": members,
        "id": group.id,
    });
    if let Some(description) = &group.description {
        value["description"] = json!(description);
    }
    if let Some(fields) = params.fields() {
        let fields = fields.split(',').map(str::trim).collect::<Vec<_>>();
        if fields.iter().any(|field| !FIELDS.contains(field)) {
            return Err(EngineError::Invalid(
                "Unknown template group field requested.",
            ));
        }
        if let Some(object) = value.as_object_mut() {
            object.retain(|key, _| key == "id" || fields.contains(&key.as_str()));
        }
    }
    Ok(value)
}
