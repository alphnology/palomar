//! Independent ephemeral scenarios; no live preference policy or webhook emission is inferred.
use crate::{
    engine::EngineError,
    errors::GraphError,
    model::Db,
    params::Params,
    state::{AppState, RequestId},
    templates::Category,
};
use axum::{
    Extension, Json,
    extract::{Path, Request, State, rejection::PathRejection},
};
use palomar_domain::marketing_preferences::{Preference, Record};
use serde_json::{Value, json};
use std::collections::BTreeMap;
const LIMIT: usize = 64;
#[derive(Debug, Default)]
pub(crate) struct Store(BTreeMap<String, Fixture>);
#[derive(Debug)]
struct Fixture {
    phone: String,
    waba: String,
    recipient: String,
    record: Record,
    last_time: u64,
}
impl Store {
    pub(crate) fn forget_recipient(&mut self, recipient: &str) {
        self.0.retain(|_, fixture| fixture.recipient != recipient);
    }
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}
fn keys(params: &Params, allowed: &[&str]) -> Result<(), EngineError> {
    if params
        .entries()
        .any(|(key, _)| !allowed.contains(&key.as_str()))
    {
        return Err(EngineError::Invalid(
            "Unknown preference fixture parameter.",
        ));
    }
    Ok(())
}
fn preference(params: &Params) -> Result<Preference, EngineError> {
    match params.required("preference")? {
        "stop" => Ok(Preference::Stop),
        "resume" => Ok(Preference::Resume),
        _ => Err(EngineError::Invalid(
            "Fixture preference must be stop or resume.",
        )),
    }
}
fn valid(db: &Db, f: &Fixture) -> Result<(), EngineError> {
    if db.phone_waba(&f.phone)? != f.waba || !db.sessions.contains_key(&f.recipient) {
        return Err(EngineError::Invalid(
            "Preference fixture assets no longer exist.",
        ));
    }
    Ok(())
}
fn view(id: &str, f: &Fixture) -> Value {
    json!({"scope":"local_preference_fixture","policy_applied":false,"notification_emitted":false,"data":{"id":id,"phone_number_id":f.phone,"waba_id":f.waba,"wa_id":f.recipient,"record":f.record}})
}
fn id(path: Result<Path<String>, PathRejection>, trace: &RequestId) -> Result<String, GraphError> {
    path.map(|Path(id)| id)
        .map_err(|_| GraphError::invalid(trace, "Invalid fixture identifier."))
}
pub(crate) async fn create(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let params = Params::parse(request, &trace).await?;
    let result = || {
        keys(&params, &["phone_number_id", "wa_id", "preference"])?;
        let phone = params.required("phone_number_id")?;
        let recipient = crate::params::wa_id(params.required("wa_id")?)?;
        let value = preference(&params)?;
        state.locked(|db, _| {
            state.ensure_running()?;
            let waba = db.phone_waba(phone)?.to_owned();
            if !db.sessions.contains_key(recipient) {
                return Err(EngineError::Invalid("Unknown simulated user."));
            }
            let mut store = state.inner.preference_fixtures.lock();
            store.0.retain(|_, f| valid(db, f).is_ok());
            if store.0.len() >= LIMIT {
                return Err(EngineError::Capacity(
                    "Preference fixture limit reached (64).",
                ));
            }
            let now = state.now();
            let fixture = Fixture {
                phone: phone.into(),
                waba,
                recipient: recipient.into(),
                record: Record::new(value, now),
                last_time: now,
            };
            let id = state.resource_id("preference-fixture");
            let result = view(&id, &fixture);
            store.0.insert(id, fixture);
            Ok(result)
        })
    };
    result()
        .map(Json)
        .map_err(|error| GraphError::engine(&trace, error))
}
pub(crate) async fn get(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<Value>, GraphError> {
    let id = id(path, &trace)?;
    state
        .locked(|db, _| {
            let store = state.inner.preference_fixtures.lock();
            let f = store
                .0
                .get(&id)
                .ok_or(EngineError::Invalid("Unknown preference fixture."))?;
            valid(db, f)?;
            Ok(Json(view(&id, f)))
        })
        .map_err(|error| GraphError::engine(&trace, error))
}
pub(crate) async fn remove(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<Value>, GraphError> {
    let id = id(path, &trace)?;
    state
        .locked(|_, _| {
            state.ensure_running()?;
            if state
                .inner
                .preference_fixtures
                .lock()
                .0
                .remove(&id)
                .is_none()
            {
                return Err(EngineError::Invalid("Unknown preference fixture."));
            }
            Ok(Json(json!({"success":true})))
        })
        .map_err(|error| GraphError::engine(&trace, error))
}
pub(crate) async fn change(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let id = id(path, &trace)?;
    let params = Params::parse(request, &trace).await?;
    let result = || {
        keys(&params, &["preference"])?;
        let value = preference(&params)?;
        state.locked(|db, _| {
            state.ensure_running()?;
            let mut store = state.inner.preference_fixtures.lock();
            let f = store
                .0
                .get_mut(&id)
                .ok_or(EngineError::Invalid("Unknown preference fixture."))?;
            valid(db, f)?;
            let now = state.now();
            if now < f.last_time {
                return Err(EngineError::Invalid("Fixture clock moved backwards."));
            }
            let changed = f
                .record
                .change(value, now)
                .map_err(|_| EngineError::Invalid("Fixture clock moved backwards."))?;
            f.last_time = now;
            let mut result = view(&id, f);
            result["changed"] = json!(changed);
            Ok(result)
        })
    };
    result()
        .map(Json)
        .map_err(|error| GraphError::engine(&trace, error))
}
pub(crate) async fn preview(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let id = id(path, &trace)?;
    let params = Params::parse(request, &trace).await?;
    let result = || {
        keys(&params, &["template_id"])?;
        let template = params.required("template_id")?;
        state.locked(|db,_|{let store=state.inner.preference_fixtures.lock();let f=store.0.get(&id).ok_or(EngineError::Invalid("Unknown preference fixture."))?;valid(db,f)?;
            if state.now()<f.last_time{return Err(EngineError::Invalid("Fixture clock moved backwards."));}
            let template=db.templates.get(template).filter(|t|t.waba_id==f.waba).ok_or(EngineError::Invalid("Unknown or foreign fixture template."))?;
            let failure=f.record.delivery_failure(template.category==Category::Marketing);
            Ok(json!({"scope":"local_preference_fixture_preview","policy_applied":false,"notification_emitted":false,"fixture_id":id,"template_id":template.id,"would_fail":failure.is_some(),"failure_code":failure.map(|f|f.code)}))
        })
    };
    result()
        .map(Json)
        .map_err(|error| GraphError::engine(&trace, error))
}
