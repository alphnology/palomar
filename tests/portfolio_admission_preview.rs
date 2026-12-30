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

async fn new_account(app: &Router, business: Option<&str>) -> String {
    let mut body = json!({"name":"Other"});
    if let Some(id) = business {
        body["business_id"] = json!(id);
    }
    ok(app, Method::POST, "/_palomar/wabas", Some(body)).await["data"]["id"]
        .as_str()
        .unwrap()
        .into()
}
async fn new_phone(app: &Router, waba: &str, number: &str) -> String {
    ok(
        app,
        Method::POST,
        "/_palomar/phone_numbers",
        Some(json!({"waba_id":waba,"display_phone_number":number,"verified_name":"Fixture"})),
    )
    .await["data"]["id"]
        .as_str()
        .unwrap()
        .into()
}

const PREVIEW: &str = "/_palomar/portfolio-usage/preview";
fn body(phone: &str, recipient: &str) -> Value {
    json!({"phone_number_id":phone,"recipient":recipient,"allowance":250})
}
async fn preview(app: &Router, phone: &str, recipient: &str) -> Value {
    ok(app, Method::POST, PREVIEW, Some(body(phone, recipient))).await
}
async fn advance(clock: &TestClock, at: u64) {
    clock.0.store(at, Ordering::Relaxed);
    tokio::task::yield_now().await;
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    for _ in 0..3 {
        tokio::task::yield_now().await;
    }
}
#[tokio::test(start_paused = true)]
async fn observed_deliveries_drive_preview_and_do_not_configure_real_allowances() {
    let (app, state, clock) = application();
    let initial = preview(&app, PHONE, "15551230001").await;
    assert_eq!(initial["local_admission"], "available");
    assert_eq!(initial["complete_local_window"], false);
    ok(&app,Method::POST,&format!("/v26.0/{PHONE}/messages"),Some(json!({"messaging_product":"whatsapp","to":"15551230001","type":"text","text":{"body":"Hello"}}))).await;
    advance(&clock, START + 1).await;
    advance(&clock, START + 2).await;
    let observed = preview(&app, PHONE, "15551230001").await;
    assert_eq!(observed["observed_unique_recipients"], 1);
    assert_eq!(observed["local_admission"], "existing_recipient");
    assert_eq!(observed["enforced"], false);
    let same = new_account(&app, None).await;
    let phone = new_phone(&app, &same, "15550009999").await;
    assert_eq!(
        preview(&app, &phone, "15551230001").await["observed_unique_recipients"],
        1
    );
    let file = checkpoint("admission-preview");
    state.save_checkpoint(&file).unwrap();
    let before = std::fs::read(&file).unwrap();
    let mut changed = body(PHONE, "15551230002");
    changed["allowance"] = json!("unlimited");
    assert_eq!(
        ok(&app, Method::POST, PREVIEW, Some(changed)).await["unlimited"],
        true
    );
    state.save_checkpoint(&file).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), before);
    state.restore_checkpoint(&file).unwrap();
    assert_eq!(
        preview(&app, PHONE, "15551230001").await["complete_local_window"],
        false
    );
    assert_eq!(
        preview(&app, PHONE, "15551230001").await["observed_unique_recipients"],
        1
    );
    clock.0.store(START + 2 + 24 * 60 * 60, Ordering::Relaxed);
    assert_eq!(
        preview(&app, PHONE, "15551230001").await["observed_unique_recipients"],
        0
    );
    ok(&app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(
        preview(&app, PHONE, "15551230001").await["complete_local_window"],
        false
    );
    std::fs::remove_file(file).unwrap();
}
#[tokio::test]
async fn service_window_exemption_foreign_portfolios_and_inputs_are_explicit() {
    let (app, _, _) = application();
    ok(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"phone_number_id":PHONE,"type":"text","text":{"body":"Hello"}})),
    )
    .await;
    assert_eq!(
        preview(&app, PHONE, "15551230001").await["local_admission"],
        "exempt"
    );
    let id = ok(
        &app,
        Method::POST,
        "/_palomar/businesses",
        Some(json!({"name":"Foreign"})),
    )
    .await["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let waba = new_account(&app, Some(&id)).await;
    let phone = new_phone(&app, &waba, "15550008888").await;
    assert_eq!(
        preview(&app, &phone, "15551230001").await["local_admission"],
        "available"
    );
    let seed = preview(&app, PHONE, "15551230001").await;
    let bsuid = palomar_domain::bsuid::derive(seed["business_id"].as_str().unwrap(), "15551230001")
        .unwrap();
    assert_eq!(
        preview(&app, PHONE, &bsuid).await["local_admission"],
        "exempt"
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            PREVIEW,
            "EMULATOR_TOKEN",
            Some(body(&phone, &bsuid))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    for invalid in [
        json!({"phone_number_id":PHONE,"recipient":"15551230001","allowance":1}),
        json!({"phone_number_id":PHONE,"recipient":"US.ENT.parent","allowance":250}),
        json!({"phone_number_id":PHONE,"recipient":"15551230001","allowance":250,"business_id":"foreign"}),
        json!({"phone_number_id":"foreign","recipient":"15551230001","allowance":250}),
    ] {
        assert_eq!(
            call(&app, Method::POST, PREVIEW, "EMULATOR_TOKEN", Some(invalid))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        ok(&app, Method::GET, &format!("/v26.0/{WABA}"), None).await["id"],
        WABA
    );
}
