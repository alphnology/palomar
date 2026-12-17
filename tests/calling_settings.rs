//! Calling settings follow Meta's Calling API reference: `POST /{phone}/settings` with a
//! `calling` object updates them and `GET /{phone}/settings` reads them back. The
//! request shapes are the ones Chatwoot's `WhatsApp` calling sends. `call_permission_mode`
//! follows Meta's call settings guide; quality-based calling is not emulated.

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

fn state() -> AppState {
    let args = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--auth-mode", "strict"]);
    AppState::new(Config::from_arg_matches(&args).unwrap()).unwrap()
}

fn app() -> Router {
    router(state())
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
async fn bare_sip_disable_is_idempotent_and_preserves_graph_calling() {
    let app = app();
    for status in ["DISABLED", "ENABLED"] {
        assert_eq!(
            update(&app, json!({"calling":{"status":status}})).await.0,
            StatusCode::OK
        );
        let before = read(&app).await;
        for _ in 0..2 {
            assert_eq!(
                update(&app, json!({"calling":{"sip":{"status":"DISABLED"}}})).await,
                (StatusCode::OK, json!({"success":true}))
            );
            assert_eq!(read(&app).await, before);
        }
        for sip in [
            json!({"status":"ENABLED"}),
            json!({"status":"DISABLED","servers":[]}),
            json!({"status":"DISABLED","webhook_delivery":"DISABLED"}),
            json!({"status":"disabled"}),
            json!({}),
            json!(false),
        ] {
            assert_eq!(
                update(
                    &app,
                    json!({"calling":{"sip":sip,"call_icon_visibility":"DISABLE_ALL"}})
                )
                .await
                .0,
                StatusCode::BAD_REQUEST
            );
            assert_eq!(read(&app).await, before);
        }
    }
    assert_eq!(
        update(
            &app,
            json!({"calling":{"sip":{"status":"DISABLED"},"call_icon_visibility":"DISABLE_ALL"}})
        )
        .await
        .0,
        StatusCode::OK
    );
    let after = read(&app).await;
    assert_eq!(after["calling"]["status"], "ENABLED");
    assert_eq!(after["calling"]["call_icon_visibility"], "DISABLE_ALL");
    assert!(after["calling"].get("sip").is_none());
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
            "callback_permission_status": "ENABLED",
            "call_permission_mode": "ALLOW_APPROVED_PERMISSION_ONLY"
        }})
    );
}

#[tokio::test]
async fn call_permission_mode_round_trips_and_is_kept_when_omitted() {
    let app = app();
    let (status, value) = update(
        &app,
        json!({"calling": {"call_permission_mode": "ALLOW_APPROVED_PERMISSION_ONLY"}}),
    )
    .await;
    assert_eq!((status, value), (StatusCode::OK, json!({"success": true})));
    let calling = read(&app).await["calling"].clone();
    assert_eq!(calling["status"], "DISABLED");
    assert_eq!(
        calling["call_permission_mode"],
        "ALLOW_APPROVED_PERMISSION_ONLY"
    );
    for body in [
        json!({"calling": {"status": "ENABLED"}}),
        json!({"calling": {"call_icon_visibility": "DISABLE_ALL"}}),
        json!({"calling": {"status": "DISABLED"}}),
    ] {
        let (status, value) = update(&app, body).await;
        assert_eq!((status, value), (StatusCode::OK, json!({"success": true})));
        assert_eq!(
            read(&app).await["calling"]["call_permission_mode"],
            "ALLOW_APPROVED_PERMISSION_ONLY"
        );
    }
}

#[tokio::test]
async fn enabling_with_the_mode_in_one_request_succeeds() {
    let app = app();
    let (status, value) = update(
        &app,
        json!({"calling": {
            "status": "ENABLED",
            "call_permission_mode": "ALLOW_APPROVED_PERMISSION_ONLY"
        }}),
    )
    .await;
    assert_eq!((status, value), (StatusCode::OK, json!({"success": true})));
    let calling = read(&app).await["calling"].clone();
    assert_eq!(calling["status"], "ENABLED");
    assert_eq!(
        calling["call_permission_mode"],
        "ALLOW_APPROVED_PERMISSION_ONLY"
    );
}

#[tokio::test]
async fn opting_in_to_quality_based_calling_is_refused_and_changes_nothing() {
    let app = app();
    let before = read(&app).await;
    for body in [
        json!({"calling": {"call_permission_mode": "ALLOW_UNLESS_PERMISSION_REVOKED"}}),
        json!({"calling": {
            "status": "ENABLED",
            "call_permission_mode": "ALLOW_UNLESS_PERMISSION_REVOKED"
        }}),
    ] {
        let (status, error) = update(&app, body.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(error["error"]["code"], 100, "{body}");
        assert_eq!(
            error["error"]["error_data"]["details"],
            "Quality-based business-initiated calling (ALLOW_UNLESS_PERMISSION_REVOKED) is not emulated."
        );
    }
    assert_eq!(read(&app).await, before);
}

#[tokio::test]
async fn the_mode_survives_a_checkpoint_restore() {
    let state = state();
    update(
        &router(state.clone()),
        json!({"calling": {"status": "ENABLED"}}),
    )
    .await;
    let file = std::env::temp_dir().join(format!(
        "palomar-call-permission-mode-{}.json",
        std::process::id()
    ));
    state.save_checkpoint(&file).unwrap();
    let restored = self::state();
    restored.restore_checkpoint(&file).unwrap();
    assert_eq!(
        read(&router(restored)).await["calling"]["call_permission_mode"],
        "ALLOW_APPROVED_PERMISSION_ONLY"
    );
    // A checkpoint written before the mode existed: an enabled number gets the default
    // that enabling the Calling API sets, and a disabled one stays without a mode.
    let mut checkpoint: Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    strip(&mut checkpoint, "call_permission_mode");
    std::fs::write(&file, checkpoint.to_string()).unwrap();
    let upgraded = self::state();
    upgraded.restore_checkpoint(&file).unwrap();
    assert_eq!(
        read(&router(upgraded)).await["calling"]["call_permission_mode"],
        "ALLOW_APPROVED_PERMISSION_ONLY"
    );
    std::fs::remove_file(&file).unwrap();
    let _ = std::fs::remove_dir_all(file.with_extension("json.media"));
}

fn strip(value: &mut Value, key: &str) {
    match value {
        Value::Object(map) => {
            map.remove(key);
            map.values_mut().for_each(|child| strip(child, key));
        }
        Value::Array(items) => items.iter_mut().for_each(|child| strip(child, key)),
        _ => {}
    }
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
        json!({"calling": {"call_permission_mode": "ALWAYS"}}),
        json!({"calling": {"call_permission_mode": "allow_approved_permission_only"}}),
        json!({"calling": {"call_permission_mode": 1}}),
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
