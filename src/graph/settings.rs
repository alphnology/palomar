//! `GET/POST /{phone}/settings`: calling, identity checks and in-country storage.
//! Meta's settings edge also carries payload encryption, storage and user identity
//! change settings; updates accept exactly one feature per request as Meta
//! requires. Validation failures are Graph's generic invalid-parameter error (code 100).
//! A voicemail announcement must name audio this number uploaded with
//! `use_case=call_voicemail_announcement`. Meta requires such an upload but documents no
//! error for another ID, so that check is Palomar's and uses the same code 100.

use axum::http::Method;
use serde_json::{Value, json};

use crate::{engine::EngineError, params::Params, state::AppState};
use palomar_domain::calling::{CallingPatch, CallingRequest};

const FEATURES: [&str; 4] = [
    "calling",
    "payload_encryption",
    "storage_configuration",
    "user_identity_change",
];

pub(super) fn dispatch(
    state: &AppState,
    version: &str,
    id: &str,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    match *method {
        Method::GET => read(state, id),
        Method::POST => update(state, version, id, params),
        _ => Err(EngineError::Invalid("Unsupported phone operation.")),
    }
}

fn read(state: &AppState, id: &str) -> Result<Value, EngineError> {
    let db = state.inner.db.read();
    let settings = db
        .phone_settings
        .get(id)
        .ok_or(EngineError::Invalid("Unknown business phone number."))?;
    let mut value = json!({"calling": settings.calling()});
    if let Some(region) = db.storage_configuration.get(id) {
        value["storage_configuration"] =
            json!({"status":"IN_COUNTRY_STORAGE_ENABLED","data_localization_region":region});
    }
    Ok(value)
}

fn update(
    state: &AppState,
    version: &str,
    id: &str,
    params: &Params,
) -> Result<Value, EngineError> {
    if FEATURES
        .iter()
        .filter(|feature| params.contains(feature))
        .count()
        != 1
    {
        return Err(EngineError::Parameter(
            "Supply exactly one feature setting per request.",
        ));
    }
    if params.contains("storage_configuration") {
        if version
            .strip_prefix('v')
            .and_then(|version| version.split_once('.'))
            .and_then(|(major, _)| major.parse::<u32>().ok())
            .is_none_or(|major| major < 21)
        {
            return Err(EngineError::Parameter(
                "Use API v21.0 or newer for storage settings.",
            ));
        }
        let object = params
            .object("storage_configuration")
            .map_err(|_| EngineError::Parameter("storage_configuration must be an object."))?
            .ok_or(EngineError::Parameter(
                "storage_configuration must be an object.",
            ))?;
        let change = serde_json::from_value::<palomar_domain::storage::Change>(Value::Object(object))
            .map_err(|_| EngineError::Parameter("Use IN_COUNTRY_STORAGE_ENABLED with a supported data_localization_region, or IN_COUNTRY_STORAGE_DISABLED without extra fields. No Storage is not emulated."))?;
        state.configure_storage(id, change)?;
        return Ok(json!({"success":true}));
    }
    if params.contains("user_identity_change") {
        let value = params
            .object("user_identity_change")?
            .ok_or(EngineError::Parameter(
                "user_identity_change must be an object.",
            ))?;
        let change = serde_json::from_value::<crate::identity::Change>(Value::Object(value)).map_err(|_| EngineError::Parameter("user_identity_change accepts only boolean enable_identity_key_check, following the identity-change guide."))?;
        state.configure_identity(id, change)?;
        return Ok(json!({"success":true}));
    }
    if ["payload_encryption"]
        .iter()
        .any(|feature| params.contains(feature))
    {
        return Err(EngineError::Parameter(
            "Payload encryption is not emulated.",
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
