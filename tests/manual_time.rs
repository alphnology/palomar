//! Manual business time exercises real router/domain transitions without timing sleeps.
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{
    config::Config,
    router,
    state::AppState,
    transport::{Method, TransportFuture, TransportRequest, TransportResponse, WebhookTransport},
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use tower::ServiceExt;
#[derive(Debug, Default)]
struct Receiver {
    requests: Mutex<Vec<TransportRequest>>,
    failed: AtomicUsize,
}
impl WebhookTransport for Receiver {
    fn execute(&self, request: TransportRequest) -> TransportFuture {
        let response = if request.method == Method::Get {
            TransportResponse {
                status: 200,
                body: request
                    .url
                    .query_pairs()
                    .find(|(k, _)| k == "hub.challenge")
                    .unwrap()
                    .1
                    .as_bytes()
                    .to_vec(),
            }
        } else {
            TransportResponse {
                status: if self
                    .failed
                    .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
                    .is_ok()
                {
                    503
                } else {
                    200
                },
                body: vec![],
            }
        };
        self.requests.lock().unwrap().push(request);
        Box::pin(async move { Ok(response) })
    }
}
fn application(manual: bool) -> (Router, AppState, Arc<Receiver>) {
    let mut args = vec![
        "palomar",
        "--enforce-window",
        "--sent-delay-ms",
        "1000",
        "--delivered-delay-ms",
        "2000",
        "--auto-read",
        "--auto-read-delay-ms",
        "3000",
        "--template-review-delay-ms",
        "2000",
        "--webhook-retry-delay-ms",
        "1000",
    ];
    if manual {
        args.extend(["--manual-time", "--manual-time-start", "1000"]);
    }
    let matches = Config::command()
        .mut_args(|a| a.env(None::<&str>))
        .get_matches_from(args);
    let receiver = Arc::new(Receiver::default());
    let state = AppState::with_services(
        Config::from_arg_matches(&matches).unwrap(),
        Arc::new(FixedClock),
        receiver.clone(),
    );
    (router(state.clone()), state, receiver)
}
#[derive(Debug)]
struct FixedClock;
impl palomar::clock::Clock for FixedClock {
    fn now_seconds(&self) -> u64 {
        1000
    }
}
async fn call(app: &Router, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("host", "localhost:4590")
                .header("authorization", "Bearer EMULATOR_TOKEN")
                .header("content-type", "application/json")
                .body(if body.is_null() {
                    Body::empty()
                } else {
                    Body::from(body.to_string())
                })
                .unwrap(),
        )
        .await
        .unwrap();
    (
        response.status(),
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
}
async fn ok(app: &Router, method: &str, path: &str, body: Value) -> Value {
    let (s, v) = call(app, method, path, body).await;
    assert_eq!(s, StatusCode::OK, "{path}: {v}");
    v
}
async fn inbound(app: &Router) {
    ok(
        app,
        "POST",
        "/_palomar/sessions/15551230001/messages",
        json!({"text":{"body":"window"}}),
    )
    .await;
}
async fn send(app: &Router) -> Value {
    ok(app,"POST","/v26.0/1000000000000201/messages",json!({"messaging_product":"whatsapp","to":"15551230001","type":"text","text":{"body":"outbound"}})).await
}
async fn advance(app: &Router, millis: u64) -> Value {
    ok(
        app,
        "POST",
        "/_palomar/time/advance",
        json!({"to_ms":millis}),
    )
    .await
}

#[tokio::test]
async fn virtual_status_timestamps_follow_due_order_and_service_windows_expire() {
    let (app, state, _) = application(true);
    inbound(&app).await;
    let accepted = send(&app).await;
    let id = accepted["messages"][0]["id"].as_str().unwrap();
    assert!(advance(&app, 999).await["completed"].as_bool().unwrap());
    let messages = ok(&app, "GET", "/_palomar/conversations", Value::Null).await;
    assert_eq!(messages["data"][1]["status"], "accepted");
    let result = advance(&app, 20000).await;
    assert_eq!(result["elapsed_ms"], 20000);
    assert_eq!(result["completed"], true);
    let hooks = ok(&app, "GET", "/_palomar/webhooks", Value::Null).await;
    let statuses: Vec<_> = hooks["data"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| {
            let body: Value = serde_json::from_str(c["body"].as_str().unwrap()).unwrap();
            body["entry"][0]["changes"][0]["value"]["statuses"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .filter(|s| s["id"] == id)
        .map(|s| {
            (
                s["status"].as_str().unwrap().to_owned(),
                s["timestamp"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        statuses,
        [
            ("sent".into(), "1001".into()),
            ("delivered".into(), "1003".into()),
            ("read".into(), "1006".into())
        ]
    );
    advance(&app, 86_401_000).await;
    let accepted = send(&app).await;
    let id = accepted["messages"][0]["id"].as_str().unwrap();
    assert_eq!(
        ok(&app, "POST", "/_palomar/time/drain", json!({})).await["completed"],
        true
    );
    let messages = ok(&app, "GET", "/_palomar/conversations", Value::Null).await;
    let failed = messages["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == id)
        .unwrap();
    assert_eq!(failed["status"], "failed");
    assert_eq!(failed["error"]["code"], 131_047);
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test]
async fn drain_handles_reviews_retries_and_immutable_callback_bytes() {
    let (app, state, receiver) = application(true);
    receiver.failed.store(2, Ordering::Relaxed);
    ok(&app,"PUT","/_palomar/webhook",json!({"scope":"app","callback_url":"http://receiver.test/cb","verify_token":"test","fields":["messages"]})).await;
    inbound(&app).await;
    let result = ok(&app, "POST", "/_palomar/time/drain", json!({})).await;
    assert_eq!(result["completed"], true);
    assert_eq!(result["elapsed_ms"], 3000);
    let hooks = ok(&app, "GET", "/_palomar/webhooks", Value::Null).await;
    let attempts = hooks["data"][0]["attempts"].as_array().unwrap();
    assert_eq!(
        attempts
            .iter()
            .map(|a| a["timestamp"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["1000", "1001", "1003"]
    );
    {
        let requests = receiver.requests.lock().unwrap();
        let posts: Vec<_> = requests
            .iter()
            .filter(|r| r.method == Method::Post)
            .collect();
        assert_eq!(posts.len(), 3);
        for request in &posts[1..] {
            assert_eq!(request.body, posts[0].body);
            assert_eq!(request.headers, posts[0].headers);
        }
    }
    let template=ok(&app,"POST","/v26.0/1000000000000101/message_templates",json!({"name":"manual_review","language":"en_US","category":"UTILITY","components":[{"type":"BODY","text":"Your order is ready"}]})).await;
    let id = template["id"].as_str().unwrap();
    assert_eq!(
        ok(&app, "GET", &format!("/v26.0/{id}"), Value::Null).await["status"],
        "PENDING"
    );
    let result = ok(&app, "POST", "/_palomar/time/drain", json!({})).await;
    assert_eq!(result["completed"], true);
    assert_eq!(result["elapsed_ms"], 5000);
    assert_eq!(
        ok(&app, "GET", &format!("/v26.0/{id}"), Value::Null).await["status"],
        "APPROVED"
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test]
async fn reset_cancels_waiters_and_preserves_monotonic_time() {
    let (app, state, _) = application(true);
    inbound(&app).await;
    send(&app).await;
    advance(&app, 500).await;
    ok(&app, "POST", "/_palomar/reset", json!({})).await;
    let result = ok(&app, "POST", "/_palomar/time/drain", json!({})).await;
    assert_eq!(result["completed"], true);
    assert_eq!(result["pending_timers"], 0);
    assert_eq!(result["elapsed_ms"], 500);
    assert_eq!(
        ok(&app, "GET", "/_palomar/conversations", Value::Null).await["data"],
        json!([])
    );
    assert_eq!(
        call(&app, "POST", "/_palomar/time/advance", json!({"to_ms":499}))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        state
            .save_checkpoint(std::path::Path::new(""))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::Unsupported
    );
    assert_eq!(
        state
            .restore_checkpoint(std::path::Path::new(""))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::Unsupported
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test]
async fn live_instances_refuse_manual_commands_and_invalid_budgets_are_atomic() {
    let (app, state, _) = application(false);
    assert_eq!(
        ok(&app, "GET", "/_palomar/time", Value::Null).await["mode"],
        "live"
    );
    assert_eq!(
        call(&app, "POST", "/_palomar/time/drain", json!({}))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    state.shutdown();
    state.wait_for_shutdown().await;
    let (app, state, _) = application(true);
    for value in [
        json!({"to_ms":-1}),
        json!({"to_ms":1.5}),
        json!({"to_ms":1,"max_steps":0}),
        json!({"to_ms":31_u64*86_400_000+1}),
        json!({"to_ms":1,"unknown":true}),
    ] {
        assert_eq!(
            call(&app, "POST", "/_palomar/time/advance", value).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        ok(&app, "GET", "/_palomar/time", Value::Null).await["elapsed_ms"],
        0
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test]
async fn calling_ring_deadlines_use_manual_business_time() {
    let (app, state, _) = application(true);
    ok(
        &app,
        "POST",
        "/v26.0/1000000000000201/settings",
        json!({"calling":{"status":"ENABLED"}}),
    )
    .await;
    ok(
        &app,
        "POST",
        "/_palomar/sessions/15551230001/calls",
        json!({"phone_number_id":"1000000000000201"}),
    )
    .await;
    advance(&app, 44999).await;
    assert_eq!(
        ok(&app, "GET", "/_palomar/state", Value::Null).await["data"]["calls"][0]["state"],
        "ringing"
    );
    advance(&app, 45000).await;
    let call = &ok(&app, "GET", "/_palomar/state", Value::Null).await["data"]["calls"][0];
    assert_eq!(call["state"], "ended");
    assert_eq!(call["end_reason"], "not_answered");
    assert!(call["end_time"].is_null());
    let hooks = ok(&app, "GET", "/_palomar/webhooks", Value::Null).await;
    let value: Value = serde_json::from_str(
        hooks["data"].as_array().unwrap().last().unwrap()["body"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        value["entry"][0]["changes"][0]["value"]["calls"][0]["timestamp"],
        "1045"
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test]
async fn cancelled_reads_do_not_advance_time_and_the_activity_loop_survives_reset() {
    let (app, state, _) = application(true);
    inbound(&app).await;
    send(&app).await;
    advance(&app, 3000).await;
    ok(
        &app,
        "POST",
        "/_palomar/sessions/15551230001/read",
        json!({}),
    )
    .await;
    let result = ok(&app, "POST", "/_palomar/time/drain", json!({})).await;
    assert_eq!(result["completed"], true);
    assert_eq!(result["elapsed_ms"], 3000);
    ok(&app, "POST", "/_palomar/reset", json!({})).await;
    inbound(&app).await;
    send(&app).await;
    let result = ok(&app, "POST", "/_palomar/time/drain", json!({})).await;
    assert_eq!(result["completed"], true);
    assert_eq!(result["elapsed_ms"], 9000);
    let messages = ok(&app, "GET", "/_palomar/conversations", Value::Null).await;
    assert_eq!(messages["data"][1]["status"], "read");
    state.shutdown();
    state.wait_for_shutdown().await;
}

async fn callback(app: &Router) {
    ok(app,"PUT","/_palomar/webhook",json!({"scope":"app","callback_url":"http://receiver.test/cb","verify_token":"test","fields":["messages"]})).await;
}
async fn scenario_trace(seed: u32) -> (Vec<Value>, Vec<(String, String)>) {
    let (app, state, receiver) = application(true);
    callback(&app).await;
    ok(
        &app,
        "PUT",
        "/_palomar/scenarios",
        json!({"seed":seed,"captures":20,"drop_bps":2500,"duplicate_bps":5000,"max_delay_ms":1000}),
    )
    .await;
    for index in 0..20 {
        ok(
            &app,
            "POST",
            "/_palomar/sessions/15551230001/messages",
            json!({"text":{"body":format!("input-{index}")}}),
        )
        .await;
    }
    let result = ok(&app, "POST", "/_palomar/time/drain", json!({})).await;
    assert_eq!(result["completed"], true, "{result}");
    let captures = ok(&app, "GET", "/_palomar/webhooks", Value::Null).await;
    let plans: Vec<_> = captures["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["scenario"].clone())
        .collect();
    assert!(plans.iter().any(|p| p["dropped"] == true));
    assert!(plans.iter().any(|p| p["copies"] == 2));
    let trace: Vec<_> = receiver
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.method == Method::Post)
        .map(|r| (r.body.clone(), r.headers["X-Hub-Signature-256"].clone()))
        .collect();
    assert_eq!(
        trace.len(),
        plans
            .iter()
            .map(|p| usize::try_from(p["copies"].as_u64().unwrap()).unwrap())
            .sum::<usize>()
    );
    for (body, signature) in &trace {
        use hmac::{Hmac, Mac};
        use sha2::Sha256;
        let mut mac = Hmac::<Sha256>::new_from_slice(b"emulator-app-secret").unwrap();
        mac.update(body.as_bytes());
        let expected = format!("sha256={:x}", mac.finalize().into_bytes());
        assert_eq!(*signature, expected);
        assert!(!body.contains("scenario"));
    }
    // Actual arrival order must agree with the selected latency, then capture order.
    let mut expected: Vec<_> = captures["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["scenario"]["dropped"] == false)
        .collect();
    expected.sort_by_key(|c| {
        (
            c["scenario"]["delay_ms"].as_u64().unwrap(),
            c["scenario"]["sequence"].as_u64().unwrap(),
        )
    });
    let expected: Vec<_> = expected
        .into_iter()
        .flat_map(|c| {
            std::iter::repeat_n(
                c["body"].as_str().unwrap().to_owned(),
                usize::try_from(c["scenario"]["copies"].as_u64().unwrap()).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        trace.iter().map(|(b, _)| b.clone()).collect::<Vec<_>>(),
        expected
    );
    assert!(
        plans
            .windows(2)
            .any(|p| p[0]["delay_ms"].as_u64() > p[1]["delay_ms"].as_u64())
    );
    state.shutdown();
    state.wait_for_shutdown().await;
    (plans, trace)
}
#[tokio::test]
async fn seeded_scenarios_repeat_receiver_arrivals_with_unchanged_signed_bytes() {
    let first = scenario_trace(42).await;
    assert_eq!(first, scenario_trace(42).await);
    assert_ne!(first, scenario_trace(43).await);
}
#[tokio::test]
async fn dropped_callbacks_leave_message_state_intact_and_batch_exhaustion_restores_delivery() {
    let (app, state, receiver) = application(true);
    ok(
        &app,
        "PUT",
        "/_palomar/scenarios",
        json!({"seed":1,"drop_bps":10000,"captures":2}),
    )
    .await;
    inbound(&app).await;
    assert_eq!(
        ok(&app, "GET", "/_palomar/scenarios", Value::Null).await["remaining"],
        2
    );
    callback(&app).await;
    send(&app).await;
    advance(&app, 3000).await;
    let captures = ok(&app, "GET", "/_palomar/webhooks", Value::Null).await;
    let dropped: Vec<_> = captures["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["status"] == "dropped")
        .collect();
    assert_eq!(dropped.len(), 2);
    assert!(dropped.iter().all(|c| c["total_attempts"] == 0));
    assert_eq!(
        receiver
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == Method::Post)
            .count(),
        0
    );
    assert_eq!(
        ok(&app, "GET", "/_palomar/conversations", Value::Null).await["data"][1]["status"],
        "delivered"
    );
    let diagnostics = ok(&app, "GET", "/_palomar/diagnostics", Value::Null).await;
    assert_eq!(diagnostics["callback_scenario"]["remaining"], 0);
    assert!(
        diagnostics["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["code"] == "callback_scenario_dropped")
    );
    let id = dropped[0]["id"].as_str().unwrap();
    ok(
        &app,
        "POST",
        &format!("/_palomar/webhooks/{id}/redeliver"),
        json!({}),
    )
    .await;
    assert_eq!(
        ok(&app, "POST", "/_palomar/time/drain", json!({})).await["completed"],
        true
    );
    assert_eq!(
        receiver
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == Method::Post)
            .count(),
        2
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test]
async fn duplicate_copies_have_separate_bounded_retry_budgets() {
    let (app, state, receiver) = application(true);
    callback(&app).await;
    ok(
        &app,
        "PUT",
        "/_palomar/scenarios",
        json!({"seed":1,"duplicate_bps":10000,"captures":1}),
    )
    .await;
    receiver.failed.store(3, Ordering::Relaxed);
    inbound(&app).await;
    assert_eq!(
        ok(&app, "POST", "/_palomar/time/drain", json!({})).await["completed"],
        true
    );
    let captures = ok(&app, "GET", "/_palomar/webhooks", Value::Null).await;
    let capture = &captures["data"][0];
    assert_eq!(capture["status"], "delivered");
    assert_eq!(capture["total_attempts"], 4);
    assert_eq!(
        capture["attempts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["scenario_copy"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [0, 0, 0, 1]
    );
    {
        let requests = receiver.requests.lock().unwrap();
        let posts: Vec<_> = requests
            .iter()
            .filter(|r| r.method == Method::Post)
            .collect();
        assert!(
            posts
                .iter()
                .all(|r| r.body == posts[0].body && r.headers == posts[0].headers)
        );
    }
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test]
async fn scenario_validation_is_atomic_and_reset_cancels_pending_arrivals() {
    let (live, state, _) = application(false);
    assert_eq!(
        call(&live, "PUT", "/_palomar/scenarios", json!({"seed":1}))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    state.shutdown();
    state.wait_for_shutdown().await;
    let (app, state, receiver) = application(true);
    callback(&app).await;
    ok(
        &app,
        "PUT",
        "/_palomar/scenarios",
        json!({"seed":42,"max_delay_ms":60000}),
    )
    .await;
    for value in [
        json!({"seed":1,"drop_bps":10001}),
        json!({"seed":1,"duplicate_bps":-1}),
        json!({"seed":1,"captures":0}),
        json!({"seed":1,"captures":1001}),
        json!({"seed":1,"max_delay_ms":60001}),
        json!({"seed":1,"extra":true}),
    ] {
        assert_eq!(
            call(&app, "PUT", "/_palomar/scenarios", value).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        ok(&app, "GET", "/_palomar/scenarios", Value::Null).await["config"]["seed"],
        42
    );
    inbound(&app).await;
    ok(&app, "POST", "/_palomar/reset", json!({})).await;
    let result = ok(&app, "POST", "/_palomar/time/drain", json!({})).await;
    assert_eq!(result["completed"], true);
    assert_eq!(result["elapsed_ms"], 0);
    assert_eq!(
        receiver
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == Method::Post)
            .count(),
        0
    );
    assert!(ok(&app, "GET", "/_palomar/scenarios", Value::Null).await["config"].is_null());
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test]
async fn delayed_status_arrivals_can_reverse_while_domain_state_stays_read() {
    let (app, state, receiver) = application(true);
    inbound(&app).await;
    callback(&app).await;
    ok(
        &app,
        "PUT",
        "/_palomar/scenarios",
        json!({"seed":42,"captures":3,"max_delay_ms":60000}),
    )
    .await;
    send(&app).await;
    let result = ok(&app, "POST", "/_palomar/time/drain", json!({})).await;
    assert_eq!(result["completed"], true);
    let arrivals: Vec<_> = receiver
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.method == Method::Post)
        .map(|r| {
            let body: Value = serde_json::from_str(&r.body).unwrap();
            let status = &body["entry"][0]["changes"][0]["value"]["statuses"][0];
            (
                status["status"].as_str().unwrap().to_owned(),
                status["timestamp"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        arrivals,
        [
            ("read".into(), "1006".into()),
            ("sent".into(), "1001".into()),
            ("delivered".into(), "1003".into())
        ]
    );
    assert_eq!(
        ok(&app, "GET", "/_palomar/conversations", Value::Null).await["data"][1]["status"],
        "read"
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test]
async fn journal_observations_follow_business_deadlines_despite_callback_reordering() {
    let (app, state, _) = application(true);
    inbound(&app).await;
    callback(&app).await;
    ok(
        &app,
        "PUT",
        "/_palomar/scenarios",
        json!({"seed":42,"captures":3,"max_delay_ms":60000}),
    )
    .await;
    let accepted = send(&app).await;
    let id = accepted["messages"][0]["id"].as_str().unwrap();
    assert_eq!(
        ok(&app, "POST", "/_palomar/time/drain", json!({})).await["completed"],
        true
    );
    let messages = ok(&app, "GET", "/_palomar/conversations", Value::Null).await;
    let message = messages["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == id)
        .unwrap();
    assert_eq!(
        message["status_journal"],
        json!({"complete":true,"entries":[
            {"status":"accepted","timestamp":1000,"origin":"transition"},
            {"status":"sent","timestamp":1001,"origin":"transition"},
            {"status":"delivered","timestamp":1003,"origin":"transition"},
            {"status":"read","timestamp":1006,"origin":"transition"}
        ]})
    );
    let hooks = ok(&app, "GET", "/_palomar/webhooks", Value::Null).await;
    assert!(
        hooks["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|h| !h["body"].as_str().unwrap().contains("status_journal"))
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test]
async fn identity_rotation_after_sent_records_failure_at_the_business_deadline() {
    let (app, state, _) = application(true);
    ok(
        &app,
        "POST",
        "/v26.0/1000000000000201/settings",
        json!({"user_identity_change":{"enable_identity_key_check":true}}),
    )
    .await;
    let identity = "/_palomar/sessions/15551230001/identity";
    ok(
        &app,
        "POST",
        identity,
        json!({"identity_key_hash":"original-fixture"}),
    )
    .await;
    inbound(&app).await;
    let accepted = ok(&app,"POST","/v26.0/1000000000000201/messages",json!({"messaging_product":"whatsapp","to":"15551230001","type":"text","text":{"body":"identity check"},"recipient_identity_key_hash":"original-fixture"})).await;
    let id = accepted["messages"][0]["id"].as_str().unwrap();
    assert_eq!(advance(&app, 1000).await["completed"], true);
    ok(
        &app,
        "POST",
        identity,
        json!({"identity_key_hash":"rotated-fixture"}),
    )
    .await;
    assert_eq!(advance(&app, 3000).await["completed"], true);
    let messages = ok(&app, "GET", "/_palomar/conversations", Value::Null).await;
    let message = messages["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == id)
        .unwrap();
    assert_eq!(message["status"], "failed");
    assert_eq!(message["recipient_identity_key_hash"], "original-fixture");
    assert_eq!(
        message["status_journal"],
        json!({"complete":true,"entries":[
            {"status":"accepted","timestamp":1000,"origin":"transition"},
            {"status":"sent","timestamp":1001,"origin":"transition"},
            {"status":"failed","timestamp":1003,"origin":"transition","error_code":137_000}
        ]})
    );
    let hooks = ok(&app, "GET", "/_palomar/webhooks", Value::Null).await;
    assert!(
        hooks["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|h| !h["body"].as_str().unwrap().contains("status_journal"))
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}
