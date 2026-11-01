//! Ephemeral Graph credentials are hashed at rest and never serialized into snapshots/checkpoints.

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
}
struct Credential {
    metadata: Metadata,
    digest: [u8; 32],
}
#[derive(Default)]
pub(crate) struct Store {
    entries: BTreeMap<String, Credential>,
}
impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("count", &self.entries.len())
            .finish()
    }
}
impl Store {
    pub(crate) fn lookup(&self, token: &str) -> Option<Metadata> {
        let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        self.entries
            .values()
            .find(|entry| entry.digest == digest)
            .map(|entry| entry.metadata.clone())
    }
    pub(crate) fn revoke_waba(&mut self, id: &str) {
        self.entries.retain(|_, entry| entry.metadata.waba_id != id);
    }
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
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
            .lookup(token)
            .ok_or_else(|| GraphError::auth(trace))?;
        let db = self.inner.db.read();
        let owner = match db.kind_of(id) {
            Some(NodeKind::Waba) => Some(id),
            Some(NodeKind::Phone) => db.phone_numbers.get(id).map(|phone| phone.waba_id.as_str()),
            Some(NodeKind::Template) => db
                .templates
                .get(id)
                .map(|template| template.waba_id.as_str()),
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
            .any(|(key, _)| !matches!(key.as_str(), "name" | "waba_id" | "access"))
        {
            return Err(EngineError::Invalid(
                "Credential creation accepts name, waba_id, and access only.",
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
