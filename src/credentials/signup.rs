//! Administrative signup fixtures; deliberately separate from native OAuth errors.
use super::{Access, Credential, HEX, LIMIT, Metadata, PREFIX};
use crate::{
    engine::EngineError,
    errors::GraphError,
    model::Db,
    params::Params,
    state::{AppState, RequestId},
};
use axum::{
    Extension, Json,
    extract::{Request, State},
    http::header,
    response::{IntoResponse, Response},
};
use palomar_domain::onboarding::{Assets, CODE_LIFETIME_SECONDS, CodeDigest, Grant};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn secret(prefix: &str) -> Result<String, EngineError> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)
        .map_err(|_| EngineError::Invalid("Fixture randomness is unavailable."))?;
    let mut result = String::from(prefix);
    for byte in bytes {
        result.push(char::from(HEX[usize::from(byte >> 4)]));
        result.push(char::from(HEX[usize::from(byte & 15)]));
    }
    Ok(result)
}
fn digest(code: &str) -> CodeDigest {
    CodeDigest::from_sha256(Sha256::digest(code.as_bytes()).into())
}
fn assets(db: &Db, phone_id: &str) -> Result<Assets, EngineError> {
    let phone = db
        .phone_numbers
        .get(phone_id)
        .ok_or(EngineError::Invalid("Unknown fixture phone."))?;
    let waba = db
        .wabas
        .get(&phone.waba_id)
        .ok_or(EngineError::Invalid("Unknown fixture account."))?;
    if !db.businesses.contains_key(&waba.business_id) {
        return Err(EngineError::Invalid("Unknown fixture business."));
    }
    Ok(Assets {
        business_id: waba.business_id.clone(),
        waba_id: waba.id.clone(),
        phone_number_id: phone.id.clone(),
    })
}
fn keys(params: &Params, allowed: &[&str]) -> Result<(), EngineError> {
    if params
        .entries()
        .any(|(key, _)| !allowed.contains(&key.as_str()))
    {
        return Err(EngineError::Invalid("Unknown signup fixture parameter."));
    }
    Ok(())
}
fn response(result: Result<Value, EngineError>, trace: &RequestId) -> Result<Response, GraphError> {
    result
        .map(|value| ([(header::CACHE_CONTROL, "no-store")], Json(value)).into_response())
        .map_err(|error| GraphError::engine(trace, error))
}
pub(crate) async fn issue(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Response, GraphError> {
    let params = Params::parse(request, &trace).await?;
    let result = || {
        keys(&params, &["phone_number_id"])?;
        let phone = params.required("phone_number_id")?;
        // Codes share the reserved scoped-token prefix, so they cannot become
        // compatibility access tokens, even in lenient Graph authentication.
        let code = secret(&format!("{PREFIX}signup_code_"))?;
        state.locked(|db, _| {
            state.ensure_running()?;
            let now = state.now();
            let assets = assets(db, phone)?;
            let expires_at = now.checked_add(CODE_LIFETIME_SECONDS).ok_or(EngineError::Invalid("Fixture clock overflow."))?;
            let grant = Grant { app_id: db.app_id.clone(), assets };
            state.inner.credentials.lock().signup_codes.issue(digest(&code), grant.clone(), now)
                .map_err(|_| EngineError::Invalid("Signup fixture code could not be issued; check clock and capacity."))?;
            Ok(json!({"scope":"local_signup_fixture", "code":code, "app_id":grant.app_id, "assets":{"business_id":grant.assets.business_id,"waba_id":grant.assets.waba_id,"phone_number_id":grant.assets.phone_number_id}, "expires_at":expires_at, "token_access":"read_write"}))
        })
    };
    response(result(), &trace)
}
pub(crate) async fn redeem(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Response, GraphError> {
    let params = Params::parse(request, &trace).await?;
    let result = || {
        keys(&params, &["code", "app_id"])?;
        let code = params.required("code")?;
        if code.len() > 256 || !code.starts_with(&format!("{PREFIX}signup_code_")) {
            return Err(EngineError::Invalid("Invalid local signup fixture code."));
        }
        let app_id = params.required("app_id")?;
        let token = secret(PREFIX)?;
        state.locked(|db, _| {
            state.ensure_running()?;
            let now = state.now();
            let mut store = state.inner.credentials.lock();
            let grant = store
                .signup_codes
                .inspect(digest(code), app_id, now)
                .map_err(|_| {
                    EngineError::Invalid(
                        "Signup fixture code is unavailable for this app or clock.",
                    )
                })?
                .clone();
            if store.entries.len() >= LIMIT {
                return Err(EngineError::Capacity("Credential limit reached (64)."));
            }
            if db.app_id != grant.app_id
                || assets(db, &grant.assets.phone_number_id)? != grant.assets
            {
                return Err(EngineError::Invalid(
                    "Signup fixture assets no longer belong to this app.",
                ));
            }
            let metadata = Metadata {
                id: state.numeric_id()?,
                name: "Signup fixture".into(),
                waba_id: grant.assets.waba_id,
                access: Access::ReadWrite,
                issued_at: now,
                expires_at: None,
            };
            let result =
                json!({"scope":"local_signup_fixture", "data":metadata, "access_token":token});
            store
                .signup_codes
                .redeem(digest(code), app_id, now)
                .map_err(|_| EngineError::Invalid("Signup fixture code could not be consumed."))?;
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
    response(result(), &trace)
}
