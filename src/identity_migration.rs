//! Read-only local impact inventory; native migration and alias semantics remain gated.
use crate::{
    engine::EngineError,
    errors::GraphError,
    model::{Db, Direction, MessageStatus},
    params::Params,
    state::{AppState, RequestId},
};
use axum::{
    Extension, Json,
    extract::{Request, State},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn preview(db: &Db, params: &Params) -> Result<Value, EngineError> {
    if params.entries().any(|(key, _)| {
        !matches!(
            key.as_str(),
            "phone_number_id" | "previous_wa_id" | "new_wa_id"
        )
    }) {
        return Err(EngineError::Invalid("Unknown identity preview parameter."));
    }
    let phone = params.required("phone_number_id")?;
    let waba = db.phone_waba(phone)?;
    let business = db.bsuid_scope(waba);
    let previous = crate::params::wa_id(params.required("previous_wa_id")?)?;
    let next = crate::params::wa_id(params.required("new_wa_id")?)?;
    crate::users::validate(next)?;
    if previous == next {
        return Err(EngineError::Invalid(
            "Identity preview requires distinct numbers.",
        ));
    }
    if !db.sessions.contains_key(previous) {
        return Err(EngineError::Invalid("Unknown source simulated user."));
    }
    let phones: BTreeSet<_> = db
        .phone_numbers
        .values()
        .filter(|p| db.bsuid_scope(&p.waba_id) == business)
        .map(|p| p.id.as_str())
        .collect();
    let messages: Vec<_> = db
        .messages
        .iter()
        .filter(|m| phones.contains(m.phone_number_id.as_str()) && m.wa_id == previous)
        .collect();
    let ids: BTreeSet<_> = messages.iter().map(|m| m.id.as_str()).collect();
    let pending = messages
        .iter()
        .filter(|m| {
            m.direction == Direction::Outbound
                && matches!(m.status, MessageStatus::Accepted | MessageStatus::Sent)
        })
        .count();
    let replies = db
        .messages
        .iter()
        .filter(|m| {
            phones.contains(m.phone_number_id.as_str())
                && m.reply_to.as_deref().is_some_and(|id| ids.contains(id))
        })
        .count();
    let windows = db
        .windows
        .keys()
        .filter(|(phone, user)| phones.contains(phone.as_str()) && user == previous)
        .count();
    let blocked = phones
        .iter()
        .filter(|phone| {
            db.blocked_users
                .get(**phone)
                .is_some_and(|users| users.contains(previous))
        })
        .count();
    let contact = db
        .contact_book
        .get(business)
        .is_some_and(|book| book.values().any(|user| user == previous));
    let target_messages = db
        .messages
        .iter()
        .filter(|m| phones.contains(m.phone_number_id.as_str()) && m.wa_id == next)
        .count();
    Ok(
        json!({"scope":"local_identity_migration_preview","applied":false,"native_migration_supported":false,
        "business_id":business,"source":{"wa_id":previous,"user_id":db.user_id(waba,previous)},"target":{"wa_id":next,"user_id":db.user_id(waba,next)},
        "impacts":{"retained_messages":messages.len(),"pending_outbound_messages":pending,"reply_links":replies,"service_windows":windows,"blocked_phone_lists":blocked,"portfolio_contact_known":contact},
        "target_collision":{"session_exists":db.sessions.contains_key(next),"retained_messages":target_messages},
        "limits":{"retained_history_only":true,"sessions_are_instance_wide":true,"queued_send_and_alias_policy":"unresolved"}}),
    )
}
pub(crate) async fn inspect(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let params = Params::parse(request, &trace).await?;
    preview(&state.inner.db.read(), &params)
        .map(Json)
        .map_err(|error| GraphError::engine(&trace, error))
}
