//! Simulator identities preserve delivery and service-window invariants.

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
async fn session_creation_rename_and_deletion_are_validated_and_resettable() {
    let (app, _) = application(&[]);
    let (status, created) = call(
        &app,
        Method::POST,
        "/_emulator/sessions",
        Some(json!({"wa_id":"+15551230003","name":"  Carla 🕊  ","online":false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(
        created["data"],
        json!({"wa_id":"15551230003","name":"Carla 🕊","online":false})
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/_emulator/sessions",
            Some(json!({"wa_id":"15551230003","name":"Duplicate"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let path = "/_emulator/sessions/15551230003";
    assert_eq!(
        call(&app, Method::PATCH, path, Some(json!({"name":"New name"})))
            .await
            .1["data"]["online"],
        false
    );
    for body in [
        json!({"name":" "}),
        json!({"name":"x".repeat(81)}),
        json!({"name":"bad\nname"}),
        json!({"name":42}),
        json!({"name":"name","online":true}),
    ] {
        assert_eq!(
            call(&app, Method::PATCH, path, Some(body)).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        call(&app, Method::PATCH, path, Some(json!({"online":true})))
            .await
            .1["data"]["name"],
        "New name"
    );
    assert_eq!(
        call(&app, Method::DELETE, path, None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::DELETE, path, None).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, Method::PATCH, path, Some(json!({"name":"gone"})))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    call(&app, Method::POST, "/_emulator/reset", None).await;
    assert_eq!(
        call(&app, Method::GET, "/_emulator/sessions", None).await.1["data"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test(start_paused = true)]
async fn deletion_requires_delivery_to_finish_and_clears_the_service_window() {
    let (app, _) = application(&["--enforce-window"]);
    let session = "/_emulator/sessions/15551230001";
    call(
        &app,
        Method::POST,
        &format!("{session}/messages"),
        Some(json!({"text":{"body":"hello"}})),
    )
    .await;
    call(&app, Method::PATCH, session, Some(json!({"online":false}))).await;
    let send = json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":"reply"}});
    let path = "/v26.0/1000000000000201/messages";
    assert_eq!(
        call(&app, Method::POST, path, Some(send.clone())).await.0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::DELETE, session, None).await.0,
        StatusCode::BAD_REQUEST
    );
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
    assert_eq!(
        call(&app, Method::DELETE, session, None).await.0,
        StatusCode::BAD_REQUEST
    );
    call(&app, Method::PATCH, session, Some(json!({"online":true}))).await;
    assert_eq!(
        call(&app, Method::DELETE, session, None).await.0,
        StatusCode::OK
    );
    call(
        &app,
        Method::POST,
        "/_emulator/sessions",
        Some(json!({"wa_id":"15551230001","name":"Recreated"})),
    )
    .await;
    call(&app, Method::POST, path, Some(send)).await;
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
    let messages = call(&app, Method::GET, "/_emulator/conversations", None)
        .await
        .1;
    assert_eq!(messages["data"].as_array().unwrap().len(), 3);
    assert_eq!(messages["data"][1]["status"], "delivered");
    assert_eq!(messages["data"][2]["error"]["code"], 131_047);
}

#[tokio::test]
async fn explicit_session_creation_obeys_capacity_and_shutdown() {
    let (app, state) = application(&[]);
    for n in 0..126 {
        let result = call(
            &app,
            Method::POST,
            "/_emulator/sessions",
            Some(json!({"wa_id":format!("1555999{n:04}"),"name":"User"})),
        )
        .await;
        assert_eq!(result.0, StatusCode::OK);
    }
    let extra = json!({"wa_id":"15558880000","name":"Extra"});
    assert_ne!(
        call(
            &app,
            Method::POST,
            "/_emulator/sessions",
            Some(extra.clone())
        )
        .await
        .0,
        StatusCode::OK
    );
    call(
        &app,
        Method::DELETE,
        "/_emulator/sessions/15551230002",
        None,
    )
    .await;
    assert_eq!(
        call(&app, Method::POST, "/_emulator/sessions", Some(extra))
            .await
            .0,
        StatusCode::OK
    );
    state.shutdown();
    assert_ne!(
        call(
            &app,
            Method::DELETE,
            "/_emulator/sessions/15558880000",
            None
        )
        .await
        .0,
        StatusCode::OK
    );
}
