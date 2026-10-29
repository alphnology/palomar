//! Stream contracts run in process so ordering and overflow never rely on TCP or sleeps.

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{config::Config, router, state::AppState};
use serde_json::Value;
use tower::ServiceExt;

fn application() -> (Router, AppState) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let state = AppState::new(Config::from_arg_matches(&matches).unwrap());
    (router(state.clone()), state)
}

async fn get(app: &Router, path: &str) -> axum::response::Response {
    app.clone()
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .uri(path)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn event(body: &mut Body) -> Value {
    let frame = tokio::time::timeout(std::time::Duration::from_secs(1), body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let data = frame.into_data().unwrap();
    let text = std::str::from_utf8(&data).unwrap();
    let json = text
        .lines()
        .find_map(|line| line.strip_prefix("data:"))
        .unwrap();
    serde_json::from_str(json).unwrap()
}

#[tokio::test(start_paused = true)]
async fn connection_snapshot_is_followed_by_ordered_reset_and_request_events() {
    let (app, _) = application();
    let response = get(&app, "/_emulator/events").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "text/event-stream");
    assert_eq!(response.headers()["cache-control"], "no-cache");
    let mut stream = response.into_body();
    let snapshot = event(&mut stream).await;
    assert_eq!(snapshot["type"], "snapshot");
    assert_eq!(
        snapshot["data"]["state"]["data"]["sessions"]["15551230001"]["name"],
        "Ana"
    );
    assert_eq!(snapshot["data"]["missed_events"], 0);
    let connected = event(&mut stream).await;
    assert_eq!(connected["type"], "request_recorded");
    let reset = app
        .clone()
        .oneshot(
            Request::post("/_emulator/reset")
                .header("host", "localhost:4590")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reset.status(), StatusCode::OK);
    let reset_event = event(&mut stream).await;
    assert_eq!(reset_event["type"], "state_reset");
    let completed = event(&mut stream).await;
    assert_eq!(completed["type"], "request_recorded");
    assert!(snapshot["id"].as_u64() < connected["id"].as_u64());
    assert!(connected["id"].as_u64() < reset_event["id"].as_u64());
    assert!(reset_event["id"].as_u64() < completed["id"].as_u64());
}

#[tokio::test(start_paused = true)]
async fn slow_consumers_receive_fresh_snapshots_then_resume_without_stale_events() {
    let (app, _) = application();
    let mut stream = get(&app, "/_emulator/events").await.into_body();
    event(&mut stream).await;
    event(&mut stream).await;
    for _ in 0..200 {
        get(&app, "/_emulator/health").await;
    }
    let recovered = event(&mut stream).await;
    assert_eq!(recovered["type"], "snapshot");
    assert!(recovered["data"]["missed_events"].as_u64().unwrap() > 0);
    assert_eq!(
        recovered["data"]["state"]["requests"]
            .as_array()
            .unwrap()
            .len(),
        201
    );
    get(&app, "/_emulator/health").await;
    let next = event(&mut stream).await;
    assert_eq!(next["type"], "request_recorded");
    assert_eq!(
        next["id"].as_u64().unwrap(),
        recovered["id"].as_u64().unwrap() + 1
    );
}

#[tokio::test(start_paused = true)]
async fn reconnect_receives_current_state_instead_of_replaying_an_old_event_id() {
    let (app, _) = application();
    let mut first = get(&app, "/_emulator/events").await.into_body();
    let before = event(&mut first).await;
    drop(first);
    get(&app, "/_emulator/health").await;
    let response = app
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .uri("/_emulator/events")
                .header("last-event-id", "0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let mut second = response.into_body();
    let after = event(&mut second).await;
    assert_eq!(after["type"], "snapshot");
    assert!(after["id"].as_u64() > before["id"].as_u64());
    assert_eq!(
        after["data"]["state"]["requests"].as_array().unwrap().len(),
        2
    );
}

#[tokio::test(start_paused = true)]
async fn connection_budget_is_released_when_a_client_disconnects() {
    let (app, _) = application();
    let mut connections = Vec::new();
    for _ in 0..32 {
        let response = get(&app, "/_emulator/events").await;
        assert_eq!(response.status(), StatusCode::OK);
        connections.push(response);
    }
    assert_eq!(
        get(&app, "/_emulator/events").await.status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    connections.pop();
    assert_eq!(
        get(&app, "/_emulator/events").await.status(),
        StatusCode::OK
    );
    // Limits belong to this emulator, not the process.
    let (other, _) = application();
    assert_eq!(
        get(&other, "/_emulator/events").await.status(),
        StatusCode::OK
    );
}

#[tokio::test(start_paused = true)]
async fn shutdown_closes_streams_and_refuses_new_connections() {
    let (app, state) = application();
    let mut stream = get(&app, "/_emulator/events").await.into_body();
    event(&mut stream).await;
    state.shutdown();
    assert!(stream.frame().await.is_none());
    assert_eq!(
        get(&app, "/_emulator/events").await.status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test(start_paused = true)]
async fn stream_payloads_do_not_include_credentials_or_submitted_urls() {
    let (app, _) = application();
    let mut stream = get(&app, "/_emulator/events").await.into_body();
    event(&mut stream).await;
    event(&mut stream).await;
    get(&app, "/v26.0/secret-path?access_token=private-token").await;
    let text = event(&mut stream).await.to_string();
    assert!(!text.contains("secret-path"));
    assert!(!text.contains("private-token"));
    assert!(!text.contains("EMULATOR_TOKEN"));
}

#[tokio::test(start_paused = true)]
async fn user_messages_publish_message_and_signed_webhook_events_in_commit_order() {
    let (app, _) = application();
    let mut stream = get(&app, "/_emulator/events").await.into_body();
    event(&mut stream).await;
    event(&mut stream).await;
    let response = app
        .oneshot(
            Request::post("/_emulator/sessions/15551230001/messages")
                .header("host", "localhost:4590")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"type":"text","text":{"body":"Hello from Ana"}}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let message = event(&mut stream).await;
    let webhook = event(&mut stream).await;
    let completed = event(&mut stream).await;
    assert_eq!(message["type"], "message_changed");
    assert_eq!(message["data"]["body"], "Hello from Ana");
    assert_eq!(webhook["type"], "webhook_recorded");
    assert!(
        webhook["data"]["headers"]["X-Hub-Signature-256"]
            .as_str()
            .unwrap()
            .starts_with("sha256=")
    );
    assert_eq!(completed["type"], "request_recorded");
    assert!(message["id"].as_u64() < webhook["id"].as_u64());
    assert!(webhook["id"].as_u64() < completed["id"].as_u64());
}

#[tokio::test(start_paused = true)]
async fn business_events_precede_request_completion_and_restore_in_snapshots() {
    let (app, _) = application();
    let mut stream = get(&app, "/_emulator/events").await.into_body();
    event(&mut stream).await;
    event(&mut stream).await;
    let created = app
        .clone()
        .oneshot(
            Request::post("/_emulator/businesses")
                .header("host", "localhost:4590")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"Second"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    let changed = event(&mut stream).await;
    assert_eq!(changed["type"], "business_changed");
    assert_eq!(changed["data"]["name"], "Second");
    let id = changed["data"]["id"].as_str().unwrap();
    assert_eq!(event(&mut stream).await["type"], "request_recorded");
    let mut fresh = get(&app, "/_emulator/events").await.into_body();
    assert_eq!(
        event(&mut fresh).await["data"]["state"]["data"]["businesses"][id]["name"],
        "Second"
    );
    // The second stream's completed request is observable on the first stream.
    assert_eq!(event(&mut stream).await["type"], "request_recorded");
    let removed = app
        .clone()
        .oneshot(
            Request::delete(format!("/_emulator/businesses/{id}"))
                .header("host", "localhost:4590")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(removed.status(), StatusCode::OK);
    let deleted = event(&mut stream).await;
    assert_eq!(deleted["type"], "business_deleted");
    assert_eq!(deleted["data"], id);
    assert_eq!(event(&mut stream).await["type"], "request_recorded");
}
