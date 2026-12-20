//! Published review decisions as samples only; account state remains unchanged.
use crate::engine::EngineError;
use serde_json::{Value, json};
pub(super) fn value(scenario: &str) -> Result<Value, EngineError> {
    let decision = match scenario {
        "approved" => "APPROVED",
        "rejected" => "REJECTED",
        "pending" => "PENDING",
        "deferred" => "DEFERRED",
        _ => return Err(EngineError::Invalid("Unsupported account review sample.")),
    };
    Ok(json!({"decision":decision}))
}
