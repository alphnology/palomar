//! Calling settings follow Meta's Calling API reference: `POST /{phone}/settings` with a
//! `calling` object updates them and `GET /{phone}/settings` reads them back. The
//! request shapes are the ones Chatwoot's `WhatsApp` calling sends.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{config::Config, router, state::AppState};
use serde_json::{Value, json};
use tower::ServiceExt;

const SETTINGS: &str = "/v22.0/1000000000000201/settings";

fn app() -> Router {
    let args = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--auth-mode", "strict"]);
    router(AppState::new(Config::from_arg_matches(&args).unwrap()).unwrap())
}

async fn send(app: &Router, method: Method, body: String) -> (StatusCode, Value) {
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(method)
        .uri(SETTINGS)
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn update(app: &Router, body: Value) -> (StatusCode, Value) {
    send(app, Method::POST, body.to_string()).await
}

async fn read(app: &Router) -> Value {
    let (status, value) = send(app, Method::GET, String::new()).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value
}

fn weekly() -> Value {
    json!([
        {"day_of_week": "MONDAY", "open_time": "0900", "close_time": "1700"},
        {"day_of_week": "TUESDAY", "open_time": "0900", "close_time": "1700"}
    ])
}

#[tokio::test]
async fn calling_is_disabled_until_enabled() {
    let app = app();
    assert_eq!(
        read(&app).await,
        json!({"calling": {
            "status": "DISABLED",
            "call_icon_visibility": "DEFAULT",
            "callback_permission_status": "DISABLED"
        }})
    );
}

#[tokio::test]
async fn chatwoot_enable_sequence_reads_back() {
    let app = app();
    for body in [
        json!({"calling": {"status": "ENABLED"}}),
        json!({"calling": {"callback_permission_status": "ENABLED"}}),
        json!({"calling": {"call_hours": {
            "status": "ENABLED",
            "timezone_id": "America/Santo_Domingo",
            "weekly_operating_hours": weekly()
        }}}),
    ] {
        let (status, value) = update(&app, body).await;
        assert_eq!((status, value), (StatusCode::OK, json!({"success": true})));
    }
    assert_eq!(
        read(&app).await,
        json!({"calling": {
            "status": "ENABLED",
            "call_icon_visibility": "DEFAULT",
            "call_hours": {
                "status": "ENABLED",
                "timezone_id": "America/Santo_Domingo",
                "weekly_operating_hours": weekly(),
                "holiday_schedule": []
            },
            "callback_permission_status": "ENABLED"
        }})
    );
}

#[tokio::test]
async fn invalid_updates_are_invalid_parameter_errors_and_change_nothing() {
    let app = app();
    update(&app, json!({"calling": {"status": "ENABLED"}})).await;
    let before = read(&app).await;
    let rejected = [
        json!({}),
        json!({"calling": {}}),
        json!({"calling": {"status": "ON"}}),
        json!({"calling": {"status": 1}}),
        json!({"calling": {"video": {"status": "ENABLED"}}}),
        json!({"calling": {"sip": {"status": "ENABLED"}}}),
        json!({"calling": {"call_hours": {
            "status": "ENABLED", "timezone_id": "America/Manaus", "weekly_operating_hours": []
        }}}),
        json!({"calling": {"call_hours": {
            "status": "ENABLED",
            "timezone_id": "America/Manaus",
            "weekly_operating_hours": [
                {"day_of_week": "MONDAY", "open_time": "0900", "close_time": "1200"},
                {"day_of_week": "MONDAY", "open_time": "1100", "close_time": "1400"}
            ]
        }}}),
        json!({"payload_encryption": {"status": "ENABLED"}}),
    ];
    for body in rejected {
        let (status, error) = update(&app, body.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(error["error"]["code"], 100, "{body}");
    }
    assert_eq!(read(&app).await, before);
}

#[tokio::test]
async fn settings_require_a_known_phone_number() {
    let app = app();
    let request = Request::builder()
        .header("host", "localhost:4590")
        .uri("/v22.0/999999999999999/settings")
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}
