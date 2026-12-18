//! Local controls expose deterministic resources without returning secrets.

pub(crate) mod accounts;
pub(crate) mod businesses;

use axum::response::{IntoResponse, Response};
use axum::{
    Extension, Json,
    extract::{Path, Request, State, rejection::PathRejection},
};
use serde_json::{Value, json};

use crate::{
    errors::GraphError,
    model::PHONE_ID,
    params::{Params, wa_id},
    state::{AppState, RequestId},
};

pub(crate) fn account_json(waba: String, value: Value) -> Response {
    let mut response = Json(value).into_response();
    response
        .extensions_mut()
        .insert(crate::state::RequestWaba(waba));
    response
}

pub(crate) async fn health() -> Json<Value> {
    Json(json!({"status": "ok", "service": "palomar", "version": env!("CARGO_PKG_VERSION")}))
}

pub(crate) async fn state(State(state): State<AppState>) -> Json<Value> {
    let db = state.inner.db.read();
    Json(json!({"data": *db, "settings": state.settings()}))
}

pub(crate) async fn reset(State(state): State<AppState>) -> Json<Value> {
    state.reset();
    Json(json!({"success": true}))
}

pub(crate) async fn requests(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"data": state.requests()}))
}

pub(crate) async fn conversations(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"data": state.inner.db.read().messages}))
}

pub(crate) async fn media(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"data": state.inner.db.read().media.values().collect::<Vec<_>>()}))
}

/// Stores a file a simulated user is about to send, owned by the business number that
/// will receive it, so the bot downloads it like any other inbound media.
pub(crate) async fn upload_media(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let params = Params::from_headers_query(request.headers(), request.uri().query(), &trace)?;
    let phone = params
        .required("phone_number_id")
        .map_err(|error| GraphError::engine(&trace, error))?
        .to_owned();
    crate::media::upload(
        &state,
        &phone,
        &trace,
        request,
        crate::media::Uploader::Simulator,
    )
    .await
    .map(Json)
}

pub(crate) async fn webhooks(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"data": state.inner.db.read().webhooks}))
}

pub(crate) async fn webhook_settings(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"data":state.subscription_json()}))
}

fn callback_scope<'a>(
    params: &'a Params,
    trace: &RequestId,
) -> Result<crate::subscriptions::Scope<'a>, GraphError> {
    Ok(
        match params
            .string("scope")
            .map_err(|error| GraphError::engine(trace, error))?
            .unwrap_or("app")
        {
            "app" => crate::subscriptions::Scope::App,
            "waba" => crate::subscriptions::Scope::Waba(
                params
                    .string("waba_id")
                    .map_err(|error| GraphError::engine(trace, error))?
                    .unwrap_or(crate::model::WABA_ID),
            ),
            "phone" => crate::subscriptions::Scope::Phone(
                params
                    .required("phone_number_id")
                    .map_err(|error| GraphError::engine(trace, error))?,
            ),
            _ => {
                return Err(GraphError::invalid(
                    trace,
                    "scope must be app, waba, or phone.",
                ));
            }
        },
    )
}

pub(crate) async fn configure_webhook(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Response, GraphError> {
    let params = Params::parse(request, &trace).await?;
    let scope = callback_scope(&params, &trace)?;
    let owner = state
        .callback_waba(scope, &params)
        .map_err(|error| GraphError::engine(&trace, error))?;
    state
        .configure_callback(
            scope,
            &params,
            crate::subscriptions::Activation::ConfigureAll,
        )
        .await
        .map_err(|error| GraphError::engine(&trace, error))?;
    Ok(account_json(
        owner,
        json!({"success":true,"data":state.subscription_json()}),
    ))
}

/// Re-run the verification handshake against a saved callback without resending its URL,
/// whose query string saved views hide. Configuration is left unchanged.
pub(crate) async fn verify_webhook(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Response, GraphError> {
    let params = Params::parse(request, &trace).await?;
    let scope = callback_scope(&params, &trace)?;
    let owner = state
        .callback_waba(scope, &params)
        .map_err(|error| GraphError::engine(&trace, error))?;
    state
        .reverify_callback(scope, &params)
        .await
        .map_err(|error| GraphError::engine(&trace, error))?;
    Ok(account_json(owner, json!({"success":true})))
}

pub(crate) async fn redeliver(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<Value>, GraphError> {
    let Path(id) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    state
        .redeliver(&id)
        .map_err(|error| GraphError::engine(&trace, error))?;
    Ok(Json(json!({"success":true})))
}

pub(crate) async fn sessions(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"data": state.inner.db.read().sessions.values().collect::<Vec<_>>()}))
}

pub(crate) async fn faults(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let params = Params::parse(request, &trace).await?;
    let waba = params
        .string("waba_id")
        .map_err(|error| GraphError::engine(&trace, error))?;
    let db = state.inner.db.read();
    if waba.is_some_and(|id| !db.wabas.contains_key(id)) {
        return Err(GraphError::invalid(&trace, "Unknown WABA scope."));
    }
    Ok(Json(
        json!({"data":db.faults.iter().filter(|fault|waba.is_none_or(|waba|fault.waba_id.as_deref()==Some(waba))).collect::<Vec<_>>()}),
    ))
}

pub(crate) async fn add_fault(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Response, GraphError> {
    let params = Params::parse(request, &trace).await?;
    state
        .add_fault(&params)
        .map(|fault| {
            let owner = fault.waba_id.clone();
            let value = json!({"data":fault});
            if let Some(owner) = owner {
                account_json(owner, value)
            } else {
                Json(value).into_response()
            }
        })
        .map_err(|error| GraphError::engine(&trace, error))
}

pub(crate) async fn clear_faults(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let params = Params::parse(request, &trace).await?;
    let waba = params
        .string("waba_id")
        .map_err(|error| GraphError::engine(&trace, error))?;
    state
        .remove_faults(None, waba)
        .map(|removed| Json(json!({"success":true,"removed":removed})))
        .map_err(|error| GraphError::engine(&trace, error))
}

pub(crate) async fn delete_fault(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let Path(id) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let params = Params::parse(request, &trace).await?;
    let waba = params
        .string("waba_id")
        .map_err(|error| GraphError::engine(&trace, error))?;
    state
        .remove_faults(Some(&id), waba)
        .map(|removed| Json(json!({"success":true,"removed":removed})))
        .map_err(|error| GraphError::engine(&trace, error))
}

pub(crate) async fn session(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let Path(recipient) =
        path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let params = Params::parse(request, &trace).await?;
    let result = (|| {
        let recipient = wa_id(&recipient)?;
        if params.contains("name") {
            if params.contains("online") {
                return Err(crate::engine::EngineError::Invalid(
                    "Update name and online in separate requests.",
                ));
            }
            state.rename_session(recipient, &params)
        } else {
            state.set_online(recipient, params.boolean("online")?)
        }
    })();
    result
        .map(|session| Json(json!({"data": session})))
        .map_err(|error| GraphError::engine(&trace, error))
}

pub(crate) async fn inbound(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Response, GraphError> {
    let Path(recipient) =
        path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let params = Params::parse(request, &trace).await?;
    let result = (|| {
        let timestamp = params
            .value("timestamp")
            .map(|value| {
                crate::params::unsigned(value).ok_or(crate::engine::EngineError::Invalid(
                    "timestamp must be a Unix timestamp in seconds.",
                ))
            })
            .transpose()?;
        state.inbound_at(
            params.string("phone_number_id")?.unwrap_or(PHONE_ID),
            wa_id(&recipient)?,
            params.inbound()?,
            timestamp,
        )
    })();
    result
        .map(|message| account_json(message.waba_id.clone(), json!({"data":message})))
        .map_err(|error| GraphError::engine(&trace, error))
}

pub(crate) async fn read(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let Path(recipient) =
        path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let params = Params::parse(request, &trace).await?;
    let result = (|| {
        state.read_outbound(
            params.string("phone_number_id")?.unwrap_or(PHONE_ID),
            wa_id(&recipient)?,
        )
    })();
    result
        .map(|count| Json(json!({"success": true, "read": count})))
        .map_err(|error| GraphError::engine(&trace, error))
}

pub(crate) async fn play(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let Path(recipient) =
        path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let params = Params::parse(request, &trace).await?;
    let result = (|| {
        state.play_outbound(
            params.string("phone_number_id")?.unwrap_or(PHONE_ID),
            wa_id(&recipient)?,
            params.required("message_id")?,
        )
    })();
    result
        .map(|played| Json(json!({"success": true, "played": played})))
        .map_err(|error| GraphError::engine(&trace, error))
}

pub(crate) async fn templates(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"data":state.inner.db.read().templates.values().collect::<Vec<_>>()}))
}

pub(crate) async fn review_template(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let Path(id) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let params = Params::parse(request, &trace).await?;
    let status = params
        .required("status")
        .map_err(|error| GraphError::engine(&trace, error))?;
    let status =
        serde_json::from_value::<crate::templates::Status>(json!(status)).map_err(|_| {
            GraphError::invalid(&trace, "Choose APPROVED, REJECTED, PAUSED, or DISABLED.")
        })?;
    state
        .review_template(&id, status)
        .map_err(|error| GraphError::engine(&trace, error))?;
    Ok(Json(json!({"success":true})))
}

/// Approve or decline a phone's pending display name (the review Meta runs).
pub(crate) async fn review_display_name(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let Path(id) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let params = Params::parse(request, &trace).await?;
    let decision = match params
        .required("decision")
        .map_err(|error| GraphError::engine(&trace, error))?
    {
        "APPROVED" => crate::phone::NameDecision::Approved,
        "REJECTED" => {
            let reason = params
                .string("rejection_reason")
                .map_err(|error| GraphError::engine(&trace, error))?
                .unwrap_or("UNKNOWN");
            let reason = crate::phone::REJECTION_REASONS
                .iter()
                .find(|known| **known == reason)
                .ok_or_else(|| {
                    GraphError::invalid(&trace, "Choose a documented rejection reason.")
                })?;
            crate::phone::NameDecision::Rejected(reason)
        }
        _ => return Err(GraphError::invalid(&trace, "Choose APPROVED or REJECTED.")),
    };
    state
        .review_display_name(&id, decision)
        .map_err(|error| GraphError::engine(&trace, error))?;
    Ok(Json(json!({"success":true})))
}

pub(crate) async fn create_session(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let params = Params::parse(request, &trace).await?;
    state
        .create_session(&params)
        .map(|session| Json(json!({"data": session})))
        .map_err(|error| GraphError::engine(&trace, error))
}

pub(crate) async fn delete_session(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<Value>, GraphError> {
    let Path(recipient) =
        path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let result = (|| state.delete_session(wa_id(&recipient)?))();
    result
        .map(|()| Json(json!({"success":true})))
        .map_err(|error| GraphError::engine(&trace, error))
}

pub(crate) async fn settings(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"data":state.settings()}))
}
pub(crate) async fn update_settings(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let params = Params::parse(request, &trace).await?;
    state
        .update_settings(&params)
        .map(|settings| Json(json!({"data":settings})))
        .map_err(|error| GraphError::engine(&trace, error))
}

pub(crate) async fn create_phone(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Response, GraphError> {
    let params = Params::parse(request, &trace).await?;
    crate::business_numbers::NewPhone::from_control(&params)
        .and_then(|new| state.create_phone(new))
        .map(|phone| account_json(phone.waba_id.clone(), json!({"data":phone})))
        .map_err(|error| GraphError::engine(&trace, error))
}

/// A simulated user calls a business number, optionally by tapping the call button of
/// `message_id`; returns the ringing call.
pub(crate) async fn start_call(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let Path(caller) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let params = Params::parse(request, &trace).await?;
    let result = (|| {
        state.start_user_call(
            params.string("phone_number_id")?.unwrap_or(PHONE_ID),
            wa_id(&caller)?,
            params.string("message_id")?,
        )
    })();
    result
        .map(|call| Json(json!({"data": call})))
        .map_err(|error| GraphError::engine(&trace, error))
}

/// The simulated user answers a business-initiated call.
pub(crate) async fn answer_call(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<Value>, GraphError> {
    let Path(id) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    state
        .answer_call(&id)
        .map(|call| Json(json!({"data": call})))
        .map_err(|error| GraphError::engine(&trace, error))
}

/// The simulated user hangs up a call, or declines a ringing business-initiated call.
pub(crate) async fn hang_up_call(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<Value>, GraphError> {
    let Path(id) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    state
        .hang_up_call(&id)
        .map(|call| Json(json!({"data": call})))
        .map_err(|error| GraphError::engine(&trace, error))
}

/// Local identity fixtures; this is not a Graph identity acknowledgement operation.
pub(crate) async fn identity(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let Path(user) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let method = request.method().clone();
    let params = Params::parse(request, &trace).await?;
    let result = (|| {
        let user = wa_id(&user)?;
        if method == axum::http::Method::POST {
            state.set_identity_hash(user, params.required("identity_key_hash")?)?;
        }
        let db = state.inner.db.read();
        if !db.sessions.contains_key(user) {
            return Err(crate::engine::EngineError::Invalid(
                "Unknown simulated session.",
            ));
        }
        Ok(json!({"data":{"identity_key_hash":crate::identity::hash(&db, user)}}))
    })();
    result
        .map(Json)
        .map_err(|error| GraphError::engine(&trace, error))
}
