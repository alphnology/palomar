//! Flow assets reuse the bounded one-file multipart decoder and media upload permits.

use axum::{
    Extension,
    body::to_bytes,
    extract::{Path, Request, State},
    http::{Method, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{
    engine::EngineError,
    errors::GraphError,
    params::Params,
    state::{AppState, RequestId},
};

pub(crate) async fn asset(
    state: &AppState,
    trace: &RequestId,
    id: &str,
    request: Request,
) -> Result<Value, GraphError> {
    let epoch = state.inner.engine.epoch.lock().clone();
    let (parts, body) = request.into_parts();
    let params = Params::from_headers_query(&parts.headers, parts.uri.query(), trace)?;
    state.authorize_graph(params.token(), id, &Method::POST, trace)?;
    if !state.inner.db.read().flows.contains_key(id) {
        return Err(GraphError::invalid(trace, "Unknown Flow."));
    }
    let content_type = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let permit = state
        .inner
        .media
        .uploads
        .clone()
        .try_acquire_owned()
        .map_err(|_| {
            GraphError::engine(
                trace,
                EngineError::Capacity("Two uploads are already in progress; retry shortly."),
            )
        })?;
    let bytes = tokio::select! {
        biased;
        () = epoch.cancelled() => return Err(GraphError::invalid(trace, "State changed during the Flow upload; retry.")),
        bytes = to_bytes(body, super::ASSET_LIMIT + 64 * 1024) => bytes.map_err(|_| GraphError::invalid(trace, "Flow upload exceeds its size limit or could not be read."))?,
    };
    let (upload, _permit) = state
        .inner
        .engine
        .tasks
        .spawn_blocking(move || {
            crate::multipart::decode_fields(
                &bytes,
                &content_type,
                &["name", "asset_type", "messaging_product", "access_token"],
            )
            .map(|upload| (upload, permit))
        })
        .await
        .map_err(|_| GraphError::invalid(trace, "Flow upload processing failed."))?
        .map_err(|error| GraphError::media(trace, error))?;
    // The authorization header/query is checked again after both awaits.
    state.authorize_graph(params.token(), id, &Method::POST, trace)?;
    if upload.fields.get("name").and_then(Value::as_str) != Some("flow.json")
        || upload.fields.get("asset_type").and_then(Value::as_str) != Some("FLOW_JSON")
    {
        return Err(GraphError::invalid(
            trace,
            "Flow assets require name=flow.json and asset_type=FLOW_JSON.",
        ));
    }
    let asset = String::from_utf8(upload.data.to_vec())
        .map_err(|_| GraphError::invalid(trace, "Flow JSON must be UTF-8."))?;
    let errors = state
        .set_flow_asset(id, asset, &epoch)
        .map_err(|error| GraphError::engine(trace, error))?;
    // The definition was saved; validation errors are reported beside `success`.
    Ok(json!({"success":true,"validation_errors":errors}))
}

pub(crate) async fn download(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, axum::extract::rejection::PathRejection>,
    request: Request,
) -> Result<Response, GraphError> {
    let Path(id) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let params = Params::parse(request, &trace).await?;
    state.authorize_graph(params.token(), &id, &Method::GET, &trace)?;
    let db = state.inner.db.read();
    let asset = db
        .flows
        .get(&id)
        .and_then(|flow| flow.asset.as_deref())
        .ok_or_else(|| GraphError::invalid(&trace, "Flow asset is not available."))?;
    Ok((
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        asset.to_owned(),
    )
        .into_response())
}
