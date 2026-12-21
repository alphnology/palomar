//! Published impending/completed category notifications with a synthetic template reference.
//! No recategorization job is scheduled and no existing template is changed.
use crate::engine::EngineError;
use serde_json::{Value, json};
pub(super) fn value(scenario: &str, timestamp: &str) -> Result<Value, EngineError> {
    let mut value = json!({"message_template_id":900_000_000_000_001_u64,
        "message_template_name":"palomar_test_template","message_template_language":"en-US"});
    match scenario {
        "impending" => {
            let effective =
                super::seconds(timestamp)?
                    .checked_add(86_400)
                    .ok_or(EngineError::Internal(
                        "Category sample timestamp is out of range.",
                    ))?;
            value["correct_category"] = json!("MARKETING");
            value["new_category"] = json!("UTILITY");
            value["category_update_timestamp"] = json!(effective);
        }
        "changed" => {
            value["previous_category"] = json!("UTILITY");
            value["new_category"] = json!("MARKETING");
        }
        _ => {
            return Err(EngineError::Invalid(
                "Unsupported template category sample.",
            ));
        }
    }
    Ok(value)
}
