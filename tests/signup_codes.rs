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
    if status == StatusCode::OK && path.starts_with(ISSUE) {
        assert_eq!(response.headers()["cache-control"], "no-store");
    }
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

const ISSUE: &str = "/_palomar/signup-codes";
const REDEEM: &str = "/_palomar/signup-codes/redeem";
async fn issue(app: &Router) -> Value {
    ok(
        app,
        Method::POST,
        ISSUE,
        Some(json!({"phone_number_id":PHONE})),
    )
    .await
}
fn redeem_body(code: &Value) -> Value {
    json!({"code":code["code"],"app_id":code["app_id"]})
}
#[tokio::test]
async fn one_use_codes_issue_credentials_scoped_to_the_selected_waba() {
    let (app, _, _) = application();
    let code = issue(&app).await;
    assert_eq!(code["assets"]["waba_id"], WABA);
    assert_eq!(code["expires_at"], START + 300);
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("/v26.0/{WABA}"),
            code["code"].as_str().unwrap(),
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            REDEEM,
            "EMULATOR_TOKEN",
            Some(json!({"code":code["code"],"app_id":"foreign"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let issued = ok(&app, Method::POST, REDEEM, Some(redeem_body(&code))).await;
    let token = issued["access_token"].as_str().unwrap();
    assert_eq!(
        call(
            &app,
            Method::POST,
            REDEEM,
            "EMULATOR_TOKEN",
            Some(redeem_body(&code))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, Method::GET, &format!("/v26.0/{WABA}"), token, None)
            .await
            .0,
        StatusCode::OK
    );
    let other = ok(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Other"})),
    )
    .await;
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("/v26.0/{}", other["data"]["id"].as_str().unwrap()),
            token,
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}
#[tokio::test]
async fn codes_expire_at_five_minutes_and_cannot_revive_after_rewind() {
    let (app, _, clock) = application();
    let code = issue(&app).await;
    clock.0.store(START + 300, Ordering::Relaxed);
    assert_eq!(
        call(
            &app,
            Method::POST,
            REDEEM,
            "EMULATOR_TOKEN",
            Some(redeem_body(&code))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    clock.0.store(START + 299, Ordering::Relaxed);
    assert_eq!(
        call(
            &app,
            Method::POST,
            REDEEM,
            "EMULATOR_TOKEN",
            Some(redeem_body(&code))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}
#[tokio::test]
async fn reset_restore_and_diagnostics_do_not_retain_secrets() {
    let (app, state, _) = application();
    let code = issue(&app).await;
    let file = checkpoint("signup-codes");
    state.save_checkpoint(&file).unwrap();
    let raw = code["code"].as_str().unwrap();
    assert!(!std::fs::read_to_string(&file).unwrap().contains(raw));
    for path in [
        "/_palomar/state",
        "/_palomar/requests",
        "/_palomar/credentials",
    ] {
        assert!(
            !ok(&app, Method::GET, path, None)
                .await
                .to_string()
                .contains(raw)
        );
    }
    state.restore_checkpoint(&file).unwrap();
    assert_eq!(
        call(
            &app,
            Method::POST,
            REDEEM,
            "EMULATOR_TOKEN",
            Some(redeem_body(&code))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let code = issue(&app).await;
    ok(&app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(
        call(
            &app,
            Method::POST,
            REDEEM,
            "EMULATOR_TOKEN",
            Some(redeem_body(&code))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    std::fs::remove_file(file).unwrap();
}
#[tokio::test]
async fn concurrent_redemption_mints_exactly_one_credential() {
    let (app, _, _) = application();
    let code = issue(&app).await;
    let (a, b) = tokio::join!(
        call(
            &app,
            Method::POST,
            REDEEM,
            "EMULATOR_TOKEN",
            Some(redeem_body(&code))
        ),
        call(
            &app,
            Method::POST,
            REDEEM,
            "EMULATOR_TOKEN",
            Some(redeem_body(&code))
        )
    );
    assert_eq!(
        usize::from(a.0 == StatusCode::OK) + usize::from(b.0 == StatusCode::OK),
        1
    );
    assert_eq!(
        ok(&app, Method::GET, "/_palomar/credentials", None).await["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn capacity_failures_do_not_consume_codes_and_expired_slots_are_pruned() {
    let (app, _, clock) = application();
    let mut first = Value::Null;
    for i in 0..64 {
        let item = ok(
            &app,
            Method::POST,
            "/_palomar/credentials",
            Some(json!({"name":format!("fixture-{i}"),"waba_id":WABA,"access":"read_write"})),
        )
        .await;
        if i == 0 {
            first = item;
        }
    }
    let code = issue(&app).await;
    assert!(
        !call(
            &app,
            Method::POST,
            REDEEM,
            "EMULATOR_TOKEN",
            Some(redeem_body(&code))
        )
        .await
        .0
        .is_success()
    );
    ok(
        &app,
        Method::DELETE,
        &format!(
            "/_palomar/credentials/{}",
            first["data"]["id"].as_str().unwrap()
        ),
        None,
    )
    .await;
    ok(&app, Method::POST, REDEEM, Some(redeem_body(&code))).await;
    for _ in 1..64 {
        issue(&app).await;
    }
    assert!(
        !call(
            &app,
            Method::POST,
            ISSUE,
            "EMULATOR_TOKEN",
            Some(json!({"phone_number_id":PHONE}))
        )
        .await
        .0
        .is_success()
    );
    clock.0.store(START + 300, Ordering::Relaxed);
    issue(&app).await;
}
