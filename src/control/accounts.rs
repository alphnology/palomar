//! Local account commands operate on explicit IDs, independent of browser selection.
use crate::{
    accounts::{AccountName, BUSINESS_ID, CreateWaba},
    errors::GraphError,
    params::Params,
    state::{AppState, RequestId},
};
use axum::response::Response;
use axum::{
    Extension, Json,
    extract::{Path, Request, State, rejection::PathRejection},
};
use serde_json::{Value, json};
pub(crate) async fn list(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"data":state.inner.db.read().wabas.values().collect::<Vec<_>>()}))
}
pub(crate) async fn create(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Response, GraphError> {
    let params = Params::parse(request, &trace).await?;
    if params
        .entries()
        .any(|(key, _)| !matches!(key.as_str(), "name" | "business_id"))
    {
        return Err(GraphError::invalid(
            &trace,
            "Account creation accepts name and business_id only.",
        ));
    }
    let command = CreateWaba {
        name: params
            .required("name")
            .map_err(|error| GraphError::engine(&trace, error))?
            .into(),
        business_id: params
            .string("business_id")
            .map_err(|error| GraphError::engine(&trace, error))?
            .unwrap_or(BUSINESS_ID)
            .into(),
    };
    state
        .create_waba(&command)
        .map(|waba| super::account_json(waba.id.clone(), json!({"data":waba})))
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
    if params.contains("business_id") || params.contains("catalog_id") {
        return Err(GraphError::invalid(
            &trace,
            "Account ownership and catalog links cannot be changed by renaming.",
        ));
    }
    let command = AccountName {
        name: params
            .required("name")
            .map_err(|error| GraphError::engine(&trace, error))?
            .into(),
    };
    state
        .rename_waba(&id, &command)
        .map(|waba| super::account_json(waba.id.clone(), json!({"data":waba})))
        .map_err(|error| GraphError::engine(&trace, error))
}
pub(crate) async fn delete(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, GraphError> {
    let Path(id) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    state
        .delete_waba(&id)
        .map(|()| super::account_json(id.clone(), json!({"success":true})))
        .map_err(|error| GraphError::engine(&trace, error))
}
