//! Exercise the complete message lifecycle with paused timers and an isolated wall clock.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use tower::ServiceExt;

const PHONE: &str = "1000000000000201";
const USER: &str = "15551230001";
// FNV-1a of the seeded business ID and USER, computed independently of the server.
const USER_ID: &str = "US.01002758161833993199";
const SEND: &str = "/v26.0/1000000000000201/messages";
const INBOUND: &str = "/_palomar/sessions/15551230001/messages";
const READ: &str = "/_palomar/sessions/15551230001/read";

#[derive(Debug)]
struct TestClock(AtomicU64);
impl Clock for TestClock {
    fn now_seconds(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

fn application(args: &[&str]) -> (Router, AppState, Arc<TestClock>) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(std::iter::once("palomar").chain(args.iter().copied()));
    let config = Config::from_arg_matches(&matches)
        .unwrap()
        .with_app_secret("fixture-secret".into())
        .unwrap();
    let clock = Arc::new(TestClock(AtomicU64::new(1_700_000_000)));
    let state = AppState::with_clock(config, clock.clone());
    (router(state.clone()), state, clock)
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(method)
        .uri(uri)
        .header("authorization", "Bearer test")
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn text(to: &str) -> Value {
    json!({"messaging_product": "whatsapp", "to": to, "type": "text", "text": {"body": "Hello from the business"}})
}

async fn tick(milliseconds: u64) {
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(milliseconds)).await;
    tokio::task::yield_now().await;
}

async fn messages(app: &Router) -> Value {
    call(app, Method::GET, "/_palomar/conversations", None)
        .await
        .1["data"]
        .clone()
}
async fn webhooks(app: &Router) -> Value {
    call(app, Method::GET, "/_palomar/webhooks", None).await.1["data"].clone()
}
fn payload(webhook: &Value) -> Value {
    serde_json::from_str(webhook["body"].as_str().unwrap()).unwrap()
}
fn webhook_value(webhook: &Value) -> Value {
    payload(webhook)["entry"][0]["changes"][0]["value"].clone()
}

#[tokio::test(start_paused = true)]
async fn text_is_accepted_then_sent_delivered_and_read_with_exact_status_payloads() {
    let (app, state, _) = application(&[]);
    let mut request = text("+15551230001");
    request["biz_opaque_callback_data"] = json!("request-123");
    let (status, response) = call(&app, Method::POST, SEND, Some(request)).await;
    assert_eq!(status, StatusCode::OK);
    let id = response["messages"][0]["id"].as_str().unwrap();
    assert_eq!(
        response,
        json!({"messaging_product":"whatsapp","contacts":[{"input":"+15551230001","wa_id":USER}],"messages":[{"id":id}]})
    );
    assert_eq!(messages(&app).await[0]["status"], "accepted");
    assert!(webhooks(&app).await.as_array().unwrap().is_empty());
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "sent");
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "delivered");
    let (_, read) = call(&app, Method::POST, READ, None).await;
    assert_eq!(read, json!({"success":true,"read":1}));
    assert_eq!(messages(&app).await[0]["status"], "read");
    let recorded = webhooks(&app).await;
    for (index, status) in ["sent", "delivered", "read"].into_iter().enumerate() {
        let mut expected = json!({"id":id,"recipient_id":USER,"recipient_user_id":USER_ID,"status":status,"timestamp":"1700000000","biz_opaque_callback_data":"request-123"});
        // Meta prices on sent and one of delivered/read; free-form text is service.
        if status != "read" {
            expected["pricing"] = json!({"billable":false,"pricing_model":"PMP","type":"free_customer_service","category":"service"});
        }
        assert_eq!(
            webhook_value(&recorded[index]),
            json!({
                "messaging_product":"whatsapp", "metadata":{"display_phone_number":"15550100001","phone_number_id":PHONE},
                "contacts":[{"profile":{"name":"Ana"},"wa_id":USER,"user_id":USER_ID}],
                "statuses":[expected]
            })
        );
        assert_eq!(recorded[index]["status"], "no_endpoint");
    }
    call(&app, Method::POST, READ, None).await;
    assert_eq!(webhooks(&app).await.as_array().unwrap().len(), 3);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn offline_delivery_waits_for_online_and_does_not_duplicate_receipts() {
    let (app, state, _) = application(&[]);
    let path = format!("/_palomar/sessions/{USER}");
    call(&app, Method::PATCH, &path, Some(json!({"online":false}))).await;
    call(&app, Method::POST, SEND, Some(text(USER))).await;
    tick(100).await;
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "sent");
    assert_eq!(
        call(&app, Method::POST, READ, None).await.0,
        StatusCode::BAD_REQUEST
    );
    call(&app, Method::PATCH, &path, Some(json!({"online":true}))).await;
    assert_eq!(messages(&app).await[0]["status"], "delivered");
    call(&app, Method::PATCH, &path, Some(json!({"online":true}))).await;
    assert_eq!(webhooks(&app).await.as_array().unwrap().len(), 2);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn reconnecting_before_delivery_is_due_does_not_bypass_the_delay() {
    let (app, state, _) = application(&[]);
    let path = format!("/_palomar/sessions/{USER}");
    call(&app, Method::PATCH, &path, Some(json!({"online":false}))).await;
    call(&app, Method::POST, SEND, Some(text(USER))).await;
    tick(100).await;
    call(&app, Method::PATCH, &path, Some(json!({"online":true}))).await;
    assert_eq!(messages(&app).await[0]["status"], "sent");
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "delivered");
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn inbound_payload_and_signature_match_an_independent_utf8_fixture() {
    let (app, _, _) = application(&[]);
    let (status, incoming) = call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"type":"text","text":{"body":"Hola 🕊️\n\"Palomar\""}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(incoming["data"]["direction"], "inbound");
    let recorded = webhooks(&app).await;
    assert_eq!(
        recorded[0]["body"].as_str().unwrap(),
        include_str!("fixtures/inbound-text-body.json").trim_end()
    );
    assert_eq!(
        recorded[0]["headers"]["X-Hub-Signature-256"]
            .as_str()
            .unwrap(),
        include_str!("fixtures/inbound-text-signature.txt").trim()
    );
    assert_eq!(recorded[0]["headers"]["User-Agent"], "facebookexternalua");
    assert!(!recorded.to_string().contains("fixture-secret"));
    let (status, _) = call(&app, Method::POST, SEND, Some(json!({"messaging_product":"whatsapp","status":"read","message_id":incoming["data"]["id"]}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(messages(&app).await[0]["status"], "read");
    assert_eq!(webhooks(&app).await.as_array().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn unknown_users_are_auto_created_or_fail_asynchronously_when_disabled() {
    let (app, state, _) = application(&[]);
    call(&app, Method::POST, SEND, Some(text("15551239999"))).await;
    let (_, snapshot) = call(&app, Method::GET, "/_palomar/state", None).await;
    assert_eq!(snapshot["data"]["sessions"]["15551239999"]["online"], true);
    state.shutdown();
    state.wait_for_shutdown().await;
    let (app, state, _) = application(&["--no-auto-create-sessions"]);
    assert_eq!(
        call(&app, Method::POST, SEND, Some(text("15551239999")))
            .await
            .0,
        StatusCode::OK
    );
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "failed");
    let recorded = webhooks(&app).await;
    assert_eq!(
        webhook_value(&recorded[0])["statuses"][0]["errors"][0]["code"],
        131_026
    );
    tick(1000).await;
    assert_eq!(messages(&app).await[0]["status"], "failed");
    assert_eq!(webhooks(&app).await.as_array().unwrap().len(), 1);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn inbound_text_opens_the_window_and_its_exact_24_hour_boundary_expires() {
    let (app, state, clock) = application(&["--enforce-window"]);
    call(&app, Method::POST, SEND, Some(text(USER))).await;
    tick(100).await;
    assert_eq!(messages(&app).await[0]["error"]["code"], 131_047);
    call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"text":{"body":"Hi"}})),
    )
    .await;
    call(&app, Method::POST, SEND, Some(text(USER))).await;
    tick(100).await;
    tick(100).await;
    assert_eq!(messages(&app).await[2]["status"], "delivered");
    clock
        .0
        .store(1_700_000_000 + 24 * 60 * 60, Ordering::Relaxed);
    call(&app, Method::POST, SEND, Some(text(USER))).await;
    tick(100).await;
    assert_eq!(messages(&app).await[3]["error"]["code"], 131_047);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn reset_cancels_old_workers_and_does_not_reuse_message_ids() {
    let (app, state, _) = application(&[]);
    let (_, first) = call(&app, Method::POST, SEND, Some(text(USER))).await;
    call(&app, Method::POST, "/_palomar/reset", None).await;
    let (_, second) = call(&app, Method::POST, SEND, Some(text(USER))).await;
    assert_ne!(first["messages"][0]["id"], second["messages"][0]["id"]);
    tick(100).await;
    tick(100).await;
    let list = messages(&app).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["status"], "delivered");
    assert_eq!(webhooks(&app).await.as_array().unwrap().len(), 2);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn shutdown_cancels_pending_work_and_refuses_new_message_actions() {
    let (app, state, _) = application(&["--sent-delay-ms", "60000"]);
    call(&app, Method::POST, SEND, Some(text(USER))).await;
    state.shutdown();
    state.wait_for_shutdown().await;
    tick(60_000).await;
    assert_eq!(messages(&app).await[0]["status"], "accepted");
    assert!(webhooks(&app).await.as_array().unwrap().is_empty());
    assert_eq!(
        call(&app, Method::POST, SEND, Some(text(USER))).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test(start_paused = true)]
async fn invalid_text_and_cross_conversation_context_fail_before_mutating_state() {
    let (app, _, _) = application(&[]);
    for bad in [
        json!({}),
        json!({"messaging_product":"sms","to":USER,"text":{"body":"hello"}}),
        json!({"messaging_product":"whatsapp","to":"not-a-number","text":{"body":"hello"}}),
        json!({"messaging_product":"whatsapp","to":USER,"type":"image","image":{"id":"1"}}),
        json!({"messaging_product":"whatsapp","to":USER,"text":{"body":" "}}),
        json!({"messaging_product":"whatsapp","to":USER,"text":{"body":"x".repeat(4097)}}),
    ] {
        assert_eq!(
            call(&app, Method::POST, SEND, Some(bad)).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert!(messages(&app).await.as_array().unwrap().is_empty());
    let (_, incoming) = call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"text":{"body":"Hi"}})),
    )
    .await;
    let mut wrong = text("15551230002");
    wrong["context"] = json!({"message_id":incoming["data"]["id"]});
    assert_eq!(
        call(&app, Method::POST, SEND, Some(wrong)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(messages(&app).await.as_array().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn pending_work_is_bounded_and_capacity_recovers_after_reset() {
    let (app, state, _) = application(&["--sent-delay-ms", "60000"]);
    for _ in 0..256 {
        assert_eq!(
            call(&app, Method::POST, SEND, Some(text(USER))).await.0,
            StatusCode::OK
        );
    }
    assert_eq!(
        call(&app, Method::POST, SEND, Some(text(USER))).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    call(&app, Method::POST, "/_palomar/reset", None).await;
    tokio::task::yield_now().await;
    assert_eq!(
        call(&app, Method::POST, SEND, Some(text(USER))).await.0,
        StatusCode::OK
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn urlencoded_text_and_reply_context_preserve_the_conversation() {
    let (app, state, _) = application(&[]);
    let encoded = serde_urlencoded::to_string([
        ("messaging_product", "whatsapp"),
        ("to", USER),
        ("type", "text"),
        ("text", "{\"body\":\"Form message 🕊️\"}"),
    ])
    .unwrap();
    let response = app
        .clone()
        .oneshot(
            Request::post(SEND)
                .header("host", "localhost:4590")
                .header("authorization", "Bearer test")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(encoded))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let id = messages(&app).await[0]["id"].clone();
    tick(100).await;
    tick(100).await;
    let (_, incoming) = call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"text":{"body":"Reply"},"context":{"message_id":id}})),
    )
    .await;
    let recorded = webhooks(&app).await;
    assert_eq!(
        webhook_value(&recorded[2])["messages"][0]["context"],
        json!({"from":"15550100001","id":id})
    );
    assert_eq!(incoming["data"]["reply_to"], id);
    assert_eq!(messages(&app).await[0]["body"], "Form message 🕊️");
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn business_read_marks_only_earlier_inbound_messages_in_that_conversation() {
    let (app, _, _) = application(&[]);
    let other = "/_palomar/sessions/15551230002/messages";
    call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"text":{"body":"Ana first"}})),
    )
    .await;
    call(
        &app,
        Method::POST,
        other,
        Some(json!({"text":{"body":"Ben"}})),
    )
    .await;
    let (_, middle) = call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"text":{"body":"Ana second"}})),
    )
    .await;
    call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"text":{"body":"Ana third"}})),
    )
    .await;
    let (_, response) = call(&app, Method::POST, SEND, Some(json!({"messaging_product":"whatsapp","status":"read","message_id":middle["data"]["id"]}))).await;
    assert_eq!(response, json!({"success":true}));
    let list = messages(&app).await;
    assert_eq!(list[0]["status"], "read");
    assert_eq!(list[1]["status"], "delivered");
    assert_eq!(list[2]["status"], "read");
    assert_eq!(list[3]["status"], "delivered");
    assert_eq!(webhooks(&app).await.as_array().unwrap().len(), 4);
}

#[tokio::test(start_paused = true)]
async fn full_history_drops_the_oldest_settled_message_instead_of_rejecting_sends() {
    let (app, _, _) = application(&[]);
    // A message to an offline user stays pending and must survive eviction.
    call(
        &app,
        Method::PATCH,
        "/_palomar/sessions/15551230002",
        Some(json!({"online":false})),
    )
    .await;
    let (status, pending) = call(&app, Method::POST, SEND, Some(json!({"messaging_product":"whatsapp","to":"15551230002","type":"text","text":{"body":"Held"}}))).await;
    assert_eq!(status, StatusCode::OK);
    let pending = pending["messages"][0]["id"].clone();
    let mut first = Value::Null;
    for index in 0..1024 {
        let (status, body) = call(
            &app,
            Method::POST,
            INBOUND,
            Some(json!({"text":{"body":"History"}})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "inbound {index}");
        if index == 0 {
            first = body["data"]["id"].clone();
        }
    }
    let history = messages(&app).await;
    let history = history.as_array().unwrap();
    assert_eq!(history.len(), 1024);
    assert_eq!(history[0]["id"], pending);
    assert!(["accepted", "sent"].contains(&history[0]["status"].as_str().unwrap()));
    assert!(history.iter().all(|message| message["id"] != first));
    let journal = webhooks(&app).await;
    assert_eq!(journal.as_array().unwrap().len(), 256);
    assert_eq!(
        webhook_value(&journal[0])["messages"][0]["id"],
        history[768]["id"]
    );
    call(&app, Method::POST, "/_palomar/reset", None).await;
    assert!(messages(&app).await.as_array().unwrap().is_empty());
    assert!(webhooks(&app).await.as_array().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn full_history_preserves_incoming_and_pending_reaction_targets_until_settled() {
    let (app, state, _) = application(&[]);
    let mut target = Value::Null;
    let mut next_oldest = Value::Null;
    for index in 0..1024 {
        let (status, body) = call(
            &app,
            Method::POST,
            INBOUND,
            Some(json!({"text":{"body":"History"}})),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        match index {
            0 => target = body["data"]["id"].clone(),
            1 => next_oldest = body["data"]["id"].clone(),
            _ => {}
        }
    }
    let (status, response) = call(&app, Method::POST, SEND, Some(json!({"messaging_product":"whatsapp","to":USER,"type":"reaction","reaction":{"message_id":target,"emoji":"👍"}}))).await;
    assert_eq!(status, StatusCode::OK);
    let history = messages(&app).await;
    assert!(
        history
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == target)
    );
    assert!(
        history
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["id"] != next_oldest)
    );
    // A subsequent inbound message must also respect an accepted reaction's pin.
    call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"text":{"body":"While accepted"}})),
    )
    .await;
    tick(100).await;
    call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"text":{"body":"While sent"}})),
    )
    .await;
    tick(100).await;
    let history = messages(&app).await;
    let history = history.as_array().unwrap();
    assert_eq!(history.len(), 1024);
    assert!(history.iter().any(|item| item["id"] == target));
    let reaction = history
        .iter()
        .find(|item| item["id"] == response["messages"][0]["id"])
        .unwrap();
    assert_eq!(reaction["status"], "delivered");
    // Settled reactions no longer pin their targets forever.
    call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"text":{"body":"After delivery"}})),
    )
    .await;
    assert!(
        messages(&app)
            .await
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["id"] != target)
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn null_object_parameters_are_treated_as_omitted() {
    let (app, state, _) = application(&[]);
    let mut body = text(USER);
    body["context"] = Value::Null;
    let (status, sent) = call(&app, Method::POST, SEND, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    let mut body = text(USER);
    body["context"] = json!("not-an-object");
    assert_eq!(
        call(&app, Method::POST, SEND, Some(body)).await.0,
        StatusCode::BAD_REQUEST
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn direct_send_category_follows_metas_documented_errors_without_sending() {
    let (app, state, _) = application(&[]);
    for category in ["marketing", "promotional"] {
        let mut body = text(USER);
        body["category"] = json!(category);
        let (status, mut error) = call(&app, Method::POST, SEND, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        error["error"]["fbtrace_id"] = json!("<FBTRACE_ID>");
        assert_eq!(
            error,
            json!({"error": {
                "message": format!("(#100) Param category must be one of {{AUTHENTICATION, SERVICE, UTILITY}} - got \"{category}\"."),
                "type": "OAuthException",
                "code": 100,
                "fbtrace_id": "<FBTRACE_ID>"
            }})
        );
    }
    // No emulated account is eligible for Direct Send.
    for category in ["utility", "authentication", "UTILITY"] {
        let mut body = text(USER);
        body["category"] = json!(category);
        let (status, mut error) = call(&app, Method::POST, SEND, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        error["error"]["fbtrace_id"] = json!("<FBTRACE_ID>");
        assert_eq!(
            error,
            json!({"error": {
                "message": "(#100) Invalid parameter",
                "type": "OAuthException",
                "code": 100,
                "error_data": {
                    "messaging_product": "whatsapp",
                    "details": "Parameter Invalid: The 'category' value requires Direct Send, which isn't enabled for this account. Use an approved message template instead."
                },
                "fbtrace_id": "<FBTRACE_ID>"
            }})
        );
    }
    let mut body = text(USER);
    body["category"] = json!(7);
    assert_eq!(
        call(&app, Method::POST, SEND, Some(body)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert!(
        messages(&app).await.as_array().unwrap().is_empty(),
        "refused sends store no message"
    );
    assert_eq!(webhooks(&app).await, json!([]));
    // An omitted category and `service` are ordinary sends.
    for category in ["service", "SERVICE"] {
        let mut body = text(USER);
        body["category"] = json!(category);
        let (status, sent) = call(&app, Method::POST, SEND, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{sent}");
    }
    state.shutdown();
    state.wait_for_shutdown().await;
}
