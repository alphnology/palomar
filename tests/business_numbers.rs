//! Multiple business numbers have isolated lifecycles, media, and conversations.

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
async fn provisioned_numbers_are_deregistered_isolated_and_discoverable() {
    let (app, _) = application(&[]);
    let (status, created) = call(
        &app,
        Method::POST,
        "/_emulator/phone_numbers",
        Some(json!({"display_phone_number":"+15550100002","verified_name":"Second business"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["data"]["id"].as_str().unwrap();
    assert_eq!(id.len(), 16);
    let numbers = call(
        &app,
        Method::GET,
        "/v26.0/1000000000000101/phone_numbers",
        None,
    )
    .await
    .1;
    assert_eq!(numbers["data"].as_array().unwrap().len(), 2);
    let path = format!("/v26.0/{id}");
    assert_eq!(
        call(&app, Method::GET, &path, None).await.1["verified_name"],
        "Second business"
    );
    let send = json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":"Hello"}});
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("{path}/messages"),
            Some(send.clone())
        )
        .await
        .1["error"]["code"],
        133_010
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("{path}/register"),
            Some(json!({"messaging_product":"whatsapp","pin":"123456"}))
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::POST, &format!("{path}/messages"), Some(send))
            .await
            .0,
        StatusCode::OK
    );
    let state = call(&app, Method::GET, "/_emulator/state", None).await.1;
    assert_eq!(state["data"]["blocked_users"][id], json!([]));
    assert_eq!(
        state["data"]["phone_settings"][id]["two_step_enabled"],
        true
    );
    assert!(!state.to_string().contains("123456"));
    call(&app, Method::POST, "/_emulator/reset", None).await;
    let fresh = call(
        &app,
        Method::POST,
        "/_emulator/phone_numbers",
        Some(json!({"display_phone_number":"15550100002","verified_name":"New"})),
    )
    .await
    .1;
    assert_ne!(fresh["data"]["id"], id);
}

#[tokio::test]
async fn phone_provisioning_rejects_duplicates_malformed_fields_and_capacity() {
    let (app, _) = application(&[]);
    for body in [
        json!({"display_phone_number":"+1 555","verified_name":"x"}),
        json!({"display_phone_number":"15550100001","verified_name":"duplicate seeded"}),
        json!({"display_phone_number":"15550100002","verified_name":" "}),
        json!({"display_phone_number":"15550100002","verified_name":"x".repeat(101)}),
        json!({"display_phone_number":"15550100002","verified_name":"bad\nname"}),
    ] {
        assert_eq!(
            call(&app, Method::POST, "/_emulator/phone_numbers", Some(body))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    for number in 0..31 {
        assert_eq!(call(&app, Method::POST, "/_emulator/phone_numbers", Some(json!({"display_phone_number":format!("1555888{number:04}"),"verified_name":"Business"}))).await.0, StatusCode::OK);
    }
    assert_ne!(
        call(
            &app,
            Method::POST,
            "/_emulator/phone_numbers",
            Some(json!({"display_phone_number":"15559990000","verified_name":"Excess"}))
        )
        .await
        .0,
        StatusCode::OK
    );
}
