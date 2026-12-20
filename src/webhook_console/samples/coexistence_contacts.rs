//! Published contact sync samples; never mutate the emulator contact book.
use super::TEST_USER;
use crate::{engine::EngineError, model::Db};
use serde_json::{Value, json};

pub(super) fn value(
    db: &Db,
    waba: &str,
    phone: &str,
    scenario: &str,
    _id: &str,
    timestamp: &str,
) -> Result<Value, EngineError> {
    let (remove, private) = match scenario {
        "add" => (false, false),
        "remove" => (true, false),
        "add_private" => (false, true),
        "remove_private" => (true, true),
        _ => {
            return Err(EngineError::Invalid(
                "Unsupported contact sync sample scenario.",
            ));
        }
    };
    let user_id = palomar_domain::bsuid::derive(db.bsuid_scope(waba), TEST_USER)?;
    let mut contact = json!({"user_id":user_id});
    if private {
        contact["username"] = json!("palomar.test.user");
    } else {
        contact["phone_number"] = json!(TEST_USER);
    }
    if !remove {
        contact["first_name"] = json!("Palomar");
        contact["full_name"] = json!("Palomar test user");
    }
    // The published JSON example represents Unix seconds as a string.
    Ok(
        json!({"messaging_product":"whatsapp","metadata":crate::webhook::metadata(db,phone),
        "state_sync":[{"type":"contact","contact":contact,"action":if remove {"remove"} else {"add"},"metadata":{"timestamp":timestamp}}]}),
    )
}
