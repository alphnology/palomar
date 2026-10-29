//! Reactions preserve exact payloads and fail invalid/expired targets without crossing conversations.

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
struct TestClock(std::sync::atomic::AtomicU64);
impl Clock for TestClock {
    fn now_seconds(&self) -> u64 {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
}
fn application(args: &[&str]) -> (Router, AppState, Arc<TestClock>) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(std::iter::once("palomar").chain(args.iter().copied()));
    let clock = Arc::new(TestClock(std::sync::atomic::AtomicU64::new(1_700_000_000)));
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

const SEND: &str = "/v26.0/1000000000000201/messages";
const INBOUND: &str = "/_emulator/sessions/15551230001/messages";
async fn tick() {
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
}
async fn target(app: &Router) -> String {
    let result = call(app, Method::POST, SEND, Some(json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":"React to this"}}))).await;
    assert_eq!(result.0, StatusCode::OK);
    tick().await;
    tick().await;
    result.1["messages"][0]["id"].as_str().unwrap().into()
}
fn payload(id: &str, emoji: &str) -> Value {
    json!({"messaging_product":"whatsapp","to":"15551230001","type":"reaction","reaction":{"message_id":id,"emoji":emoji}})
}
async fn history(app: &Router) -> Value {
    call(app, Method::GET, "/_emulator/conversations", None)
        .await
        .1["data"]
        .clone()
}

#[tokio::test(start_paused = true)]
async fn reactions_replace_and_remove_without_rewriting_the_target_and_emit_exact_webhooks() {
    let (app, _, _) = application(&[]);
    let id = target(&app).await;
    let before = history(&app).await[0].clone();
    for emoji in ["👍🏽", "👩‍👩‍👧‍👦", ""] {
        let (status, received) = call(&app, Method::POST, INBOUND, Some(payload(&id, emoji))).await;
        assert_eq!(status, StatusCode::OK, "{received}");
        assert_eq!(
            received["data"]["rich"],
            json!({"type":"reaction","data":{"message_id":id,"emoji":emoji}})
        );
        assert!(received["data"]["reply_to"].is_null());
        let hooks = call(&app, Method::GET, "/_emulator/webhooks", None).await.1;
        let hook = hooks["data"].as_array().unwrap().last().unwrap();
        let body: Value = serde_json::from_str(hook["body"].as_str().unwrap()).unwrap();
        let message = &body["entry"][0]["changes"][0]["value"]["messages"][0];
        assert_eq!(message["type"], "reaction");
        assert_eq!(message["reaction"], json!({"message_id":id,"emoji":emoji}));
        assert!(message.get("text").is_none());
        assert!(message.get("context").is_none());
        if emoji == "👍🏽" {
            assert_eq!(
                hook["body"],
                include_str!("fixtures/inbound-reaction-body.json")
            );
            assert_eq!(
                hook["headers"]["X-Hub-Signature-256"],
                include_str!("fixtures/inbound-reaction-signature.txt")
            );
        }
    }
    assert_eq!(history(&app).await[0], before);
    for emoji in ["❤️", ""] {
        assert_eq!(
            call(&app, Method::POST, SEND, Some(payload(&id, emoji)))
                .await
                .0,
            StatusCode::OK
        );
        tick().await;
        tick().await;
    }
    assert_eq!(
        history(&app).await.as_array().unwrap().last().unwrap()["status"],
        "delivered"
    );
}

#[tokio::test(start_paused = true)]
async fn invalid_target_ownership_and_reaction_targets_fail_at_the_correct_stage() {
    let (app, _, _) = application(&[]);
    let id = target(&app).await;
    let received = call(&app, Method::POST, INBOUND, Some(payload(&id, "👍")))
        .await
        .1;
    let reaction_id = received["data"]["id"].as_str().unwrap();
    for invalid in ["missing", reaction_id] {
        assert_eq!(
            call(&app, Method::POST, INBOUND, Some(payload(invalid, "👍")))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            call(&app, Method::POST, SEND, Some(payload(invalid, "👍")))
                .await
                .0,
            StatusCode::OK
        );
        tick().await;
        assert_eq!(
            history(&app).await.as_array().unwrap().last().unwrap()["error"]["code"],
            131_009
        );
    }
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/_emulator/sessions/15551230002/messages",
            Some(payload(&id, "👍"))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let mut other = payload(&id, "👍");
    other["to"] = json!("15551230002");
    assert_eq!(
        call(&app, Method::POST, SEND, Some(other)).await.0,
        StatusCode::OK
    );
    tick().await;
    assert_eq!(
        history(&app).await.as_array().unwrap().last().unwrap()["error"]["code"],
        131_009
    );
    let created = call(
        &app,
        Method::POST,
        "/_emulator/phone_numbers",
        Some(json!({"display_phone_number":"15559990000","verified_name":"Other"})),
    )
    .await
    .1;
    let phone = created["data"]["id"].as_str().unwrap();
    call(
        &app,
        Method::POST,
        &format!("/v26.0/{phone}/register"),
        Some(json!({"messaging_product":"whatsapp","pin":"123456"})),
    )
    .await;
    let mut cross = payload(&id, "👍");
    cross["phone_number_id"] = json!(phone);
    assert_eq!(
        call(&app, Method::POST, INBOUND, Some(cross)).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(start_paused = true)]
async fn target_age_is_inclusive_at_thirty_days_and_rechecked_for_offline_delivery() {
    let (app, _, clock) = application(&[]);
    let id = target(&app).await;
    clock.0.store(
        1_700_000_000 + 30 * 86400,
        std::sync::atomic::Ordering::Relaxed,
    );
    assert_eq!(
        call(&app, Method::POST, INBOUND, Some(payload(&id, "🇲🇽")))
            .await
            .0,
        StatusCode::OK
    );
    call(
        &app,
        Method::PATCH,
        "/_emulator/sessions/15551230001",
        Some(json!({"online":false})),
    )
    .await;
    assert_eq!(
        call(&app, Method::POST, SEND, Some(payload(&id, "❤️")))
            .await
            .0,
        StatusCode::OK
    );
    tick().await;
    tick().await;
    assert_eq!(history(&app).await[2]["status"], "sent");
    clock.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    call(
        &app,
        Method::PATCH,
        "/_emulator/sessions/15551230001",
        Some(json!({"online":true})),
    )
    .await;
    assert_eq!(history(&app).await[2]["error"]["code"], 131_009);
    assert_eq!(
        call(&app, Method::POST, INBOUND, Some(payload(&id, "👍")))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(start_paused = true)]
async fn malformed_reactions_fail_without_consuming_fault_rules_or_mutating_history() {
    let (app, _, _) = application(&[]);
    let id = target(&app).await;
    call(
        &app,
        Method::POST,
        "/_emulator/faults",
        Some(json!({"message_type":"reaction","mode":"sync","code":131_049})),
    )
    .await;
    for reaction in [
        json!({"message_id":id}),
        json!({"message_id":id,"emoji":"👍👍"}),
        json!({"message_id":id,"emoji":" "}),
        json!({"message_id":id,"emoji":42}),
        json!({"message_id":id,"emoji":"👍","extra":true}),
        json!({"message_id":"","emoji":"👍"}),
        json!({"message_id":id,"emoji":"x".repeat(129)}),
    ] {
        let mut input = payload(&id, "👍");
        input["reaction"] = reaction;
        assert_eq!(
            call(&app, Method::POST, SEND, Some(input)).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    let mut input = payload(&id, "👍");
    input["context"] = json!({"message_id":id});
    assert_eq!(
        call(&app, Method::POST, SEND, Some(input)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(history(&app).await.as_array().unwrap().len(), 1);
    assert_eq!(
        call(&app, Method::POST, SEND, Some(payload(&id, "👍")))
            .await
            .1["error"]["code"],
        131_049
    );
    assert_eq!(
        call(&app, Method::POST, SEND, Some(payload(&id, "👍")))
            .await
            .0,
        StatusCode::OK
    );
}

#[tokio::test(start_paused = true)]
async fn reaction_controls_enforce_lifecycle_blocking_and_reset_cancels_queued_work() {
    let (app, state, _) = application(&[]);
    let id = target(&app).await;
    call(
        &app,
        Method::PATCH,
        "/_emulator/sessions/15551230001",
        Some(json!({"online":false})),
    )
    .await;
    assert_eq!(
        call(&app, Method::POST, INBOUND, Some(payload(&id, "👍")))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    call(
        &app,
        Method::PATCH,
        "/_emulator/sessions/15551230001",
        Some(json!({"online":true})),
    )
    .await;
    call(
        &app,
        Method::POST,
        "/v26.0/1000000000000201/block_users",
        Some(json!({"messaging_product":"whatsapp","block_users":[{"user":"15551230001"}]})),
    )
    .await;
    let count = call(&app, Method::GET, "/_emulator/webhooks", None).await.1["data"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(
        call(&app, Method::POST, INBOUND, Some(payload(&id, "👍")))
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::GET, "/_emulator/webhooks", None).await.1["data"]
            .as_array()
            .unwrap()
            .len(),
        count
    );
    assert_eq!(
        call(&app, Method::POST, SEND, Some(payload(&id, "👍")))
            .await
            .1["error"]["code"],
        131_026
    );
    call(
        &app,
        Method::POST,
        "/v26.0/1000000000000201/deregister",
        None,
    )
    .await;
    assert_eq!(
        call(&app, Method::POST, INBOUND, Some(payload(&id, "👍")))
            .await
            .1["error"]["code"],
        133_010
    );
    call(&app, Method::POST, "/_emulator/reset", None).await;
    let id = target(&app).await;
    call(&app, Method::POST, SEND, Some(payload(&id, "👍"))).await;
    call(&app, Method::POST, "/_emulator/reset", None).await;
    tick().await;
    tick().await;
    assert_eq!(history(&app).await, json!([]));
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test]
async fn quoted_replies_to_user_messages_identify_the_original_user_in_webhook_context() {
    let (app, _, _) = application(&[]);
    let original = call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"text":{"body":"Original user text"}})),
    )
    .await
    .1;
    let id = original["data"]["id"].as_str().unwrap();
    let received = call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"text":{"body":"Quoted follow-up"},"context":{"message_id":id}})),
    )
    .await;
    assert_eq!(received.0, StatusCode::OK);
    let hooks = call(&app, Method::GET, "/_emulator/webhooks", None).await.1;
    let body: Value = serde_json::from_str(hooks["data"][1]["body"].as_str().unwrap()).unwrap();
    assert_eq!(
        body["entry"][0]["changes"][0]["value"]["messages"][0]["context"],
        json!({"from":"15551230001","id":id})
    );
}
