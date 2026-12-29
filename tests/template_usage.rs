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

async fn summary(app: &Router, start: u64, end: u64) -> Value {
    ok(
        app,
        Method::GET,
        &format!("/_palomar/template-usage?waba_id={WABA}&start={start}&end={end}"),
        None,
    )
    .await
}
async fn send(app: &Router) -> String {
    let template=ok(app,Method::POST,&format!("/v26.0/{WABA}/message_templates"),Some(json!({"name":"usage_fixture","language":"en_US","category":"UTILITY","components":[{"type":"BODY","text":"Private template body"}]}))).await;
    ok(
        app,
        Method::POST,
        &format!(
            "/_palomar/templates/{}/review",
            template["id"].as_str().unwrap()
        ),
        Some(json!({"status":"APPROVED"})),
    )
    .await;
    ok(app,Method::POST,&format!("/v26.0/{PHONE}/messages"),Some(json!({"messaging_product":"whatsapp","to":"15551230001","type":"template","template":{"name":"usage_fixture","language":{"code":"en_US"},"components":[]}}))).await;
    template["id"].as_str().unwrap().to_owned()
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
async fn summaries_count_observed_transitions_in_half_open_ranges_without_private_content() {
    let (app, _, clock) = application();
    let template = send(&app).await;
    advance(&clock, START + 5).await;
    advance(&clock, START + 9).await;
    clock.0.store(START + 12, Ordering::Relaxed);
    ok(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/read",
        None,
    )
    .await;
    let all = summary(&app, START, START + 20).await;
    assert_eq!(
        all["data"],
        json!([{"template_id":template,"name":"usage_fixture","language":"en_US","category":"utility","sent":1,"delivered":1,"read":1,"failed":0,"recovery_observations":0}])
    );
    assert_eq!(all["coverage"]["complete_history"], false);
    assert_eq!(all["coverage"]["selected_retained_messages"], 1);
    let sent_only = summary(&app, START + 5, START + 9).await;
    assert_eq!(sent_only["data"][0]["sent"], 1);
    assert_eq!(sent_only["data"][0]["delivered"], 0);
    for secret in ["15551230001", "Private template body", "components"] {
        assert!(!all.to_string().contains(secret));
    }
    ok(
        &app,
        Method::DELETE,
        &format!("/v26.0/{WABA}/message_templates?name=usage_fixture"),
        None,
    )
    .await;
    assert_eq!(summary(&app, START, START + 20).await["data"], all["data"]);
}
#[tokio::test(start_paused = true)]
async fn checkpoint_retains_journals_and_legacy_missing_journals_are_reported_without_inference() {
    let (app, state, clock) = application();
    send(&app).await;
    advance(&clock, START + 5).await;
    advance(&clock, START + 9).await;
    let before = summary(&app, START, START + 20).await;
    let file = checkpoint("template-usage");
    state.save_checkpoint(&file).unwrap();
    state.restore_checkpoint(&file).unwrap();
    assert_eq!(
        summary(&app, START, START + 20).await["data"],
        before["data"]
    );
    let mut checkpoint: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for message in checkpoint["data"]["messages"].as_array_mut().unwrap() {
        message.as_object_mut().unwrap().remove("status_journal");
    }
    std::fs::write(&file, serde_json::to_vec(&checkpoint).unwrap()).unwrap();
    state.restore_checkpoint(&file).unwrap();
    let legacy = summary(&app, START, START + 20).await;
    assert!(legacy["data"].as_array().unwrap().is_empty());
    assert_eq!(legacy["coverage"]["messages_without_journal"], 1);
    clock.0.store(START + 15, Ordering::Relaxed);
    ok(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/read",
        None,
    )
    .await;
    let partial = summary(&app, START, START + 20).await;
    assert_eq!(partial["coverage"]["messages_with_partial_journal"], 1);
    assert_eq!(partial["data"][0]["read"], 1);
    assert_eq!(partial["data"][0]["sent"], 0);
    ok(&app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(
        summary(&app, START, START + 20).await["coverage"]["selected_retained_messages"],
        0
    );
    std::fs::remove_file(file).unwrap();
}
#[tokio::test]
async fn filters_validate_owner_and_bounds() {
    let (app, _, _) = application();
    for query in [
        format!("waba_id={WABA}&start=2&end=2"),
        format!("waba_id={WABA}&start=3&end=2"),
        format!("waba_id={WABA}&start=0&end=2678401"),
        format!("waba_id={WABA}&start=-1&end=2"),
        format!("waba_id={WABA}&start=1&end=2&phone_number_id=foreign"),
        format!("waba_id={WABA}&start=1&end=2&granularity=DAILY"),
        "waba_id=foreign&start=1&end=2".into(),
    ] {
        assert_eq!(
            call(
                &app,
                Method::GET,
                &format!("/_palomar/template-usage?{query}"),
                "EMULATOR_TOKEN",
                None
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert!(
        ok(
            &app,
            Method::GET,
            &format!(
                "/_palomar/template-usage?waba_id={WABA}&phone_number_id={PHONE}&start=1&end=2"
            ),
            None
        )
        .await["data"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test(start_paused = true)]
async fn restore_recovery_is_separate_from_outbound_delivery_failures() {
    let (app, state, _) = application();
    send(&app).await;
    let file = checkpoint("usage-recovery");
    state.save_checkpoint(&file).unwrap();
    let (restored_app, restored, clock) = application();
    clock.0.store(START + 20, Ordering::Relaxed);
    restored.restore_checkpoint(&file).unwrap();
    let report = summary(&restored_app, START, START + 30).await;
    assert_eq!(report["data"][0]["recovery_observations"], 1);
    assert_eq!(report["data"][0]["failed"], 0);
    std::fs::remove_file(file).unwrap();
}
