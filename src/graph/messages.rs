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
    let input = params.required("to")?;
    let recipient = wa_id(input)?;
    let message = state.outbound(phone, recipient, params.outbound()?)?;
    Ok(
        json!({"messaging_product": "whatsapp", "contacts": [{"input": input, "wa_id": recipient}], "messages": [{"id": message.id}]}),
    )
}
