//! Published business-app echo shapes; samples never send or edit live messages.
use super::TEST_USER;
use crate::{engine::EngineError, model::Db};
use serde_json::{Value, json};

pub(super) fn value(
    db: &Db,
    waba: &str,
    phone: &str,
    scenario: &str,
    id: &str,
    timestamp: &str,
) -> Result<Value, EngineError> {
    let user_id = palomar_domain::bsuid::derive(db.bsuid_scope(waba), TEST_USER)?;
    let mut contact = json!({"wa_id":TEST_USER,"user_id":user_id});
    let mut message = json!({"from":super::metadata_number(db,phone),"to":TEST_USER,"to_user_id":user_id,
        "id":format!("wamid.test.{id}"),"timestamp":timestamp,"type":"text","text":{"body":"Hello from the synthetic Business app"}});
    match scenario {
        "text" => {}
        "text_private" => {
            contact
                .as_object_mut()
                .ok_or(EngineError::Internal("Invalid sample contact."))?
                .remove("wa_id");
            contact["profile"] = json!({"username":"palomar.test.user"});
            message
                .as_object_mut()
                .ok_or(EngineError::Internal("Invalid sample echo."))?
                .remove("to");
        }
        "revoke" => {
            message["type"] = json!("revoke");
            message
                .as_object_mut()
                .ok_or(EngineError::Internal("Invalid sample echo."))?
                .remove("text");
            message["revoke"] = json!({"original_message_id":"wamid.test.original"});
        }
        _ => return Err(EngineError::Invalid("Unsupported echo sample scenario.")),
    }
    Ok(
        json!({"messaging_product":"whatsapp","metadata":crate::webhook::metadata(db,phone),
        "contacts":[contact],"message_echoes":[message]}),
    )
}
