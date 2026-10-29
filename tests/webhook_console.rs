//! Event configuration and synthetic sends exercise the real router and signed transport.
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
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
#[derive(Debug, Default)]
struct Receiver(Mutex<Vec<TransportRequest>>, std::sync::atomic::AtomicBool);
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
        let pending =
            request.method == Method::Post && self.1.load(std::sync::atomic::Ordering::Relaxed);
        self.0.lock().unwrap().push(request);
        if pending {
            return Box::pin(std::future::pending());
        }
        Box::pin(async move { Ok(TransportResponse { status: 200, body }) })
    }
}
#[derive(Debug)]
struct FixedClock;
impl palomar::clock::Clock for FixedClock {
    fn now_seconds(&self) -> u64 {
        1_700_000_000
    }
}
fn app() -> (Router, AppState, Arc<Receiver>) {
    let config = Config::from_arg_matches(
        &Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from(["palomar"]),
    )
    .unwrap();
    let receiver = Arc::new(Receiver::default());
    let state = AppState::with_services(config, Arc::new(FixedClock), receiver.clone());
    (router(state.clone()), state, receiver)
}
async fn call(app: &Router, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let response = app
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
    (
        response.status(),
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
}
fn command(field: &str, scenario: &str) -> Value {
    json!({"field":field,"version":"v26.0","scenario":scenario,"waba_id":"1000000000000101","phone_number_id":"1000000000000201"})
}
async fn configure(app: &Router) {
    assert_eq!(call(app,"PUT","/_emulator/webhook",json!({"scope":"app","callback_url":"http://receiver.test/cb?private=value","verify_token":"verify","fields":[]})).await.0,StatusCode::OK);
}
async fn snapshot(app: &Router) -> Value {
    call(app, "GET", "/_emulator/state", Value::Null).await.1
}
#[tokio::test]
async fn fields_versions_are_atomic_app_wide_and_visible_through_graph() {
    let (app, _, _) = app();
    let catalog = call(&app, "GET", "/_emulator/webhook-fields", Value::Null)
        .await
        .1;
    assert!(
        catalog["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|field| field["name"] == "account_alerts" && field["scenarios"] == json!([]))
    );
    configure(&app).await;
    let valid = json!({"fields":["messages"],"versions":{"messages":"v26.0"}});
    assert_eq!(
        call(&app, "PUT", "/_emulator/webhook-fields", valid.clone())
            .await
            .0,
        StatusCode::OK
    );
    for invalid in [
        json!({"fields":["unknown"]}),
        json!({"fields":["messages"],"versions":{"messages":"v25.0"}}),
        json!({"fields":[],"versions":{"messages":"v26.0"}}),
    ] {
        assert_eq!(
            call(&app, "PUT", "/_emulator/webhook-fields", invalid)
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            snapshot(&app).await["data"]["subscriptions"]["versions"],
            valid["versions"]
        );
    }
    let graph = call(
        &app,
        "GET",
        "/v26.0/1000000000000001/subscriptions",
        Value::Null,
    )
    .await
    .1;
    assert_eq!(
        graph["data"][0]["fields"],
        json!([{"name":"messages","version":"v26.0"}])
    );
    call(&app, "POST", "/_emulator/reset", json!({})).await;
    assert!(
        snapshot(&app).await["data"]["subscriptions"]
            .get("versions")
            .is_none()
    );
}
#[tokio::test]
async fn previews_do_not_send_and_tests_deliver_signed_while_unsubscribed_without_business_mutations()
 {
    use hmac::{Hmac, Mac};
    let (app, _, receiver) = app();
    configure(&app).await;
    let before = snapshot(&app).await;
    let test = command("messages", "received");
    let preview = call(
        &app,
        "POST",
        "/_emulator/webhook-tests/preview",
        test.clone(),
    )
    .await;
    assert_eq!(preview.0, StatusCode::OK);
    assert_eq!(preview.1["subscribed"], false);
    assert_eq!(preview.1["endpoint"], "http://receiver.test/cb");
    assert_eq!(receiver.0.lock().unwrap().len(), 1);
    assert_eq!(
        call(&app, "POST", "/_emulator/webhook-tests", test).await.0,
        StatusCode::OK
    );
    tokio::task::yield_now().await;
    let after = snapshot(&app).await;
    for key in [
        "messages",
        "sessions",
        "templates",
        "phone_numbers",
        "subscriptions",
        "faults",
    ] {
        assert_eq!(before["data"][key], after["data"][key], "{key}");
    }
    let hook = &after["data"]["webhooks"][0];
    assert_eq!(hook["status"], "delivered");
    assert_eq!(hook["test"]["scenario"], "received");
    let requests = receiver.0.lock().unwrap();
    let outgoing = requests
        .iter()
        .find(|request| request.method == Method::Post)
        .unwrap();
    assert_eq!(outgoing.body, hook["body"].as_str().unwrap());
    let mut signer = Hmac::<sha2::Sha256>::new_from_slice(b"emulator-app-secret").unwrap();
    signer.update(outgoing.body.as_bytes());
    assert_eq!(
        outgoing.headers["X-Hub-Signature-256"],
        format!("sha256={:x}", signer.finalize().into_bytes())
    );
    assert!(outgoing.url.query().is_some());
}
#[tokio::test]
async fn invalid_test_combinations_and_unconfigured_callbacks_have_no_capture_side_effects() {
    let (app, _, receiver) = app();
    for mut test in [
        command("messages", "unknown"),
        command("account_alerts", "received"),
        command("messages", "received"),
        command("message_template_status_update", "approved"),
    ] {
        if test["field"] == "messages" && test["scenario"] == "received" {
            test["phone_number_id"] = json!("missing");
        }
        assert_eq!(
            call(&app, "POST", "/_emulator/webhook-tests", test).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
    assert!(receiver.0.lock().unwrap().is_empty());
}
#[tokio::test]
async fn test_provenance_and_field_versions_survive_checkpoint_and_redelivery() {
    let (app, state, _) = app();
    configure(&app).await;
    call(&app,"PUT","/_emulator/webhook-fields",json!({"fields":["message_template_status_update"],"versions":{"message_template_status_update":"v26.0"}})).await;
    assert_eq!(
        call(
            &app,
            "POST",
            "/_emulator/webhook-tests",
            command("message_template_status_update", "approved")
        )
        .await
        .0,
        StatusCode::OK
    );
    tokio::task::yield_now().await;
    let before = snapshot(&app).await;
    let path = std::env::temp_dir().join(format!(
        "palomar-test-console-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    state.save_checkpoint(&path).unwrap();
    let (other, restored, _) = self::app();
    restored.restore_checkpoint(&path).unwrap();
    let after = snapshot(&other).await;
    assert_eq!(
        before["data"]["subscriptions"],
        after["data"]["subscriptions"]
    );
    assert_eq!(
        before["data"]["webhooks"][0]["test"],
        after["data"]["webhooks"][0]["test"]
    );
    let id = after["data"]["webhooks"][0]["id"].as_str().unwrap();
    assert_eq!(
        call(
            &other,
            "POST",
            &format!("/_emulator/webhooks/{id}/redeliver"),
            json!({})
        )
        .await
        .0,
        StatusCode::OK
    );
    tokio::task::yield_now().await;
    assert_eq!(
        snapshot(&other).await["data"]["webhooks"][0]["body"],
        before["data"]["webhooks"][0]["body"]
    );
    drop(restored);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(format!("{}.lock", path.display()));
}

#[tokio::test(start_paused = true)]
async fn tests_share_delivery_capacity_and_reset_cancels_pending_runs() {
    let (app, state, receiver) = app();
    configure(&app).await;
    receiver.1.store(true, std::sync::atomic::Ordering::Relaxed);
    for _ in 0..33 {
        assert_eq!(
            call(
                &app,
                "POST",
                "/_emulator/webhook-tests",
                command("messages", "delivered")
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    assert_eq!(
        snapshot(&app).await["data"]["webhooks"][32]["status"],
        "queue_full"
    );
    tokio::task::yield_now().await;
    assert_eq!(
        snapshot(&app).await["data"]["webhooks"][0]["status"],
        "sending"
    );
    call(&app, "POST", "/_emulator/reset", json!({})).await;
    tokio::task::yield_now().await;
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
    configure(&app).await;
    receiver
        .1
        .store(false, std::sync::atomic::Ordering::Relaxed);
    call(
        &app,
        "POST",
        "/_emulator/webhook-tests",
        command("messages", "delivered"),
    )
    .await;
    tokio::task::yield_now().await;
    assert_eq!(
        snapshot(&app).await["data"]["webhooks"][0]["status"],
        "delivered"
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test]
async fn every_catalogued_test_scenario_uses_the_selected_field_envelope() {
    let (app, _, _) = app();
    configure(&app).await;
    for (scope, callback) in [
        ("waba", "http://receiver.test/waba"),
        ("phone", "http://receiver.test/phone"),
    ] {
        assert_eq!(call(&app,"PUT","/_emulator/webhook",json!({"scope":scope,"phone_number_id":"1000000000000201","callback_url":callback,"verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    }
    let catalog = call(&app, "GET", "/_emulator/webhook-fields", Value::Null)
        .await
        .1;
    for field in catalog["data"].as_array().unwrap() {
        for scenario in field["scenarios"].as_array().unwrap() {
            let preview = call(
                &app,
                "POST",
                "/_emulator/webhook-tests/preview",
                command(field["name"].as_str().unwrap(), scenario.as_str().unwrap()),
            )
            .await;
            assert_eq!(preview.0, StatusCode::OK);
            assert_eq!(
                preview.1["endpoint"],
                if field["name"] == "messages" {
                    "http://receiver.test/phone"
                } else {
                    "http://receiver.test/waba"
                }
            );
            let body: Value = serde_json::from_str(preview.1["body"].as_str().unwrap()).unwrap();
            assert_eq!(body["entry"][0]["id"], "1000000000000101");
            assert_eq!(body["entry"][0]["changes"][0]["field"], field["name"]);
        }
    }
}
#[tokio::test]
async fn callback_only_changes_preserve_fields_and_test_phones_cannot_cross_accounts() {
    let (app, _, _) = app();
    configure(&app).await;
    let settings = json!({"fields":["message_template_status_update"],"versions":{"message_template_status_update":"v26.0"}});
    call(&app, "PUT", "/_emulator/webhook-fields", settings.clone()).await;
    call(&app,"PUT","/_emulator/webhook",json!({"scope":"app","callback_url":"http://receiver.test/new","verify_token":"verify","preserve_fields":true})).await;
    let subscriptions = snapshot(&app).await["data"]["subscriptions"].clone();
    assert_eq!(subscriptions["fields"], settings["fields"]);
    assert_eq!(subscriptions["versions"], settings["versions"]);
    let waba = call(
        &app,
        "POST",
        "/_emulator/wabas",
        json!({"name":"Other owner"}),
    )
    .await
    .1["data"]["id"]
        .clone();
    let mut test = command("messages", "received");
    test["waba_id"] = waba;
    assert_eq!(
        call(&app, "POST", "/_emulator/webhook-tests", test).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
}
