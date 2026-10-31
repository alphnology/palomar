//! Map Graph message operations into transport-independent engine commands.

use serde_json::{Value, json};

use crate::{
    activity::TypingIndicator,
    engine::EngineError,
    params::{Params, wa_id},
    state::AppState,
};

pub(super) fn post(state: &AppState, phone: &str, params: &Params) -> Result<Value, EngineError> {
    if params.required("messaging_product")? != "whatsapp" {
        return Err(EngineError::Invalid("messaging_product must be whatsapp."));
    }
    if let Some(status) = params.string("status")? {
        if status != "read" {
            return Err(EngineError::Invalid(
                "Only the read status operation is supported.",
            ));
        }
        let indicator = params
            .object("typing_indicator")?
            .map(|value| {
                if value.len() == 1 && value.get("type").and_then(Value::as_str) == Some("text") {
                    Ok(TypingIndicator::Text)
                } else {
                    Err(EngineError::Invalid(
                        "typing_indicator must contain only type: text.",
                    ))
                }
            })
            .transpose()?;
        state.read_inbound(phone, params.required("message_id")?, indicator)?;
        return Ok(json!({"success": true}));
    }
    if params.contains("typing_indicator") {
        return Err(EngineError::Invalid(
            "typing_indicator requires status: read.",
        ));
    }
    // Meta: `to` (phone number) takes precedence over `recipient` (BSUID); either suffices.
    let (input, recipient, to_user_id) = if let Some(input) = params.string("to")? {
        (input, wa_id(input)?.to_owned(), false)
    } else if let Some(input) = params.string("recipient")? {
        let db = state.inner.db.read();
        (input, db.resolve_user(db.phone_waba(phone)?, input)?, true)
    } else {
        let input = params.required("to")?;
        (input, wa_id(input)?.to_owned(), false)
    };
    let mut outbound = params.outbound()?;
    outbound.context.to_user_id = to_user_id;
    let message = state.outbound(phone, &recipient, outbound)?;
    // The response echoes the identifier used: wa_id for phone sends, user_id for BSUID sends.
    let contact = if message.to_user_id {
        json!({"input": input, "user_id": input})
    } else {
        json!({"input": input, "wa_id": recipient})
    };
    Ok(
        json!({"messaging_product": "whatsapp", "contacts": [contact], "messages": [{"id": message.id}]}),
    )
}
