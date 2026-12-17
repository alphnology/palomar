//! Dedicated business-username edges. Reserved suggestions are empty because
//! reservation allocation and Meta's eligibility/moderation systems are not modeled.
use crate::{engine::EngineError, params::Params, state::AppState};
use axum::http::Method;
use palomar_domain::usernames::{Error, Name, Transfer};
use serde_json::{Value, json};

pub(super) fn dispatch(
    state: &AppState,
    phone: &str,
    edge: &str,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    match (edge, method) {
        ("username_suggestions", &Method::GET) => {
            state.inner.db.read().phone_waba(phone)?;
            Ok(json!({"data":[{"username_suggestions":[]}]}))
        }
        ("username", &Method::GET) => {
            let db = state.inner.db.read();
            db.phone_waba(phone)?;
            Ok(db
                .usernames
                .get(phone)
                .and_then(|record| record.current())
                .map_or_else(
                    || json!({}),
                    |name| json!({"username":name,"status":"approved"}),
                ))
        }
        ("username", &Method::POST) => {
            let input = params
                .string("username")
                .map_err(|_| Error::Invalid("username must be a string."))?
                .ok_or(Error::Invalid("username is required."))?;
            let name = Name::parse(input)?;
            let transfer = Transfer::parse(
                params
                    .string("transfer_action")
                    .map_err(|_| Error::Invalid("transfer_action must be a string."))?
                    .unwrap_or("none"),
            )?;
            state.set_username(phone, name, transfer)?;
            Ok(json!({"status":"approved"}))
        }
        ("username", &Method::DELETE) => Ok(json!({"success":state.delete_username(phone)?})),
        _ => Err(Error::Invalid(
            "Use GET/POST/DELETE for username, or GET for username_suggestions.",
        )
        .into()),
    }
}
