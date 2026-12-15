//! Explicit endpoint diagnostics are bounded, signed, cancellable and never retained in journals.
use super::crypto;
pub(crate) use super::crypto::public_key as validate_key;
use crate::{
    engine::EngineError,
    errors::GraphError,
    params::Params,
    state::{AppState, RequestId},
    transport::{Method as OutgoingMethod, TransportRequest},
};
use axum::{
    Extension, Json,
    extract::{Path, Request, State, rejection::PathRejection},
    http::Method,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::Semaphore;

#[derive(Debug)]
pub(crate) struct Runtime {
    pub crypto: Arc<Semaphore>,
    pub exchanges: Arc<Semaphore>,
}
impl Runtime {
    pub fn new() -> Self {
        Self {
            crypto: Arc::new(Semaphore::new(2)),
            exchanges: Arc::new(Semaphore::new(4)),
        }
    }
}

/// The only parameters the encryption key upload accepts, in any body encoding.
pub(crate) const KEY_FIELDS: &[&str] = &["business_public_key", "access_token"];

pub(crate) async fn key(
    state: &AppState,
    trace: &RequestId,
    phone: &str,
    method: &Method,
    params: &Params,
) -> Result<Value, GraphError> {
    if *method == Method::GET {
        // Meta's guide shows a flat object. With no key stored Palomar returns `{}`;
        // Meta documents no response for that case.
        let db = state.inner.db.read();
        return Ok(db.flow_keys.get(phone).map_or_else(
            || json!({}),
            |key| json!({"business_public_key":key,"business_public_key_signature_status":"VALID"}),
        ));
    }
    if *method != Method::POST {
        return Err(GraphError::invalid(
            trace,
            "Unsupported encryption key operation.",
        ));
    }
    let raw = params
        .required("business_public_key")
        .map_err(|e| GraphError::engine(trace, e))?
        .to_owned();
    if params
        .entries()
        .any(|(key, _)| !KEY_FIELDS.contains(&key.as_str()))
    {
        return Err(GraphError::invalid(
            trace,
            "Encryption setup accepts business_public_key only.",
        ));
    }
    let epoch = state.inner.engine.epoch.lock().clone();
    let permit = state
        .inner
        .flow_endpoint
        .crypto
        .clone()
        .try_acquire_owned()
        .map_err(|_| {
            GraphError::engine(
                trace,
                EngineError::Capacity("Flow encryption workers are busy."),
            )
        })?;
    let task = state.inner.engine.tasks.spawn_blocking(move || {
        let _permit = permit;
        crypto::public_key(&raw).map(|(pem, _)| pem)
    });
    let pem = tokio::select! {biased;()=epoch.cancelled()=>return Err(GraphError::engine(trace,EngineError::ShuttingDown)),result=task=>result.map_err(|_|GraphError::engine(trace,EngineError::Internal("Flow encryption worker failed.")))?.map_err(|e|GraphError::engine(trace,e))?};
    state.authorize_graph(params.token(), phone, method, trace)?;
    state
        .mutate(|db, _| {
            state.ensure_running()?;
            if epoch.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            db.phone_waba(phone)?;
            db.flow_keys.insert(phone.into(), pem);
            Ok(())
        })
        .map_err(|e| GraphError::engine(trace, e))?;
    Ok(json!({"success":true}))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    version: String,
    action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    flow_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    screen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    data: Option<Map<String, Value>>,
}
/// The response contract Meta's endpoint guide documents for a request.
enum Expect {
    /// Health checks answer `{"data":{"status":"active"}}`.
    Ping,
    /// Error notifications answer `{"data":{"acknowledged":true}}`.
    Acknowledgement,
    /// Screen requests answer a `screen` and a `data` object; `SUCCESS` carries
    /// `extension_message_response.params.flow_token`, the request's token.
    Data { token: Option<String> },
}

impl Expect {
    fn check(&self, response: &Value) -> Result<(), EngineError> {
        let data = &response["data"];
        let ok = match self {
            Self::Ping => data["status"] == "active",
            Self::Acknowledgement => data["acknowledged"] == true,
            // The envelope rules simulator forms apply, so a diagnostic pass means
            // a form accepts the response's shape too.
            Self::Data { token } => super::forms::envelope(response).is_ok_and(|(screen, data)| {
                if screen == "SUCCESS" {
                    data.get("extension_message_response")
                        .and_then(|v| v["params"]["flow_token"].as_str())
                        .is_some_and(|t| Some(t) == token.as_deref())
                } else {
                    super::r#static::name(screen)
                }
            }),
        };
        if ok {
            return Ok(());
        }
        Err(EngineError::Invalid(match self {
            Self::Ping => r#"Flow endpoints must answer ping with {"data":{"status":"active"}}."#,
            Self::Acknowledgement => {
                r#"Flow endpoints must answer error notifications with {"data":{"acknowledged":true}}."#
            }
            Self::Data { .. } => {
                "Flow endpoint responses must contain only version 3.0, a screen and a data object within 8 KiB; SUCCESS needs extension_message_response.params.flow_token matching the request."
            }
        }))
    }
}

fn request(params: &Params) -> Result<(Vec<u8>, Expect), EngineError> {
    let value = params
        .object("request")?
        .ok_or(EngineError::Missing("request is required."))?;
    let input: Input = serde_json::from_value(Value::Object(value)).map_err(|_| {
        EngineError::Invalid(
            "Use a Flow request with version, action and optional flow_token, screen and data.",
        )
    })?;
    let notification = input
        .data
        .as_ref()
        .is_some_and(|data| data.contains_key("error"));
    if input.version != "3.0"
        || !matches!(
            input.action.as_str(),
            "ping" | "INIT" | "BACK" | "data_exchange"
        )
        || (input.action != "ping"
            && input
                .flow_token
                .as_ref()
                .is_none_or(|s| s.is_empty() || s.len() > 256))
        || input
            .flow_token
            .as_ref()
            .is_some_and(|s| s.len() > 256 || s.chars().any(char::is_control))
        || input
            .screen
            .as_deref()
            .is_some_and(|s| !super::r#static::name(s))
        // Meta: for INIT and BACK, `screen` "may not be populated"; its error
        // notification sample also has none.
        || (input.action == "data_exchange" && input.screen.is_none() && !notification)
    {
        return Err(EngineError::Invalid(
            "Use Flow data API 3.0, ping/INIT/BACK/data_exchange, and a bounded token and screen for interactive requests.",
        ));
    }
    if let Some(data) = &input.data {
        super::r#static::check_data(&Value::Object(data.clone()))?;
    }
    // Meta sends error notifications only for INIT and data_exchange.
    let expect = if input.action == "ping" {
        Expect::Ping
    } else if input.action != "BACK" && notification {
        Expect::Acknowledgement
    } else {
        Expect::Data {
            token: input.flow_token.clone(),
        }
    };
    let encoded = serde_json::to_vec(&input)
        .map_err(|_| EngineError::Internal("Flow payload could not be serialized."))?;
    if encoded.len() > crypto::PLAIN_LIMIT {
        return Err(EngineError::Invalid(
            "Flow endpoint request exceeds 16 KiB.",
        ));
    }
    Ok((encoded, expect))
}
pub(crate) async fn exchange(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request_body: Request,
) -> Result<Json<Value>, GraphError> {
    let Path(id) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let params = Params::parse(request_body, &trace).await?;
    state.authorize_graph(params.token(), &id, &Method::POST, &trace)?;
    let phone = params
        .required("phone_number_id")
        .map_err(|e| GraphError::engine(&trace, e))?;
    state.authorize_graph(params.token(), phone, &Method::POST, &trace)?;
    if params
        .entries()
        .any(|(key, _)| !matches!(key.as_str(), "phone_number_id" | "request" | "access_token"))
    {
        return Err(GraphError::invalid(
            &trace,
            "Endpoint exchange accepts phone_number_id and request only.",
        ));
    }
    let (plain, expect) = request(&params).map_err(|e| GraphError::engine(&trace, e))?;
    let result = state
        .flow_exchange(&id, phone, plain)
        .await
        .map_err(|e| GraphError::engine(&trace, e))?;
    expect
        .check(&result)
        .map_err(|e| GraphError::engine(&trace, e))?;
    state.authorize_graph(params.token(), &id, &Method::POST, &trace)?;
    state.authorize_graph(params.token(), phone, &Method::POST, &trace)?;
    Ok(Json(json!({"data":result})))
}
impl AppState {
    fn flow_target(
        &self,
        id: &str,
        phone: &str,
        epoch: &tokio_util::sync::CancellationToken,
    ) -> Result<(String, reqwest::Url, String), EngineError> {
        self.locked(|db, _| {
            if epoch.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            let owner = db.phone_waba(phone)?;
            let flow = db
                .flows
                .get(id)
                .filter(|flow| flow.metadata.waba_id == owner)
                .ok_or(EngineError::Invalid(
                    "Flow and phone must belong to the same WABA.",
                ))?;
            let url = flow
                .metadata
                .endpoint_uri
                .as_deref()
                .ok_or(EngineError::Invalid("Configure a Flow endpoint_uri first."))?;
            let key = db
                .flow_keys
                .get(phone)
                .ok_or(EngineError::Invalid(
                    "Register this phone's business public key first.",
                ))?
                .clone();
            Ok((key, super::endpoint_url(url)?, url.to_owned()))
        })
    }
    async fn flow_exchange(
        &self,
        id: &str,
        phone: &str,
        plain: Vec<u8>,
    ) -> Result<Value, EngineError> {
        let epoch = self.inner.engine.epoch.lock().clone();
        let (_, _, uri) = self.flow_target(id, phone, &epoch)?;
        let result = self.encrypted_request(phone, &uri, plain, &epoch).await?;
        let (_, _, current) = self.flow_target(id, phone, &epoch)?;
        if current != uri {
            return Err(EngineError::Invalid(
                "Flow endpoint changed during exchange.",
            ));
        }
        Ok(result)
    }
    pub(super) async fn encrypted_request(
        &self,
        phone: &str,
        uri: &str,
        plain: Vec<u8>,
        epoch: &tokio_util::sync::CancellationToken,
    ) -> Result<Value, EngineError> {
        let _permit = self
            .inner
            .flow_endpoint
            .exchanges
            .clone()
            .try_acquire_owned()
            .map_err(|_| EngineError::Capacity("Too many Flow endpoint exchanges are pending."))?;
        self.endpoint_allowed(Some(uri))?;
        let url = super::endpoint_url(uri)?;
        let key =
            self.inner
                .db
                .read()
                .flow_keys
                .get(phone)
                .cloned()
                .ok_or(EngineError::Invalid(
                    "Register this phone's business public key first.",
                ))?;
        let current_key = key.clone();
        let crypto_permit = self
            .inner
            .flow_endpoint
            .crypto
            .clone()
            .try_acquire_owned()
            .map_err(|_| EngineError::Capacity("Flow encryption workers are busy."))?;
        let task = self.inner.engine.tasks.spawn_blocking(move || {
            let _permit = crypto_permit;
            crypto::Session::seal(&key, &plain)
        });
        let (body, session) = tokio::select! {biased;()=epoch.cancelled()=>return Err(EngineError::ShuttingDown),result=task=>result.map_err(|_|EngineError::Internal("Flow encryption worker failed."))??};
        self.locked(|db, _| {
            if epoch.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            if db.flow_keys.get(phone) != Some(&current_key) {
                return Err(EngineError::Invalid(
                    "Flow endpoint or encryption key changed during exchange.",
                ));
            }
            Ok(())
        })?;
        let signature = crate::webhook::signature(&body, self.inner.config.app_secret())?;
        let outgoing = TransportRequest {
            method: OutgoingMethod::PostWithResponse,
            url,
            headers: BTreeMap::from([
                ("Content-Type".into(), "application/json".into()),
                ("X-Hub-Signature-256".into(), signature),
            ]),
            body,
        };
        let response = tokio::select! {biased;()=epoch.cancelled()=>return Err(EngineError::ShuttingDown),result=tokio::time::timeout(Duration::from_secs(10),self.inner.transport.execute(outgoing))=>result.map_err(|_|EngineError::Invalid("Flow endpoint request timed out after 10 seconds."))?.map_err(transport_failure)?};
        check_status(response.status)?;
        // AES work is small, but stays off the async worker and under the same global bound.
        // The endpoint has already answered (and may have acted), so wait for a worker
        // rather than failing; the exchange permit bounds how many can wait.
        let permit = tokio::select! {biased;()=epoch.cancelled()=>return Err(EngineError::ShuttingDown),permit=self.inner.flow_endpoint.crypto.clone().acquire_owned()=>permit.map_err(|_|EngineError::ShuttingDown)?};
        let task = self.inner.engine.tasks.spawn_blocking(move || {
            let _permit = permit;
            session.open(&response.body)
        });
        let value = tokio::select! {biased;()=epoch.cancelled()=>return Err(EngineError::ShuttingDown),result=task=>result.map_err(|_|EngineError::Internal("Flow encryption worker failed."))??};
        self.locked(|db, _| {
            if epoch.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            if db.flow_keys.get(phone) != Some(&current_key) {
                return Err(EngineError::Invalid(
                    "Flow endpoint or encryption key changed during exchange.",
                ));
            }
            Ok(value)
        })
    }
}

/// Distinguishes an unreachable endpoint from an oversized reply.
fn transport_failure(error: crate::transport::TransportError) -> EngineError {
    use crate::transport::TransportError;
    EngineError::Invalid(match error {
        TransportError::Timeout => "Flow endpoint request timed out after 10 seconds.",
        TransportError::ResponseTooLarge => "Flow endpoint response exceeded 32 KiB.",
        TransportError::Network => {
            "Flow endpoint could not be reached; check that it is running and the URL is correct."
        }
        TransportError::Client => "HTTP client could not be initialized.",
    })
}

fn check_status(status: u16) -> Result<(), EngineError> {
    match status {
        200 => Ok(()),
        421 => Err(EngineError::Invalid(
            "Flow endpoint rejected the encryption key (HTTP 421).",
        )),
        432 => Err(EngineError::Invalid(
            "Flow endpoint rejected the request signature (HTTP 432).",
        )),
        427 => Err(EngineError::Invalid(
            "Flow endpoint reported an expired Flow (HTTP 427).",
        )),
        _ => Err(EngineError::Invalid(
            "Flow endpoint did not return HTTP 200.",
        )),
    }
}
