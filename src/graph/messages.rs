//! Map Graph message operations into transport-independent engine commands.

use serde_json::{Value, json};

use crate::{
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
        state.read_inbound(phone, params.required("message_id")?)?;
        return Ok(json!({"success": true}));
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
