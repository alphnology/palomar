//! Exercise the production reqwest path against a real local receiver where sockets are allowed.

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::Method,
    response::{IntoResponse, Response},
    routing::any,
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{config::Config, router, state::AppState};
use serde_json::{Value, json};
use tokio::{net::TcpListener, sync::Notify};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

#[derive(Clone, Default)]
struct Receiver {
    captured: Arc<Mutex<Option<(String, String)>>>,
    received: Arc<Notify>,
}

async fn receive(State(receiver): State<Receiver>, request: Request) -> Response {
    if request.method() == Method::GET {
        let params: std::collections::BTreeMap<String, String> =
            serde_urlencoded::from_str(request.uri().query().unwrap_or_default()).unwrap();
        assert_eq!(params["hub.mode"], "subscribe");
        assert_eq!(params["hub.verify_token"], "local-test-token");
        return params["hub.challenge"].clone().into_response();
    }
    let signature = request.headers()["x-hub-signature-256"]
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(request.headers()["content-type"], "application/json");
    assert_eq!(request.headers()["user-agent"], "facebookexternalua");
    assert!(!request.headers().contains_key("authorization"));
    let body = to_bytes(request.into_body(), 1024 * 1024).await.unwrap();
    *receiver.captured.lock().unwrap() =
        Some((String::from_utf8(body.to_vec()).unwrap(), signature));
    receiver.received.notify_one();
    "ok".into_response()
}

async fn call(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (axum::http::StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .method(method)
                .uri(path)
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

#[tokio::test]
#[ignore = "requires permission to bind and connect to a loopback socket; CI runs this explicitly"]
async fn production_http_verifies_challenge_and_posts_the_captured_signed_bytes() {
    let receiver = Receiver::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let callback = format!("http://{}/webhook", listener.local_addr().unwrap());
    let stop = CancellationToken::new();
    let server_stop = stop.clone();
    let service = Router::new()
        .route("/webhook", any(receive))
        .with_state(receiver.clone());
    let server = tokio::spawn(async move {
        axum::serve(listener, service)
            .with_graceful_shutdown(server_stop.cancelled_owned())
            .await
            .unwrap();
    });
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let state = AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap();
    let app = router(state.clone());
    let (status, result) = call(
        &app,
        Method::PUT,
        "/_palomar/webhook",
        Some(json!({"callback_url":callback,"verify_token":"local-test-token"})),
    )
    .await;
    assert!(status.is_success(), "{result}");
    let notification = receiver.received.notified();
    call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"text":{"body":"Actual HTTP 🕊️"}})),
    )
    .await;
    tokio::time::timeout(std::time::Duration::from_secs(5), notification)
        .await
        .unwrap();
    let (_, journal) = call(&app, Method::GET, "/_palomar/webhooks", None).await;
    {
        let captured = receiver.captured.lock().unwrap();
        let (body, signature) = captured.as_ref().unwrap();
        assert_eq!(body, journal["data"][0]["body"].as_str().unwrap());
        assert_eq!(
            signature,
            journal["data"][0]["headers"]["X-Hub-Signature-256"]
                .as_str()
                .unwrap()
        );
    }
    state.shutdown();
    state.wait_for_shutdown().await;
    stop.cancel();
    server.await.unwrap();
}
