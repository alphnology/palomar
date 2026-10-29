//! Local business commands never assign a fabricated WABA to diagnostics.
use crate::{
    accounts::AccountName,
    errors::GraphError,
    params::Params,
    state::{AppState, RequestId},
};
use axum::response::{IntoResponse, Response};
use axum::{
    Extension, Json,
    extract::{Path, Request, State, rejection::PathRejection},
};
use serde_json::{Value, json};
pub(crate) async fn list(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"data":state.inner.db.read().businesses.values().collect::<Vec<_>>()}))
}
pub(crate) async fn create(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Response, GraphError> {
    let params = Params::parse(request, &trace).await?;
    let command = business_name(&params, &trace)?;
    state
        .create_business(&command)
        .map(|business| Json(json!({"data":business})).into_response())
        .map_err(|error| GraphError::engine(&trace, error))
}
pub(crate) async fn rename(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Response, GraphError> {
    let Path(id) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let params = Params::parse(request, &trace).await?;
    let command = business_name(&params, &trace)?;
    state
        .rename_business(&id, &command)
        .map(|business| Json(json!({"data":business})).into_response())
        .map_err(|error| GraphError::engine(&trace, error))
}
pub(crate) async fn delete(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, GraphError> {
    let Path(id) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    state
        .delete_business(&id)
        .map(|()| Json(json!({"success":true})).into_response())
        .map_err(|error| GraphError::engine(&trace, error))
}

fn business_name(params: &Params, trace: &RequestId) -> Result<AccountName, GraphError> {
    if params.entries().any(|(key, _)| key != "name") {
        return Err(GraphError::invalid(
            trace,
            "Business commands accept name only.",
        ));
    }
    Ok(AccountName {
        name: params
            .required("name")
            .map_err(|error| GraphError::engine(trace, error))?
            .into(),
    })
}
