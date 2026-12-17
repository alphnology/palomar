//! Graph-shaped Flow metadata, paging, and lifecycle operations; JSON assets use a separate adapter.

use axum::http::Method;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{
    engine::EngineError,
    flows::{Draft, EndpointChange, Flow, Patch},
    params::Params,
    state::AppState,
};

pub(super) fn dispatch(
    state: &AppState,
    version: &str,
    id: &str,
    collection: bool,
    edge: Option<&str>,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    let allowed: &[&str] = match (collection, edge, method) {
        (true, _, &Method::POST) => &[
            "name",
            "categories",
            "endpoint_uri",
            "clone_flow_id",
            "flow_json",
            "publish",
        ],
        (true, _, &Method::GET) => &["fields", "limit", "after", "before"],
        (false, None, &Method::POST) => &["name", "categories", "endpoint_uri"],
        (_, _, &Method::GET) => &["fields"],
        _ => &[],
    };
    if params
        .entries()
        .any(|(key, _)| key != "access_token" && !allowed.contains(&key.as_str()))
    {
        return Err(EngineError::Invalid(
            "Unsupported Flow parameter; use the documented management subset.",
        ));
    }
    match (collection, edge, method) {
        (true, _, &Method::POST) => {
            let asset = params.value("flow_json").map(|value| {
                value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned)
            });
            let flow = state.create_flow(
                id,
                Draft {
                    name: params.required("name")?.into(),
                    categories: decode(params, "categories")?
                        .ok_or(EngineError::Missing("categories is required."))?,
                    endpoint_uri: params.string("endpoint_uri")?.map(str::to_owned),
                    clone_flow_id: params.string("clone_flow_id")?.map(str::to_owned),
                    asset,
                    publish: if params.contains("publish") {
                        params.boolean("publish")?
                    } else {
                        false
                    },
                },
            )?;
            // `success` reports that the Flow was saved, with any errors beside it,
            // as in Meta's create example.
            Ok(
                json!({"id":flow.metadata.id,"success":true,"validation_errors":flow.validation_errors}),
            )
        }
        (true, _, &Method::GET) => list(state, version, id, params),
        (false, None, &Method::GET) => read(state, id, params.fields()),
        (false, None, &Method::POST) => {
            state.edit_flow(id, patch(params)?)?;
            Ok(json!({"success":true}))
        }
        (false, None, &Method::DELETE) => {
            state.flow_lifecycle(id, "delete")?;
            Ok(json!({"success":true}))
        }
        (false, Some(action @ ("publish" | "deprecate")), &Method::POST) => {
            state.flow_lifecycle(id, action)?;
            Ok(json!({"success":true}))
        }
        (false, Some("assets"), &Method::GET) => {
            let db = state.inner.db.read();
            let flow = db
                .flows
                .get(id)
                .ok_or(EngineError::Invalid("Unknown Flow."))?;
            Ok(json!({"data": if flow.asset.is_some() {
                vec![json!({"name":"flow.json","asset_type":"FLOW_JSON","download_url":format!("{}/_palomar/flows/{id}/asset",state.inner.config.base_url())})]
            } else { vec![] }}))
        }
        _ => Err(EngineError::Invalid(
            "This Flow operation is not implemented.",
        )),
    }
}

fn patch(params: &Params) -> Result<Patch, EngineError> {
    let patch = Patch {
        name: params.string("name")?.map(str::to_owned),
        categories: decode(params, "categories")?,
        // An empty endpoint_uri clears it (Palomar's choice; Meta documents none).
        endpoint_uri: match params.string("endpoint_uri")? {
            None => EndpointChange::Keep,
            Some("") => EndpointChange::Clear,
            Some(uri) => EndpointChange::Set(uri.into()),
        },
    };
    if patch.name.is_none()
        && patch.categories.is_none()
        && matches!(patch.endpoint_uri, EndpointChange::Keep)
    {
        return Err(EngineError::Missing(
            "Supply name, categories, or endpoint_uri to update a Flow.",
        ));
    }
    Ok(patch)
}

fn decode<T: DeserializeOwned>(params: &Params, key: &str) -> Result<Option<T>, EngineError> {
    params
        .value(key)
        .map(|value| {
            let value = match value {
                Value::String(text) => serde_json::from_str(text)
                    .map_err(|_| EngineError::Invalid("Expected JSON Flow parameters."))?,
                value => value.clone(),
            };
            serde_json::from_value(value)
                .map_err(|_| EngineError::Invalid("Use supported Flow categories."))
        })
        .transpose()
}

/// `GET /{flow-id}`. The owner and app objects are Palomar's shape, `{id, name}` as a
/// default read of each node returns: Meta elides both in its example.
fn read(state: &AppState, id: &str, fields: Option<&str>) -> Result<Value, EngineError> {
    let requested = requested_fields(fields)?;
    state.locked(|db, events| selected_flow(state, db, events, id, fields, &requested))
}

/// Build a read under the caller's mutation locks so a collection stays consistent
/// even when reading it issues preview links.
fn selected_flow(
    state: &AppState,
    db: &mut crate::model::Db,
    events: &mut crate::events::EventBus,
    id: &str,
    fields: Option<&str>,
    requested: &[&str],
) -> Result<Value, EngineError> {
    let flow = db
        .flows
        .get(id)
        .ok_or(EngineError::Invalid("Unknown Flow."))?;
    let mut value = derived(db, flow, requested, requested_phone(requested))?;
    if requested.contains(&"application") {
        value["application"]["link"] = json!(format!("{}/portal", state.inner.config.base_url()));
    }
    if requested.iter().any(|field| field.starts_with("preview")) {
        let preview = state.flow_preview(
            db,
            events,
            id,
            requested.contains(&"preview.invalidate(true)"),
        )?;
        value["preview"] = json!({
            "preview_url": format!("{}/portal/flows/{id}/preview?token={}", state.inner.config.base_url(), preview.token),
            "expires_at": timestamp(preview.expires_at),
        });
    }
    selected(value, fields)
}

/// Reject invalid field modifiers before a read can invalidate a shared link.
fn requested_fields(fields: Option<&str>) -> Result<Vec<&str>, EngineError> {
    let requested: Vec<_> = fields
        .map(super::fields::split)
        .transpose()?
        .unwrap_or_default()
        .into_iter()
        .filter(|field| !field.is_empty())
        .collect();
    for field in &requested {
        if matches!(
            *field,
            "id" | "name"
                | "categories"
                | "status"
                | "validation_errors"
                | "json_version"
                | "data_api_version"
                | "endpoint_uri"
                | "updated_at"
                | "whatsapp_business_account"
                | "application"
                | "data_channel_uri"
                | "preview"
                | "preview.invalidate(true)"
                | "preview.invalidate(false)"
                | "health_status"
        ) {
            continue;
        }
        if field
            .strip_prefix("health_status.phone_number(")
            .and_then(|rest| rest.strip_suffix(')'))
            .is_some_and(|phone| {
                !phone.is_empty() && phone.len() <= 32 && phone.bytes().all(|b| b.is_ascii_digit())
            })
        {
            continue;
        }
        return Err(EngineError::Invalid("Unknown or unsupported Flow field."));
    }
    Ok(requested)
}

fn requested_phone<'a>(requested: &[&'a str]) -> Option<&'a str> {
    requested.iter().find_map(|field| {
        field
            .strip_prefix("health_status.phone_number(")
            .and_then(|rest| rest.strip_suffix(')'))
    })
}

/// A Flow's stored fields plus the ones derived from account state: owner, app and, when
/// requested, health.
fn derived(
    db: &crate::model::Db,
    flow: &Flow,
    requested: &[&str],
    phone: Option<&str>,
) -> Result<Value, EngineError> {
    let mut value = view(flow);
    let waba = &flow.metadata.waba_id;
    if requested.contains(&"whatsapp_business_account") {
        let owner = db
            .wabas
            .get(waba)
            .ok_or(EngineError::Invalid("Unknown Flow owner."))?;
        value["whatsapp_business_account"] = json!({
            "id": waba, "name": owner.name, "timezone_id": owner.timezone_id(),
        });
    }
    if requested.contains(&"application") {
        value["application"] = json!({"id": db.app_id, "name": "Palomar"});
    }
    if requested
        .iter()
        .any(|field| field.starts_with("health_status"))
    {
        value["health_status"] = health(db, flow, phone)?;
    }
    Ok(value)
}

/// Meta's messaging health with the Flow as its first entity. The Flow is `BLOCKED` while
/// a draft fails a publishing check Palomar enforces, or once it is deprecated; Palomar
/// never throttles or blocks a published Flow, so that is `AVAILABLE`. Meta documents no
/// wording for a deprecated Flow's error, and shows code 131000 for publishing checks,
/// which Palomar uses for both.
fn health(db: &crate::model::Db, flow: &Flow, phone: Option<&str>) -> Result<Value, EngineError> {
    let waba = flow.metadata.waba_id.as_str();
    if let Some(phone) = phone
        && db.phone_waba(phone).ok() != Some(waba)
    {
        return Err(EngineError::Parameter(
            "health_status.phone_number must name a phone number of the Flow's WhatsApp Business Account.",
        ));
    }
    let problem = match flow.metadata.status {
        crate::flows::Status::Published => None,
        crate::flows::Status::Deprecated => {
            Some("The Flow is deprecated, so it can no longer be sent or opened.")
        }
        crate::flows::Status::Draft => crate::flows::publish_problem(db, flow),
    };
    let mut entity =
        json!({"entity_type": "FLOW", "id": flow.metadata.id, "can_send_message": "AVAILABLE"});
    if let Some(problem) = problem {
        entity["can_send_message"] = json!("BLOCKED");
        entity["errors"] = json!([{"error_code": 131_000, "error_description": problem,
            "possible_solution": "/documentation/business-messaging/whatsapp/flows/guides/healthmonitoring#publishing-checks"}]);
    }
    let mut health = super::nodes::health_status(db, waba, phone);
    if problem.is_some() {
        health["can_send_message"] = json!("BLOCKED");
    }
    if let Some(entities) = health["entities"].as_array_mut() {
        entities.insert(0, entity);
    }
    Ok(health)
}

fn view(flow: &Flow) -> Value {
    let asset = flow
        .asset
        .as_deref()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .unwrap_or(Value::Null);
    json!({"id":flow.metadata.id,"name":flow.metadata.name,"categories":flow.metadata.categories,"status":flow.metadata.status,
        "validation_errors":flow.validation_errors,"json_version":asset.get("version"),"data_api_version":asset.get("data_api_version"),
        "endpoint_uri":flow.metadata.endpoint_uri,"updated_at":timestamp(flow.updated_at)})
}

fn selected(value: Value, fields: Option<&str>) -> Result<Value, EngineError> {
    let Some(fields) = fields else {
        return Ok(value);
    };
    let mut result = json!({"id":value["id"]});
    for field in super::fields::split(fields)?
        .into_iter()
        .filter(|s| !s.is_empty())
    {
        let field = match field {
            "preview.invalidate(true)" | "preview.invalidate(false)" => "preview",
            field if field.starts_with("health_status.phone_number(") && field.ends_with(')') => {
                "health_status"
            }
            field => field,
        };
        if let Some(item) = value.get(field) {
            result[field] = item.clone();
        } else if field == "data_channel_uri" {
            // Deprecated in favour of endpoint_uri; Palomar keeps no separate value.
            result[field] = Value::Null;
        } else {
            return Err(EngineError::Invalid("Unknown or unsupported Flow field."));
        }
    }
    Ok(result)
}

fn list(
    state: &AppState,
    version: &str,
    waba: &str,
    params: &Params,
) -> Result<Value, EngineError> {
    let limit = params
        .value("limit")
        .map(|value| {
            value
                .as_u64()
                .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
                .filter(|n| (1..=100).contains(n))
                .ok_or(EngineError::Invalid("limit must be 1 to 100."))
        })
        .transpose()?
        .unwrap_or(25);
    let cursor = |key| {
        params
            .string(key)?
            .map(|cursor| {
                cursor
                    .strip_prefix("palomar-flow-")
                    .filter(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_digit()))
                    .ok_or(EngineError::Invalid("Invalid Flow cursor."))
            })
            .transpose()
    };
    let (after, before) = (cursor("after")?, cursor("before")?);
    if after.is_some() && before.is_some() {
        return Err(EngineError::Invalid("Supply after or before, not both."));
    }
    let limit = usize::try_from(limit).map_err(|_| EngineError::Invalid("Invalid page size."))?;
    state.locked(|db, events| {
        let owned: Vec<_> = db
            .flows
            .values()
            .filter(|flow| flow.metadata.waba_id == waba)
            .collect();
        // IDs are fixed-width digits, so string order is creation order.
        let start = match (after, before) {
            (Some(id), _) => owned.partition_point(|flow| flow.metadata.id.as_str() <= id),
            (_, Some(id)) => owned
                .partition_point(|flow| flow.metadata.id.as_str() < id)
                .saturating_sub(limit),
            _ => 0,
        };
        let end = match before {
            Some(id) => owned.partition_point(|flow| flow.metadata.id.as_str() < id),
            None => (start + limit).min(owned.len()),
        };
        let total = owned.len();
        let items = &owned[start..end];
        let requested = requested_fields(params.fields())?;
        let phone = requested_phone(&requested);
        // Validate every selected row before generating any preview links.
        for flow in items {
            derived(db, flow, &requested, phone)?;
        }
        let ids: Vec<_> = items.iter().map(|flow| flow.metadata.id.clone()).collect();
        let data = ids
            .iter()
            .map(|id| selected_flow(state, db, events, id, params.fields(), &requested))
            .collect::<Result<Vec<_>, _>>()?;
        let mut result = json!({"data":data});
        if let (Some(first), Some(last)) = (ids.first(), ids.last()) {
            let first = format!("palomar-flow-{first}");
            let last = format!("palomar-flow-{last}");
            let link = |key: &str, cursor: &str| -> Result<Value, EngineError> {
                let mut url = reqwest::Url::parse(&format!(
                    "{}/{version}/{waba}/flows",
                    state.inner.config.base_url()
                ))
                .map_err(|_| EngineError::Invalid("Invalid paging origin."))?;
                url.query_pairs_mut()
                    .append_pair(key, cursor)
                    .append_pair("limit", &limit.to_string());
                if let Some(fields) = params.fields() {
                    url.query_pairs_mut().append_pair("fields", fields);
                }
                Ok(json!(url.as_str()))
            };
            result["paging"] = json!({"cursors":{"before":first,"after":last}});
            if end < total {
                result["paging"]["next"] = link("after", &last)?;
            }
            if start > 0 {
                result["paging"]["previous"] = link("before", &first)?;
            }
        }
        Ok(result)
    })
}

// Gregorian civil date from days since the Unix epoch; UTC only, no host timezone.
// Clamp synthetic clocks to the four-digit year range accepted by Graph clients.
pub(super) fn timestamp(seconds: u64) -> String {
    let seconds = seconds.min(253_402_300_799);
    let days = seconds / 86_400 + 719_468;
    let era = days / 146_097;
    let day = days % 146_097;
    let year_in_era = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let mut year = year_in_era + era * 400;
    let day_in_year = day - (365 * year_in_era + year_in_era / 4 - year_in_era / 100);
    let month_shifted = (5 * day_in_year + 2) / 153;
    let date = day_in_year - (153 * month_shifted + 2) / 5 + 1;
    let month = if month_shifted < 10 {
        month_shifted + 3
    } else {
        month_shifted - 9
    };
    year += u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{date:02}T{:02}:{:02}:{:02}+0000",
        seconds % 86_400 / 3600,
        seconds % 3600 / 60,
        seconds % 60
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn flow_timestamps_handle_epoch_leap_days_and_extreme_test_clocks() {
        assert_eq!(super::timestamp(0), "1970-01-01T00:00:00+0000");
        assert_eq!(super::timestamp(951_782_400), "2000-02-29T00:00:00+0000");
        assert_eq!(super::timestamp(1_700_000_000), "2023-11-14T22:13:20+0000");
        assert_eq!(super::timestamp(u64::MAX), "9999-12-31T23:59:59+0000");
    }
}
