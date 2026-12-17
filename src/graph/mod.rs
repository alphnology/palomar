//! Version validation and node-kind dispatch are shared by every Graph resource.

mod authentication;
mod automation;
mod blocks;
mod calls;
mod commerce;
mod compliance;
mod contact_book;
mod fields;
mod flows;
mod media;
mod messages;
mod migration;
mod nodes;
mod pagination;
mod phone;
mod phone_numbers;
pub(crate) mod qr;
mod settings;
mod subscriptions;
mod template_groups;
mod templates;
mod usernames;
mod waba;

use axum::{
    Extension, Json,
    extract::{Path, Request, State, rejection::PathRejection},
    http::Method,
};
use serde_json::{Value, json};

use crate::{
    errors::GraphError,
    model::NodeKind,
    params::Params,
    state::{AppState, RequestId},
};

pub(crate) async fn node(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<(String, String)>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let Path((version, id)) =
        path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    dispatch(&state, &trace, &version, &id, None, request).await
}

/// `/{version}/{waba}/message_templates/{action}`: only `archive` and `unarchive` exist.
pub(crate) async fn template_action(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<(String, String, String)>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let Path((version, id, action)) =
        path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    if !matches!(action.as_str(), "archive" | "unarchive") {
        return Err(GraphError::missing(&trace));
    }
    let edge = format!("message_templates/{action}");
    dispatch(&state, &trace, &version, &id, Some(&edge), request).await
}

pub(crate) async fn edge(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<(String, String, String)>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let Path((version, id, edge)) =
        path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    dispatch(&state, &trace, &version, &id, Some(&edge), request).await
}

#[allow(
    clippy::too_many_lines,
    reason = "Graph resource routing stays in one table; resource behavior is delegated to adapters."
)]
async fn dispatch(
    state: &AppState,
    trace: &RequestId,
    version: &str,
    id: &str,
    edge: Option<&str>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    if !valid_version(version) {
        return Err(GraphError::invalid(trace, "API version must match vNN.N."));
    }
    let method = request.method().clone();
    // Upload sessions authenticate from the header and stream a raw file body.
    if edge.is_none() && id.starts_with("upload:") {
        return crate::uploads::session(state, trace, id, request)
            .await
            .map(Json);
    }
    if edge == Some("media") && method == Method::POST {
        return crate::media::upload(state, id, trace, request, crate::media::Uploader::Graph)
            .await
            .map(Json);
    }
    if edge == Some("assets") && method == Method::POST {
        return crate::flows::upload::asset(state, trace, id, request)
            .await
            .map(Json);
    }
    // Meta's reference documents this edge's body as multipart/form-data and its guide as
    // URL-encoded form data, so both are accepted.
    let multipart = (edge == Some("whatsapp_business_encryption") && method == Method::POST)
        .then_some(crate::flows::endpoint::KEY_FIELDS);
    let params = Params::parse_accepting_multipart(request, trace, multipart).await?;
    if id == "debug_token" && edge.is_none() {
        crate::credentials::authorize_app_reader(state, trace, &params)?;
        crate::http_faults::apply(state, trace, id, edge, &method).await?;
        return crate::credentials::debug_token(state, trace, &method, &params).map(Json);
    }
    // Graph resolves `app` to the app that owns the token; Palomar emulates one app.
    if id == "app" && edge.is_none() && method == Method::GET {
        crate::credentials::authorize_app_reader(state, trace, &params)?;
        crate::http_faults::apply(state, trace, id, edge, &method).await?;
        // Credentials may be revoked while an injected delay is pending.
        crate::credentials::authorize_app_reader(state, trace, &params)?;
        let app = app_node(&state.inner.db.read());
        return select_fields(app, &params, trace, &[]);
    }
    if id == "me" && edge == Some("permissions") {
        crate::credentials::me_permissions(state, trace, &method, &params)?;
        crate::http_faults::apply(state, trace, id, edge, &method).await?;
        // Read again: the credential may be revoked or narrowed during an injected delay.
        let permissions = crate::credentials::me_permissions(state, trace, &method, &params)?;
        return Ok(Json(permissions));
    }
    state.authorize_graph(params.token(), id, &method, trace)?;
    crate::http_faults::apply(state, trace, id, edge, &method).await?;
    // Credentials may be revoked while an injected delay is pending.
    state.authorize_graph(params.token(), id, &method, trace)?;
    let kind = state
        .inner
        .db
        .read()
        .kind_of(id)
        .ok_or_else(|| GraphError::invalid(trace, "The requested object does not exist."))?;
    if kind == NodeKind::Phone
        && edge.is_none()
        && method == Method::POST
        && params.contains("username")
    {
        return Err(GraphError::invalid(
            trace,
            "Use the dedicated /{phone}/username edge to change a business username.",
        ));
    }
    if kind == NodeKind::Phone && edge == Some("whatsapp_business_encryption") {
        return crate::flows::endpoint::key(state, trace, id, &method, &params)
            .await
            .map(Json);
    }
    if matches!((kind, edge), (NodeKind::Waba, Some("flows"))) || kind == NodeKind::Flow {
        return flows::dispatch(
            state,
            version,
            id,
            kind == NodeKind::Waba,
            if kind == NodeKind::Waba { None } else { edge },
            &method,
            &params,
        )
        .map(Json)
        .map_err(|error| GraphError::engine(trace, error));
    }
    if matches!(
        (kind, edge),
        (
            NodeKind::Waba,
            Some("message_templates" | "message_templates/archive" | "message_templates/unarchive")
        ) | (NodeKind::Template, None | Some("unpause"))
    ) {
        let action = edge.and_then(|edge| {
            edge.strip_prefix("message_templates/")
                .or_else(|| (edge == "unpause").then_some(edge))
        });
        return templates::dispatch(
            state,
            version,
            id,
            matches!(kind, NodeKind::Template),
            action,
            &method,
            &params,
        )
        .map(Json)
        .map_err(|error| GraphError::engine(trace, error));
    }
    if kind == NodeKind::Waba && matches!(edge, Some("migrate_message_templates" | "migrate_flows"))
    {
        if method != Method::POST {
            return Err(GraphError::invalid(
                trace,
                "Unsupported migration operation.",
            ));
        }
        // The token must also cover the source account; a WABA-scoped credential covers
        // only one.
        let source =
            migration::source(&params).map_err(|error| GraphError::engine(trace, error))?;
        state.authorize_graph(params.token(), &source, &Method::GET, trace)?;
        return if edge == Some("migrate_flows") {
            migration::flows(state, id, &params)
        } else {
            migration::templates(state, id, &params)
        }
        .map(Json)
        .map_err(|error| GraphError::engine(trace, error));
    }
    if kind == NodeKind::Waba && edge == Some("upsert_message_templates") && method == Method::POST
    {
        return authentication::upsert(state, id, &params)
            .map(Json)
            .map_err(|error| GraphError::engine(trace, error));
    }
    if kind == NodeKind::Waba && edge == Some("message_template_previews") && method == Method::GET
    {
        return authentication::previews(&params)
            .map(Json)
            .map_err(|error| GraphError::engine(trace, error));
    }
    if matches!((kind, edge), (NodeKind::Waba, Some("template_groups"))) {
        return template_groups::create(state, id, &method, &params)
            .map(Json)
            .map_err(|error| GraphError::engine(trace, error));
    }
    if kind == NodeKind::TemplateGroup && edge.is_none() {
        return template_groups::node(state, id, &method, &params)
            .map(Json)
            .map_err(|error| GraphError::engine(trace, error));
    }
    if matches!((kind, edge), (NodeKind::App, Some("uploads"))) && method == Method::POST {
        return crate::uploads::start(state, &params)
            .map(Json)
            .map_err(|error| GraphError::engine(trace, error));
    }
    if matches!((kind, edge), (NodeKind::Phone, Some("marketing_messages")))
        && method == Method::POST
    {
        return messages::marketing(state, id, &params)
            .map(Json)
            .map_err(|error| GraphError::engine(trace, error));
    }
    if matches!((kind, edge), (NodeKind::Phone, Some("messages"))) && method == Method::POST {
        return messages::post(state, id, &params)
            .map(Json)
            .map_err(|error| GraphError::engine(trace, error));
    }
    if matches!(kind, NodeKind::Phone)
        && edge.is_none()
        && method == Method::POST
        && params.value("pin").is_some()
        && params.value("webhook_configuration").is_some()
    {
        return Err(GraphError::invalid(
            trace,
            "Update the PIN and webhook configuration in separate requests.",
        ));
    }
    if matches!(edge, Some("subscriptions" | "subscribed_apps"))
        || (matches!(kind, NodeKind::Phone)
            && edge.is_none()
            && method == Method::POST
            && params.value("webhook_configuration").is_some())
    {
        return subscriptions::dispatch(state, kind, id, edge, &method, &params)
            .await
            .map(Json)
            .map_err(|error| GraphError::engine(trace, error));
    }
    if matches!(kind, NodeKind::Phone)
        && let Some(response) = phone_resource(state, trace, version, id, edge, &method, &params)
    {
        return response;
    }
    if matches!(kind, NodeKind::Media) && edge.is_none() {
        return media::node(state, trace, id, &method, &params);
    }
    if kind == NodeKind::Waba
        && method == Method::POST
        && matches!(edge, None | Some("phone_numbers"))
    {
        return if edge.is_none() {
            waba::update(state, id, &params)
        } else {
            waba::add_phone(state, id, &params)
        }
        .map(Json)
        .map_err(|error| GraphError::engine(trace, error));
    }
    if method != Method::GET {
        return Err(GraphError::invalid(
            trace,
            "This operation is not implemented yet.",
        ));
    }
    if kind == NodeKind::Waba && edge == Some("phone_numbers") {
        return phone_numbers::list(state, trace, version, id, &params).map(Json);
    }
    read_node(state, trace, id, kind, edge, &params)
}

fn phone_resource(
    state: &AppState,
    trace: &RequestId,
    version: &str,
    id: &str,
    edge: Option<&str>,
    method: &Method,
    params: &Params,
) -> Option<Result<Json<Value>, GraphError>> {
    let result = if let Some(edge @ ("username" | "username_suggestions")) = edge {
        usernames::dispatch(state, id, edge, method, params)
    } else if edge == Some("contact_book") {
        contact_book::dispatch(state, id, method, params)
    } else if edge == Some("block_users") {
        blocks::dispatch(state, version, id, method, params)
    } else if edge == Some("conversational_automation") {
        automation::dispatch(state, id, method, params)
    } else if edge == Some("settings") {
        settings::dispatch(state, version, id, method, params)
    } else if edge == Some("business_compliance_info") {
        compliance::dispatch(state, id, method, params)
    } else if edge == Some("whatsapp_commerce_settings") {
        commerce::dispatch(state, id, method, params)
    } else if edge == Some("calls") {
        calls::dispatch(state, id, method, params)
    } else if edge == Some("call_permissions") {
        calls::permissions(state, id, method, params)
    } else if edge == Some("message_qrdls") {
        qr::dispatch(state, version, id, None, method, params)
    } else if phone::handles(edge, method) {
        phone::dispatch(state, id, edge, method, params)
    } else if edge.is_none() && *method == Method::GET && params.fields().is_some() {
        return Some(
            phone::details(state, id)
                .map_err(|error| GraphError::engine(trace, error))
                .and_then(|value| select_fields(value, params, trace, phone::OPTIONAL_FIELDS)),
        );
    } else {
        return None;
    };
    Some(
        result
            .map(Json)
            .map_err(|error| GraphError::engine(trace, error)),
    )
}

fn read_node(
    state: &AppState,
    trace: &RequestId,
    id: &str,
    kind: NodeKind,
    edge: Option<&str>,
    params: &Params,
) -> Result<Json<Value>, GraphError> {
    let db = state.inner.db.read();
    if db.kind_of(id) != Some(kind) {
        return Err(GraphError::invalid(
            trace,
            "The requested object does not exist.",
        ));
    }
    let missing = || GraphError::invalid(trace, "The requested object does not exist.");
    let value = match (kind, edge) {
        (NodeKind::Phone, None) => {
            let phone = db.phone_numbers.get(id).ok_or_else(missing)?;
            json!({"id":phone.id,"display_phone_number":phone.display_number,"verified_name":phone.verified_name})
        }
        (NodeKind::Waba, None) => {
            let waba = db.wabas.get(id).ok_or_else(missing)?;
            if params.fields().is_some() {
                nodes::waba_details(&db, waba)
            } else {
                json!({"id":id,"name":waba.name})
            }
        }
        (NodeKind::Business, None) => json!(db.businesses.get(id).ok_or_else(missing)?),
        (NodeKind::Business, Some("owned_whatsapp_business_accounts")) => {
            json!({"data":db.wabas.values().filter(|waba| waba.business_id == id).collect::<Vec<_>>()})
        }
        (NodeKind::App, None) => app_node(&db),
        (NodeKind::Catalog, None) => json!({"id": db.catalog_id, "name": "Emulator Catalog"}),
        _ => {
            return Err(GraphError::invalid(
                trace,
                "This edge is not implemented for the requested object.",
            ));
        }
    };
    if edge.is_some() {
        return Ok(Json(value));
    }
    select_fields(value, params, trace, &[])
}

fn app_node(db: &crate::model::Db) -> Value {
    json!({"id": db.app_id, "name": "Palomar"})
}

fn select_fields(
    mut value: Value,
    params: &Params,
    trace: &RequestId,
    optional: &[&str],
) -> Result<Json<Value>, GraphError> {
    if let Some(fields) = params.fields() {
        value = pick(value, fields, trace, optional)?;
    }
    Ok(Json(value))
}

/// Keep the requested fields. `optional` names fields that exist but are omitted while
/// they have no value, as Meta does.
fn pick(
    mut value: Value,
    fields: &str,
    trace: &RequestId,
    optional: &[&str],
) -> Result<Value, GraphError> {
    let object = value
        .as_object_mut()
        .ok_or_else(|| GraphError::invalid(trace, "Object fields are unavailable."))?;
    let selected = fields::split(fields).map_err(|error| GraphError::engine(trace, error))?;
    if selected
        .iter()
        .any(|key| !object.contains_key(*key) && !optional.contains(key))
    {
        return Err(GraphError::invalid(
            trace,
            "An unknown field was requested.",
        ));
    }
    object.retain(|key, _| key == "id" || selected.contains(&key.as_str()));
    Ok(value)
}

fn valid_version(version: &str) -> bool {
    version
        .strip_prefix('v')
        .and_then(|v| v.split_once('.'))
        .is_some_and(|(major, minor)| {
            !major.is_empty()
                && !minor.is_empty()
                && major.bytes().all(|b| b.is_ascii_digit())
                && minor.bytes().all(|b| b.is_ascii_digit())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, FromArgMatches};
    #[test]
    fn stale_node_kinds_are_rejected_after_deletion_instead_of_panicking() {
        let matches = crate::config::Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from(["palomar"]);
        let state =
            AppState::new(crate::config::Config::from_arg_matches(&matches).unwrap()).unwrap();
        let params = Params::from_object(serde_json::Map::new());
        let trace = RequestId("stale-read".into());
        for (id, kind) in [
            (crate::model::PHONE_ID, NodeKind::Phone),
            (crate::model::WABA_ID, NodeKind::Waba),
            (crate::accounts::BUSINESS_ID, NodeKind::Business),
        ] {
            state.mutate(|db, _| {
                db.phone_numbers.remove(id);
                db.wabas.remove(id);
                db.businesses.remove(id);
            });
            assert!(read_node(&state, &trace, id, kind, None, &params).is_err());
            assert!(read_node(&state, &trace, id, kind, Some("phone_numbers"), &params).is_err());
        }
    }
}
