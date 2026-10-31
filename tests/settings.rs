//! Runtime settings change behavior atomically without exposing secrets.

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

#[tokio::test]
async fn settings_patch_is_atomic_bounded_secret_free_and_preserved_by_reset() {
    let (app, _) = application(&[]);
    let path = "/_palomar/settings";
    let defaults = call(&app, Method::GET, path, None).await.1;
    for body in [
        json!({"sent_delay_ms":60001}),
        json!({"delivered_delay_ms":-1}),
        json!({"auto_read_delay_ms":60001}),
        json!({"auto_read":"true"}),
        json!({"sent_delay_ms":1.5}),
        json!({"webhook_timeout_ms":0}),
        json!({"webhook_retry_delay_ms":10001}),
        json!({"webhook_max_attempts":6}),
        json!({"auto_create_sessions":"true"}),
        json!({"auth_mode":"disabled"}),
        json!({"token":"private-marker"}),
        json!({"enforce_window":true,"unknown":false}),
    ] {
        let result = call(&app, Method::PUT, path, Some(body)).await;
        assert_eq!(result.0, StatusCode::BAD_REQUEST);
        assert!(!result.1.to_string().contains("private-marker"));
        assert_eq!(call(&app, Method::GET, path, None).await.1, defaults);
    }
    let result = call(&app, Method::PUT, path, Some(json!({"auth_mode":"strict","sent_delay_ms":0,"enforce_window":true,"auto_review_templates":false}))).await;
    assert_eq!(result.0, StatusCode::OK);
    assert_eq!(result.1["data"]["delivered_delay_ms"], 100);
    assert!(!result.1.to_string().contains("EMULATOR_TOKEN"));
    call(&app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(call(&app, Method::GET, path, None).await.1, result.1);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .uri("/v26.0/1000000000000201?access_token=wrong")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    call(
        &app,
        Method::PUT,
        path,
        Some(json!({"auth_mode":"lenient"})),
    )
    .await;
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .uri("/v26.0/1000000000000201?access_token=wrong")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test(start_paused = true)]
async fn runtime_policy_applies_and_existing_delivery_deadlines_remain_stable() {
    let (app, _) = application(&[]);
    let path = "/v26.0/1000000000000201/messages";
    let body = json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":"hello"}});
    call(
        &app,
        Method::PUT,
        "/_palomar/settings",
        Some(json!({"delivered_delay_ms":1000})),
    )
    .await;
    call(&app, Method::POST, path, Some(body.clone())).await;
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
    call(
        &app,
        Method::PUT,
        "/_palomar/settings",
        Some(json!({"delivered_delay_ms":0,"sent_delay_ms":0})),
    )
    .await;
    tokio::task::yield_now().await;
    let messages = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1;
    assert_eq!(messages["data"][0]["status"], "sent");
    tokio::time::advance(std::time::Duration::from_millis(1000)).await;
    tokio::task::yield_now().await;
    assert_eq!(
        call(&app, Method::GET, "/_palomar/conversations", None)
            .await
            .1["data"][0]["status"],
        "delivered"
    );
    call(
        &app,
        Method::PUT,
        "/_palomar/settings",
        Some(json!({"enforce_window":true,"auto_create_sessions":false})),
    )
    .await;
    call(&app, Method::POST, path, Some(body)).await;
    tokio::task::yield_now().await;
    tokio::time::advance(std::time::Duration::from_millis(1)).await;
    tokio::task::yield_now().await;
    assert_eq!(
        call(&app, Method::GET, "/_palomar/conversations", None)
            .await
            .1["data"][1]["error"]["code"],
        131_047
    );
}
