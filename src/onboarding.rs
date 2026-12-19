//! Stateless local administrative session-event fixtures. Native OAuth and hosted login remain gated.

use crate::{
    engine::EngineError,
    errors::GraphError,
    params::Params,
    state::{AppState, RequestId},
};
use axum::{
    Extension, Json,
    extract::{Request, State},
    response::{IntoResponse, Response},
};
use palomar_domain::onboarding::{
    AccountKind, Assets, FinishEvent, Version,
    events::{CancelEvent, CancelStep, Completion, ReportedErrorEvent},
};
use serde_json::{Value, json};

pub(crate) async fn preview(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Response, GraphError> {
    let params = Params::parse(request, &trace).await?;
    render(&state, &params)
        .map(|(value, owner)| match owner {
            Some(owner) => crate::control::account_json(owner, value),
            None => Json(value).into_response(),
        })
        .map_err(|error| GraphError::engine(&trace, error))
}
fn render(state: &AppState, params: &Params) -> Result<(Value, Option<String>), EngineError> {
    state.ensure_running()?;
    let action = params.required("action")?;
    let allowed: &[&str] = match action {
        "finish" | "close_final" => &["action", "version", "phone_number_id", "account_kind"],
        "cancel" => &["action", "current_step"],
        "error_report" => &[
            "action",
            "error_message",
            "error_code",
            "session_id",
            "timestamp",
        ],
        _ => return Err(EngineError::Invalid("Unknown signup event fixture action.")),
    };
    if params
        .entries()
        .any(|(key, _)| !allowed.contains(&key.as_str()))
    {
        return Err(EngineError::Invalid(
            "Unexpected signup event fixture parameter.",
        ));
    }
    let (payload, code_expected, owner) = match action {
        "finish" | "close_final" => {
            let version = Version::launch(params.string("version")?);
            let account = match params.required("account_kind")? {
                "cloud" => AccountKind::Cloud,
                "business_app" => AccountKind::BusinessApp,
                _ => {
                    return Err(EngineError::Invalid(
                        "Choose cloud or business_app for the signup fixture.",
                    ));
                }
            };
            let db = state.inner.db.read();
            let phone = db
                .phone_numbers
                .get(params.required("phone_number_id")?)
                .ok_or(EngineError::Invalid("Unknown business phone number."))?;
            let waba = db
                .wabas
                .get(&phone.waba_id)
                .ok_or(EngineError::Invalid("Missing phone owner."))?;
            let assets = Assets {
                business_id: waba.business_id.clone(),
                waba_id: waba.id.clone(),
                phone_number_id: phone.id.clone(),
            };
            let event = FinishEvent::new(version, assets, account)
                .map_err(|_| EngineError::Invalid("Invalid local signup asset fixture."))?;
            let completion = if action == "finish" {
                Completion::FinishButton
            } else {
                Completion::CloseFinalScreen
            };
            (
                serde_json::to_value(event),
                completion.authorization_code_expected(),
                Some(waba.id.clone()),
            )
        }
        "cancel" => {
            let step = CancelStep::requested(params.required("current_step")?).ok_or(
                EngineError::Invalid("Choose a documented, emitted cancellation step."),
            )?;
            (serde_json::to_value(CancelEvent::new(step)), false, None)
        }
        "error_report" => {
            let code = params
                .value("error_code")
                .and_then(Value::as_u64)
                .and_then(|code| u32::try_from(code).ok())
                .ok_or(EngineError::Invalid(
                    "Fixture error_code must be a positive JSON integer.",
                ))?;
            let event = ReportedErrorEvent::new(
                params.required("error_message")?.into(),
                code,
                params.required("session_id")?.into(),
                params.required("timestamp")?.into(),
            )
            .map_err(|_| EngineError::Invalid("Invalid local reported-error fixture."))?;
            (serde_json::to_value(event), false, None)
        }
        _ => return Err(EngineError::Invalid("Unknown signup event fixture action.")),
    };
    let payload = payload.map_err(|_| EngineError::Invalid("Could not encode signup fixture."))?;
    let body = serde_json::to_string(&payload)
        .map_err(|_| EngineError::Invalid("Could not encode signup fixture."))?;
    Ok((
        json!({"payload": payload, "body": body, "meta_authorization_code_expected": code_expected}),
        owner,
    ))
}
