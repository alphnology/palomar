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

const ROOT: &str = "/_palomar/preference-fixtures";
async fn fixture(app: &Router, preference: &str) -> String {
    ok(
        app,
        Method::POST,
        ROOT,
        Some(json!({"phone_number_id":PHONE,"wa_id":"15551230001","preference":preference})),
    )
    .await["data"]["id"]
        .as_str()
        .unwrap()
        .into()
}
async fn template(app: &Router, waba: &str, name: &str, category: &str) -> String {
    ok(app,Method::POST,&format!("/v26.0/{waba}/message_templates"),Some(json!({"name":name,"language":"en_US","category":category,"components":[{"type":"BODY","text":"Hello"}]}))).await["id"].as_str().unwrap().into()
}
#[tokio::test]
async fn fixture_transitions_are_idempotent_and_category_preview_is_not_live_enforcement() {
    let (app, _, clock) = application();
    let id = fixture(&app, "stop").await;
    let path = format!("{ROOT}/{id}");
    let marketing = template(&app, WABA, "marketing_fixture", "MARKETING").await;
    let utility = template(&app, WABA, "utility_fixture", "UTILITY").await;
    let preview = ok(
        &app,
        Method::POST,
        &format!("{path}/preview"),
        Some(json!({"template_id":marketing})),
    )
    .await;
    assert_eq!(preview["would_fail"], true);
    assert_eq!(preview["failure_code"], 131_050);
    assert_eq!(preview["policy_applied"], false);
    assert_eq!(
        ok(
            &app,
            Method::POST,
            &format!("{path}/preview"),
            Some(json!({"template_id":utility}))
        )
        .await["would_fail"],
        false
    );
    clock.0.store(START + 10, Ordering::Relaxed);
    let repeated = ok(
        &app,
        Method::PATCH,
        &path,
        Some(json!({"preference":"stop"})),
    )
    .await;
    assert_eq!(repeated["changed"], false);
    assert_eq!(repeated["data"]["record"]["timestamp"], START);
    clock.0.store(START + 9, Ordering::Relaxed);
    assert_eq!(
        call(
            &app,
            Method::PATCH,
            &path,
            "EMULATOR_TOKEN",
            Some(json!({"preference":"resume"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    clock.0.store(START + 11, Ordering::Relaxed);
    assert_eq!(
        ok(
            &app,
            Method::PATCH,
            &path,
            Some(json!({"preference":"resume"}))
        )
        .await["changed"],
        true
    );
    assert_eq!(
        ok(
            &app,
            Method::POST,
            &format!("{path}/preview"),
            Some(json!({"template_id":marketing}))
        )
        .await["would_fail"],
        false
    );
    assert!(
        ok(&app, Method::GET, "/_palomar/conversations", None).await["data"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        ok(&app, Method::GET, "/_palomar/webhooks", None).await["data"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}
#[tokio::test]
async fn scenarios_are_independent_and_refuse_foreign_templates_and_spoofed_owners() {
    let (app, _, _) = application();
    let first = fixture(&app, "stop").await;
    let second = fixture(&app, "resume").await;
    assert_ne!(first, second);
    let removable = fixture(&app, "stop").await;
    ok(&app, Method::DELETE, &format!("{ROOT}/{removable}"), None).await;
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("{ROOT}/{removable}"),
            "EMULATOR_TOKEN",
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let other = new_account(&app, None).await;
    let foreign = template(&app, &other, "foreign_fixture", "MARKETING").await;
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("{ROOT}/{first}/preview"),
            "EMULATOR_TOKEN",
            Some(json!({"template_id":foreign}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    for body in [
        json!({"phone_number_id":PHONE,"wa_id":"15551230001","preference":"stop","waba_id":other}),
        json!({"phone_number_id":PHONE,"wa_id":"US.ENT.parent","preference":"stop"}),
        json!({"phone_number_id":PHONE,"wa_id":"15551230001","preference":"not_interested"}),
    ] {
        assert_eq!(
            call(&app, Method::POST, ROOT, "EMULATOR_TOKEN", Some(body))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        ok(&app, Method::GET, &format!("{ROOT}/{second}"), None).await["data"]["record"]["value"],
        "resume"
    );
}
#[tokio::test]
async fn fixtures_are_bounded_ephemeral_and_invalidated_when_sessions_disappear() {
    let (app, state, _) = application();
    let id = fixture(&app, "stop").await;
    for _ in 1..64 {
        fixture(&app, "stop").await;
    }
    assert!(
        !call(
            &app,
            Method::POST,
            ROOT,
            "EMULATOR_TOKEN",
            Some(json!({"phone_number_id":PHONE,"wa_id":"15551230001","preference":"stop"}))
        )
        .await
        .0
        .is_success()
    );
    let file = checkpoint("preference-fixtures");
    state.save_checkpoint(&file).unwrap();
    assert!(!std::fs::read_to_string(&file).unwrap().contains(&id));
    state.restore_checkpoint(&file).unwrap();
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("{ROOT}/{id}"),
            "EMULATOR_TOKEN",
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let id = fixture(&app, "stop").await;
    ok(&app, Method::DELETE, "/_palomar/sessions/15551230001", None).await;
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("{ROOT}/{id}"),
            "EMULATOR_TOKEN",
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    ok(
        &app,
        Method::POST,
        "/_palomar/sessions",
        Some(json!({"wa_id":"15551230001","name":"Recreated"})),
    )
    .await;
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("{ROOT}/{id}"),
            "EMULATOR_TOKEN",
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );

    ok(&app, Method::POST, "/_palomar/reset", None).await;
    let id = fixture(&app, "stop").await;
    ok(&app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("{ROOT}/{id}"),
            "EMULATOR_TOKEN",
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    std::fs::remove_file(file).unwrap();
}
