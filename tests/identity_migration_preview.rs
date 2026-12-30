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

const PREVIEW: &str = "/_palomar/identity-migration/preview";
fn parameters(phone: &str) -> Value {
    json!({"phone_number_id":phone,"previous_wa_id":"15551230001","new_wa_id":"15551230999"})
}
async fn send(app: &Router, phone: &str, reply: Option<&str>) -> Value {
    let mut body = json!({"messaging_product":"whatsapp","to":"15551230001","type":"text","text":{"body":"Private body"}});
    if let Some(id) = reply {
        body["context"] = json!({"message_id":id});
    }
    ok(
        app,
        Method::POST,
        &format!("/v26.0/{phone}/messages"),
        Some(body),
    )
    .await
}
#[tokio::test(start_paused = true)]
async fn inventory_counts_pending_history_replies_and_windows_without_applying_migration() {
    let (app, state, _) = application();
    let incoming = ok(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"phone_number_id":PHONE,"type":"text","text":{"body":"Incoming"}})),
    )
    .await;
    ok(
        &app,
        Method::PATCH,
        "/_palomar/sessions/15551230001",
        Some(json!({"online":false})),
    )
    .await;
    send(&app, PHONE, Some(incoming["data"]["id"].as_str().unwrap())).await;
    let before = ok(&app, Method::GET, "/_palomar/state", None).await;
    let file = checkpoint("identity-preview");
    state.save_checkpoint(&file).unwrap();
    let bytes = std::fs::read(&file).unwrap();
    let report = ok(&app, Method::POST, PREVIEW, Some(parameters(PHONE))).await;
    assert_eq!(report["applied"], false);
    assert_eq!(report["native_migration_supported"], false);
    assert_eq!(report["impacts"]["retained_messages"], 2);
    assert_eq!(report["impacts"]["pending_outbound_messages"], 1);
    assert_eq!(report["impacts"]["reply_links"], 1);
    assert_eq!(report["impacts"]["service_windows"], 1);
    assert_eq!(report["target_collision"]["session_exists"], false);
    assert!(!report.to_string().contains("Private body"));
    assert_eq!(
        ok(&app, Method::GET, "/_palomar/state", None).await["data"],
        before["data"]
    );
    state.save_checkpoint(&file).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    std::fs::remove_file(file).unwrap();
}
#[tokio::test(start_paused = true)]
async fn inventory_is_portfolio_scoped_and_reports_global_session_collisions() {
    let (app, _, _) = application();
    send(&app, PHONE, None).await;
    let other = new_account(&app, None).await;
    let phone = new_phone(&app, &other, "15550009999").await;
    let same = ok(&app, Method::POST, PREVIEW, Some(parameters(&phone))).await;
    assert_eq!(same["impacts"]["retained_messages"], 1);
    let business = ok(
        &app,
        Method::POST,
        "/_palomar/businesses",
        Some(json!({"name":"Foreign"})),
    )
    .await["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let foreign = new_account(&app, Some(&business)).await;
    let other_phone = new_phone(&app, &foreign, "15550008888").await;
    let report = ok(&app, Method::POST, PREVIEW, Some(parameters(&other_phone))).await;
    assert_eq!(report["impacts"]["retained_messages"], 0);
    assert_ne!(report["source"]["user_id"], same["source"]["user_id"]);
    ok(
        &app,
        Method::POST,
        "/_palomar/sessions",
        Some(json!({"wa_id":"15551230999","name":"Collision"})),
    )
    .await;
    assert_eq!(
        ok(&app, Method::POST, PREVIEW, Some(parameters(PHONE))).await["target_collision"]["session_exists"],
        true
    );
    assert_eq!(
        ok(&app, Method::GET, &format!("/v26.0/{WABA}"), None).await["id"],
        WABA
    );
}
#[tokio::test]
async fn invalid_or_incomplete_plans_fail_without_changing_users() {
    let (app, _, clock) = application();
    clock.0.store(START + 1, Ordering::Relaxed);
    for body in [
        json!({"phone_number_id":PHONE,"previous_wa_id":"15551230001","new_wa_id":"15551230001"}),
        json!({"phone_number_id":"foreign","previous_wa_id":"15551230001","new_wa_id":"15551230999"}),
        json!({"phone_number_id":PHONE,"previous_wa_id":"15551230998","new_wa_id":"15551230999"}),
        json!({"phone_number_id":PHONE,"previous_wa_id":"15551230001","new_wa_id":"US.ENT.parent"}),
        json!({"phone_number_id":PHONE,"previous_wa_id":"15551230001","new_wa_id":"15551230999","apply":true}),
    ] {
        assert_eq!(
            call(&app, Method::POST, PREVIEW, "EMULATOR_TOKEN", Some(body))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        ok(&app, Method::GET, "/_palomar/sessions", None).await["data"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
