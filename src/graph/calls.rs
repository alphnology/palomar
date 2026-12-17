//! `POST /{phone}/calls`: the business side of a call's signaling. Palomar answers
//! user-initiated calls (`pre_accept`, `accept`, `reject`, `terminate`) and places calls
//! to users who granted call permission (`connect`, then `terminate`).
//! `GET /{phone}/call_permissions` reports a user's permission.
//! Request validation failures are Graph's invalid-parameter error (code 100); a number
//! whose calling is not enabled gets `138000`.

use axum::http::Method;
use serde_json::{Value, json};

use crate::{engine::EngineError, params::Params, state::AppState};
use palomar_domain::calls::{Action, MAX_CALLBACK_DATA};

const UNSUPPORTED_OPTIONS: [&str; 2] = ["recording", "transcription"];

pub(super) fn dispatch(
    state: &AppState,
    id: &str,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    if *method != Method::POST {
        return Err(EngineError::Invalid("Unsupported phone operation."));
    }
    if params.required("messaging_product")? != "whatsapp" {
        return Err(EngineError::Parameter(
            "messaging_product must be whatsapp.",
        ));
    }
    if UNSUPPORTED_OPTIONS
        .iter()
        .any(|option| params.contains(option))
    {
        return Err(EngineError::Parameter(
            "Call recording and transcription are not emulated.",
        ));
    }
    let action_name = params
        .string("action")?
        .ok_or(EngineError::Parameter("action is required."))?;
    if action_name == "connect" {
        let user = user(state, id, params, "to")?;
        sdp(params, "offer")?;
        let call = state.start_business_call(
            id,
            &user,
            params.string("to")?.is_none(),
            callback_data(params)?,
        )?;
        return Ok(json!({"messaging_product": "whatsapp", "calls": [{"id": call.id}]}));
    }
    let call_id = params
        .string("call_id")?
        .ok_or(EngineError::Parameter("call_id is required."))?;
    let action = match action_name {
        "pre_accept" => Action::PreAccept {
            sdp: sdp(params, "answer")?,
        },
        "accept" => Action::Accept {
            sdp: sdp(params, "answer")?,
            callback_data: callback_data(params)?,
        },
        "reject" => Action::Reject,
        "terminate" => Action::Terminate,
        _ => {
            return Err(EngineError::Parameter(
                "action must be connect, pre_accept, accept, reject, or terminate.",
            ));
        }
    };
    state.act_on_call(id, call_id, action)?;
    Ok(json!({"messaging_product": "whatsapp", "success": true}))
}

/// The business's SDP offer or answer. Palomar is not a WebRTC peer, so it checks only
/// that the description is an RFC 8866 session with an audio stream.
fn sdp(params: &Params, sdp_type: &str) -> Result<String, EngineError> {
    let session = params
        .object("session")?
        .ok_or(EngineError::Parameter("session is required."))?;
    if session.get("sdp_type").and_then(Value::as_str) != Some(sdp_type) {
        return Err(EngineError::Parameter(if sdp_type == "offer" {
            "session.sdp_type must be offer."
        } else {
            "session.sdp_type must be answer."
        }));
    }
    let sdp = session
        .get("sdp")
        .and_then(Value::as_str)
        .ok_or(EngineError::Parameter("session.sdp is required."))?;
    if !sdp.starts_with("v=0") || !sdp.lines().any(|line| line.starts_with("m=audio ")) {
        return Err(EngineError::Parameter(
            "session.sdp must be an RFC 8866 session description with an audio stream.",
        ));
    }
    Ok(sdp.to_owned())
}

fn callback_data(params: &Params) -> Result<Option<String>, EngineError> {
    let data = params.string("biz_opaque_callback_data")?;
    if data.is_some_and(|data| data.chars().count() > MAX_CALLBACK_DATA) {
        return Err(EngineError::Parameter(
            "biz_opaque_callback_data is at most 512 characters.",
        ));
    }
    Ok(data.map(str::to_owned))
}

/// `GET /{phone}/call_permissions` with `user_wa_id` or `recipient` (a BSUID).
pub(super) fn permissions(
    state: &AppState,
    id: &str,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    if *method != Method::GET {
        return Err(EngineError::Invalid("Unsupported phone operation."));
    }
    let user = user(state, id, params, "user_wa_id")?;
    let db = state.inner.db.read();
    crate::engine::validate_phone(&db, id)?;
    crate::call_permissions::state(&db, id, &user, state.now())
}

/// The user a request names, by phone number (`number_key`) or by BSUID (`recipient`).
fn user(
    state: &AppState,
    id: &str,
    params: &Params,
    number_key: &str,
) -> Result<String, EngineError> {
    if let Some(number) = params.string(number_key)? {
        return Ok(crate::params::wa_id(number.trim_start_matches('+'))?.to_owned());
    }
    let value = params.string("recipient")?.ok_or(EngineError::Parameter(
        "A user phone number or recipient is required.",
    ))?;
    let db = state.inner.db.read();
    db.resolve_user(db.phone_waba(id)?, value)
}
