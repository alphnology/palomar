//! Business-initiated calls follow Meta's "Business-initiated calls" guide: `connect`
//! needs the user's call permission and returns the call id; Meta then sends `connect`
//! with the user's SDP answer and the `RINGING`, `ACCEPTED` or `REJECTED` statuses, and
//! `terminate` when either side ends the call. Four consecutive unanswered calls revoke
//! the permission with an automatic `call_permission_reply`.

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
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tower::ServiceExt;

const PHONE: &str = "1000000000000201";
const MESSAGES: &str = "/v22.0/1000000000000201/messages";
const CALLS: &str = "/v22.0/1000000000000201/calls";
const SETTINGS: &str = "/v22.0/1000000000000201/settings";
const PERMISSIONS: &str = "/v22.0/1000000000000201/call_permissions?user_wa_id=15551230001";
/// Ana, a seeded simulated user who is online.
const USER: &str = "15551230001";
const START: u64 = 1_700_000_000;
const OFFER: &str = "v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=setup:actpass\r\n";

#[derive(Debug, Default)]
struct Receiver;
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
        let state = AppState::with_services(config, clock.clone(), Arc::new(Receiver));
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

    async fn calling(&self, settings: Value) {
        let body = json!({"calling": settings});
        assert_eq!(self.send("POST", SETTINGS, body).await.0, StatusCode::OK);
    }

    /// Chatwoot's free-form request.
    async fn request(&self) -> (StatusCode, Value) {
        let body = json!({"messaging_product": "whatsapp", "recipient_type": "individual",
            "to": USER, "type": "interactive", "interactive": {
                "type": "call_permission_request",
                "action": {"name": "call_permission_request"},
                "body": {"text": "We would like to call you about your order."}}});
        self.send("POST", MESSAGES, body).await
    }

    async fn requested(&self) -> String {
        let (status, body) = self.request().await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let id = body["messages"][0]["id"].as_str().unwrap().to_owned();
        // Let the request reach the user.
        for _ in 0..3 {
            tokio::time::advance(std::time::Duration::from_millis(100)).await;
            tokio::task::yield_now().await;
        }
        id
    }

    async fn reply(&self, context: Option<&str>, reply: Value) -> (StatusCode, Value) {
        let mut body = json!({"phone_number_id": PHONE, "type": "interactive",
            "interactive": {"type": "call_permission_reply", "call_permission_reply": reply}});
        if let Some(context) = context {
            body["context"] = json!({"message_id": context});
        }
        self.send("POST", &format!("/_palomar/sessions/{USER}/messages"), body)
            .await
    }

    async fn permission(&self) -> Value {
        let (status, body) = self.send("GET", PERMISSIONS, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }

    /// Grants Ana a temporary call permission through a request she accepts.
    async fn grant(&self) {
        let request = self.requested().await;
        let (status, body) = self
            .reply(Some(&request), json!({"response": "accept"}))
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    async fn connect(&self, extra: Value) -> (StatusCode, Value) {
        let mut body = json!({"messaging_product": "whatsapp", "to": USER, "action": "connect",
            "session": {"sdp_type": "offer", "sdp": OFFER}});
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().cloned().unwrap_or_default());
        self.send("POST", CALLS, body).await
    }

    /// Places a call and lets Meta's `connect` and `RINGING` arrive; returns the call id.
    async fn ring(&self) -> String {
        let (status, body) = self.connect(json!({})).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let id = body["calls"][0]["id"].as_str().unwrap().to_owned();
        settle(1).await;
        id
    }

    async fn simulator(&self, call_id: &str, verb: &str) -> (StatusCode, Value) {
        self.send(
            "POST",
            &format!("/_palomar/calls/{call_id}/{verb}"),
            Value::Null,
        )
        .await
    }

    async fn terminate(&self, call_id: &str) -> (StatusCode, Value) {
        let body =
            json!({"messaging_product": "whatsapp", "call_id": call_id, "action": "terminate"});
        self.send("POST", CALLS, body).await
    }

    /// Every captured webhook value as (field, value), oldest first.
    async fn webhooks(&self) -> Vec<(String, Value)> {
        let state = self.send("GET", "/_palomar/state", Value::Null).await.1;
        state["data"]["webhooks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|capture| {
                serde_json::from_str::<Value>(capture["body"].as_str().unwrap()).unwrap()
            })
            .map(|body| {
                let change = &body["entry"][0]["changes"][0];
                (
                    change["field"].as_str().unwrap().to_owned(),
                    change["value"].clone(),
                )
            })
            .collect()
    }

    /// The `calls` field events for one call: `connect`/`terminate` entries and statuses.
    async fn call_events(&self, call_id: &str) -> Vec<Value> {
        self.webhooks()
            .await
            .into_iter()
            .filter(|(field, _)| field == "calls")
            .filter_map(|(_, value)| {
                value["calls"]
                    .get(0)
                    .or_else(|| value["statuses"].get(0))
                    .cloned()
            })
            .filter(|event| event["id"] == call_id)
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

/// Lets `seconds` of engine time pass so timers fire.
async fn settle(seconds: u64) {
    tokio::time::advance(std::time::Duration::from_secs(seconds)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
}

fn code(body: &Value) -> u64 {
    body["error"]["code"].as_u64().unwrap()
}

/// What each event reports, in order: `connect`, `terminate` or a status.
fn kinds(events: &[Value]) -> Vec<&str> {
    events
        .iter()
        .map(|event| {
            event["event"]
                .as_str()
                .or_else(|| event["status"].as_str())
                .unwrap()
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn an_answered_business_call_reports_ringing_accepted_and_its_duration() {
    let harness = Harness::new().await;
    harness.calling(json!({"status": "ENABLED"})).await;
    harness.grant().await;
    let (status, body) = harness
        .connect(json!({"biz_opaque_callback_data": "ticket-9"}))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let id = body["calls"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        body,
        json!({"messaging_product": "whatsapp", "calls": [{"id": id}]})
    );
    // Meta signals the call after the API response.
    assert!(harness.call_events(&id).await.is_empty());
    settle(1).await;
    let events = harness.call_events(&id).await;
    assert_eq!(kinds(&events), ["connect", "RINGING"]);
    let connect = &events[0];
    assert_eq!(connect["direction"], "BUSINESS_INITIATED");
    assert_eq!(connect["from"], "15550100001");
    assert_eq!(connect["to"], USER);
    assert_eq!(connect["session"]["sdp_type"], "answer");
    assert!(
        connect["session"]["sdp"]
            .as_str()
            .unwrap()
            .starts_with("v=0")
    );
    assert_eq!(connect["biz_opaque_callback_data"], "ticket-9");
    assert_eq!(events[1]["type"], "call");
    assert_eq!(events[1]["recipient_id"], USER);
    assert_eq!(events[1]["biz_opaque_callback_data"], "ticket-9");

    harness.advance(5);
    assert_eq!(harness.simulator(&id, "answer").await.0, StatusCode::OK);
    assert_eq!(harness.call_state(&id).await["state"], "ongoing");
    harness.advance(30);
    assert_eq!(harness.terminate(&id).await.0, StatusCode::OK);
    let events = harness.call_events(&id).await;
    assert_eq!(
        kinds(&events),
        ["connect", "RINGING", "ACCEPTED", "terminate"]
    );
    let terminate = &events[3];
    assert_eq!(
        (
            &terminate["direction"],
            &terminate["from"],
            &terminate["to"]
        ),
        (
            &json!("BUSINESS_INITIATED"),
            &json!("15550100001"),
            &json!(USER)
        )
    );
    assert_eq!(terminate["status"], "COMPLETED");
    assert_eq!(terminate["start_time"], (START + 5).to_string());
    assert_eq!(terminate["duration"], 30);
    assert_eq!(terminate["biz_opaque_callback_data"], "ticket-9");
    let start_call = &harness.permission().await["actions"][1];
    assert_eq!(start_call["limits"][0]["current_usage"], 1);
}

#[tokio::test(start_paused = true)]
async fn declined_and_missed_business_calls_end_without_times() {
    let harness = Harness::new().await;
    harness.calling(json!({"status": "ENABLED"})).await;
    harness.grant().await;
    let declined = harness.ring().await;
    assert_eq!(
        harness.simulator(&declined, "hangup").await.0,
        StatusCode::OK
    );
    let events = harness.call_events(&declined).await;
    assert_eq!(
        kinds(&events),
        ["connect", "RINGING", "REJECTED", "terminate"]
    );
    assert!(events[3].get("duration").is_none());
    assert_eq!(
        harness.call_state(&declined).await["end_reason"],
        "user_declined"
    );

    let missed = harness.ring().await;
    settle(45).await;
    assert_eq!(
        kinds(&harness.call_events(&missed).await),
        ["connect", "RINGING", "terminate"]
    );
    assert_eq!(
        harness.call_state(&missed).await["end_reason"],
        "not_answered"
    );

    // The business may cancel before the user answers; Meta still reports COMPLETED.
    let cancelled = harness.ring().await;
    assert_eq!(harness.terminate(&cancelled).await.0, StatusCode::OK);
    let events = harness.call_events(&cancelled).await;
    assert_eq!(kinds(&events), ["connect", "RINGING", "terminate"]);
    assert_eq!(events[2]["status"], "COMPLETED");
}

#[tokio::test(start_paused = true)]
async fn four_unanswered_calls_in_a_row_revoke_the_permission() {
    let harness = Harness::new().await;
    harness.calling(json!({"status": "ENABLED"})).await;
    harness.grant().await;
    // An answered call resets the count.
    for _ in 0..3 {
        let id = harness.ring().await;
        harness.simulator(&id, "hangup").await;
    }
    let answered = harness.ring().await;
    harness.simulator(&answered, "answer").await;
    harness.terminate(&answered).await;
    for _ in 0..3 {
        let id = harness.ring().await;
        harness.simulator(&id, "hangup").await;
    }
    assert_eq!(
        harness.permission().await["permission"]["status"],
        "temporary"
    );
    harness.ring().await;
    settle(45).await;

    let (_, revocation) = harness
        .webhooks()
        .await
        .into_iter()
        .rev()
        .find(|(field, _)| field == "messages")
        .unwrap();
    let message = &revocation["messages"][0];
    assert_eq!(
        message["interactive"],
        json!({"type": "call_permission_reply", "call_permission_reply":
            {"response": "reject", "response_source": "automatic"}})
    );
    assert!(message.get("context").is_none());
    assert_eq!(
        harness.permission().await["permission"]["status"],
        "no_permission"
    );
    let (status, body) = harness.connect(json!({})).await;
    assert_eq!((status, code(&body)), (StatusCode::UNAUTHORIZED, 138_006));
}

#[tokio::test(start_paused = true)]
async fn connect_is_refused_without_calling_permission_a_callee_or_a_free_line() {
    let harness = Harness::new().await;
    let (status, body) = harness.connect(json!({})).await;
    assert_eq!((status, code(&body)), (StatusCode::UNAUTHORIZED, 138_000));
    harness.calling(json!({"status": "ENABLED"})).await;
    let (status, body) = harness.connect(json!({})).await;
    assert_eq!((status, code(&body)), (StatusCode::UNAUTHORIZED, 138_006));
    let (status, body) = harness.connect(json!({"to": "15559990000"})).await;
    assert_eq!((status, code(&body)), (StatusCode::BAD_REQUEST, 138_001));

    harness.grant().await;
    let id = harness.ring().await;
    let (status, body) = harness.connect(json!({})).await;
    assert_eq!((status, code(&body)), (StatusCode::BAD_REQUEST, 138_003));
    for invalid in [
        json!({"session": {"sdp_type": "answer", "sdp": OFFER}}),
        json!({"session": {"sdp_type": "offer", "sdp": "hello"}}),
        json!({"biz_opaque_callback_data": "x".repeat(513)}),
    ] {
        let (status, body) = harness.connect(invalid.clone()).await;
        assert_eq!(
            (status, code(&body)),
            (StatusCode::BAD_REQUEST, 100),
            "{invalid}"
        );
    }
    // Only terminate applies to a business call, and only the user answers it.
    let accept = json!({"messaging_product": "whatsapp", "call_id": id, "action": "accept",
        "session": {"sdp_type": "answer", "sdp": OFFER}});
    let (status, body) = harness.send("POST", CALLS, accept).await;
    assert_eq!((status, code(&body)), (StatusCode::BAD_REQUEST, 100));
    let user_call = harness
        .send(
            "POST",
            "/_palomar/sessions/15551230002/calls",
            json!({"phone_number_id": PHONE}),
        )
        .await
        .1;
    let user_call = user_call["data"]["id"].as_str().unwrap();
    assert_eq!(
        harness.simulator(user_call, "answer").await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(harness.call_state(&id).await["state"], "ringing");
}
