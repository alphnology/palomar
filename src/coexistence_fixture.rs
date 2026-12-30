//! Explicit ephemeral lifecycle fixtures, not a native SMB App Data implementation.
use crate::{
    engine::EngineError,
    errors::GraphError,
    model::Db,
    params::Params,
    state::{AppState, RequestId},
};
use axum::{
    Extension, Json,
    extract::{Path, Request, State, rejection::PathRejection},
};
use palomar_domain::coexistence::{
    Connection, Eligibility, Error, HistoryConsent, Number, Owner, Snapshot, SyncKind, SyncState,
    Ticket,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const CAPACITY: usize = 64;
#[derive(Debug, Default)]
pub(crate) struct Store(BTreeMap<String, Fixture>);
#[derive(Debug)]
struct Fixture {
    number: Number,
    tickets: BTreeMap<String, Ticket>,
}
impl Store {
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}
fn owner(db: &Db, phone: &str) -> Result<Owner, EngineError> {
    let phone = db
        .phone_numbers
        .get(phone)
        .ok_or(EngineError::Invalid("Unknown fixture phone."))?;
    let waba = db
        .wabas
        .get(&phone.waba_id)
        .ok_or(EngineError::Invalid("Unknown fixture WABA."))?;
    if !db.businesses.contains_key(&waba.business_id) {
        return Err(EngineError::Invalid("Unknown fixture business."));
    }
    Ok(Owner {
        business_id: waba.business_id.clone(),
        waba_id: waba.id.clone(),
        phone_number_id: phone.id.clone(),
    })
}
fn local_error(error: Error) -> EngineError {
    EngineError::Invalid(match error {
        Error::Eligibility => "Fixture eligibility must be explicitly confirmed.",
        Error::WindowClosed => "The fixture's 24-hour sync initiation window has closed.",
        Error::AlreadyRequested => "This fixture sync type was already requested.",
        Error::Disconnected => "The fixture is offboarded.",
        Error::AlreadyConnected => "The fixture is already connected.",
        Error::StaleJob | Error::NotPending => {
            "The fixture job is stale, foreign or no longer pending."
        }
        Error::Clock => "The fixture clock is invalid or has moved backwards.",
        _ => "Invalid fixture owner, request identifier or snapshot.",
    })
}
fn keys(params: &Params, allowed: &[&str]) -> Result<(), EngineError> {
    if params
        .entries()
        .any(|(key, _)| !allowed.contains(&key.as_str()))
    {
        return Err(EngineError::Invalid(
            "Unknown Coexistence fixture parameter.",
        ));
    }
    Ok(())
}
fn choices(params: &Params) -> Result<(Eligibility, HistoryConsent), EngineError> {
    let eligibility = match params.required("eligibility")? {
        "confirmed" => Eligibility::Confirmed,
        _ => {
            return Err(EngineError::Invalid(
                "Fixture eligibility must be explicitly confirmed.",
            ));
        }
    };
    let consent = match params.required("history_consent")? {
        "shared" => HistoryConsent::Shared,
        "declined" => HistoryConsent::Declined,
        _ => {
            return Err(EngineError::Invalid(
                "Fixture history_consent must be shared or declined.",
            ));
        }
    };
    Ok((eligibility, consent))
}
fn view(fixture: &Fixture) -> Value {
    json!({"scope":"local_coexistence_fixture", "data":fixture.number.snapshot()})
}
fn phone(
    path: Result<Path<String>, PathRejection>,
    trace: &RequestId,
) -> Result<String, GraphError> {
    path.map(|Path(id)| id)
        .map_err(|_| GraphError::invalid(trace, "Invalid fixture phone encoding."))
}
pub(crate) async fn create(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let params = Params::parse(request, &trace).await?;
    let result = || {
        let phone = params.required("phone_number_id")?;
        let snapshot = if params.contains("snapshot") {
            keys(&params, &["phone_number_id", "snapshot"])?;
            Some(
                serde_json::from_value::<Snapshot>(
                    params.value("snapshot").cloned().unwrap_or(Value::Null),
                )
                .map_err(|_| EngineError::Invalid("Invalid fixture snapshot."))?,
            )
        } else {
            keys(
                &params,
                &["phone_number_id", "eligibility", "history_consent"],
            )?;
            None
        };
        state.locked(|db, _| {
            state.ensure_running()?;
            let expected = owner(db, phone)?;
            let number = if let Some(snapshot) = snapshot {
                Number::restore(snapshot, &expected, state.now()).map_err(local_error)?
            } else {
                let (eligibility, consent) = choices(&params)?;
                Number::onboard(expected, eligibility, consent, state.now()).map_err(local_error)?
            };
            let mut store = state.inner.coexistence_fixtures.lock();
            if store.0.contains_key(phone) {
                return Err(EngineError::Invalid(
                    "Delete the existing fixture before replacing it.",
                ));
            }
            store.0.retain(|id, _| db.phone_numbers.contains_key(id));
            if store.0.len() >= CAPACITY {
                return Err(EngineError::Capacity(
                    "Coexistence fixture limit reached (64).",
                ));
            }
            let fixture = Fixture {
                number,
                tickets: BTreeMap::new(),
            };
            let result = view(&fixture);
            store.0.insert(phone.into(), fixture);
            Ok(result)
        })
    };
    result()
        .map(Json)
        .map_err(|e| GraphError::engine(&trace, e))
}
pub(crate) async fn get(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<Value>, GraphError> {
    let phone = phone(path, &trace)?;
    state
        .locked(|db, _| {
            let expected = owner(db, &phone)?;
            let store = state.inner.coexistence_fixtures.lock();
            let fixture = store
                .0
                .get(&phone)
                .ok_or(EngineError::Invalid("Unknown Coexistence fixture."))?;
            if fixture.number.owner() != &expected {
                return Err(EngineError::Invalid("Fixture ownership changed."));
            }
            Ok(Json(view(fixture)))
        })
        .map_err(|e| GraphError::engine(&trace, e))
}
pub(crate) async fn remove(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<Value>, GraphError> {
    let phone = phone(path, &trace)?;
    state
        .locked(|_, _| {
            state.ensure_running()?;
            if state
                .inner
                .coexistence_fixtures
                .lock()
                .0
                .remove(&phone)
                .is_none()
            {
                return Err(EngineError::Invalid("Unknown Coexistence fixture."));
            }
            Ok(Json(json!({"success":true})))
        })
        .map_err(|e| GraphError::engine(&trace, e))
}
pub(crate) async fn action(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Json<Value>, GraphError> {
    let phone = phone(path, &trace)?;
    let params = Params::parse(request, &trace).await?;
    let result = || {
        let action = params.required("action")?;
        let allowed: &[&str] = match action {
            "offboard" => &["action"],
            "reconnect" => &["action", "eligibility", "history_consent"],
            "request_sync" => &["action", "kind"],
            "complete_sync" | "fail_sync" => &["action", "request_id"],
            _ => return Err(EngineError::Invalid("Unknown Coexistence fixture action.")),
        };
        keys(&params, allowed)?;
        state.locked(|db, _| {
            state.ensure_running()?;
            let expected = owner(db, &phone)?;
            let mut store = state.inner.coexistence_fixtures.lock();
            let fixture = store
                .0
                .get_mut(&phone)
                .ok_or(EngineError::Invalid("Unknown Coexistence fixture."))?;
            if fixture.number.owner() != &expected {
                return Err(EngineError::Invalid("Fixture ownership changed."));
            }
            let now = state.now();
            match action {
                "offboard" => {
                    fixture.number.offboard(now).map_err(local_error)?;
                    fixture.tickets.clear();
                }
                "reconnect" => {
                    let (eligibility, consent) = choices(&params)?;
                    fixture
                        .number
                        .reconnect(eligibility, consent, now)
                        .map_err(local_error)?;
                    fixture.tickets.clear();
                }
                "request_sync" => {
                    let kind = match params.required("kind")? {
                        "contacts" => SyncKind::Contacts,
                        "history" => SyncKind::History,
                        _ => {
                            return Err(EngineError::Invalid(
                                "Fixture kind must be contacts or history.",
                            ));
                        }
                    };
                    let request_id = state.resource_id("coexistence-sync");
                    let ticket = fixture
                        .number
                        .request_sync(kind, request_id.clone(), now)
                        .map_err(local_error)?;
                    if matches!(fixture.number.sync_state(kind), SyncState::Pending { .. }) {
                        fixture.tickets.insert(request_id.clone(), ticket);
                    }
                    let mut result = view(fixture);
                    result["request_id"] = json!(request_id);
                    return Ok(result);
                }
                _ => {
                    let id = params.required("request_id")?;
                    let ticket = fixture
                        .tickets
                        .get(id)
                        .ok_or(EngineError::Invalid("Unknown or foreign fixture request."))?;
                    if action == "complete_sync" {
                        fixture.number.complete(ticket, now).map_err(local_error)?;
                    } else {
                        fixture.number.fail(ticket, now).map_err(local_error)?;
                    }
                    fixture.tickets.remove(id);
                }
            }
            debug_assert!(
                fixture.number.connection() == Connection::Connected || fixture.tickets.is_empty()
            );
            Ok(view(fixture))
        })
    };
    result()
        .map(Json)
        .map_err(|e| GraphError::engine(&trace, e))
}
