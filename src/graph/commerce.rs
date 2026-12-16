//! `GET/POST /{phone}/whatsapp_commerce_settings`: a number's shopping cart and catalog
//! storefront icon. Meta sends both flags as query parameters; `Params` also accepts them
//! in a form or JSON body. A value other than `true` or `false` is Graph's generic
//! invalid-parameter error (code 100), and a request naming neither flag changes nothing.

use axum::http::Method;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{engine::EngineError, params::Params, phone::Command, state::AppState};
use palomar_domain::commerce::CommercePatch;

pub(super) fn dispatch(
    state: &AppState,
    id: &str,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    match *method {
        Method::GET => read(state, id),
        Method::POST => {
            let patch = CommercePatch {
                is_cart_enabled: flag(params, "is_cart_enabled")?,
                is_catalog_visible: flag(params, "is_catalog_visible")?,
            };
            state.update_phone(id, Command::ConfigureCommerce(patch))?;
            Ok(json!({"success": true}))
        }
        _ => Err(EngineError::Invalid("Unsupported phone operation.")),
    }
}

fn read(state: &AppState, id: &str) -> Result<Value, EngineError> {
    let db = state.inner.db.read();
    let settings = db
        .phone_settings
        .get(id)
        .ok_or(EngineError::Invalid("Unknown business phone number."))?
        .commerce();
    Ok(json!({"data": [{
        "is_cart_enabled": settings.is_cart_enabled,
        "is_catalog_visible": settings.is_catalog_visible,
        "id": settings_id(id),
    }]}))
}

/// Meta's sample `id` is not the phone number's ID and Meta does not say what it names, so
/// Palomar derives a stable 15-digit ID from the phone number ID.
fn settings_id(phone: &str) -> String {
    let digest = Sha256::digest(format!("whatsapp_commerce_settings:{phone}"));
    let mut bytes = [0; 8];
    bytes.copy_from_slice(&digest[..8]);
    (100_000_000_000_000 + u64::from_be_bytes(bytes) % 900_000_000_000_000).to_string()
}

fn flag(params: &Params, key: &str) -> Result<Option<bool>, EngineError> {
    match params.value(key) {
        None => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(Value::String(value)) if value == "true" => Ok(Some(true)),
        Some(Value::String(value)) if value == "false" => Ok(Some(false)),
        Some(_) => Err(EngineError::Parameter(
            "is_cart_enabled and is_catalog_visible must be true or false.",
        )),
    }
}
