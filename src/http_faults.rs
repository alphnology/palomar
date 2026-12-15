//! Ephemeral HTTP faults match exact resources after authorization; waits are bounded
//! and observe reset/shutdown. No URLs, tokens, or request bodies enter this store.
use crate::{
    engine::EngineError,
    errors::GraphError,
    model::NodeKind,
    params::Params,
    state::{AppState, RequestId},
};
use axum::{
    Extension, Json,
    extract::{Path, Request, State},
    http::Method,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::sync::Semaphore;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Route {
    DebugToken,
    /// `GET /{version}/app`, the alias for the token's app.
    App,
    /// `GET /{version}/me/permissions`.
    Permissions,
    PhoneNumbers,
    MessageTemplates,
    Flows,
    Media,
    Catalog,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Rule {
    id: String,
    method: String,
    route: Route,
    resource_id: String,
    waba_id: Option<String>,
    remaining: u32,
    delay_ms: u64,
    status: Option<u16>,
    retry_after: Option<u32>,
}
#[derive(Debug)]
pub(crate) struct Runtime {
    rules: Mutex<Vec<Rule>>,
    waits: Arc<Semaphore>,
}
impl Default for Runtime {
    fn default() -> Self {
        Self {
            rules: Mutex::new(Vec::new()),
            waits: Arc::new(Semaphore::new(32)),
        }
    }
}
impl Runtime {
    pub(crate) fn clear(&self) {
        self.rules.lock().clear();
    }
    pub(crate) fn remove_waba(&self, id: &str) {
        self.rules
            .lock()
            .retain(|rule| rule.waba_id.as_deref() != Some(id));
    }
}

pub(crate) async fn list(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"data":*state.inner.http_faults.rules.lock()}))
}
fn integer(params: &Params, name: &str, default: u64, max: u64) -> Result<u64, EngineError> {
    params.value(name).map_or(Ok(default), |value| {
        crate::params::unsigned(value)
            .filter(|value| *value <= max)
            .ok_or(EngineError::Invalid("HTTP fault integer is out of range."))
    })
}
#[allow(
    clippy::too_many_lines,
    reason = "Validate the entire local rule before acquiring mutation locks."
)]
pub(crate) async fn create(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let params = Params::parse(request, &trace).await?;
    let result = (|| {
        if params.entries().any(|(key, _)| {
            !matches!(
                key.as_str(),
                "method"
                    | "route"
                    | "resource_id"
                    | "waba_id"
                    | "count"
                    | "delay_ms"
                    | "status"
                    | "retry_after"
            )
        }) {
            return Err(EngineError::Invalid("Unknown HTTP fault parameter."));
        }
        if params.required("method")? != "GET" {
            return Err(EngineError::Invalid("HTTP faults support GET only."));
        }
        let route: Route = serde_json::from_value(json!(params.required("route")?))
            .map_err(|_| EngineError::Invalid("Unsupported HTTP fault route."))?;
        let resource_id = params.required("resource_id")?.to_owned();
        let waba_id = params.string("waba_id")?.map(str::to_owned);
        let count = integer(&params, "count", 1, 1000)?;
        if count == 0 {
            return Err(EngineError::Invalid("HTTP fault count must be 1 to 1000."));
        }
        let delay_ms = integer(&params, "delay_ms", 0, 60_000)?;
        let status = params
            .value("status")
            .map(|value| match crate::params::unsigned(value) {
                Some(429) => Ok(429),
                Some(503) => Ok(503),
                _ => Err(EngineError::Invalid(
                    "HTTP fault status must be 429 or 503.",
                )),
            })
            .transpose()?;
        let retry_after = params
            .value("retry_after")
            .map(|_| {
                integer(&params, "retry_after", 0, 3600).and_then(|value| {
                    u32::try_from(value).map_err(|_| EngineError::Invalid("Invalid retry_after."))
                })
            })
            .transpose()?;
        if retry_after.is_some() && status != Some(429) {
            return Err(EngineError::Invalid("retry_after requires status 429."));
        }
        if status.is_none() && delay_ms == 0 {
            return Err(EngineError::Invalid(
                "Supply a status or positive delay_ms.",
            ));
        }
        state.locked(|db, _| {
            state.ensure_running()?;
            let owner = match (&route, db.kind_of(&resource_id)) {
                (Route::DebugToken | Route::App | Route::Permissions, Some(NodeKind::App))
                | (Route::Catalog, Some(NodeKind::Catalog)) => None,
                (
                    Route::PhoneNumbers | Route::MessageTemplates | Route::Flows,
                    Some(NodeKind::Waba),
                ) => Some(resource_id.clone()),
                (Route::Media, Some(NodeKind::Media)) => db
                    .media
                    .get(&resource_id)
                    .and_then(|media| db.phone_waba(&media.phone_number_id).ok())
                    .map(str::to_owned),
                _ => {
                    return Err(EngineError::Invalid(
                        "Resource does not support this HTTP fault route.",
                    ));
                }
            };
            if owner != waba_id {
                return Err(EngineError::Invalid(
                    "waba_id must match the resource owner; omit it for app/catalog routes.",
                ));
            }
            let mut rules = state.inner.http_faults.rules.lock();
            if rules.len() >= 64 {
                return Err(EngineError::Capacity("HTTP fault rule limit reached (64)."));
            }
            let rule = Rule {
                id: state.resource_id("http-fault"),
                method: "GET".into(),
                route,
                resource_id,
                waba_id,
                remaining: u32::try_from(count)
                    .map_err(|_| EngineError::Invalid("Invalid count."))?,
                delay_ms,
                status,
                retry_after,
            };
            rules.push(rule.clone());
            Ok(Json(json!({"data":rule})))
        })
    })();
    result.map_err(|error| GraphError::engine(&trace, error))
}
pub(crate) async fn clear(State(state): State<AppState>) -> Json<Value> {
    state.locked(|_, _| state.inner.http_faults.clear());
    Json(json!({"success":true}))
}
pub(crate) async fn delete(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    Path(id): Path<String>,
) -> Result<Json<Value>, GraphError> {
    state.locked(|_, _| {
        let mut rules = state.inner.http_faults.rules.lock();
        let before = rules.len();
        rules.retain(|rule| rule.id != id);
        if before == rules.len() {
            return Err(GraphError::invalid(&trace, "Unknown HTTP fault rule."));
        }
        Ok(Json(json!({"success":true})))
    })
}

pub(crate) async fn apply(
    state: &AppState,
    trace: &RequestId,
    id: &str,
    edge: Option<&str>,
    method: &Method,
) -> Result<(), GraphError> {
    if *method != Method::GET {
        return Ok(());
    }
    // Most requests run with no rules: skip the database lock entirely then.
    if state.inner.http_faults.rules.lock().is_empty() {
        return Ok(());
    }
    // With rules present, match under the event-bus lock too: reset rotates the epoch
    // and clears rules while holding it, so a match never pairs a stale rule with a new epoch.
    let matched = state.locked(|db, _| {
        let route = match (id, db.kind_of(id), edge) {
            ("debug_token", _, None) => Some(Route::DebugToken),
            ("app", _, None) => Some(Route::App),
            ("me", _, Some("permissions")) => Some(Route::Permissions),
            (_, Some(NodeKind::Waba), Some("phone_numbers")) => Some(Route::PhoneNumbers),
            (_, Some(NodeKind::Waba), Some("message_templates")) => Some(Route::MessageTemplates),
            (_, Some(NodeKind::Waba), Some("flows")) => Some(Route::Flows),
            (_, Some(NodeKind::Media), None) => Some(Route::Media),
            (_, Some(NodeKind::Catalog), None) => Some(Route::Catalog),
            _ => None,
        };
        let Some(route) = route else {
            return Ok(None);
        };
        // App-level reads have no resource ID in the path; rules name the emulator's app.
        let resource = if matches!(route, Route::DebugToken | Route::App | Route::Permissions) {
            db.app_id.as_str()
        } else {
            id
        };
        let mut rules = state.inner.http_faults.rules.lock();
        let Some(index) = rules.iter().position(|rule| {
            rule.route == route
                && rule.resource_id == resource
                && rule
                    .waba_id
                    .as_ref()
                    .is_none_or(|waba| db.wabas.contains_key(waba))
        }) else {
            return Ok(None);
        };
        // Only a delay holds a wait; status-only rules answer at once.
        let permit = if rules[index].delay_ms > 0 {
            Some(
                state
                    .inner
                    .http_faults
                    .waits
                    .clone()
                    .try_acquire_owned()
                    .map_err(|_| {
                        GraphError::engine(
                            trace,
                            EngineError::Capacity("HTTP fault concurrency limit reached (32)."),
                        )
                    })?,
            )
        } else {
            None
        };
        let rule = &mut rules[index];
        rule.remaining -= 1;
        let fired = rule.clone();
        // Exhausted rules leave the list and free their place under the 64-rule cap.
        if fired.remaining == 0 {
            rules.remove(index);
        }
        Ok(Some((
            fired,
            state.inner.engine.epoch.lock().clone(),
            permit,
        )))
    })?;
    let Some((rule, epoch, _permit)) = matched else {
        return Ok(());
    };
    if rule.delay_ms > 0 {
        tokio::select! {
            biased;
            () = epoch.cancelled() => return Err(GraphError::engine(trace, EngineError::ShuttingDown)),
            () = tokio::time::sleep(Duration::from_millis(rule.delay_ms)) => {}
        }
    }
    if let Some(status) = rule.status {
        return Err(GraphError::http_fault(trace, status, rule.retry_after));
    }
    Ok(())
}
