//! Ephemeral Graph credentials are hashed at rest and never serialized into snapshots/checkpoints.

pub(crate) mod signup;

use crate::{
    accounts,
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
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(crate) const PREFIX: &str = "palomar_scoped_";
const LIMIT: usize = 64;
const HEX: &[u8; 16] = b"0123456789abcdef";
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Access {
    ReadOnly,
    ReadWrite,
}
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Metadata {
    id: String,
    name: String,
    waba_id: String,
    access: Access,
    issued_at: u64,
    expires_at: Option<u64>,
}
struct Credential {
    metadata: Metadata,
    digest: [u8; 32],
}
#[derive(Default)]
pub(crate) struct Store {
    entries: BTreeMap<String, Credential>,
    signup_codes: palomar_domain::onboarding::Grants,
}
impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("count", &self.entries.len())
            .finish_non_exhaustive()
    }
}
impl Store {
    pub(crate) fn lookup(&self, token: &str, now: u64) -> Option<Metadata> {
        let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        self.entries
            .values()
            .find(|entry| {
                entry.digest == digest
                    && entry.metadata.expires_at.is_none_or(|expiry| now < expiry)
            })
            .map(|entry| entry.metadata.clone())
    }
    pub(crate) fn revoke_waba(&mut self, id: &str) {
        self.entries.retain(|_, entry| entry.metadata.waba_id != id);
        self.signup_codes.revoke_waba(id);
    }
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.signup_codes.clear();
    }
}
impl AppState {
    pub(crate) fn authorize_graph(
        &self,
        token: Option<&str>,
        id: &str,
        method: &Method,
        trace: &RequestId,
    ) -> Result<(), GraphError> {
        let token = token
            .filter(|token| self.accepts_token(token))
            .ok_or_else(|| GraphError::auth(trace))?;
        if !token.starts_with(PREFIX) {
            return Ok(());
        }
        let credential = self
            .inner
            .credentials
            .lock()
            .lookup(token, self.now())
            .ok_or_else(|| GraphError::auth(trace))?;
        let db = self.inner.db.read();
        let owner = match db.kind_of(id) {
            Some(NodeKind::Waba) => Some(id),
            Some(NodeKind::Phone) => db.phone_numbers.get(id).map(|phone| phone.waba_id.as_str()),
            Some(NodeKind::Template) => db
                .templates
                .get(id)
                .map(|template| template.waba_id.as_str()),
            Some(NodeKind::TemplateGroup) => db
                .template_groups
                .get(id)
                .map(|group| group.waba_id.as_str()),
            Some(NodeKind::Flow) => db.flows.get(id).map(|flow| flow.metadata.waba_id.as_str()),
            Some(NodeKind::Media) => db
                .media
                .get(id)
                .and_then(|media| db.phone_numbers.get(&media.phone_number_id))
                .map(|phone| phone.waba_id.as_str()),
            _ => None,
        };
        if owner != Some(credential.waba_id.as_str())
            || !db.wabas.contains_key(&credential.waba_id)
            || (matches!(credential.access, Access::ReadOnly)
                && !matches!(*method, Method::GET | Method::HEAD))
        {
            return Err(GraphError::permission(trace));
        }
        Ok(())
    }
}
pub(crate) async fn list(State(state): State<AppState>) -> Json<Value> {
    Json(
        json!({"data":state.inner.credentials.lock().entries.values().map(|entry| &entry.metadata).collect::<Vec<_>>()}),
    )
}
pub(crate) async fn create(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let params = Params::parse(request, &trace).await?;
    let result = || -> Result<Value, EngineError> {
        if params
            .entries()
            .any(|(key, _)| !matches!(key.as_str(), "name" | "waba_id" | "access" | "expires_at"))
        {
            return Err(EngineError::Invalid(
                "Credential creation accepts name, waba_id, access, and expires_at only.",
            ));
        }
        let name = accounts::name(params.required("name")?)?;
        let waba_id = params.required("waba_id")?.to_owned();
        let access = match params.required("access")? {
            "read_only" => Access::ReadOnly,
            "read_write" => Access::ReadWrite,
            _ => {
                return Err(EngineError::Invalid(
                    "Access must be read_only or read_write.",
                ));
            }
        };
        let expires_at = params
            .value("expires_at")
            .map(|value| {
                crate::params::unsigned(value)
                    .filter(|expiry| *expiry > state.now())
                    .ok_or(EngineError::Invalid(
                        "expires_at must be a future Unix timestamp in seconds.",
                    ))
            })
            .transpose()?;
        let mut random = [0u8; 32];
        getrandom::fill(&mut random)
            .map_err(|_| EngineError::Invalid("Credential randomness is unavailable."))?;
        let mut token = String::from(PREFIX);
        for byte in random {
            token.push(char::from(HEX[usize::from(byte >> 4)]));
            token.push(char::from(HEX[usize::from(byte & 15)]));
        }
        state.mutate(|db, _| {
            state.ensure_running()?;
            if !db.wabas.contains_key(&waba_id) {
                return Err(EngineError::Invalid("Unknown WABA."));
            }
            let mut store = state.inner.credentials.lock();
            if store.entries.len() >= LIMIT {
                return Err(EngineError::Capacity("Credential limit reached (64)."));
            }
            let metadata = Metadata {
                id: state.numeric_id()?,
                name,
                waba_id,
                access,
                issued_at: state.now(),
                expires_at,
            };
            let result = json!({"data":metadata,"access_token":token});
            store.entries.insert(
                metadata.id.clone(),
                Credential {
                    metadata,
                    digest: Sha256::digest(token.as_bytes()).into(),
                },
            );
            Ok(result)
        })
    };
    result()
        .map(Json)
        .map_err(|error| GraphError::engine(&trace, error))
}
pub(crate) async fn revoke(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, axum::extract::rejection::PathRejection>,
) -> Result<Json<Value>, GraphError> {
    let Path(id) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    state
        .mutate(|_, _| {
            state.ensure_running()?;
            if state.inner.credentials.lock().entries.remove(&id).is_none() {
                return Err(EngineError::Invalid("Unknown credential."));
            }
            Ok(Json(json!({"success":true})))
        })
        .map_err(|error| GraphError::engine(&trace, error))
}

/// Introspection recognizes configured/issued tokens even in lenient mode; arbitrary
/// compatibility tokens have no identity to introspect. Static credentials do not expire.
/// Issued credentials name their WABA in `granular_scopes[].target_ids`; the admin token
/// covers every WABA, so like Meta's system-user sample it lists scopes without targets.
pub(crate) fn debug_token(
    state: &AppState,
    trace: &RequestId,
    method: &Method,
    params: &Params,
) -> Result<Value, GraphError> {
    authorize_app_reader(state, trace, params)?;
    if *method != Method::GET {
        return Err(GraphError::invalid(trace, "debug_token supports GET only."));
    }
    let input = params
        .required("input_token")
        .map_err(|error| GraphError::engine(trace, error))?;
    let db = state.inner.db.read();
    let credential = state
        .inner
        .credentials
        .lock()
        .lookup(input, state.now())
        .filter(|credential| db.wabas.contains_key(&credential.waba_id));
    if credential.is_none()
        && !state
            .inner
            .config
            .accepts_token_in_mode(input, crate::config::AuthMode::Strict)
    {
        return Ok(json!({"data":{"is_valid":false}}));
    }
    let scopes = granted_scopes(credential.as_ref());
    let granular: Vec<Value> = scopes
        .iter()
        .map(|scope| match &credential {
            Some(credential) => json!({"scope":scope,"target_ids":[credential.waba_id]}),
            None => json!({"scope":scope}),
        })
        .collect();
    let mut data = json!({
        "app_id": db.app_id, "application":"Palomar", "type":"SYSTEM_USER",
        "is_valid":true,
        "expires_at":credential.as_ref().and_then(|credential| credential.expires_at).unwrap_or(0),
        "data_access_expires_at":0, "scopes":scopes, "granular_scopes":granular
    });
    if let Some(credential) = &credential {
        data["issued_at"] = json!(credential.issued_at);
    }
    Ok(json!({ "data": data }))
}

/// `GET /me/permissions` lists the calling token's granted permissions in the generic
/// Graph permissions-edge shape, which the Cloud API docs do not cover. Issued read-only
/// credentials lack `whatsapp_business_messaging`; every other accepted token holds both.
pub(crate) fn me_permissions(
    state: &AppState,
    trace: &RequestId,
    method: &Method,
    params: &Params,
) -> Result<Value, GraphError> {
    let token = params
        .token()
        .filter(|token| state.accepts_token(token))
        .ok_or_else(|| GraphError::auth(trace))?;
    if *method != Method::GET {
        return Err(GraphError::invalid(trace, "permissions supports GET only."));
    }
    let credential = state.inner.credentials.lock().lookup(token, state.now());
    let data: Vec<Value> = granted_scopes(credential.as_ref())
        .into_iter()
        .map(|permission| json!({"permission": permission, "status": "granted"}))
        .collect();
    Ok(json!({ "data": data }))
}

fn granted_scopes(credential: Option<&Metadata>) -> Vec<&'static str> {
    if credential.is_some_and(|credential| matches!(credential.access, Access::ReadOnly)) {
        vec!["whatsapp_business_management"]
    } else {
        vec![
            "whatsapp_business_management",
            "whatsapp_business_messaging",
        ]
    }
}

/// Reads that any app or System User token may make: `debug_token`, and the `app` alias
/// for the token's app. A token shaped like `{app_id}|{secret}` is always checked as an
/// app token, even in lenient mode; any other token must pass normal Graph acceptance,
/// including WABA-scoped tokens, which belong to the same app.
pub(crate) fn authorize_app_reader(
    state: &AppState,
    trace: &RequestId,
    params: &Params,
) -> Result<(), GraphError> {
    match params.token() {
        Some(token) if token.contains('|') => authorize_app(state, trace, token),
        Some(token) if state.accepts_token(token) => Ok(()),
        _ => Err(GraphError::auth(trace)),
    }
}

fn authorize_app(state: &AppState, trace: &RequestId, token: &str) -> Result<(), GraphError> {
    use hmac::{Hmac, Mac};
    let (app, secret) = token
        .split_once('|')
        .ok_or_else(|| GraphError::auth(trace))?;
    if app != state.inner.db.read().app_id {
        return Err(GraphError::auth(trace));
    }
    let mut expected = Hmac::<Sha256>::new_from_slice(state.inner.config.app_secret().as_bytes())
        .map_err(|_| GraphError::auth(trace))?;
    let mut candidate =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).map_err(|_| GraphError::auth(trace))?;
    expected.update(b"palomar-app-token-comparison-v1");
    candidate.update(b"palomar-app-token-comparison-v1");
    expected
        .verify_slice(&candidate.finalize().into_bytes())
        .map_err(|_| GraphError::auth(trace))
}
