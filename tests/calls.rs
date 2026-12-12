//! User-initiated calls follow Meta's Calling API reference: the user's call sends a
//! `connect` webhook with an SDP offer, the business answers through `POST /{phone}/calls`
//! (`pre_accept`, `accept`, `reject`, `terminate`, the requests Chatwoot sends), and every
//! ending sends one `terminate` webhook. Signaling only: no media flows.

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
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;
use tower::ServiceExt;

const PHONE: &str = "1000000000000201";
const CALLS: &str = "/v22.0/1000000000000201/calls";
const SETTINGS: &str = "/v22.0/1000000000000201/settings";
/// Ana, a seeded simulated user who is online.
const USER: &str = "15551230001";
const START: u64 = 1_700_000_000;
const ANSWER: &str = "v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=setup:active\r\n";

#[derive(Debug, Default)]
struct Receiver(Mutex<Vec<TransportRequest>>);
impl WebhookTransport for Receiver {
    fn execute(&self, request: TransportRequest) -> TransportFuture {
        let body = if request.method == Method::Get {
            request
                .url
                .query_pairs()
                .find(|(key, _)| key == "hub.challenge")
                .unwrap()
                .1
                .as_bytes()
                .to_vec()
        } else {
            vec![]
        };
        self.0.lock().unwrap().push(request);
        Box::pin(async move { Ok(TransportResponse { status: 200, body }) })
    }
}

#[derive(Debug)]
struct Clock(AtomicU64);
impl palomar::clock::Clock for Clock {
    fn now_seconds(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

struct Harness {
    app: Router,
    clock: Arc<Clock>,
}

impl Harness {
    async fn new() -> Self {
        let config = Config::from_arg_matches(
            &Config::command()
                .mut_args(|arg| arg.env(None::<&str>))
                .get_matches_from(["palomar"]),
        )
        .unwrap();
        let clock = Arc::new(Clock(AtomicU64::new(START)));
        let state = AppState::with_services(config, clock.clone(), Arc::new(Receiver::default()));
        let harness = Self {
            app: router(state),
            clock,
        };
        let fields = json!({"scope": "app", "callback_url": "http://receiver.test/cb",
            "verify_token": "verify", "fields": ["calls", "messages"]});
        assert_eq!(
            harness.send("PUT", "/_palomar/webhook", fields).await.0,
            StatusCode::OK
        );
        harness
    }

    async fn send(&self, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
        let response = self
            .app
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
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn enable_calling(&self) {
        let body = json!({"calling": {"status": "ENABLED"}});
        assert_eq!(self.send("POST", SETTINGS, body).await.0, StatusCode::OK);
    }

    /// The simulated user calls the business; returns the call id.
    async fn user_calls(&self) -> String {
        let (status, body) = self
            .send(
                "POST",
                &format!("/_palomar/sessions/{USER}/calls"),
                json!({"phone_number_id": PHONE}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["data"]["state"], "ringing");
        body["data"]["id"].as_str().unwrap().to_owned()
    }

    async fn act(&self, call_id: &str, action: &str, extra: Value) -> (StatusCode, Value) {
        let mut body =
            json!({"messaging_product": "whatsapp", "call_id": call_id, "action": action});
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().cloned().unwrap_or_default());
        self.send("POST", CALLS, body).await
    }

    async fn accept(&self, call_id: &str, action: &str) {
        let session = json!({"session": {"sdp_type": "answer", "sdp": ANSWER}});
        let (status, body) = self.act(call_id, action, session).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            body,
            json!({"messaging_product": "whatsapp", "success": true})
        );
    }

    /// The `calls` values captured so far, oldest first.
    async fn call_events(&self) -> Vec<Value> {
        let state = self.send("GET", "/_palomar/state", Value::Null).await.1;
        state["data"]["webhooks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|capture| {
                serde_json::from_str::<Value>(capture["body"].as_str().unwrap()).unwrap()
            })
            .filter(|body| body["entry"][0]["changes"][0]["field"] == "calls")
            .map(|body| body["entry"][0]["changes"][0]["value"]["calls"][0].clone())
            .collect()
    }

    async fn call_state(&self, call_id: &str) -> Value {
        let state = self.send("GET", "/_palomar/state", Value::Null).await.1;
        state["data"]["calls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|call| call["id"] == call_id)
            .unwrap()
            .clone()
    }

    fn advance(&self, seconds: u64) {
        self.clock.0.fetch_add(seconds, Ordering::Relaxed);
    }
}

fn error_code(body: &Value) -> u64 {
    body["error"]["code"].as_u64().unwrap()
}

#[tokio::test]
async fn an_answered_call_reports_its_times_and_callback_data_when_the_business_hangs_up() {
    let harness = Harness::new().await;
    harness.enable_calling().await;
    let id = harness.user_calls().await;
    let connect = &harness.call_events().await[0];
    assert_eq!(connect["event"], "connect");
    assert_eq!(connect["id"], id.as_str());
    assert_eq!(connect["from"], USER);
    assert_eq!(connect["direction"], "USER_INITIATED");
    assert_eq!(connect["session"]["sdp_type"], "offer");

    harness.advance(2);
    harness.accept(&id, "pre_accept").await;
    assert_eq!(harness.call_state(&id).await["state"], "pre_accepted");
    let session = json!({"session": {"sdp_type": "answer", "sdp": ANSWER},
        "biz_opaque_callback_data": "ticket-7"});
    assert_eq!(harness.act(&id, "accept", session).await.0, StatusCode::OK);
    assert_eq!(harness.call_state(&id).await["state"], "ongoing");

    harness.advance(90);
    assert_eq!(
        harness.act(&id, "terminate", json!({})).await.0,
        StatusCode::OK
    );
    let events = harness.call_events().await;
    assert_eq!(events.len(), 2);
    let terminate = &events[1];
    assert_eq!(terminate["event"], "terminate");
    assert_eq!(terminate["status"], "COMPLETED");
    assert_eq!(terminate["start_time"], (START + 2).to_string());
    assert_eq!(terminate["end_time"], (START + 92).to_string());
    assert_eq!(terminate["duration"], 90);
    assert_eq!(terminate["biz_opaque_callback_data"], "ticket-7");
    assert!(terminate.get("session").is_none());
    let ended = harness.call_state(&id).await;
    assert_eq!(ended["state"], "ended");
    assert_eq!(ended["end_reason"], "business_terminated");

    let (status, body) = harness.act(&id, "terminate", json!({})).await;
    assert_eq!((status, error_code(&body)), (StatusCode::BAD_REQUEST, 100));
    assert_eq!(harness.call_events().await.len(), 2);
}

#[tokio::test]
async fn rejecting_or_hanging_up_a_ringing_call_ends_it_without_times() {
    let harness = Harness::new().await;
    harness.enable_calling().await;
    let rejected = harness.user_calls().await;
    assert_eq!(
        harness.act(&rejected, "reject", json!({})).await.0,
        StatusCode::OK
    );
    let terminate = harness.call_events().await[1].clone();
    assert_eq!(terminate["event"], "terminate");
    assert_eq!(terminate["status"], "COMPLETED");
    assert!(terminate.get("duration").is_none() && terminate.get("start_time").is_none());
    assert_eq!(
        harness.call_state(&rejected).await["end_reason"],
        "business_rejected"
    );

    let hung_up = harness.user_calls().await;
    let (status, body) = harness
        .send(
            "POST",
            &format!("/_palomar/calls/{hung_up}/hangup"),
            Value::Null,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["end_reason"], "user_hung_up");
    let (status, body) = harness
        .act(
            &hung_up,
            "accept",
            json!({"session": {"sdp_type": "answer", "sdp": ANSWER}}),
        )
        .await;
    assert_eq!((status, error_code(&body)), (StatusCode::BAD_REQUEST, 100));
    assert_eq!(harness.call_events().await.len(), 4);
}

#[tokio::test]
async fn the_user_hanging_up_an_answered_call_reports_its_duration() {
    let harness = Harness::new().await;
    harness.enable_calling().await;
    let id = harness.user_calls().await;
    harness.accept(&id, "accept").await;
    harness.advance(30);
    let path = format!("/_palomar/calls/{id}/hangup");
    assert_eq!(
        harness.send("POST", &path, Value::Null).await.0,
        StatusCode::OK
    );
    let terminate = harness.call_events().await[1].clone();
    assert_eq!(terminate["duration"], 30);
    assert_eq!(terminate["start_time"], START.to_string());
    assert_eq!(
        harness.send("POST", &path, Value::Null).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(start_paused = true)]
async fn an_unanswered_call_ends_after_the_ring_timeout() {
    let harness = Harness::new().await;
    harness.enable_calling().await;
    let id = harness.user_calls().await;
    harness.accept(&id, "pre_accept").await;
    tokio::time::advance(Duration::from_secs(44)).await;
    tokio::task::yield_now().await;
    assert_eq!(harness.call_state(&id).await["state"], "pre_accepted");
    harness.advance(45);
    tokio::time::advance(Duration::from_secs(1)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    let call = harness.call_state(&id).await;
    assert_eq!(
        (call["state"].as_str(), call["end_reason"].as_str()),
        (Some("ended"), Some("not_answered"))
    );
    let terminate = harness.call_events().await[1].clone();
    assert_eq!(terminate["status"], "COMPLETED");
    assert!(terminate.get("duration").is_none());

    // An answered call is not ended by the timer.
    let answered = harness.user_calls().await;
    harness.accept(&answered, "accept").await;
    tokio::time::advance(Duration::from_secs(60)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(harness.call_state(&answered).await["state"], "ongoing");
}

#[tokio::test]
async fn calls_need_calling_enabled_and_one_call_per_user() {
    let harness = Harness::new().await;
    let path = format!("/_palomar/sessions/{USER}/calls");
    let (status, _) = harness
        .send("POST", &path, json!({"phone_number_id": PHONE}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(harness.call_events().await.is_empty());

    harness.enable_calling().await;
    let id = harness.user_calls().await;
    let (status, _) = harness
        .send("POST", &path, json!({"phone_number_id": PHONE}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let disable = json!({"calling": {"status": "DISABLED"}});
    assert_eq!(
        harness.send("POST", SETTINGS, disable).await.0,
        StatusCode::OK
    );
    let (status, body) = harness.act(&id, "reject", json!({})).await;
    assert_eq!(
        (status, error_code(&body)),
        (StatusCode::UNAUTHORIZED, 138_000)
    );
    assert_eq!(body["error"]["message"], "(#138000) Calling not enabled");
}

#[tokio::test]
async fn invalid_call_requests_are_refused_without_changing_the_call() {
    let harness = Harness::new().await;
    harness.enable_calling().await;
    let id = harness.user_calls().await;
    let other_sdp = ANSWER.replace("a=setup:active", "a=setup:passive");
    harness.accept(&id, "pre_accept").await;
    for (action, extra) in [
        ("accept", json!({})),
        (
            "accept",
            json!({"session": {"sdp_type": "offer", "sdp": ANSWER}}),
        ),
        (
            "accept",
            json!({"session": {"sdp_type": "answer", "sdp": "hello"}}),
        ),
        (
            "accept",
            json!({"session": {"sdp_type": "answer", "sdp": other_sdp}}),
        ),
        (
            "accept",
            json!({"session": {"sdp_type": "answer", "sdp": ANSWER}, "biz_opaque_callback_data": "x".repeat(513)}),
        ),
        (
            "pre_accept",
            json!({"session": {"sdp_type": "answer", "sdp": ANSWER}}),
        ),
        ("connect", json!({})),
        ("hold", json!({})),
        (
            "accept",
            json!({"session": {"sdp_type": "answer", "sdp": ANSWER}, "recording": {"status": "ENABLED"}}),
        ),
    ] {
        let (status, body) = harness.act(&id, action, extra.clone()).await;
        assert_eq!(
            (status, error_code(&body)),
            (StatusCode::BAD_REQUEST, 100),
            "{action} {extra}"
        );
    }
    let (status, body) = harness.act("wacid.unknown", "reject", json!({})).await;
    assert_eq!((status, error_code(&body)), (StatusCode::BAD_REQUEST, 100));
    let (status, _) = harness
        .send("POST", CALLS, json!({"call_id": id, "action": "reject"}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(harness.call_state(&id).await["state"], "pre_accepted");
    assert_eq!(harness.call_events().await.len(), 1);
}
