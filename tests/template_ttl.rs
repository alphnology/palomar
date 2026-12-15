//! Template time-to-live follows Meta's guide: per-category ranges, reads, edits and dropped
//! deliveries, using a controlled wall clock.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tower::ServiceExt;

const WABA: &str = "/v26.0/1000000000000101/message_templates";
const SEND: &str = "/v26.0/1000000000000201/messages";
const MARKETING_SEND: &str = "/v26.0/1000000000000201/marketing_messages";
const SESSION: &str = "/_palomar/sessions/15551230001";

#[derive(Debug)]
struct TestClock(AtomicU64);
impl Clock for TestClock {
    fn now_seconds(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}
fn application() -> (Router, AppState, Arc<TestClock>) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--no-auto-review-templates"]);
    let clock = Arc::new(TestClock(AtomicU64::new(1_700_000_000)));
    let state = AppState::with_clock(Config::from_arg_matches(&matches).unwrap(), clock.clone());
    (router(state.clone()), state, clock)
}
async fn call(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(method)
        .uri(path)
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    (
        status,
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
}
fn definition(name: &str, category: &str, ttl: Option<Value>) -> Value {
    let mut body = json!({"name":name,"language":"en_US","category":category,"components":[{"type":"BODY","text":"Hello"}]});
    if let Some(ttl) = ttl {
        body["message_send_ttl_seconds"] = ttl;
    }
    body
}
async fn create(
    app: &Router,
    name: &str,
    category: &str,
    ttl: Option<Value>,
) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        WABA,
        Some(definition(name, category, ttl)),
    )
    .await
}
async fn approve(app: &Router, id: &str) {
    let path = format!("/_palomar/templates/{id}/review");
    let (status, body) = call(app, Method::POST, &path, Some(json!({"status":"APPROVED"}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}
async fn read_ttl(app: &Router, id: &str) -> Value {
    let path = format!("/v26.0/{id}?fields=message_send_ttl_seconds,status");
    call(app, Method::GET, &path, None).await.1
}
async fn online(app: &Router, online: bool) {
    call(app, Method::PATCH, SESSION, Some(json!({"online":online}))).await;
}
async fn status(app: &Router) -> Value {
    let messages = call(app, Method::GET, "/_palomar/conversations", None)
        .await
        .1;
    messages["data"].as_array().unwrap().last().unwrap()["status"].clone()
}
fn send(name: &str) -> Value {
    json!({"messaging_product":"whatsapp","to":"15551230001","type":"template","template":{"name":name,"language":{"code":"en_US"}}})
}
async fn tick() {
    for _ in 0..3 {
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn creation_accepts_only_each_categorys_documented_range() {
    let (app, _, _) = application();
    let cases = [
        ("UTILITY", json!(30), true),
        ("UTILITY", json!(43_200), true),
        ("UTILITY", json!(-1), true),
        ("UTILITY", json!("600"), true),
        ("UTILITY", json!(29), false),
        ("UTILITY", json!(43_201), false),
        ("UTILITY", json!(0), false),
        ("MARKETING", json!(43_200), true),
        ("MARKETING", json!(2_592_000), true),
        ("MARKETING", json!(43_199), false),
        ("MARKETING", json!(2_592_001), false),
        ("MARKETING", json!(-1), false),
        ("UTILITY", json!(1.5), false),
        ("UTILITY", json!("soon"), false),
    ];
    for (index, (category, ttl, accepted)) in cases.into_iter().enumerate() {
        let name = format!("ttl_{index}");
        let (code, body) = create(&app, &name, category, Some(ttl.clone())).await;
        if accepted {
            assert_eq!(code, StatusCode::OK, "{category} {ttl}: {body}");
        } else {
            assert_eq!(code, StatusCode::BAD_REQUEST, "{category} {ttl}: {body}");
            assert_eq!(body["error"]["code"], 100, "{body}");
        }
    }
    let list = call(&app, Method::GET, &format!("{WABA}?limit=100"), None)
        .await
        .1;
    assert_eq!(
        list["data"].as_array().unwrap().len(),
        6,
        "refused definitions leave no template: {list}"
    );
}

#[tokio::test(start_paused = true)]
async fn reads_edits_and_category_changes_keep_the_ttl_consistent() {
    let (app, state, _) = application();
    let id = create(&app, "reminder", "UTILITY", Some(json!(600)))
        .await
        .1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    approve(&app, &id).await;
    assert_eq!(
        read_ttl(&app, &id).await,
        json!({"id":id,"message_send_ttl_seconds":600,"status":"APPROVED"})
    );
    // A TTL-only edit changes no content, so the template stays approved.
    let path = format!("/v26.0/{id}");
    let edit = call(
        &app,
        Method::POST,
        &path,
        Some(json!({"message_send_ttl_seconds":900})),
    )
    .await;
    assert_eq!(edit, (StatusCode::OK, json!({"success":true})));
    assert_eq!(
        read_ttl(&app, &id).await,
        json!({"id":id,"message_send_ttl_seconds":900,"status":"APPROVED"})
    );
    let refused = call(
        &app,
        Method::POST,
        &path,
        Some(json!({"message_send_ttl_seconds":20})),
    )
    .await;
    assert_eq!(refused.0, StatusCode::BAD_REQUEST);
    assert_eq!(read_ttl(&app, &id).await["message_send_ttl_seconds"], 900);
    // The TTL survives a checkpoint restore.
    let file =
        std::env::temp_dir().join(format!("palomar-template-ttl-{}.json", std::process::id()));
    state.save_checkpoint(&file).unwrap();
    let (_, restored, _) = application();
    restored.restore_checkpoint(&file).unwrap();
    assert_eq!(
        read_ttl(&router(restored), &id).await["message_send_ttl_seconds"],
        900
    );
    std::fs::remove_file(&file).unwrap();
    let _ = std::fs::remove_dir(file.with_extension("json.media"));
    // Moving to a category whose range the TTL does not fit clears it, as Meta does on
    // an automatic category update; a template without a TTL omits the field.
    let moved = call(
        &app,
        Method::POST,
        &path,
        Some(json!({"category":"MARKETING"})),
    )
    .await;
    assert_eq!(moved.0, StatusCode::OK, "{}", moved.1);
    assert_eq!(
        read_ttl(&app, &id).await,
        json!({"id":id,"status":"PENDING"})
    );
}

#[tokio::test(start_paused = true)]
async fn a_template_message_is_dropped_once_its_ttl_passes_undelivered() {
    let (app, _, clock) = application();
    let id = create(&app, "short", "UTILITY", Some(json!(60))).await.1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    approve(&app, &id).await;
    // Delivered inside the TTL.
    online(&app, false).await;
    let (code, body) = call(&app, Method::POST, SEND, Some(send("short"))).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    tick().await;
    assert_eq!(status(&app).await, "sent");
    clock.0.fetch_add(59, Ordering::Relaxed);
    online(&app, true).await;
    assert_eq!(status(&app).await, "delivered");
    // Dropped after it: no delivered status, so no webhook for it.
    online(&app, false).await;
    call(&app, Method::POST, SEND, Some(send("short"))).await;
    tick().await;
    clock.0.fetch_add(60, Ordering::Relaxed);
    online(&app, true).await;
    tick().await;
    assert_eq!(status(&app).await, "sent");
}

#[tokio::test(start_paused = true)]
async fn a_custom_marketing_ttl_applies_only_to_the_marketing_messages_api() {
    let (app, _, clock) = application();
    let id = create(&app, "promo", "MARKETING", Some(json!(43_200)))
        .await
        .1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    approve(&app, &id).await;
    online(&app, false).await;
    // Cloud API keeps the 30-day default, so the message is still delivered after 12 hours.
    call(&app, Method::POST, SEND, Some(send("promo"))).await;
    tick().await;
    clock.0.fetch_add(43_200, Ordering::Relaxed);
    online(&app, true).await;
    assert_eq!(status(&app).await, "delivered");
    // The Marketing Messages API applies the custom 12 hours.
    online(&app, false).await;
    let (code, body) = call(&app, Method::POST, MARKETING_SEND, Some(send("promo"))).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    tick().await;
    clock.0.fetch_add(43_200, Ordering::Relaxed);
    online(&app, true).await;
    tick().await;
    assert_eq!(status(&app).await, "sent");
}
