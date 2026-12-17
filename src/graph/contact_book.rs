//! Contact-book presence/deletion has one per-portfolio BSUID per request. Unknown
//! and foreign BSUIDs are successful misses, not identity-resolution errors.
use crate::{engine::EngineError, params::Params, state::AppState};
use axum::http::Method;
use serde_json::{Value, json};

pub(super) fn dispatch(
    state: &AppState,
    phone: &str,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    if params
        .string("messaging_product")
        .map_err(|_| EngineError::Parameter("messaging_product must be whatsapp."))?
        != Some("whatsapp")
    {
        return Err(EngineError::Parameter(
            "messaging_product must be whatsapp.",
        ));
    }
    let bsuid = params
        .string("bsuid")
        .map_err(|_| EngineError::Parameter("bsuid must be a string."))?
        .ok_or(EngineError::Parameter("bsuid is required."))?;
    if bsuid.split('.').nth(1) == Some("ENT") {
        // Meta requires an error but supplies no code. Reuse the existing
        // unsupported-parent-BSUID error (131009) used by message sends.
        return Err(EngineError::Invalid(
            "Parent BSUIDs are not supported for contact books.",
        ));
    }
    if !palomar_domain::bsuid::is_bsuid(bsuid) {
        return Err(EngineError::Parameter(
            "bsuid must use the standard country-prefixed BSUID format.",
        ));
    }
    match *method {
        Method::GET => Ok(
            json!({"messaging_product":"whatsapp","contacts":[{"bsuid":bsuid,"present":state.contact_present(phone, bsuid)?}]}),
        ),
        Method::DELETE => Ok(
            json!({"messaging_product":"whatsapp","success":true,"deleted":state.delete_contact(phone, bsuid)?}),
        ),
        _ => Err(EngineError::Parameter(
            "Contact books support GET and DELETE only.",
        )),
    }
}
