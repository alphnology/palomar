//! Stable, owner-filtered phone collection pages; links never carry credentials.

use super::{phone, pick};
use crate::{
    errors::GraphError,
    params::Params,
    state::{AppState, RequestId},
};
use serde_json::{Value, json};

pub(super) fn list(
    state: &AppState,
    trace: &RequestId,
    version: &str,
    waba: &str,
    params: &Params,
) -> Result<Value, GraphError> {
    if params.contains("before") {
        return Err(GraphError::invalid(
            trace,
            "Use after for phone-number pagination.",
        ));
    }
    let limit = params
        .value("limit")
        .map(|value| {
            crate::params::unsigned(value)
                .filter(|limit| (1..=100).contains(limit))
                .ok_or_else(|| GraphError::invalid(trace, "limit must be 1 to 100."))
        })
        .transpose()?
        .unwrap_or(25);
    let limit =
        usize::try_from(limit).map_err(|_| GraphError::invalid(trace, "Invalid page size."))?;
    let after = params
        .string("after")
        .map_err(|error| GraphError::engine(trace, error))?
        .map(|cursor| {
            let (owner, id) = cursor
                .strip_prefix("palomar-phone-")
                .and_then(|cursor| cursor.split_once('-'))
                .ok_or_else(|| GraphError::invalid(trace, "Invalid phone-number cursor."))?;
            if owner != waba || id.len() != 16 || !id.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(GraphError::invalid(trace, "Invalid phone-number cursor."));
            }
            Ok(id)
        })
        .transpose()?;
    let phones: Vec<_> = state
        .inner
        .db
        .read()
        .phone_numbers
        .values()
        .filter(|phone| {
            phone.waba_id == waba && after.is_none_or(|after| phone.id.as_str() > after)
        })
        .take(limit + 1)
        .cloned()
        .collect();
    let has_next = phones.len() > limit;
    let mut data = Vec::new();
    for item in phones.iter().take(limit) {
        data.push(if let Some(fields) = params.fields() {
            pick(phone::details(state, &item.id).map_err(|error| GraphError::engine(trace, error))?, fields, trace, phone::OPTIONAL_FIELDS)?
        } else {
            json!({"id":item.id,"display_phone_number":item.display_number,"verified_name":item.verified_name})
        });
    }
    let mut result = json!({"data":data});
    if let (Some(first), Some(last)) = (data.first(), data.last()) {
        let cursor = |item: &Value| {
            format!(
                "palomar-phone-{waba}-{}",
                item["id"].as_str().unwrap_or_default()
            )
        };
        result["paging"] = json!({"cursors":{"before":cursor(first),"after":cursor(last)}});
        if has_next {
            let mut url = reqwest::Url::parse(&format!(
                "{}/{version}/{waba}/phone_numbers",
                state.inner.config.base_url()
            ))
            .map_err(|_| GraphError::invalid(trace, "Invalid paging origin."))?;
            url.query_pairs_mut()
                .append_pair("after", &cursor(last))
                .append_pair("limit", &limit.to_string());
            if let Some(fields) = params.fields() {
                url.query_pairs_mut().append_pair("fields", fields);
            }
            result["paging"]["next"] = json!(url.as_str());
        }
    }
    Ok(result)
}
