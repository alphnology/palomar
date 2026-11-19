//! `POST /{phone}/conversational_automation` configures a number's welcome-message
//! toggle, ice breakers (`prompts`) and commands. Parameters may arrive as a JSON body,
//! form fields, or query parameters holding JSON, as Meta's examples use all three.
//! Invalid values are Graph's generic invalid-parameter error (code 100).

use axum::http::Method;
use serde_json::{Value, json};

use crate::{engine::EngineError, params::Params, phone::Command, state::AppState};
use palomar_domain::automation::{AutomationPatch, BotCommand};

pub(super) fn dispatch(
    state: &AppState,
    id: &str,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    if *method != Method::POST {
        return Err(EngineError::Invalid("Unsupported phone operation."));
    }
    let patch = AutomationPatch::new(welcome(params)?, prompts(params)?, commands(params)?)
        .map_err(|error| EngineError::Parameter(error.0))?;
    state.update_phone(id, Command::ConfigureAutomation(patch))?;
    Ok(json!({"success": true}))
}

fn welcome(params: &Params) -> Result<Option<bool>, EngineError> {
    match params.value("enable_welcome_message") {
        None => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(Value::String(value)) if value == "true" => Ok(Some(true)),
        Some(Value::String(value)) if value == "false" => Ok(Some(false)),
        Some(_) => Err(EngineError::Parameter(
            "enable_welcome_message must be a boolean.",
        )),
    }
}

/// A list parameter is either a JSON array or a string holding one.
fn list(
    params: &Params,
    key: &str,
    error: &'static str,
) -> Result<Option<Vec<Value>>, EngineError> {
    let Some(value) = params.value(key) else {
        return Ok(None);
    };
    let parsed = match value {
        Value::String(text) => {
            serde_json::from_str::<Value>(text).map_err(|_| EngineError::Parameter(error))?
        }
        other => other.clone(),
    };
    match parsed {
        Value::Array(items) => Ok(Some(items)),
        _ => Err(EngineError::Parameter(error)),
    }
}

fn prompts(params: &Params) -> Result<Option<Vec<String>>, EngineError> {
    const ERROR: &str = "prompts must be an array of strings.";
    list(params, "prompts", ERROR)?
        .map(|items| {
            items
                .into_iter()
                .map(|item| match item {
                    Value::String(text) => Ok(text),
                    _ => Err(EngineError::Parameter(ERROR)),
                })
                .collect()
        })
        .transpose()
}

fn commands(params: &Params) -> Result<Option<Vec<BotCommand>>, EngineError> {
    const ERROR: &str =
        "commands must be an array of objects with string command_name and command_description.";
    list(params, "commands", ERROR)?
        .map(|items| {
            items
                .into_iter()
                .map(|item| {
                    let field = |key| {
                        item.get(key)
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                            .ok_or(EngineError::Parameter(ERROR))
                    };
                    Ok(BotCommand {
                        command_name: field("command_name")?,
                        command_description: field("command_description")?,
                    })
                })
                .collect()
        })
        .transpose()
}
