//! Graph block-list envelopes use the same normalized users as message routing.

use crate::{contacts::BlockAction, engine::EngineError, params::Params, state::AppState};
use axum::http::Method;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) fn dispatch(
    state: &AppState,
    phone: &str,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    if *method == Method::GET {
        if ["after", "before", "limit"]
            .iter()
            .any(|key| params.value(key).is_some())
        {
            return Err(EngineError::Invalid(
                "Block-list pagination is not implemented; the bounded list returns all users.",
            ));
        }
        let db = state.inner.db.read();
        let users = db
            .blocked_users
            .get(phone)
            .into_iter()
            .flatten()
            .map(|id| json!({"messaging_product":"whatsapp","wa_id":id}))
            .collect::<Vec<_>>();
        return Ok(json!({"data":users}));
    }
    let action = match *method {
        Method::POST => BlockAction::Add,
        Method::DELETE => BlockAction::Remove,
        _ => return Err(EngineError::Invalid("Unsupported block-list operation.")),
    };
    if params.required("messaging_product")? != "whatsapp" {
        return Err(EngineError::Invalid("messaging_product must be whatsapp."));
    }
    let users = parse_users(params)?;
    state.change_blocks(
        phone,
        &users.iter().map(|(_, id)| id.clone()).collect::<Vec<_>>(),
        action,
    )?;
    let key = if *method == Method::POST {
        "added_users"
    } else {
        "removed_users"
    };
    Ok(
        json!({"messaging_product":"whatsapp","block_users":{key:users.into_iter().map(|(input,id)|json!({"input":input,"wa_id":id})).collect::<Vec<_>>()}}),
    )
}

pub(crate) fn parse_users(
    params: &crate::params::Params,
) -> Result<Vec<(String, String)>, EngineError> {
    let value = params
        .value("block_users")
        .ok_or(EngineError::Missing("block_users is required."))?;
    let parsed;
    let value = if let Some(text) = value.as_str() {
        parsed = serde_json::from_str::<serde_json::Value>(text)
            .map_err(|_| EngineError::Invalid("block_users must be an array."))?;
        &parsed
    } else {
        value
    };
    let entries = value
        .as_array()
        .filter(|entries| (1..=100).contains(&entries.len()))
        .ok_or(EngineError::Invalid(
            "Supply 1 to 100 users per block-list request.",
        ))?;
    let mut seen = BTreeSet::new();
    let mut users = Vec::new();
    for entry in entries {
        let input = entry
            .get("user")
            .and_then(serde_json::Value::as_str)
            .ok_or(EngineError::Invalid(
                "Each block_users entry requires a user string.",
            ))?;
        let id = crate::params::wa_id(input)?;
        if seen.insert(id.to_owned()) {
            users.push((input.into(), id.into()));
        }
    }
    Ok(users)
}
