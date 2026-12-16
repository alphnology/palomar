//! `POST /{waba}` updates the account's `name` and `timezone_id`, and
//! `POST /{waba}/phone_numbers` adds an unverified business number, as Meta's reference
//! and its registration guide document.
//!
//! Validation failures are Graph's invalid-parameter error (code 100), the only code
//! Meta's examples give. Rules Meta does not document are Palomar's: `timezone_id` must be
//! in Meta's timezone table (1 to 591), names are 1 to 100 characters, `cc` is required
//! (the guide requires it; the reference does not), and a `phone_number` that does not
//! already start with `cc` is prefixed with it. Template insights,
//! `disable_marketing_messages_on_cloud_api`, on-premises migration and pre-verified
//! numbers are not emulated and are refused.

use serde_json::{Value, json};

use crate::{
    business_numbers::{NewPhone, Origin, business_name},
    engine::EngineError,
    params::Params,
    state::AppState,
};

/// `POST /{waba}`.
pub(super) fn update(state: &AppState, id: &str, params: &Params) -> Result<Value, EngineError> {
    if params.contains("is_enabled_for_insights") {
        return Err(EngineError::Parameter(
            "Template insights are not emulated.",
        ));
    }
    if params.contains("disable_marketing_messages_on_cloud_api") {
        return Err(EngineError::Parameter(
            "disable_marketing_messages_on_cloud_api is not emulated.",
        ));
    }
    let name = params
        .value("name")
        .map(|value| {
            value
                .as_str()
                .filter(|name| !name.trim().is_empty())
                .ok_or(EngineError::Parameter("name must be a non-empty string"))
                .and_then(|name| crate::accounts::name(name).map_err(parameter))
        })
        .transpose()?;
    let timezone_id = params
        .value("timezone_id")
        .map(|value| {
            let text = match value {
                Value::String(text) => text.clone(),
                Value::Number(number) => number.to_string(),
                _ => String::new(),
            };
            palomar_domain::accounts::timezone_id(&text)
                .map_err(|error| EngineError::Parameter(error.0))
        })
        .transpose()?;
    if name.is_none() && timezone_id.is_none() {
        return Err(EngineError::Parameter("Supply name or timezone_id."));
    }
    state.update_waba(id, crate::accounts::WabaUpdate { name, timezone_id })?;
    Ok(json!({"success": true}))
}

/// `POST /{waba}/phone_numbers`.
pub(super) fn add_phone(
    state: &AppState,
    waba: &str,
    params: &Params,
) -> Result<Value, EngineError> {
    if params
        .value("migrate_phone_number")
        .is_some_and(|value| value == &json!(true) || value == "true")
    {
        return Err(EngineError::Parameter(
            "Migrating an On-Premises number is not emulated.",
        ));
    }
    if params.contains("preverified_id") {
        return Err(EngineError::Parameter(
            "Pre-verified phone numbers are not emulated.",
        ));
    }
    let text = |key: &'static str, message: &'static str| {
        params
            .string(key)
            .map_err(|_| EngineError::Parameter(message))?
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or(EngineError::Parameter(message))
    };
    let cc = text("cc", "cc must be the country calling code, 1 to 3 digits.")?;
    if cc.len() > 3 || !cc.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(EngineError::Parameter(
            "cc must be the country calling code, 1 to 3 digits.",
        ));
    }
    let number = text("phone_number", "phone_number must contain only digits.")?;
    if !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(EngineError::Parameter(
            "phone_number must contain only digits.",
        ));
    }
    let number = if number.starts_with(cc) {
        number.to_owned()
    } else {
        format!("{cc}{number}")
    };
    let number = crate::params::wa_id(&number)
        .map_err(|_| EngineError::Parameter("phone_number must have 3 to 15 digits."))?
        .to_owned();
    let name =
        business_name(text("verified_name", "verified_name is required.")?).map_err(parameter)?;
    let phone = state
        .create_phone(NewPhone {
            waba: waba.into(),
            number,
            name,
            origin: Origin::Graph,
        })
        .map_err(parameter)?;
    Ok(json!({"id": phone.id}))
}

/// Meta answers these requests' validation failures with code 100, not 131009.
fn parameter(error: EngineError) -> EngineError {
    match error {
        EngineError::Invalid(message) => EngineError::Parameter(message),
        other => other,
    }
}
