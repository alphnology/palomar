//! Template and Flow migration between WABAs of one business. Meta's examples send the
//! fields in the query string and its syntax block in a JSON body, so both are read.

use serde_json::Value;

use crate::{engine::EngineError, params::Params, state::AppState, templates::Migration};

const LIMIT: usize = 500;

pub(super) fn templates(
    state: &AppState,
    destination: &str,
    params: &Params,
) -> Result<Value, EngineError> {
    const COUNT: &str = "count must be an integer from 1 to 500.";
    let count = match integer(params, "count", COUNT)? {
        Some(count) if (1..=LIMIT).contains(&count) => count,
        Some(_) => return Err(EngineError::Parameter(COUNT)),
        // Meta: page_number counts "sets of 500".
        None => LIMIT,
    };
    let page = integer(
        params,
        "page_number",
        "page_number must be a non-negative integer.",
    )?
    .unwrap_or_default();
    let ids = list(
        params,
        "template_ids",
        LIMIT,
        "template_ids must list 1 to 500 template IDs.",
    )?;
    state.migrate_templates(
        destination,
        &Migration {
            source: source(params)?,
            page,
            count,
            ids,
        },
    )
}

pub(super) fn flows(
    state: &AppState,
    destination: &str,
    params: &Params,
) -> Result<Value, EngineError> {
    let names = list(
        params,
        "source_flow_names",
        100,
        "source_flow_names must list 1 to 100 Flow names.",
    )?;
    state.migrate_flows(destination, &source(params)?, names)
}

pub(super) fn source(params: &Params) -> Result<String, EngineError> {
    params
        .string("source_waba_id")?
        .map(str::to_owned)
        .ok_or(EngineError::Missing("source_waba_id is required."))
}

fn integer(params: &Params, key: &str, error: &'static str) -> Result<Option<usize>, EngineError> {
    params
        .value(key)
        .map(|value| {
            crate::params::unsigned(value)
                .and_then(|value| usize::try_from(value).ok())
                .ok_or(EngineError::Parameter(error))
        })
        .transpose()
}

/// A JSON array of strings (integers allowed for IDs), or that array as JSON text, as
/// a query string or the form body in Meta's API description sends it.
fn list(
    params: &Params,
    key: &str,
    limit: usize,
    error: &'static str,
) -> Result<Option<Vec<String>>, EngineError> {
    let Some(value) = params.value(key) else {
        return Ok(None);
    };
    let items: Vec<Value> = match value {
        Value::Array(items) => items.clone(),
        Value::String(text) => {
            serde_json::from_str(text).map_err(|_| EngineError::Parameter(error))?
        }
        _ => return Err(EngineError::Parameter(error)),
    };
    if items.is_empty() || items.len() > limit {
        return Err(EngineError::Parameter(error));
    }
    items
        .into_iter()
        .map(|item| match item {
            Value::String(text) if !text.is_empty() => Ok(text),
            Value::Number(number) if number.is_u64() => Ok(number.to_string()),
            _ => Err(EngineError::Parameter(error)),
        })
        .collect::<Result<_, _>>()
        .map(Some)
}
