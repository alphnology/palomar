//! Published history and consent examples; no import jobs or live messages are created.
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
    let history = match scenario {
        "declined" => json!([{"errors":[{"code":2_593_109,
            "title":"History sync is turned off by the business from the WhatsApp Business App",
            "message":"History sync is turned off by the business from the WhatsApp Business App",
            "error_data":{"details":"History sharing is turned off by the business"}}]}]),
        "thread" | "thread_private" => {
            let user_id = palomar_domain::bsuid::derive(db.bsuid_scope(waba), TEST_USER)?;
            let mut context = json!({"user_id":user_id});
            let mut message = json!({"from_user_id":user_id,"id":format!("wamid.test.{id}"),
                "timestamp":timestamp,"type":"text","text":{"body":"Synthetic history message"},"history_context":{"status":"READ"}});
            let private = scenario == "thread_private";
            if private {
                context["username"] = json!("palomar.test.user");
            } else {
                context["wa_id"] = json!(TEST_USER);
                message["from"] = json!(TEST_USER);
            }
            let mut thread = json!({"context":context,"messages":[message]});
            if !private {
                thread["id"] = json!(TEST_USER);
            }
            json!([{"metadata":{"phase":0,"chunk_order":1,"progress":55},"threads":[thread]}])
        }
        _ => return Err(EngineError::Invalid("Unsupported history sample scenario.")),
    };
    Ok(
        json!({"messaging_product":"whatsapp","metadata":crate::webhook::metadata(db,phone),"history":history}),
    )
}
