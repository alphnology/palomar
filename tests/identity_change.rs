//! Identity checks follow the phone-number guide, including asynchronous mismatch failures.
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::time::Duration;
use tower::ServiceExt;
const PHONE: &str = "1000000000000201";
const USER: &str = "15551230001";
const SETTINGS: &str = "/v26.0/1000000000000201/settings";
const SEND: &str = "/v26.0/1000000000000201/messages";
const IDENTITY: &str = "/_palomar/sessions/15551230001/identity";
fn application() -> (Router, AppState) {
    let args = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let state = AppState::new(Config::from_arg_matches(&args).unwrap()).unwrap();
    (router(state.clone()), state)
}
async fn call(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("host", "localhost:4590")
                .header("authorization", "Bearer EMULATOR_TOKEN")
                .header("content-type", "application/json")
                .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
                .unwrap(),
        )
        .await
        .unwrap();
    (
        response.status(),
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
}
async fn ok(app: &Router, method: Method, path: &str, body: Option<Value>) -> Value {
    let (status, value) = call(app, method, path, body).await;
    assert_eq!(status, StatusCode::OK, "{path}: {value}");
    value
}
async fn enabled(app: &Router, value: bool) {
    assert_eq!(
        ok(
            app,
            Method::POST,
            SETTINGS,
            Some(json!({"user_identity_change":{"enable_identity_key_check":value}}))
        )
        .await,
        json!({"success":true})
    );
}
async fn tick() {
    for _ in 0..4 {
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_millis(100)).await;
    }
}
fn text(hash: Option<&str>) -> Value {
    let mut value =
        json!({"messaging_product":"whatsapp","to":USER,"type":"text","text":{"body":"Statement"}});
    if let Some(hash) = hash {
        value["recipient_identity_key_hash"] = json!(hash);
    }
    value
}
async fn send(app: &Router, hash: Option<&str>) -> String {
    ok(app, Method::POST, SEND, Some(text(hash))).await["messages"][0]["id"]
        .as_str()
        .unwrap()
        .into()
}
async fn values(app: &Router) -> Vec<Value> {
    ok(app,Method::GET,"/_palomar/webhooks",None).await["data"].as_array().unwrap().iter()
        .map(|hook|serde_json::from_str::<Value>(hook["body"].as_str().unwrap()).unwrap()["entry"][0]["changes"][0]["value"].clone()).collect()
}
async fn statuses(app: &Router, id: &str) -> Vec<Value> {
    values(app)
        .await
        .into_iter()
        .filter_map(|value| {
            value["statuses"]
                .as_array()
                .and_then(|items| items.first())
                .cloned()
        })
        .filter(|status| status["id"] == id)
        .collect()
}
async fn hash(app: &Router) -> String {
    ok(app, Method::GET, IDENTITY, None).await["data"]["identity_key_hash"]
        .as_str()
        .unwrap()
        .into()
}

#[tokio::test(start_paused = true)]
async fn hashes_appear_only_when_enabled_and_matching_sends_deliver() {
    let (app, _) = application();
    let plain = send(&app, None).await;
    tick().await;
    assert!(
        statuses(&app, &plain)
            .await
            .iter()
            .all(|s| s.get("recipient_identity_key_hash").is_none())
    );
    enabled(&app, true).await;
    let current = hash(&app).await;
    ok(
        &app,
        Method::POST,
        &format!("/_palomar/sessions/{USER}/messages"),
        Some(json!({"type":"text","text":{"body":"Hello"},"phone_number_id":PHONE})),
    )
    .await;
    let inbound = values(&app)
        .await
        .into_iter()
        .find(|v| v.get("messages").is_some())
        .unwrap();
    assert_eq!(inbound["contacts"][0]["identity_key_hash"], current);
    let id = send(&app, Some(&current)).await;
    tick().await;
    let hooks = statuses(&app, &id).await;
    assert_eq!(
        hooks
            .iter()
            .map(|s| s["status"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["sent", "delivered"]
    );
    assert!(
        hooks
            .iter()
            .all(|s| s["recipient_identity_key_hash"] == current)
    );
    assert!(
        ok(&app, Method::GET, SETTINGS, None)
            .await
            .get("user_identity_change")
            .is_none()
    );
    enabled(&app, false).await;
    let unchecked = send(&app, Some("stale")).await;
    tick().await;
    assert!(
        statuses(&app, &unchecked)
            .await
            .iter()
            .all(|s| s.get("recipient_identity_key_hash").is_none())
    );
    assert_eq!(
        statuses(&app, &unchecked).await.last().unwrap()["status"],
        "delivered"
    );
}

#[tokio::test(start_paused = true)]
async fn stale_hash_is_accepted_then_fails_and_no_hash_send_recovers() {
    let (app, _) = application();
    enabled(&app, true).await;
    let id = send(&app, Some("stale")).await;
    tick().await;
    let hooks = statuses(&app, &id).await;
    assert_eq!(hooks.len(), 1);
    assert_eq!(hooks[0]["status"], "failed");
    assert_eq!(hooks[0]["errors"][0]["code"], 137_000);
    assert_eq!(hooks[0]["recipient_identity_key_hash"], hash(&app).await);
    let id = send(&app, None).await;
    tick().await;
    assert_eq!(
        statuses(&app, &id).await.last().unwrap()["status"],
        "delivered"
    );
}

#[tokio::test(start_paused = true)]
async fn queued_delivery_rechecks_after_identity_rotation() {
    let (app, _) = application();
    enabled(&app, true).await;
    ok(
        &app,
        Method::PATCH,
        &format!("/_palomar/sessions/{USER}"),
        Some(json!({"online":false})),
    )
    .await;
    let current = hash(&app).await;
    let id = send(&app, Some(&current)).await;
    tick().await;
    assert_eq!(statuses(&app, &id).await.last().unwrap()["status"], "sent");
    ok(
        &app,
        Method::POST,
        IDENTITY,
        Some(json!({"identity_key_hash":"new-fixture"})),
    )
    .await;
    ok(
        &app,
        Method::PATCH,
        &format!("/_palomar/sessions/{USER}"),
        Some(json!({"online":true})),
    )
    .await;
    tick().await;
    let hooks = statuses(&app, &id).await;
    assert_eq!(
        hooks
            .iter()
            .map(|s| s["status"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["sent", "failed"]
    );
    assert_eq!(hooks[1]["errors"][0]["code"], 137_000);
    assert_eq!(hooks[1]["recipient_identity_key_hash"], "new-fixture");
}

#[tokio::test(start_paused = true)]
async fn private_configuration_survives_restart_and_corrupt_restore_is_atomic() {
    let (app, state) = application();
    enabled(&app, true).await;
    ok(
        &app,
        Method::POST,
        IDENTITY,
        Some(json!({"identity_key_hash":"persisted-fixture"})),
    )
    .await;
    let snapshot = ok(&app, Method::GET, "/_palomar/state", None).await;
    assert!(snapshot["data"].get("identity").is_none());
    assert!(!snapshot.to_string().contains("persisted-fixture"));
    let file = std::env::temp_dir().join(format!("palomar-identity-{}.json", std::process::id()));
    state.save_checkpoint(&file).unwrap();
    let (restored_app, restored) = application();
    restored.restore_checkpoint(&file).unwrap();
    assert_eq!(hash(&restored_app).await, "persisted-fixture");
    let id = send(&restored_app, Some("stale")).await;
    tick().await;
    assert_eq!(
        statuses(&restored_app, &id).await[0]["errors"][0]["code"],
        137_000
    );
    let mut corrupt: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    corrupt["identity"]["enabled"] = json!(["foreign-phone"]);
    std::fs::write(&file, serde_json::to_vec(&corrupt).unwrap()).unwrap();
    assert!(restored.restore_checkpoint(&file).is_err());
    assert_eq!(hash(&restored_app).await, "persisted-fixture");
    std::fs::remove_file(&file).unwrap();
    let _ = std::fs::remove_dir(file.with_extension("json.media"));
    ok(&restored_app, Method::POST, "/_palomar/reset", None).await;
    assert_ne!(hash(&restored_app).await, "persisted-fixture");
    let id = send(&restored_app, Some("stale")).await;
    tick().await;
    assert_eq!(
        statuses(&restored_app, &id).await.last().unwrap()["status"],
        "delivered"
    );
}

#[tokio::test(start_paused = true)]
async fn invalid_settings_and_hashes_leave_configuration_unchanged() {
    let (app, _) = application();
    for body in [
        json!({"user_identity_change":{"enabled":true}}),
        json!({"user_identity_change":{"enable_identity_key_check":"true"}}),
        json!({"user_identity_change":{"enable_identity_key_check":true},"calling":{"status":"ENABLED"}}),
    ] {
        assert_eq!(
            call(&app, Method::POST, SETTINGS, Some(body)).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    let current = hash(&app).await;
    for value in ["", "bad hash", "bad\n", &"x".repeat(1025)] {
        assert_eq!(
            call(
                &app,
                Method::POST,
                IDENTITY,
                Some(json!({"identity_key_hash":value}))
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            call(&app, Method::POST, SEND, Some(text(Some(value))))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(hash(&app).await, current);
    let id = send(&app, None).await;
    tick().await;
    assert!(
        statuses(&app, &id)
            .await
            .iter()
            .all(|s| s.get("recipient_identity_key_hash").is_none())
    );
}

#[tokio::test(start_paused = true)]
async fn identity_settings_are_per_phone_and_scoped_readers_cannot_enable_them() {
    let (app, _) = application();
    enabled(&app, true).await;
    let waba = ok(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Other"})),
    )
    .await["data"]["id"]
        .clone();
    let phone = ok(
        &app,
        Method::POST,
        "/_palomar/phone_numbers",
        Some(json!({"waba_id":waba,"display_phone_number":"15559900001","verified_name":"Other"})),
    )
    .await["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(
        &app,
        Method::POST,
        &format!("/v26.0/{phone}/register"),
        Some(json!({"messaging_product":"whatsapp","pin":"123456"})),
    )
    .await;
    let id = ok(
        &app,
        Method::POST,
        &format!("/v26.0/{phone}/messages"),
        Some(text(Some("stale"))),
    )
    .await["messages"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    tick().await;
    let hooks = statuses(&app, &id).await;
    assert_eq!(hooks.last().unwrap()["status"], "delivered");
    assert!(
        hooks
            .iter()
            .all(|status| status.get("recipient_identity_key_hash").is_none())
    );
    let issued = ok(
        &app,
        Method::POST,
        "/_palomar/credentials",
        Some(json!({"name":"Reader","waba_id":"1000000000000101","access":"read_only"})),
    )
    .await;
    let token = issued["access_token"].as_str().unwrap();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(SETTINGS)
                .header("host", "localhost:4590")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"user_identity_change":{"enable_identity_key_check":false}}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let id = send(&app, Some("stale")).await;
    tick().await;
    assert_eq!(statuses(&app, &id).await[0]["errors"][0]["code"], 137_000);
}
