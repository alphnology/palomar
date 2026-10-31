//! Typing and automatic reads obey conversation ownership and monotonic deadlines.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;

#[derive(Debug)]
struct FixedClock;
impl Clock for FixedClock {
    fn now_seconds(&self) -> u64 {
        1_700_000_000
    }
}
fn application(args: &[&str]) -> (Router, AppState) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(std::iter::once("palomar").chain(args.iter().copied()));
    let state = AppState::with_clock(
        Config::from_arg_matches(&matches).unwrap(),
        Arc::new(FixedClock),
    );
    (router(state.clone()), state)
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

const PHONE: &str = "1000000000000201";
const USER: &str = "15551230001";
const SEND: &str = "/v26.0/1000000000000201/messages";
async fn inbound(app: &Router, user: &str) -> String {
    let (status, value) = call(
        app,
        Method::POST,
        &format!("/_palomar/sessions/{user}/messages"),
        Some(json!({"phone_number_id":PHONE,"text":{"body":"Hello"}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value["data"]["id"].as_str().unwrap().to_owned()
}
async fn typing(app: &Router, id: &str) -> (StatusCode, Value) {
    call(app, Method::POST, SEND, Some(json!({"messaging_product":"whatsapp","status":"read","message_id":id,"typing_indicator":{"type":"text"}}))).await
}
async fn data(app: &Router) -> Value {
    call(app, Method::GET, "/_palomar/state", None).await.1["data"].clone()
}
async fn step(ms: u64) {
    tokio::task::yield_now().await;
    tokio::time::advance(std::time::Duration::from_millis(ms)).await;
    for _ in 0..4 {
        tokio::task::yield_now().await;
    }
}
async fn send(app: &Router) -> String {
    let (status, value) = call(
        app,
        Method::POST,
        SEND,
        Some(json!({"messaging_product":"whatsapp","to":USER,"text":{"body":"Reply"}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value["messages"][0]["id"].as_str().unwrap().to_owned()
}
#[tokio::test(start_paused = true)]
async fn typing_marks_only_its_conversation_read_refreshes_and_expires() {
    let (app, state) = application(&[]);
    let first = inbound(&app, USER).await;
    let other = inbound(&app, "15551230002").await;
    assert_eq!(
        typing(&app, &first).await,
        (StatusCode::OK, json!({"success":true}))
    );
    let snapshot = data(&app).await;
    assert_eq!(snapshot["messages"][0]["status"], "read");
    assert_eq!(snapshot["messages"][1]["id"], other);
    assert_eq!(snapshot["messages"][1]["status"], "delivered");
    assert_eq!(
        snapshot["typing"],
        json!([{"phone_number_id":PHONE,"wa_id":USER}])
    );
    step(24000).await;
    typing(&app, &first).await;
    step(1000).await;
    assert_eq!(data(&app).await["typing"].as_array().unwrap().len(), 1);
    step(24000).await;
    assert!(data(&app).await.get("typing").is_none());
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test(start_paused = true)]
async fn invalid_typing_does_not_mark_a_message_read_or_create_activity() {
    let (app, _) = application(&[]);
    let id = inbound(&app, USER).await;
    for indicator in [
        json!({"type":"audio"}),
        json!({}),
        json!({"type":"text","unknown":true}),
        json!(false),
    ] {
        let result = call(&app, Method::POST, SEND, Some(json!({"messaging_product":"whatsapp","status":"read","message_id":id,"typing_indicator":indicator}))).await;
        assert_eq!(result.0, StatusCode::BAD_REQUEST);
    }
    assert_eq!(data(&app).await["messages"][0]["status"], "delivered");
    assert!(data(&app).await.get("typing").is_none());
    assert_eq!(typing(&app, "unknown").await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(&app, Method::POST, SEND, Some(json!({"messaging_product":"whatsapp","to":USER,"text":{"body":"Bad"},"typing_indicator":{"type":"text"}}))).await.0, StatusCode::BAD_REQUEST);
}
#[tokio::test(start_paused = true)]
async fn a_reply_clears_typing_when_accepted_and_default_delivery_stays_unread() {
    let (app, state) = application(&["--sent-delay-ms", "0", "--delivered-delay-ms", "0"]);
    let id = inbound(&app, USER).await;
    typing(&app, &id).await;
    let reply = send(&app).await;
    assert!(data(&app).await.get("typing").is_none());
    step(30000).await;
    let messages = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1;
    assert_eq!(
        messages["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == reply)
            .unwrap()["status"],
        "delivered"
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test(start_paused = true)]
async fn a_reply_that_is_never_delivered_still_clears_typing() {
    let (app, state) = application(&["--delivered-delay-ms", "60000"]);
    let id = inbound(&app, USER).await;
    typing(&app, &id).await;
    call(
        &app,
        Method::PATCH,
        &format!("/_palomar/sessions/{USER}"),
        Some(json!({"online":false})),
    )
    .await;
    let reply = send(&app).await;
    assert!(data(&app).await.get("typing").is_none());
    step(30000).await;
    let snapshot = data(&app).await;
    let status = snapshot["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == reply)
        .unwrap()["status"]
        .clone();
    assert_eq!(status, "sent");
    assert!(snapshot.get("typing").is_none());
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test(start_paused = true)]
async fn automatic_reads_wait_for_delivery_and_online_state_and_do_not_duplicate_manual_reads() {
    let (app, state) = application(&[
        "--auto-read",
        "--auto-read-delay-ms",
        "1000",
        "--sent-delay-ms",
        "0",
        "--delivered-delay-ms",
        "0",
    ]);
    let id = send(&app).await;
    step(1).await;
    assert_eq!(data(&app).await["messages"][0]["status"], "delivered");
    call(
        &app,
        Method::PATCH,
        &format!("/_palomar/sessions/{USER}"),
        Some(json!({"online":false})),
    )
    .await;
    step(2000).await;
    assert_eq!(data(&app).await["messages"][0]["status"], "delivered");
    call(
        &app,
        Method::PATCH,
        &format!("/_palomar/sessions/{USER}"),
        Some(json!({"online":true})),
    )
    .await;
    step(1).await;
    assert_eq!(data(&app).await["messages"][0]["status"], "read");
    call(
        &app,
        Method::POST,
        &format!("/_palomar/sessions/{USER}/read"),
        Some(json!({"phone_number_id":PHONE})),
    )
    .await;
    step(2000).await;
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
    let statuses: Vec<_> = hooks["data"].as_array().unwrap().iter().map(|hook| serde_json::from_str::<Value>(hook["body"].as_str().unwrap()).unwrap()["entry"][0]["changes"][0]["value"]["statuses"][0].clone()).filter(|s| s["id"] == id).map(|s| s["status"].as_str().unwrap().to_owned()).collect();
    assert_eq!(statuses, ["sent", "delivered", "read"]);
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test(start_paused = true)]
async fn reset_and_restart_drop_typing_and_pending_automatic_reads() {
    let (app, state) = application(&[
        "--auto-read",
        "--sent-delay-ms",
        "0",
        "--delivered-delay-ms",
        "0",
    ]);
    let id = inbound(&app, USER).await;
    typing(&app, &id).await;
    send(&app).await;
    step(1).await;
    // Start typing again after the reply cleared it, then checkpoint active activity.
    typing(&app, &id).await;
    let path = std::env::temp_dir().join(format!("palomar-activity-{}.json", std::process::id()));
    state.save_checkpoint(&path).unwrap();
    let (_, restored) = application(&[]);
    restored.restore_checkpoint(&path).unwrap();
    let restored_app = router(restored.clone());
    assert!(data(&restored_app).await.get("typing").is_none());
    step(2000).await;
    assert_eq!(
        data(&restored_app).await["messages"][1]["status"],
        "delivered"
    );
    call(&app, Method::POST, "/_palomar/reset", None).await;
    step(30000).await;
    assert!(data(&app).await.get("typing").is_none());
    assert_eq!(data(&app).await["messages"], json!([]));
    state.shutdown();
    state.wait_for_shutdown().await;
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(path.with_extension("json.media")).unwrap();
}

#[tokio::test(start_paused = true)]
async fn typing_requires_write_access_and_the_inbound_messages_owning_phone() {
    let (app, state) = application(&[]);
    let message = inbound(&app, USER).await;
    let (_, created) = call(
        &app,
        Method::POST,
        "/_palomar/phone_numbers",
        Some(json!({"display_phone_number":"+15550100002","verified_name":"Other"})),
    )
    .await;
    let phone = created["data"]["id"].as_str().unwrap();
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v26.0/{phone}/register"),
            Some(json!({"messaging_product":"whatsapp","pin":"123456"}))
        )
        .await
        .0,
        StatusCode::OK
    );
    let payload = json!({"messaging_product":"whatsapp","status":"read","message_id":message,"typing_indicator":{"type":"text"}});
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v26.0/{phone}/messages"),
            Some(payload.clone())
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let (_, issued) = call(
        &app,
        Method::POST,
        "/_palomar/credentials",
        Some(json!({"name":"Reader","waba_id":"1000000000000101","access":"read_only"})),
    )
    .await;
    let request = Request::builder()
        .method(Method::POST)
        .uri(SEND)
        .header("host", "localhost:4590")
        .header(
            "authorization",
            format!("Bearer {}", issued["access_token"].as_str().unwrap()),
        )
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(request).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(data(&app).await["messages"][0]["status"], "delivered");
    assert!(data(&app).await.get("typing").is_none());
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test(start_paused = true)]
async fn manual_reads_cancel_pending_automatic_reads_without_duplicate_webhooks() {
    let (app, state) = application(&[
        "--auto-read",
        "--sent-delay-ms",
        "0",
        "--delivered-delay-ms",
        "0",
    ]);
    send(&app).await;
    step(1).await;
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/_palomar/sessions/{USER}/read"),
            Some(json!({"phone_number_id":PHONE}))
        )
        .await
        .0,
        StatusCode::OK
    );
    let before = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
    step(2000).await;
    assert_eq!(
        call(&app, Method::GET, "/_palomar/webhooks", None).await.1,
        before
    );
    assert_eq!(data(&app).await["messages"][0]["status"], "read");
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn typing_for_blocked_or_deleted_users_still_marks_the_message_read() {
    let (app, state) = application(&[]);
    let blocked = inbound(&app, USER).await;
    let deleted = inbound(&app, USER).await;
    let status = |data: &Value, id: &str| {
        data["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|message| message["id"] == id)
            .unwrap()["status"]
            .clone()
    };
    let body = json!({"messaging_product":"whatsapp","block_users":[{"user":USER}]});
    let path = format!("/v26.0/{PHONE}/block_users");
    call(&app, Method::POST, &path, Some(body.clone())).await;
    assert_eq!(
        typing(&app, &blocked).await,
        (StatusCode::OK, json!({"success": true}))
    );
    let after = data(&app).await;
    assert_eq!(status(&after, &blocked), "read");
    assert_eq!(status(&after, &deleted), "delivered");
    assert!(after.get("typing").is_none());

    call(&app, Method::DELETE, &path, Some(body)).await;
    call(
        &app,
        Method::DELETE,
        &format!("/_palomar/sessions/{USER}"),
        None,
    )
    .await;
    assert_eq!(
        typing(&app, &deleted).await,
        (StatusCode::OK, json!({"success": true}))
    );
    let after = data(&app).await;
    assert_eq!(status(&after, &deleted), "read");
    assert!(after.get("typing").is_none());
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test(start_paused = true)]
async fn blocking_and_deleting_users_clear_typing_activity() {
    let (app, state) = application(&[]);
    let id = inbound(&app, USER).await;
    typing(&app, &id).await;
    let body = json!({"messaging_product":"whatsapp","block_users":[{"user":USER}]});
    let path = format!("/v26.0/{PHONE}/block_users");
    assert_eq!(
        call(&app, Method::POST, &path, Some(body.clone())).await.0,
        StatusCode::OK
    );
    assert!(data(&app).await.get("typing").is_none());
    call(&app, Method::DELETE, &path, Some(body)).await;
    assert_eq!(typing(&app, &id).await.0, StatusCode::OK);
    call(
        &app,
        Method::DELETE,
        &format!("/_palomar/sessions/{USER}"),
        None,
    )
    .await;
    assert!(data(&app).await.get("typing").is_none());
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test(start_paused = true)]
async fn recreating_a_user_does_not_revive_their_old_automatic_reads() {
    let (app, state) = application(&[
        "--auto-read",
        "--sent-delay-ms",
        "0",
        "--delivered-delay-ms",
        "0",
    ]);
    send(&app).await;
    step(1).await;
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("/_palomar/sessions/{USER}"),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    call(
        &app,
        Method::POST,
        "/_palomar/sessions",
        Some(json!({"wa_id":USER,"name":"Recreated"})),
    )
    .await;
    step(2000).await;
    assert_eq!(data(&app).await["messages"][0]["status"], "delivered");
    state.shutdown();
    state.wait_for_shutdown().await;
}
