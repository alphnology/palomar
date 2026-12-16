//! `GET/POST /{phone}/settings`: the Cloud API Calling settings of a business number.
//! Meta's settings edge also carries payload encryption, storage and user identity
//! change settings; Palomar emulates only `calling`, one feature per request as Meta
//! requires. Validation failures are Graph's generic invalid-parameter error (code 100).
//! A voicemail announcement must name audio this number uploaded with
//! `use_case=call_voicemail_announcement`. Meta requires such an upload but documents no
//! error for another ID, so that check is Palomar's and uses the same code 100.

use axum::http::Method;
use serde_json::{Value, json};

use crate::{engine::EngineError, params::Params, state::AppState};
use palomar_domain::calling::{CallingPatch, CallingRequest};

const OTHER_FEATURES: [&str; 3] = [
    "payload_encryption",
    "storage_configuration",
    "user_identity_change",
];

pub(super) fn dispatch(
    state: &AppState,
    id: &str,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    match *method {
        Method::GET => read(state, id),
        Method::POST => update(state, id, params),
        _ => Err(EngineError::Invalid("Unsupported phone operation.")),
    }
}

fn read(state: &AppState, id: &str) -> Result<Value, EngineError> {
    let db = state.inner.db.read();
    let settings = db
        .phone_settings
        .get(id)
        .ok_or(EngineError::Invalid("Unknown business phone number."))?;
    Ok(json!({"calling": settings.calling()}))
}

fn update(state: &AppState, id: &str, params: &Params) -> Result<Value, EngineError> {
    if OTHER_FEATURES
        .iter()
        .any(|feature| params.contains(feature))
    {
        return Err(EngineError::Parameter(
            "Only calling settings are emulated.",
        ));
    }
    let calling = params
        .object("calling")?
        .ok_or(EngineError::Parameter("calling is required."))?;
    let request: CallingRequest = serde_json::from_value(Value::Object(calling)).map_err(|_| {
        EngineError::Parameter(
            "calling accepts status, call_icon_visibility, call_hours, callback_permission_status, call_permission_mode, audio, and voicemail with the documented types.",
        )
    })?;
    let patch =
        CallingPatch::new(request, state.now()).map_err(|error| EngineError::Parameter(error.0))?;
    state.configure_calling(id, patch)?;
    Ok(json!({"success": true}))
}
