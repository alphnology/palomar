//! Map Graph message operations into transport-independent engine commands.

use serde_json::{Value, json};

use crate::{
    activity::TypingIndicator,
    engine::EngineError,
    params::{Params, wa_id},
    state::AppState,
};

/// `POST /{phone}/marketing_messages`: Meta's Marketing Messages API takes the Cloud API
/// payload but only MARKETING templates, plus two optional top-level options. The emulator
/// treats every number as onboarded, so `product_policy` never changes the route.
pub(super) fn marketing(
    state: &AppState,
    phone: &str,
    params: &Params,
) -> Result<Value, EngineError> {
    if params.required("messaging_product")? != "whatsapp" {
        return Err(EngineError::Invalid("messaging_product must be whatsapp."));
    }
    if params.contains("status") {
        return Err(EngineError::Parameter(
            "Status operations are only supported on the messages endpoint.",
        ));
    }
    if params.string("type")? != Some("template") {
        return Err(EngineError::Parameter(
            "Message must be a template message.",
        ));
    }
    if let Some(policy) = params.string("product_policy")?
        && !matches!(policy, "CLOUD_API_FALLBACK" | "STRICT")
    {
        return Err(EngineError::Parameter(
            "product_policy must be CLOUD_API_FALLBACK or STRICT.",
        ));
    }
    if params.contains("message_activity_sharing") {
        params.boolean("message_activity_sharing")?;
    }
    let template = params.object("template")?.unwrap_or_default();
    let name = template.get("name").and_then(Value::as_str);
    let language = template
        .get("language")
        .and_then(|language| language.get("code"))
        .and_then(Value::as_str);
    {
        let db = state.inner.db.read();
        let waba = db.phone_waba(phone)?;
        // Unknown templates fall through so the shared send path reports them.
        let category = db
            .templates
            .values()
            .find(|t| {
                t.waba_id == waba
                    && Some(t.name.as_str()) == name
                    && Some(t.language.as_str()) == language
            })
            .map(|t| t.category);
        if category.is_some_and(|category| category != crate::templates::Category::Marketing) {
            return Err(EngineError::MarketingOnly);
        }
    }
    send(state, phone, params, true)
}

pub(super) fn post(state: &AppState, phone: &str, params: &Params) -> Result<Value, EngineError> {
    send(state, phone, params, false)
}

fn send(
    state: &AppState,
    phone: &str,
    params: &Params,
    marketing_lite: bool,
) -> Result<Value, EngineError> {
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
    direct_send_category(params)?;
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
    outbound.context.marketing_lite = marketing_lite;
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

/// Meta's Direct Send guide: an omitted `category` or `service` is an ordinary send; `utility`
/// and `authentication` need Direct Send, which no emulated account has; any other value is
/// refused. The guide lists the values in lower case and the error in upper case, so they are
/// matched without regard to case.
fn direct_send_category(params: &Params) -> Result<(), EngineError> {
    let Some(category) = params.string("category")? else {
        return Ok(());
    };
    match category.to_ascii_lowercase().as_str() {
        "service" => Ok(()),
        "utility" | "authentication" => Err(EngineError::Parameter(
            "Parameter Invalid: The 'category' value requires Direct Send, which isn't enabled for this account. Use an approved message template instead.",
        )),
        _ => Err(EngineError::CategoryValue(category.to_owned())),
    }
}
