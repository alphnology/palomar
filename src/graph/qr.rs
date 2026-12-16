//! QR management supports collection and individual reads without fabricating image URLs.

use crate::{
    engine::EngineError,
    errors::GraphError,
    params::Params,
    state::{AppState, RequestId},
};
use axum::{
    Extension, Json,
    extract::{Path, Request, State, rejection::PathRejection},
    http::Method,
};
use serde_json::{Value, json};

pub(crate) async fn individual(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<(String, String, String)>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let Path((version, phone, code)) =
        path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    if !super::valid_version(&version) {
        return Err(GraphError::invalid(&trace, "API version must match vNN.N."));
    }
    let method = request.method().clone();
    let params = Params::parse(request, &trace).await?;
    state.authorize_graph(params.token(), &phone, &method, &trace)?;
    dispatch(&state, &version, &phone, Some(&code), &method, &params)
        .map(Json)
        .map_err(|error| GraphError::engine(&trace, error))
}

pub(super) fn dispatch(
    state: &AppState,
    version: &str,
    phone: &str,
    path_code: Option<&str>,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    if !state.inner.db.read().phone_numbers.contains_key(phone) {
        return Err(EngineError::Invalid("Unknown business phone number."));
    }
    if params.value("generate_qr_image").is_some()
        || params
            .fields()
            .is_some_and(|fields| fields.contains("qr_image_url"))
    {
        return Err(EngineError::Invalid(
            "QR image rendering is not implemented; omit image fields to manage local preview links.",
        ));
    }
    let query_code = params.string("code")?;
    if path_code.is_some() && query_code.is_some_and(|code| Some(code) != path_code) {
        return Err(EngineError::Invalid("Conflicting QR code identifiers."));
    }
    let code = path_code.or(query_code);
    match *method {
        Method::GET => {
            let db = state.inner.db.read();
            if code.is_some_and(|code| {
                db.qr_codes
                    .get(code)
                    .is_none_or(|qr| qr.phone_number_id != phone)
            }) {
                return Err(EngineError::Invalid(
                    "Unknown QR code for this phone number.",
                ));
            }
            let codes = db
                .qr_codes
                .values()
                .filter(|qr| qr.phone_number_id == phone && code.is_none_or(|code| code == qr.code))
                .collect::<Vec<_>>();
            let mut data = codes
                .into_iter()
                .map(|qr| {
                    (
                        format!("{:020}.{}", u64::MAX - qr.sequence(), qr.code),
                        view(qr),
                    )
                })
                .collect::<Vec<_>>();
            if let Some(fields) = params.fields()
                && fields.split(',').any(|field| {
                    !matches!(field.trim(), "code" | "prefilled_message" | "deep_link_url")
                })
            {
                return Err(EngineError::Invalid("Unknown QR code field."));
            }
            if let Some(fields) = params.fields() {
                let selected: Vec<_> = fields.split(',').map(str::trim).collect();
                for (_, value) in &mut data {
                    if let Some(object) = value.as_object_mut() {
                        object.retain(|key, _| {
                            key == "deep_link_url" || selected.contains(&key.as_str())
                        });
                    }
                }
            }
            if path_code.is_some() {
                if ["limit", "before", "after"]
                    .iter()
                    .any(|key| params.contains(key))
                {
                    return Err(EngineError::Invalid(
                        "Pagination requires a QR collection read.",
                    ));
                }
                return Ok(
                    json!({"data":data.into_iter().map(|(_, value)| value).collect::<Vec<_>>()}),
                );
            }
            super::pagination::Collection {
                version,
                owner: phone,
                edge: "message_qrdls",
                maximum: Some(25),
                filters: &["fields", "code"],
            }
            .page(state, params, data)
        }
        Method::POST => state
            .save_qr(phone, code, params.required("prefilled_message")?)
            .map(|qr| view(&qr)),
        Method::DELETE => {
            state.delete_qr(
                phone,
                code.ok_or(EngineError::Missing("code is required."))?,
            )?;
            Ok(json!({"success":true}))
        }
        _ => Err(EngineError::Invalid("Unsupported QR code operation.")),
    }
}

fn view(qr: &crate::qr::QrCode) -> Value {
    json!({"code":qr.code,"prefilled_message":qr.prefilled_message,"deep_link_url":qr.deep_link_url})
}
