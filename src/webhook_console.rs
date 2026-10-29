//! Field contracts and synthetic deliveries share the ordinary signed callback pipeline.
use crate::{
    engine::EngineError,
    errors::GraphError,
    events::EventKind,
    params::Params,
    state::{AppState, RequestId},
};
use axum::{
    Extension, Json,
    extract::{Request, State},
    response::Response,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

mod catalog;
mod samples;
pub(crate) use catalog::{VERSION, catalog, definition, validate_settings};
use samples::TestCommand;
pub(crate) use samples::TestEvent;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FieldSettings {
    fields: BTreeSet<String>,
    #[serde(default)]
    versions: BTreeMap<String, String>,
}
async fn command<T: serde::de::DeserializeOwned>(
    request: Request,
    trace: &RequestId,
) -> Result<T, GraphError> {
    let params = Params::parse(request, trace).await?;
    let object: serde_json::Map<String, Value> = params
        .entries()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    serde_json::from_value(Value::Object(object))
        .map_err(|_| GraphError::invalid(trace, "Invalid webhook command fields or types."))
}
pub(crate) async fn settings(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let command: FieldSettings = command(request, &trace).await?;
    validate_settings(&command.fields, &command.versions)
        .map_err(|error| GraphError::engine(&trace, error))?;
    state
        .mutate(|db, events| {
            state.ensure_running()?;
            db.subscriptions.fields = command.fields;
            db.subscriptions.versions = command.versions;
            events.publish(EventKind::SubscriptionsChanged(db.subscriptions.view()));
            Ok::<_, EngineError>(())
        })
        .map_err(|error| GraphError::engine(&trace, error))?;
    Ok(Json(json!({"success":true})))
}
pub(crate) async fn preview(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let command: TestCommand = command(request, &trace).await?;
    let db = state.inner.db.read();
    let hook = command
        .prepare(
            &db,
            "preview".into(),
            state.now().to_string(),
            state.inner.config.app_secret(),
        )
        .map_err(|error| GraphError::engine(&trace, error))?;
    Ok(Json(
        json!({"body":hook.body,"endpoint":db.subscriptions.endpoint(&hook.phone,&hook.waba_id).map(|endpoint|endpoint.display()),"subscribed":db.subscriptions.subscribed(&hook.waba_id) && db.subscriptions.fields.contains(&command.field)}),
    ))
}
pub(crate) async fn send(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Response, GraphError> {
    let command: TestCommand = command(request, &trace).await?;
    state
        .mutate(|db, events| {
            state.ensure_running()?;
            let hook = command.prepare(
                db,
                state.resource_id("webhook"),
                state.now().to_string(),
                state.inner.config.app_secret(),
            )?;
            if db
                .subscriptions
                .endpoint(&hook.phone, &hook.waba_id)
                .is_none()
            {
                return Err(EngineError::Invalid(
                    "Configure and verify a callback before sending a test event.",
                ));
            }
            let result = json!({"data":hook.id});
            state.record_webhook(db, events, hook);
            Ok(crate::control::account_json(
                command.waba_id.clone(),
                result,
            ))
        })
        .map_err(|error| GraphError::engine(&trace, error))
}

#[cfg(test)]
pub(crate) fn catalog_fixture() -> Value {
    json!({"data":catalog::FIELDS})
}
