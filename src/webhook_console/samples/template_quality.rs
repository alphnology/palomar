//! Published GREEN to YELLOW example, with a synthetic template reference.
//! Samples leave template quality and review state unchanged.
use crate::engine::EngineError;
use serde_json::{Value, json};
pub(super) fn value(scenario: &str) -> Result<Value, EngineError> {
    if scenario != "green_to_yellow" {
        return Err(EngineError::Invalid("Unsupported template quality sample."));
    }
    Ok(
        json!({"previous_quality_score":"GREEN","new_quality_score":"YELLOW",
        "message_template_id":900_000_000_000_001_u64,"message_template_name":"palomar_test_template",
        "message_template_language":"en-US"}),
    )
}
