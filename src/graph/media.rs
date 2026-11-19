//! Graph media-node operations share the central field selector and error envelope.

use crate::{
    errors::GraphError,
    params::Params,
    state::{AppState, RequestId},
};
use axum::{Json, http::Method};
use serde_json::Value;

pub(super) fn node(
    state: &AppState,
    trace: &RequestId,
    id: &str,
    method: &Method,
    params: &Params,
) -> Result<Json<Value>, GraphError> {
    let owner = params
        .string("phone_number_id")
        .map_err(|error| GraphError::engine(trace, error))?;
    let value = match *method {
        Method::GET => state.media_metadata(id, owner),
        Method::DELETE => {
            return state
                .delete_media(id, owner)
                .map(Json)
                .map_err(|error| GraphError::media(trace, error));
        }
        _ => return Err(GraphError::invalid(trace, "Unsupported media operation.")),
    }
    .map_err(|error| GraphError::media(trace, error))?;
    super::select_fields(value, params, trace, &[])
}
