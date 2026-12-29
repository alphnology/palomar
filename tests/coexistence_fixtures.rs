//! Local administrative contracts use a deterministic clock and real router.
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tower::ServiceExt;
const START: u64 = 1_700_000_000;
const PHONE: &str = "1000000000000201";
const WABA: &str = "1000000000000101";
#[derive(Debug)]
struct TestClock(AtomicU64);
impl Clock for TestClock {
    fn now_seconds(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}
fn application() -> (Router, AppState, Arc<TestClock>) {
    let matches = Config::command()
        .mut_args(|a| a.env(None::<&str>))
        .get_matches_from([
            "palomar",
            "--auth-mode",
            "lenient",
            "--no-auto-review-templates",
            "--sent-delay-ms",
            "100",
            "--delivered-delay-ms",
            "100",
        ]);
    let clock = Arc::new(TestClock(AtomicU64::new(START)));
    let state = AppState::with_clock(Config::from_arg_matches(&matches).unwrap(), clock.clone());
    (router(state.clone()), state, clock)
}
async fn call(
    app: &Router,
    method: Method,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("host", "localhost:4590")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}
async fn ok(app: &Router, method: Method, path: &str, body: Option<Value>) -> Value {
    let (status, value) = call(app, method, path, "EMULATOR_TOKEN", body).await;
    assert_eq!(status, StatusCode::OK, "{path}: {value}");
    value
}
fn checkpoint(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("palomar-{name}-{}.json", std::process::id()))
}

const ROOT: &str = "/_palomar/coexistence-fixtures";
fn path() -> String {
    format!("{ROOT}/{PHONE}")
}
async fn create(app: &Router, consent: &str) -> Value {
    ok(
        app,
        Method::POST,
        ROOT,
        Some(json!({"phone_number_id":PHONE,"eligibility":"confirmed","history_consent":consent})),
    )
    .await
}
async fn action(app: &Router, body: Value) -> Value {
    ok(
        app,
        Method::POST,
        &format!("{}/actions", path()),
        Some(body),
    )
    .await
}
async fn rejected(app: &Router, body: Value) {
    assert_eq!(
        call(
            app,
            Method::POST,
            &format!("{}/actions", path()),
            "EMULATOR_TOKEN",
            Some(body)
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}
#[tokio::test]
async fn explicit_owners_and_sync_jobs_are_isolated_from_messages() {
    let (app, _, _) = application();
    assert_eq!(
        call(
            &app,
            Method::POST,
            ROOT,
            "EMULATOR_TOKEN",
            Some(json!({"phone_number_id":PHONE,"history_consent":"shared"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let fixture = create(&app, "shared").await;
    assert_eq!(fixture["data"]["state"]["owner"]["waba_id"], WABA);
    let job = action(&app, json!({"action":"request_sync","kind":"contacts"})).await;
    assert_eq!(job["data"]["state"]["contacts"]["state"], "pending");
    rejected(
        &app,
        json!({"action":"complete_sync","request_id":"foreign"}),
    )
    .await;
    let done = action(
        &app,
        json!({"action":"complete_sync","request_id":job["request_id"]}),
    )
    .await;
    assert_eq!(done["data"]["state"]["contacts"]["state"], "succeeded");
    rejected(
        &app,
        json!({"action":"complete_sync","request_id":job["request_id"]}),
    )
    .await;
    rejected(&app, json!({"action":"request_sync","kind":"contacts"})).await;
    action(&app, json!({"action":"request_sync","kind":"history"})).await;
    assert!(
        ok(&app, Method::GET, "/_palomar/conversations", None).await["data"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}
#[tokio::test]
async fn offboard_reconnect_and_snapshot_restore_invalidate_old_jobs() {
    let (app, _, _) = application();
    create(&app, "shared").await;
    let old = action(&app, json!({"action":"request_sync","kind":"contacts"})).await;
    action(&app, json!({"action":"offboard"})).await;
    action(
        &app,
        json!({"action":"reconnect","eligibility":"confirmed","history_consent":"shared"}),
    )
    .await;
    rejected(
        &app,
        json!({"action":"complete_sync","request_id":old["request_id"]}),
    )
    .await;
    let pending = action(&app, json!({"action":"request_sync","kind":"history"})).await;
    ok(&app, Method::DELETE, &path(), None).await;
    let restored = ok(
        &app,
        Method::POST,
        ROOT,
        Some(json!({"phone_number_id":PHONE,"snapshot":pending["data"]})),
    )
    .await;
    assert_eq!(restored["data"]["state"]["history"]["state"], "failed");
    assert_eq!(restored["data"]["state"]["history"]["reason"], "Recovery");
    rejected(
        &app,
        json!({"action":"complete_sync","request_id":pending["request_id"]}),
    )
    .await;
}
#[tokio::test]
async fn consent_deadlines_and_foreign_snapshot_are_checked() {
    let (app, _, clock) = application();
    create(&app, "declined").await;
    let job = action(&app, json!({"action":"request_sync","kind":"history"})).await;
    assert_eq!(job["data"]["state"]["history"]["state"], "failed");
    assert_eq!(
        job["data"]["state"]["history"]["reason"],
        "HistoryNotShared"
    );
    rejected(
        &app,
        json!({"action":"complete_sync","request_id":job["request_id"]}),
    )
    .await;
    clock.0.store(START + 24 * 60 * 60, Ordering::Relaxed);
    rejected(&app, json!({"action":"request_sync","kind":"contacts"})).await;
    ok(&app, Method::DELETE, &path(), None).await;
    let mut snapshot = job["data"].clone();
    snapshot["state"]["owner"]["waba_id"] = json!("foreign");
    assert_eq!(
        call(
            &app,
            Method::POST,
            ROOT,
            "EMULATOR_TOKEN",
            Some(json!({"phone_number_id":PHONE,"snapshot":snapshot}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}
#[tokio::test]
async fn global_restore_and_reset_clear_ephemeral_fixtures() {
    let (app, state, _) = application();
    create(&app, "shared").await;
    let job = action(&app, json!({"action":"request_sync","kind":"contacts"})).await;
    let file = checkpoint("coexistence-fixture");
    state.save_checkpoint(&file).unwrap();
    assert!(
        !std::fs::read_to_string(&file)
            .unwrap()
            .contains(job["request_id"].as_str().unwrap())
    );
    state.restore_checkpoint(&file).unwrap();
    assert_eq!(
        call(&app, Method::GET, &path(), "EMULATOR_TOKEN", None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    create(&app, "shared").await;
    ok(&app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(
        call(&app, Method::GET, &path(), "EMULATOR_TOKEN", None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    std::fs::remove_file(file).unwrap();
}
