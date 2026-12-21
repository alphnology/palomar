//! Component-change examples refer to a synthetic template; resources remain unchanged.
use crate::engine::EngineError;
use serde_json::{Value, json};
pub(super) fn value(scenario: &str) -> Result<Value, EngineError> {
    let mut value = json!({"message_template_id":900_000_000_000_001_u64,
        "message_template_name":"palomar_test_template","message_template_language":"en_US",
        "message_template_element":"Your order {{1}} is confirmed."});
    match scenario {
        "body_only" => {}
        "with_buttons" => {
            value["message_template_title"] = json!("Order confirmation");
            value["message_template_footer"] = json!("Palomar test business");
            value["message_template_buttons"] = json!([
                {"message_template_button_type":"PHONE_NUMBER","message_template_button_text":"Phone support","message_template_button_phone_number":"+15550100001"},
                {"message_template_button_type":"URL","message_template_button_text":"Order details","message_template_button_url":"https://example.com/orders"}
            ]);
        }
        _ => {
            return Err(EngineError::Invalid(
                "Unsupported template component sample.",
            ));
        }
    }
    Ok(value)
}
