//! Call permissions follow Meta's "Obtain user call permissions" guide: the business
//! sends a `call_permission_request` interactive message (the body Chatwoot sends), the
//! user answers with a `call_permission_reply` message webhook whose context is the
//! request, and `GET /{phone}/call_permissions` reports the state. Requests are limited
//! to 1 per 24 hours and 2 per 7 days per user, reset by a connected call.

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
const DAY: u64 = 24 * 60 * 60;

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

    /// The newest `messages` webhook value carrying a `call_permission_reply`.
    async fn last_permission_reply(&self) -> Value {
        let state = self.send("GET", "/_palomar/state", Value::Null).await.1;
        state["data"]["webhooks"]
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .map(|capture| {
                serde_json::from_str::<Value>(capture["body"].as_str().unwrap()).unwrap()
            })
            .map(|body| body["entry"][0]["changes"][0]["value"]["messages"][0].clone())
            .find(|message| message["interactive"]["type"] == "call_permission_reply")
            .unwrap()
    }

    async fn connect(&self) -> (StatusCode, Value) {
        let body = json!({"messaging_product": "whatsapp", "to": USER, "action": "connect",
            "session": {"sdp_type": "offer", "sdp": "v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\n"}});
        self.send("POST", CALLS, body).await
    }

    fn advance(&self, seconds: u64) {
        self.clock.0.fetch_add(seconds, Ordering::Relaxed);
    }
}

fn code(body: &Value) -> u64 {
    body["error"]["code"].as_u64().unwrap()
}

#[tokio::test(start_paused = true)]
async fn an_accepted_request_grants_a_temporary_permission_for_seven_days() {
    let harness = Harness::new().await;
    harness.calling(json!({"status": "ENABLED"})).await;
    let permission = harness.permission().await;
    assert_eq!(permission["permission"], json!({"status": "no_permission"}));
    let (status, body) = harness.connect().await;
    assert_eq!((status, code(&body)), (StatusCode::UNAUTHORIZED, 138_006));

    let request = harness.requested().await;
    let (status, body) = harness
        .reply(Some(&request), json!({"response": "accept"}))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let reply = harness.last_permission_reply().await;
    assert_eq!(reply["type"], "interactive");
    assert_eq!(reply["context"]["id"], request.as_str());
    assert_eq!(
        reply["interactive"]["call_permission_reply"],
        json!({"response": "accept", "is_permanent": false,
            "expiration_timestamp": (START + 7 * DAY).to_string(), "response_source": "user_action"})
    );
    let permission = harness.permission().await;
    assert_eq!(
        permission["permission"],
        json!({"status": "temporary", "expiration_time": START + 7 * DAY})
    );
    assert_eq!(permission["actions"][1]["action_name"], "start_call");
    assert_eq!(permission["actions"][1]["can_perform_action"], true);
    // With permission, the business can place the call.
    let (status, body) = harness.connect().await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["calls"][0]["id"].as_str().is_some());

    harness.advance(7 * DAY);
    assert_eq!(
        harness.permission().await["permission"]["status"],
        "no_permission"
    );
}

#[tokio::test(start_paused = true)]
async fn requests_are_limited_and_only_the_newest_can_be_answered() {
    let harness = Harness::new().await;
    harness.calling(json!({"status": "ENABLED"})).await;
    let first = harness.requested().await;
    let (status, body) = harness.request().await;
    assert_eq!((status, code(&body)), (StatusCode::BAD_REQUEST, 138_009));
    let limits = &harness.permission().await["actions"][0];
    assert_eq!(limits["can_perform_action"], false);
    assert_eq!(
        limits["limits"],
        json!([{"time_period": "PT24H", "max_allowed": 1, "current_usage": 1},
            {"time_period": "P7D", "max_allowed": 2, "current_usage": 1}])
    );

    harness.advance(DAY);
    let second = harness.requested().await;
    let (status, _) = harness
        .reply(Some(&first), json!({"response": "accept"}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    harness.advance(DAY);
    let (status, body) = harness.request().await;
    assert_eq!((status, code(&body)), (StatusCode::BAD_REQUEST, 138_009));

    let (status, _) = harness
        .reply(Some(&second), json!({"response": "reject"}))
        .await;
    assert_eq!(status, StatusCode::OK);
    let reply = harness.last_permission_reply().await;
    assert_eq!(
        reply["interactive"]["call_permission_reply"],
        json!({"response": "reject", "response_source": "user_action"})
    );
    assert_eq!(
        harness.permission().await["permission"]["status"],
        "no_permission"
    );
    for invalid in [
        json!({"response": "maybe"}),
        json!({"response": "reject", "is_permanent": true}),
        json!({"response": "accept", "response_source": "automatic"}),
    ] {
        let (status, _) = harness.reply(Some(&second), invalid.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid}");
    }
}

#[tokio::test(start_paused = true)]
async fn permanent_permission_blocks_new_requests_until_revoked_from_the_profile() {
    let harness = Harness::new().await;
    harness.calling(json!({"status": "ENABLED"})).await;
    let request = harness.requested().await;
    let accept = json!({"response": "accept", "is_permanent": true});
    assert_eq!(
        harness.reply(Some(&request), accept).await.0,
        StatusCode::OK
    );
    let reply = harness.last_permission_reply().await;
    assert_eq!(
        reply["interactive"]["call_permission_reply"],
        json!({"response": "accept", "is_permanent": true, "response_source": "user_action"})
    );
    assert_eq!(
        harness.permission().await["permission"],
        json!({"status": "permanent"})
    );
    harness.advance(8 * DAY);
    let (status, body) = harness.request().await;
    assert_eq!((status, code(&body)), (StatusCode::BAD_REQUEST, 138_017));

    // From the business profile: no context.
    let (status, _) = harness.reply(None, json!({"response": "reject"})).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        harness
            .last_permission_reply()
            .await
            .get("context")
            .is_none()
    );
    assert_eq!(harness.request().await.0, StatusCode::OK);
}

#[tokio::test(start_paused = true)]
async fn calling_must_be_enabled_and_requests_take_no_header_or_footer() {
    let harness = Harness::new().await;
    let (status, body) = harness.request().await;
    assert_eq!((status, code(&body)), (StatusCode::UNAUTHORIZED, 138_000));
    let (status, body) = harness.send("GET", PERMISSIONS, Value::Null).await;
    assert_eq!((status, code(&body)), (StatusCode::UNAUTHORIZED, 138_000));

    harness.calling(json!({"status": "ENABLED"})).await;
    for interactive in [
        json!({"type": "call_permission_request", "action": {"name": "call_permission_request"},
            "footer": {"text": "Thanks"}}),
        json!({"type": "call_permission_request", "action": {"name": "send_location"}}),
        json!({"type": "button", "action": {"name": "call_permission_request"}, "body": {"text": "Hi"}}),
    ] {
        let body = json!({"messaging_product": "whatsapp", "to": USER, "type": "interactive",
            "interactive": interactive});
        assert_eq!(
            harness.send("POST", MESSAGES, body).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    let without_body = json!({"messaging_product": "whatsapp", "to": USER, "type": "interactive",
        "interactive": {"type": "call_permission_request", "action": {"name": "call_permission_request"}}});
    assert_eq!(
        harness.send("POST", MESSAGES, without_body).await.0,
        StatusCode::OK
    );
}

#[tokio::test(start_paused = true)]
async fn a_user_call_grants_callback_permission_and_a_connected_call_resets_limits() {
    let harness = Harness::new().await;
    harness
        .calling(json!({"status": "ENABLED", "callback_permission_status": "ENABLED"}))
        .await;
    harness.requested().await;
    let (status, call) = harness
        .send(
            "POST",
            &format!("/_palomar/sessions/{USER}/calls"),
            json!({"phone_number_id": PHONE}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let call_id = call["data"]["id"].as_str().unwrap();
    let reply = harness.last_permission_reply().await;
    assert_eq!(reply["context"]["id"], call_id);
    assert_eq!(
        reply["interactive"]["call_permission_reply"],
        json!({"response": "accept", "is_permanent": false,
            "expiration_timestamp": (START + 7 * DAY).to_string(), "response_source": "automatic"})
    );
    assert_eq!(
        harness.permission().await["permission"]["status"],
        "temporary"
    );

    let (status, body) = harness.request().await;
    assert_eq!((status, code(&body)), (StatusCode::BAD_REQUEST, 138_009));
    let answer = json!({"messaging_product": "whatsapp", "call_id": call_id, "action": "accept",
        "session": {"sdp_type": "answer", "sdp": "v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\n"}});
    assert_eq!(harness.send("POST", CALLS, answer).await.0, StatusCode::OK);
    assert_eq!(harness.request().await.0, StatusCode::OK);
}
