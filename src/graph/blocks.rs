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
        let waba = db.phone_waba(phone)?;
        let users = db
            .blocked_users
            .get(phone)
            .into_iter()
            .flatten()
            .map(|id| {
                let mut user = json!({"messaging_product":"whatsapp","wa_id":id});
                if let Some(user_id) = db.user_id(waba, id) {
                    user["user_id"] = json!(user_id);
                }
                user
            })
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
    let users = {
        let db = state.inner.db.read();
        let waba = db.phone_waba(phone)?;
        parse_users(params, |value| db.resolve_user(waba, value))?
    };
    state.change_blocks(
        phone,
        &users
            .iter()
            .map(|user| user.wa_id.clone())
            .collect::<Vec<_>>(),
        action,
    )?;
    let key = if *method == Method::POST {
        "added_users"
    } else {
        "removed_users"
    };
    Ok(
        json!({"messaging_product":"whatsapp","block_users":{key:users.into_iter().map(BlockUser::response).collect::<Vec<_>>()}}),
    )
}

pub(crate) struct BlockUser {
    input: String,
    wa_id: String,
    by_user_id: bool,
}

impl BlockUser {
    // Meta echoes the identifier used: wa_id for phone entries, user_id for BSUID entries.
    fn response(self) -> Value {
        if self.by_user_id {
            json!({"input": self.input, "user_id": self.input})
        } else {
            json!({"input": self.input, "wa_id": self.wa_id})
        }
    }
}

/// Entries name a user by phone (`user`) or BSUID (`user_id`); `user` wins when both appear.
pub(crate) fn parse_users(
    params: &crate::params::Params,
    resolve: impl Fn(&str) -> Result<String, EngineError>,
) -> Result<Vec<BlockUser>, EngineError> {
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
        let field = |key| entry.get(key).and_then(serde_json::Value::as_str);
        let user = match (field("user"), field("user_id")) {
            (Some(input), _) => BlockUser {
                input: input.into(),
                wa_id: crate::params::wa_id(input)?.into(),
                by_user_id: false,
            },
            (None, Some(input)) => BlockUser {
                input: input.into(),
                wa_id: resolve(input)?,
                by_user_id: true,
            },
            (None, None) => {
                return Err(EngineError::Invalid(
                    "Each block_users entry requires a user or user_id string.",
                ));
            }
        };
        if seen.insert(user.wa_id.clone()) {
            users.push(user);
        }
    }
    Ok(users)
}
