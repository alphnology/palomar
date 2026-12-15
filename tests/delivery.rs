//! An injected HTTP receiver verifies callback requests without sockets or external services.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{
    clock::Clock,
    config::Config,
    router,
    state::AppState,
    transport::{
        Method as OutgoingMethod, TransportError, TransportFuture, TransportRequest,
        TransportResponse, WebhookTransport,
    },
};
use serde_json::{Value, json};
use tower::ServiceExt;

const APP: &str = "/v26.0/1000000000000001/subscriptions";
const WABA: &str = "/v26.0/1000000000000101/subscribed_apps";
const INBOUND: &str = "/_palomar/sessions/15551230001/messages";

#[derive(Debug)]
struct FixedClock;
impl Clock for FixedClock {
    fn now_seconds(&self) -> u64 {
        1_700_000_000
    }
}

#[derive(Clone, Debug)]
enum Reply {
    Status(u16),
    Error(TransportError),
    Pending,
}

#[derive(Debug, Default)]
struct Receiver {
    calls: Mutex<Vec<TransportRequest>>,
    replies: Mutex<VecDeque<Reply>>,
    bad_verification: Mutex<bool>,
    pending_verification: Mutex<bool>,
    failed_verification: Mutex<Option<TransportError>>,
}

impl WebhookTransport for Receiver {
    fn execute(&self, request: TransportRequest) -> TransportFuture {
        let reply = if request.method == OutgoingMethod::Get {
            if *self.pending_verification.lock().unwrap() {
                None
            } else if let Some(error) = *self.failed_verification.lock().unwrap() {
                Some(Err(error))
            } else {
                let challenge = request
                    .url
                    .query_pairs()
                    .find(|(name, _)| name == "hub.challenge")
                    .unwrap()
                    .1
                    .into_owned();
                Some(Ok(TransportResponse {
                    status: 200,
                    body: if *self.bad_verification.lock().unwrap() {
                        b"wrong".to_vec()
                    } else {
                        challenge.into_bytes()
                    },
                }))
            }
        } else {
            match self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Reply::Status(200))
            {
                Reply::Status(status) => Some(Ok(TransportResponse {
                    status,
                    body: Vec::new(),
                })),
                Reply::Error(error) => Some(Err(error)),
                Reply::Pending => None,
            }
        };
        self.calls.lock().unwrap().push(request);
        Box::pin(async move {
            match reply {
                Some(reply) => reply,
                None => std::future::pending().await,
            }
        })
    }
}

fn application(replies: &[Reply]) -> (Router, AppState, Arc<Receiver>) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from([
            "palomar",
            "--webhook-timeout-ms",
            "100",
            "--webhook-retry-delay-ms",
            "50",
        ]);
    let receiver = Arc::new(Receiver::default());
    receiver
        .replies
        .lock()
        .unwrap()
        .extend(replies.iter().cloned());
    let state = AppState::with_services(
        Config::from_arg_matches(&matches).unwrap(),
        Arc::new(FixedClock),
        receiver.clone(),
    );
    (router(state.clone()), state, receiver)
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
                .header("host", "localhost:4590")
                .method(method)
                .uri(path)
                .header("authorization", "Bearer local-test")
                .header("content-type", "application/json")
                .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn configure(app: &Router, scope: &str, url: &str) {
    let (status, value) = call(app, Method::PUT, "/_palomar/webhook", Some(json!({"scope":scope,"phone_number_id":"1000000000000201","callback_url":url,"verify_token":"private-verify-token","fields":["messages"]}))).await;
    assert_eq!(status, StatusCode::OK, "{value}");
}
async fn send(app: &Router) {
    assert_eq!(
        call(
            app,
            Method::POST,
            INBOUND,
            Some(json!({"text":{"body":"Hi 🕊️"}}))
        )
        .await
        .0,
        StatusCode::OK
    );
}
async fn journal(app: &Router) -> Value {
    call(app, Method::GET, "/_palomar/webhooks", None).await.1["data"].clone()
}
async fn tick(ms: u64) {
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(ms)).await;
    tokio::task::yield_now().await;
}

#[tokio::test(start_paused = true)]
async fn verification_encodes_challenge_and_commits_only_an_exact_successful_response() {
    let (app, _, receiver) = application(&[]);
    configure(
        &app,
        "app",
        "http://receiver.test/callback?private=credential",
    )
    .await;
    {
        let calls = receiver.calls.lock().unwrap();
        let request = &calls[0];
        assert_eq!(request.method, OutgoingMethod::Get);
        let pairs: std::collections::BTreeMap<_, _> = request.url.query_pairs().collect();
        assert_eq!(pairs["hub.mode"], "subscribe");
        assert_eq!(pairs["hub.verify_token"], "private-verify-token");
        assert_eq!(pairs["private"], "credential");
        assert!(!format!("{request:?}").contains("credential"));
    }
    let view = call(&app, Method::GET, "/_palomar/webhook", None).await.1;
    assert_eq!(
        view["data"]["app_callback"],
        "http://receiver.test/callback"
    );
    assert!(!view.to_string().contains("private-verify-token"));
    assert!(!view.to_string().contains("credential"));
    *receiver.bad_verification.lock().unwrap() = true;
    assert_eq!(
        call(
            &app,
            Method::PUT,
            "/_palomar/webhook",
            Some(json!({"callback_url":"http://bad.test/cb","verify_token":"do-not-echo"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, Method::GET, "/_palomar/webhook", None).await.1,
        view
    );
}

#[tokio::test(start_paused = true)]
async fn retries_preserve_exact_signed_bytes_and_stop_after_success() {
    let (app, state, receiver) = application(&[
        Reply::Status(500),
        Reply::Error(TransportError::Network),
        Reply::Status(204),
    ]);
    configure(&app, "app", "http://receiver.test/cb").await;
    send(&app).await;
    tick(0).await;
    assert_eq!(journal(&app).await[0]["status"], "retrying");
    tick(49).await;
    assert_eq!(journal(&app).await[0]["total_attempts"], 1);
    tick(1).await;
    assert_eq!(journal(&app).await[0]["total_attempts"], 2);
    tick(100).await;
    let log = journal(&app).await;
    assert_eq!(log[0]["status"], "delivered");
    assert_eq!(log[0]["total_attempts"], 3);
    {
        let calls = receiver.calls.lock().unwrap();
        let posts: Vec<_> = calls
            .iter()
            .filter(|call| call.method == OutgoingMethod::Post)
            .collect();
        assert_eq!(posts.len(), 3);
        for post in posts {
            assert_eq!(post.body, log[0]["body"].as_str().unwrap());
            assert_eq!(
                post.headers["X-Hub-Signature-256"],
                log[0]["headers"]["X-Hub-Signature-256"].as_str().unwrap()
            );
            assert!(!post.headers.contains_key("authorization"));
        }
    }
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn permanent_http_errors_stop_and_manual_redelivery_reuses_the_capture() {
    let (app, state, receiver) = application(&[Reply::Status(400), Reply::Status(200)]);
    configure(&app, "app", "http://receiver.test/cb").await;
    send(&app).await;
    tick(0).await;
    let first = journal(&app).await;
    assert_eq!(first[0]["status"], "failed");
    assert_eq!(first[0]["total_attempts"], 1);
    let path = format!(
        "/_palomar/webhooks/{}/redeliver",
        first[0]["id"].as_str().unwrap()
    );
    assert_eq!(
        call(&app, Method::POST, &path, None).await.0,
        StatusCode::OK
    );
    tick(0).await;
    let second = journal(&app).await;
    assert_eq!(second.as_array().unwrap().len(), 1);
    assert_eq!(second[0]["status"], "delivered");
    assert_eq!(second[0]["total_attempts"], 2);
    assert_eq!(second[0]["body"], first[0]["body"]);
    assert_eq!(second[0]["headers"], first[0]["headers"]);
    assert_eq!(
        receiver
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|call| call.method == OutgoingMethod::Post)
            .count(),
        2
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn timeout_attempts_are_logged_and_exhaustion_is_terminal() {
    let (app, state, _) = application(&[Reply::Pending, Reply::Pending, Reply::Pending]);
    configure(&app, "app", "http://receiver.test/cb").await;
    send(&app).await;
    tick(0).await;
    for delay in [100, 50, 100, 100, 100] {
        tick(delay).await;
    }
    let log = journal(&app).await;
    assert_eq!(log[0]["status"], "failed");
    assert_eq!(log[0]["attempts"].as_array().unwrap().len(), 3);
    for attempt in log[0]["attempts"].as_array().unwrap() {
        assert_eq!(attempt["error"], "timeout");
        assert_eq!(attempt["duration_ms"], 100);
    }
    tick(10000).await;
    assert_eq!(journal(&app).await[0]["total_attempts"], 3);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn graph_registration_requires_waba_subscription_and_honors_phone_waba_app_precedence() {
    let (app, state, receiver) = application(&[]);
    assert_eq!(call(&app, Method::POST, APP, Some(json!({"object":"whatsapp_business_account","callback_url":"http://app.test/cb","verify_token":"token","fields":"messages"}))).await.0, StatusCode::OK);
    send(&app).await;
    assert_eq!(journal(&app).await[0]["status"], "not_subscribed");
    // The app subscribed the field; the WABA has not subscribed the app.
    assert_eq!(
        journal(&app).await[0]["missing_subscription"],
        json!({"waba":true})
    );
    call(&app, Method::POST, WABA, None).await;
    send(&app).await;
    tick(0).await;
    call(
        &app,
        Method::POST,
        WABA,
        Some(json!({"override_callback_uri":"http://waba.test/cb","verify_token":"token"})),
    )
    .await;
    send(&app).await;
    tick(0).await;
    call(&app, Method::POST, "/v26.0/1000000000000201", Some(json!({"webhook_configuration":{"override_callback_uri":"http://phone.test/cb","verify_token":"token"}}))).await;
    send(&app).await;
    tick(0).await;
    {
        let calls = receiver.calls.lock().unwrap();
        let destinations: Vec<_> = calls
            .iter()
            .filter(|call| call.method == OutgoingMethod::Post)
            .map(|call| call.url.host_str().unwrap())
            .collect();
        assert_eq!(destinations, ["app.test", "waba.test", "phone.test"]);
    }
    let (_, phone) = call(
        &app,
        Method::GET,
        "/v26.0/1000000000000201?fields=webhook_configuration",
        None,
    )
    .await;
    assert_eq!(
        phone,
        json!({"id":"1000000000000201","webhook_configuration":{
            "phone_number":"http://phone.test/cb",
            "whatsapp_business_account":"http://waba.test/cb",
            "application":"http://app.test/cb"
        }})
    );
    let (_, apps) = call(&app, Method::GET, WABA, None).await;
    assert_eq!(
        apps["data"][0]["override_callback_uri"],
        "http://waba.test/cb"
    );
    call(&app, Method::DELETE, WABA, None).await;
    send(&app).await;
    assert_eq!(
        journal(&app).await.as_array().unwrap().last().unwrap()["status"],
        "not_subscribed"
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn reset_cancels_backoff_and_shutdown_cancels_pending_network_requests() {
    let (app, state, receiver) = application(&[Reply::Status(500), Reply::Pending]);
    configure(&app, "app", "http://receiver.test/cb").await;
    send(&app).await;
    tick(0).await;
    call(&app, Method::POST, "/_palomar/reset", None).await;
    tick(1000).await;
    assert!(journal(&app).await.as_array().unwrap().is_empty());
    assert_eq!(
        receiver
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|call| call.method == OutgoingMethod::Post)
            .count(),
        1
    );
    configure(&app, "app", "http://receiver.test/cb").await;
    send(&app).await;
    tick(0).await;
    state.shutdown();
    state.wait_for_shutdown().await;
    tick(10000).await;
    assert_eq!(
        receiver
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|call| call.method == OutgoingMethod::Post)
            .count(),
        2
    );
}

#[tokio::test(start_paused = true)]
async fn reset_rejects_a_verification_that_was_started_in_the_old_generation() {
    let (app, state, receiver) = application(&[]);
    *receiver.pending_verification.lock().unwrap() = true;
    let task_app = app.clone();
    let task = tokio::spawn(async move {
        call(
            &task_app,
            Method::PUT,
            "/_palomar/webhook",
            Some(json!({"callback_url":"http://receiver.test/cb","verify_token":"secret"})),
        )
        .await
    });
    tokio::task::yield_now().await;
    call(&app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(task.await.unwrap().0, StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        call(&app, Method::GET, "/_palomar/webhook", None).await.1["data"]["app_callback"]
            .is_null()
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn unsupported_urls_are_rejected_without_outbound_requests() {
    let (app, _, receiver) = application(&[]);
    for url in [
        "file:///etc/passwd",
        "http://user:password@receiver.test/cb",
        "http://receiver.test/cb#fragment",
        "http://receiver.test/cb?hub.challenge=x",
    ] {
        assert_eq!(
            call(
                &app,
                Method::PUT,
                "/_palomar/webhook",
                Some(json!({"callback_url":url,"verify_token":"secret"}))
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert!(receiver.calls.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn captured_destinations_stay_fixed_during_retries_and_redelivery_uses_current_configuration()
{
    let (app, state, receiver) =
        application(&[Reply::Status(500), Reply::Status(200), Reply::Status(200)]);
    configure(&app, "app", "http://old.test/cb?token=hidden").await;
    send(&app).await;
    tick(0).await;
    configure(&app, "app", "http://new.test/cb").await;
    tick(50).await;
    let before = journal(&app).await;
    let path = format!(
        "/_palomar/webhooks/{}/redeliver",
        before[0]["id"].as_str().unwrap()
    );
    call(&app, Method::POST, &path, None).await;
    tick(0).await;
    let after = journal(&app).await;
    assert_eq!(after[0]["body"], before[0]["body"]);
    assert_eq!(after[0]["headers"], before[0]["headers"]);
    assert_eq!(after[0]["attempts"][0]["endpoint"], "http://old.test/cb");
    assert_eq!(after[0]["attempts"][2]["endpoint"], "http://new.test/cb");
    {
        let calls = receiver.calls.lock().unwrap();
        let hosts: Vec<_> = calls
            .iter()
            .filter(|call| call.method == OutgoingMethod::Post)
            .map(|call| call.url.host_str().unwrap())
            .collect();
        assert_eq!(hosts, ["old.test", "old.test", "new.test"]);
    }
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn unsubscribed_fields_capture_without_delivery_and_can_be_redelivered_after_subscription() {
    let (app, state, receiver) = application(&[]);
    assert_eq!(call(&app,Method::PUT,"/_palomar/webhook",Some(json!({"callback_url":"http://receiver.test/cb","verify_token":"secret","fields":[]}))).await.0,StatusCode::OK);
    send(&app).await;
    tick(0).await;
    let log = journal(&app).await;
    assert_eq!(log[0]["status"], "not_subscribed");
    assert_eq!(
        log[0]["missing_subscription"],
        json!({"waba":false,"field":"messages"})
    );
    let path = format!(
        "/_palomar/webhooks/{}/redeliver",
        log[0]["id"].as_str().unwrap()
    );
    assert_eq!(
        call(&app, Method::POST, &path, None).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        receiver
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|call| call.method == OutgoingMethod::Post)
            .count(),
        0
    );
    configure(&app, "app", "http://receiver.test/cb").await;
    call(&app, Method::POST, &path, None).await;
    tick(0).await;
    assert_eq!(journal(&app).await[0]["status"], "delivered");
    assert!(journal(&app).await[0].get("missing_subscription").is_none());
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn delivery_capacity_is_bounded_and_running_captures_cannot_be_redelivered_concurrently() {
    let (app, state, _) = application(&vec![Reply::Pending; 32]);
    configure(&app, "app", "http://receiver.test/cb").await;
    for _ in 0..33 {
        send(&app).await;
    }
    tick(0).await;
    let log = journal(&app).await;
    assert_eq!(log[32]["status"], "queue_full");
    assert_eq!(log[32]["total_attempts"], 0);
    let path = format!(
        "/_palomar/webhooks/{}/redeliver",
        log[0]["id"].as_str().unwrap()
    );
    assert_eq!(
        call(&app, Method::POST, &path, None).await.0,
        StatusCode::BAD_REQUEST
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn redelivery_retains_a_bounded_attempt_history_and_original_payload() {
    let (app, state, _) = application(&[]);
    configure(&app, "app", "http://receiver.test/cb").await;
    send(&app).await;
    tick(0).await;
    let first = journal(&app).await;
    let path = format!(
        "/_palomar/webhooks/{}/redeliver",
        first[0]["id"].as_str().unwrap()
    );
    for _ in 0..20 {
        assert_eq!(
            call(&app, Method::POST, &path, None).await.0,
            StatusCode::OK
        );
        tick(0).await;
    }
    let log = journal(&app).await;
    assert_eq!(log[0]["total_attempts"], 21);
    assert_eq!(log[0]["attempts"].as_array().unwrap().len(), 16);
    assert_eq!(log[0]["attempts"][0]["number"], 6);
    assert_eq!(log[0]["body"], first[0]["body"]);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn failed_redelivery_preserves_the_existing_capture() {
    let (app, _, _) = application(&[]);
    configure(&app, "app", "http://receiver.test/cb").await;
    send(&app).await;
    tick(0).await;
    let before = journal(&app).await[0].clone();
    call(&app, Method::DELETE, WABA, None).await;
    let id = before["id"].as_str().unwrap();
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/_palomar/webhooks/{id}/redeliver"),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(journal(&app).await[0], before);
}

#[tokio::test(start_paused = true)]
async fn independent_status_callbacks_can_complete_before_an_earlier_retry() {
    let (app, _, _) = application(&[Reply::Pending, Reply::Status(200)]);
    configure(&app, "app", "http://receiver.test/callback").await;
    assert_eq!(
        call(
            &app,
            Method::PUT,
            "/_palomar/settings",
            Some(json!({"webhook_timeout_ms":1000}))
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(call(&app, Method::POST, "/v26.0/1000000000000201/messages", Some(json!({"messaging_product":"whatsapp","to":"15551230001","type":"text","text":{"body":"Independent callbacks"}}))).await.0, StatusCode::OK);
    tick(100).await;
    tick(100).await;
    let captures = journal(&app).await;
    assert_eq!(captures.as_array().unwrap().len(), 2);
    assert_eq!(captures[0]["status"], "sending");
    assert_eq!(captures[1]["status"], "delivered");
    let second: Value = serde_json::from_str(captures[1]["body"].as_str().unwrap()).unwrap();
    assert_eq!(
        second["entry"][0]["changes"][0]["value"]["statuses"][0]["status"],
        "delivered"
    );
    tick(900).await;
    tick(50).await;
    assert_eq!(journal(&app).await[0]["status"], "delivered");
}

#[tokio::test(start_paused = true)]
async fn saved_callbacks_reverify_with_their_hidden_query_and_stay_unchanged() {
    let (app, _, receiver) = application(&[]);
    assert_eq!(
        call(
            &app,
            Method::PUT,
            "/_palomar/webhook",
            Some(
                json!({"callback_url":"http://receiver.test/cb?key=hidden","verify_token":"secret"})
            )
        )
        .await
        .0,
        StatusCode::OK
    );
    let saved = call(&app, Method::GET, "/_palomar/webhook", None).await.1;
    assert_eq!(saved["data"]["app_callback"], "http://receiver.test/cb");
    let (status, body) = call(
        &app,
        Method::POST,
        "/_palomar/webhook/verify",
        Some(json!({"scope":"app","verify_token":"fresh"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["success"], true);
    // The handshake reaches the full saved URL, including the query views hide.
    let url = receiver.calls.lock().unwrap().last().unwrap().url.clone();
    assert_eq!(url.path(), "/cb");
    let query: Vec<_> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    assert!(query.contains(&("key".into(), "hidden".into())));
    assert!(query.contains(&("hub.verify_token".into(), "fresh".into())));
    // A failed handshake reports the error and leaves the saved callback in place.
    *receiver.bad_verification.lock().unwrap() = true;
    let (status, error) = call(
        &app,
        Method::POST,
        "/_palomar/webhook/verify",
        Some(json!({"scope":"app","verify_token":"fresh"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        error["error"]["error_data"]["details"]
            .as_str()
            .unwrap()
            .starts_with("Callback verification failed")
    );
    assert_eq!(
        call(&app, Method::GET, "/_palomar/webhook", None).await.1,
        saved
    );
    // Scopes with nothing saved have nothing to verify.
    let (status, error) = call(
        &app,
        Method::POST,
        "/_palomar/webhook/verify",
        Some(json!({"scope":"waba","verify_token":"fresh"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        error["error"]["error_data"]["details"],
        "No callback is saved for this scope."
    );
}

#[tokio::test]
async fn waba_and_phone_callbacks_reverify_the_selected_scope_without_configuration_changes() {
    let (app, state, receiver) = application(&[]);
    for scope in ["app", "waba", "phone"] {
        let command = json!({
            "scope": scope,
            "waba_id": "1000000000000101",
            "phone_number_id": "1000000000000201",
            "callback_url": format!("http://receiver.test/{scope}?key=hidden-{scope}"),
            "verify_token": "initial",
            "preserve_fields": true,
        });
        assert_eq!(
            call(&app, Method::PUT, "/_palomar/webhook", Some(command))
                .await
                .0,
            StatusCode::OK
        );
    }
    let saved = call(&app, Method::GET, "/_palomar/webhook", None).await.1;
    for scope in ["waba", "phone"] {
        let command = json!({
            "scope": scope,
            "waba_id": "1000000000000101",
            "phone_number_id": "1000000000000201",
            "verify_token": "fresh",
        });
        let calls_before = receiver.calls.lock().unwrap().len();
        let response = call(
            &app,
            Method::POST,
            "/_palomar/webhook/verify",
            Some(command.clone()),
        )
        .await;
        assert_eq!(response.0, StatusCode::OK);
        assert_eq!(response.1, json!({"success":true}));
        {
            let calls = receiver.calls.lock().unwrap();
            assert_eq!(calls.len(), calls_before + 1);
            let verification = calls.last().unwrap();
            assert_eq!(verification.method, OutgoingMethod::Get);
            assert_eq!(verification.url.path(), format!("/{scope}"));
            let query: std::collections::BTreeMap<_, _> = verification.url.query_pairs().collect();
            assert_eq!(query.get("key").unwrap(), &format!("hidden-{scope}"));
            assert_eq!(query.get("hub.verify_token").unwrap(), "fresh");
            assert_eq!(query.get("hub.mode").unwrap(), "subscribe");
            assert!(!query.get("hub.challenge").unwrap().is_empty());
        }
        assert_eq!(
            call(&app, Method::GET, "/_palomar/webhook", None).await.1,
            saved
        );
        *receiver.bad_verification.lock().unwrap() = true;
        assert_eq!(
            call(
                &app,
                Method::POST,
                "/_palomar/webhook/verify",
                Some(command)
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            call(&app, Method::GET, "/_palomar/webhook", None).await.1,
            saved
        );
        *receiver.bad_verification.lock().unwrap() = false;
    }
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn verification_failures_say_whether_the_callback_was_unreachable_slow_or_wrong() {
    let (app, _, receiver) = application(&[]);
    let attempt = || async {
        let (status, body) = call(
            &app,
            Method::PUT,
            "/_palomar/webhook",
            Some(json!({"callback_url":"http://receiver.test/cb","verify_token":"token"})),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        body["error"]["error_data"]["details"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    *receiver.failed_verification.lock().unwrap() = Some(TransportError::Network);
    assert!(attempt().await.contains("could not connect"));
    *receiver.failed_verification.lock().unwrap() = Some(TransportError::Timeout);
    assert!(attempt().await.contains("timed out"));
    *receiver.failed_verification.lock().unwrap() = None;
    *receiver.pending_verification.lock().unwrap() = true;
    assert!(attempt().await.contains("timed out"));
    *receiver.pending_verification.lock().unwrap() = false;
    *receiver.bad_verification.lock().unwrap() = true;
    assert!(attempt().await.contains("exact hub.challenge body"));
    let challenge = receiver
        .calls
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .url
        .query_pairs()
        .find(|(name, _)| name == "hub.challenge")
        .unwrap()
        .1
        .into_owned();
    assert!(
        challenge.len() == 10 && challenge.bytes().all(|b| b.is_ascii_digit()),
        "Meta-style integer challenge: {challenge}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_capture_held_with_neither_subscription_names_both() {
    let (app, state, _) = application(&[]);
    // An app callback without the field, and no WABA subscription.
    let (status, value) = call(&app, Method::POST, APP, Some(json!({"object":"whatsapp_business_account","callback_url":"http://app.test/cb","verify_token":"token","fields":"message_template_status_update"}))).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    send(&app).await;
    let log = journal(&app).await;
    assert_eq!(log[0]["status"], "not_subscribed");
    assert_eq!(
        log[0]["missing_subscription"],
        json!({"waba":true,"field":"messages"})
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}
