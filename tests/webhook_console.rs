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
const PERSISTED_SAMPLE_SCENARIOS: &[(&str, &str)] = &[
    ("account_update", "account_violation"),
    ("message_template_components_update", "body_only"),
    ("message_template_components_update", "with_buttons"),
    ("template_category_update", "impending"),
    ("template_category_update", "changed"),
    ("message_template_quality_update", "green_to_yellow"),
    ("account_alerts", "capabilities_deferred"),
    ("account_review_update", "approved"),
    ("account_review_update", "rejected"),
    ("account_review_update", "pending"),
    ("account_review_update", "deferred"),
    ("phone_number_quality_update", "throughput_upgrade"),
    ("user_preferences", "stop"),
    ("user_preferences", "resume"),
    ("smb_message_echoes", "text"),
    ("smb_message_echoes", "text_private"),
    ("smb_message_echoes", "revoke"),
    ("smb_app_state_sync", "add"),
    ("smb_app_state_sync", "remove"),
    ("smb_app_state_sync", "add_private"),
    ("smb_app_state_sync", "remove_private"),
    ("history", "thread"),
    ("history", "thread_private"),
    ("history", "declined"),
];
fn command(field: &str, scenario: &str) -> Value {
    json!({"field":field,"version":"v26.0","scenario":scenario,"waba_id":"1000000000000101","phone_number_id":"1000000000000201"})
}
async fn configure(app: &Router) {
    assert_eq!(call(app,"PUT","/_palomar/webhook",json!({"scope":"app","callback_url":"http://receiver.test/cb?private=value","verify_token":"verify","fields":[]})).await.0,StatusCode::OK);
}

#[tokio::test]
async fn refused_graph_subscription_updates_preserve_callback_fields_and_versions() {
    let (app, _, receiver) = app();
    configure(&app).await;
    let settings = json!({"fields":["messages"],"versions":{"messages":"v26.0"}});
    assert_eq!(
        call(&app, "PUT", "/_palomar/webhook-fields", settings)
            .await
            .0,
        StatusCode::OK
    );
    let path = "/v26.0/1000000000000001/subscriptions";
    let saved = call(&app, "GET", path, Value::Null).await.1;
    let subscriptions = snapshot(&app).await["data"]["subscriptions"].clone();
    let requests = receiver.0.lock().unwrap().len();
    for body in [
        json!({"object":"whatsapp_business_account", "fields":"calls"}),
        json!({"object":"whatsapp_business_account", "callback_url":"", "fields":"calls"}),
        json!({"object":"whatsapp_business_account", "callback_url":null, "fields":"calls"}),
        json!({"object":"whatsapp_business_account", "callback_url":false, "fields":"calls"}),
        json!({"object":"whatsapp_business_account", "callback_url":"relative", "fields":"calls"}),
        json!({"object":"whatsapp_business_account", "callback_url":"ftp://receiver.test/cb", "fields":"calls"}),
    ] {
        let refused = call(&app, "POST", path, body.clone()).await;
        assert_eq!(refused.0, StatusCode::BAD_REQUEST, "{body}: {refused:?}");
        assert!(refused.1["error"]["code"].is_number());
        assert_eq!(call(&app, "GET", path, Value::Null).await.1, saved);
        assert_eq!(snapshot(&app).await["data"]["subscriptions"], subscriptions);
        assert_eq!(receiver.0.lock().unwrap().len(), requests);
    }
    // A saved-view comparison cannot prove private query bytes were preserved.
    // Reverify the actual saved URL and inspect the isolated transport instead.
    assert_eq!(
        call(
            &app,
            "POST",
            "/_palomar/webhook/verify",
            json!({"scope":"app","verify_token":"fresh"})
        )
        .await
        .0,
        StatusCode::OK
    );
    let requests = receiver.0.lock().unwrap();
    let url = &requests.last().unwrap().url;
    assert!(
        url.query_pairs()
            .any(|(key, value)| key == "private" && value == "value")
    );
    assert!(
        url.query_pairs()
            .any(|(key, value)| key == "hub.verify_token" && value == "fresh")
    );
}

#[tokio::test]
async fn empty_callback_query_and_form_cannot_remove_a_graph_subscription() {
    let (app, _, receiver) = app();
    configure(&app).await;
    let path = "/v26.0/1000000000000001/subscriptions";
    let saved = call(&app, "GET", path, Value::Null).await.1;
    let requests = receiver.0.lock().unwrap().len();
    for (uri, body) in [
        (
            format!("{path}?object=whatsapp_business_account&callback_url=&fields=calls"),
            "",
        ),
        (
            path.to_owned(),
            "object=whatsapp_business_account&callback_url=&fields=calls",
        ),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(uri)
                    .header("host", "localhost:4590")
                    .header("authorization", "Bearer EMULATOR_TOKEN")
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, "GET", path, Value::Null).await.1, saved);
        assert_eq!(receiver.0.lock().unwrap().len(), requests);
    }
    // The explicit Graph deletion operation still removes the subscription.
    assert_eq!(
        call(&app, "DELETE", path, Value::Null).await.0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, "GET", path, Value::Null).await.1,
        json!({"data":[]})
    );
}

#[tokio::test]
async fn graph_empty_callback_cannot_create_a_callbackless_subscription() {
    let (app, _, receiver) = app();
    let path = "/v26.0/1000000000000001/subscriptions";
    for body in [
        json!({"object":"whatsapp_business_account", "fields":"messages"}),
        json!({"object":"whatsapp_business_account", "callback_url":"", "fields":"messages"}),
    ] {
        assert_eq!(
            call(&app, "POST", path, body).await.0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            call(&app, "GET", path, Value::Null).await.1,
            json!({"data":[]})
        );
        assert!(receiver.0.lock().unwrap().is_empty());
    }
    // Local admin controls intentionally support clearing callbacks.
    configure(&app).await;
    assert_eq!(
        call(
            &app,
            "PUT",
            "/_palomar/webhook",
            json!({"scope":"app","callback_url":"","preserve_fields":true})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, "GET", path, Value::Null).await.1,
        json!({"data":[]})
    );
}
async fn snapshot(app: &Router) -> Value {
    call(app, "GET", "/_palomar/state", Value::Null).await.1
}
#[tokio::test]
async fn fields_versions_are_atomic_app_wide_and_visible_through_graph() {
    let (app, _, _) = app();
    let catalog = call(&app, "GET", "/_palomar/webhook-fields", Value::Null)
        .await
        .1;
    assert!(
        catalog["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|field| field["name"] == "account_alerts"
                && field["scenarios"] == json!(["capabilities_deferred"]))
    );
    configure(&app).await;
    let valid = json!({"fields":["messages"],"versions":{"messages":"v26.0"}});
    assert_eq!(
        call(&app, "PUT", "/_palomar/webhook-fields", valid.clone())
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
            call(&app, "PUT", "/_palomar/webhook-fields", invalid)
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
    call(&app, "POST", "/_palomar/reset", json!({})).await;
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
        "/_palomar/webhook-tests/preview",
        test.clone(),
    )
    .await;
    assert_eq!(preview.0, StatusCode::OK);
    assert_eq!(preview.1["subscribed"], false);
    assert_eq!(preview.1["endpoint"], "http://receiver.test/cb");
    assert_eq!(receiver.0.lock().unwrap().len(), 1);
    assert_eq!(
        call(&app, "POST", "/_palomar/webhook-tests", test).await.0,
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
            call(&app, "POST", "/_palomar/webhook-tests", test).await.0,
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
    call(&app,"PUT","/_palomar/webhook-fields",json!({"fields":["message_template_status_update"],"versions":{"message_template_status_update":"v26.0"}})).await;
    assert_eq!(
        call(
            &app,
            "POST",
            "/_palomar/webhook-tests",
            command("message_template_status_update", "approved")
        )
        .await
        .0,
        StatusCode::OK
    );
    tokio::task::yield_now().await;
    for &(field, scenario) in PERSISTED_SAMPLE_SCENARIOS {
        assert_eq!(
            call(
                &app,
                "POST",
                "/_palomar/webhook-tests",
                command(field, scenario)
            )
            .await
            .0,
            StatusCode::OK
        );
    }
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
    for (index, hook) in after["data"]["webhooks"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let previous = &before["data"]["webhooks"][index];
        assert_eq!(previous["test"], hook["test"]);
        let id = hook["id"].as_str().unwrap();
        assert_eq!(
            call(
                &other,
                "POST",
                &format!("/_palomar/webhooks/{id}/redeliver"),
                json!({})
            )
            .await
            .0,
            StatusCode::OK
        );
        tokio::task::yield_now().await;
        let redelivered = snapshot(&other).await["data"]["webhooks"][index].clone();
        assert_eq!(redelivered["body"], previous["body"]);
        assert_eq!(redelivered["headers"], previous["headers"]);
        assert_eq!(redelivered["status"], "delivered");
        assert_eq!(redelivered["endpoint"], "http://receiver.test/cb");
    }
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
                "/_palomar/webhook-tests",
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
    call(&app, "POST", "/_palomar/reset", json!({})).await;
    tokio::task::yield_now().await;
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
    configure(&app).await;
    receiver
        .1
        .store(false, std::sync::atomic::Ordering::Relaxed);
    call(
        &app,
        "POST",
        "/_palomar/webhook-tests",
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
        assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":scope,"phone_number_id":"1000000000000201","callback_url":callback,"verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    }
    let flow = call(
        &app,
        "POST",
        "/v26.0/1000000000000101/flows",
        json!({"name":"Catalog test", "categories":["SURVEY"]}),
    )
    .await
    .1["id"]
        .clone();
    let catalog = call(&app, "GET", "/_palomar/webhook-fields", Value::Null)
        .await
        .1;
    for field in catalog["data"].as_array().unwrap() {
        for scenario in field["scenarios"].as_array().unwrap() {
            let mut test = command(field["name"].as_str().unwrap(), scenario.as_str().unwrap());
            if field["requires_flow"] == true {
                test["flow_id"] = flow.clone();
            }
            let preview = call(&app, "POST", "/_palomar/webhook-tests/preview", test).await;
            assert_eq!(preview.0, StatusCode::OK);
            assert_eq!(
                preview.1["endpoint"],
                if field["name"] == "messages"
                    || field["name"] == "calls"
                    || field["name"] == "smb_message_echoes"
                    || field["name"] == "smb_app_state_sync"
                    || field["name"] == "history"
                {
                    "http://receiver.test/phone"
                } else {
                    "http://receiver.test/cb"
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
    call(&app, "PUT", "/_palomar/webhook-fields", settings.clone()).await;
    call(&app,"PUT","/_palomar/webhook",json!({"scope":"app","callback_url":"http://receiver.test/new","verify_token":"verify","preserve_fields":true})).await;
    let subscriptions = snapshot(&app).await["data"]["subscriptions"].clone();
    assert_eq!(subscriptions["fields"], settings["fields"]);
    assert_eq!(subscriptions["versions"], settings["versions"]);
    let waba = call(
        &app,
        "POST",
        "/_palomar/wabas",
        json!({"name":"Other owner"}),
    )
    .await
    .1["data"]["id"]
        .clone();
    let mut test = command("messages", "received");
    test["waba_id"] = waba;
    assert_eq!(
        call(&app, "POST", "/_palomar/webhook-tests", test).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
}

#[tokio::test]
async fn management_samples_match_sourced_values_and_sign_without_mutating_resources() {
    use hmac::{Hmac, Mac};
    let samples: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/management-webhook-values.json")).unwrap();
    let (app, _, receiver) = app();
    configure(&app).await;
    let before = snapshot(&app).await;
    for sample in samples {
        let field = sample["field"].as_str().unwrap();
        let scenario = sample["scenario"].as_str().unwrap();
        assert_eq!(
            call(
                &app,
                "POST",
                "/_palomar/webhook-tests",
                command(field, scenario)
            )
            .await
            .0,
            StatusCode::OK
        );
        tokio::task::yield_now().await;
        let after = snapshot(&app).await;
        let hook = after["data"]["webhooks"]
            .as_array()
            .unwrap()
            .last()
            .unwrap();
        let body = hook["body"].as_str().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(body).unwrap(),
            json!({"object":"whatsapp_business_account","entry":[{"id":"1000000000000101","time":1_700_000_000,"changes":[{"field":field,"value":sample["value"]}]}]})
        );
        assert_eq!(hook["status"], "delivered");
        assert_eq!(hook["endpoint"], "http://receiver.test/cb");
        let mut signer = Hmac::<sha2::Sha256>::new_from_slice(b"emulator-app-secret").unwrap();
        signer.update(body.as_bytes());
        assert_eq!(
            hook["headers"]["X-Hub-Signature-256"],
            format!("sha256={:x}", signer.finalize().into_bytes())
        );
        assert!(
            receiver
                .0
                .lock()
                .unwrap()
                .iter()
                .any(|request| request.method == Method::Post && request.body == body)
        );
        for key in [
            "wabas",
            "phone_numbers",
            "phone_settings",
            "messages",
            "templates",
            "sessions",
            "subscriptions",
            "faults",
        ] {
            assert_eq!(before["data"][key], after["data"][key], "{key}");
        }
    }
}

#[tokio::test]
async fn management_tests_require_app_callback_and_owned_phone() {
    let (app, _, _) = app();
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"waba","callback_url":"http://receiver.test/override","verify_token":"verify"})).await.0,StatusCode::OK);
    for field in ["account_update", "phone_number_quality_update"] {
        let scenario = if field == "account_update" {
            "account_deleted"
        } else {
            "onboarding"
        };
        let test = command(field, scenario);
        let preview = call(
            &app,
            "POST",
            "/_palomar/webhook-tests/preview",
            test.clone(),
        )
        .await;
        assert_eq!(preview.0, StatusCode::OK);
        assert!(preview.1["endpoint"].is_null());
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", test).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    configure(&app).await;
    let mut missing = command("phone_number_quality_update", "onboarding");
    missing.as_object_mut().unwrap().remove("phone_number_id");
    assert_eq!(
        call(&app, "POST", "/_palomar/webhook-tests", missing)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let owner = call(&app, "POST", "/_palomar/wabas", json!({"name":"Other"}))
        .await
        .1["data"]["id"]
        .clone();
    let mut mismatched = command("phone_number_quality_update", "throughput_upgrade");
    mismatched["waba_id"] = owner.clone();
    assert_eq!(
        call(&app, "POST", "/_palomar/webhook-tests", mismatched)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
    let phone = call(
        &app,
        "POST",
        "/_palomar/phone_numbers",
        json!({"waba_id":owner,"display_phone_number":"15550009999","verified_name":"Other phone"}),
    )
    .await
    .1["data"]["id"]
        .clone();
    let mut valid = command("phone_number_quality_update", "onboarding");
    valid["waba_id"] = owner.clone();
    valid["phone_number_id"] = phone.clone();
    assert_eq!(
        call(&app, "POST", "/_palomar/webhook-tests", valid).await.0,
        StatusCode::OK
    );
    let capture = snapshot(&app).await["data"]["webhooks"][0].clone();
    assert_eq!(capture["waba_id"], owner);
    assert_eq!(capture["test"]["phone_number_id"], phone);
    let body: Value = serde_json::from_str(capture["body"].as_str().unwrap()).unwrap();
    assert_eq!(body["entry"][0]["id"], owner);
    assert_eq!(
        body["entry"][0]["changes"][0]["value"]["display_phone_number"],
        "15550009999"
    );
}
#[tokio::test]
async fn smb_message_echoes_is_catalogued_and_saved_with_the_app_subscription() {
    let (app, _, _) = app();
    let catalog = call(&app, "GET", "/_palomar/webhook-fields", Value::Null)
        .await
        .1;
    assert!(catalog["data"].as_array().unwrap().iter().any(|field| {
        field["name"] == "smb_message_echoes"
            && field["scenarios"] == json!(["text", "text_private", "revoke"])
            && field["live"] == false
    }));
    let saved = call(
        &app,
        "POST",
        "/v26.0/1000000000000001/subscriptions",
        json!({"object":"whatsapp_business_account","callback_url":"http://receiver.test/cb","verify_token":"verify","fields":"messages,smb_message_echoes"}),
    )
    .await;
    assert_eq!(saved.0, StatusCode::OK, "{saved:?}");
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
        json!([{"name":"messages","version":"v26.0"},{"name":"smb_message_echoes","version":"v26.0"}])
    );
}

#[tokio::test]
async fn call_samples_follow_the_calling_reference_and_phone_overrides() {
    let (app, _, _) = app();
    configure(&app).await;
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"phone","phone_number_id":"1000000000000201","callback_url":"http://receiver.test/phone","verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    for scenario in ["connect", "terminate"] {
        assert_eq!(
            call(
                &app,
                "POST",
                "/_palomar/webhook-tests",
                command("calls", scenario)
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    let webhooks = snapshot(&app).await["data"]["webhooks"].clone();
    let values: Vec<Value> = webhooks
        .as_array()
        .unwrap()
        .iter()
        .map(|capture| {
            let body: Value = serde_json::from_str(capture["body"].as_str().unwrap()).unwrap();
            assert_eq!(body["entry"][0]["changes"][0]["field"], "calls");
            body["entry"][0]["changes"][0]["value"].clone()
        })
        .collect();
    let connect = values
        .iter()
        .find(|value| value["calls"][0]["event"] == "connect")
        .unwrap();
    let call_event = &connect["calls"][0];
    assert_eq!(connect["metadata"]["phone_number_id"], "1000000000000201");
    assert_eq!(connect["contacts"][0]["wa_id"], "15551230001");
    assert_eq!(call_event["from"], "15551230001");
    assert_eq!(
        call_event["from_user_id"],
        connect["contacts"][0]["user_id"]
    );
    assert_eq!(call_event["direction"], "USER_INITIATED");
    assert!(call_event["id"].as_str().unwrap().starts_with("wacid."));
    assert_eq!(call_event["session"]["sdp_type"], "offer");
    let sdp = call_event["session"]["sdp"].as_str().unwrap();
    assert!(sdp.starts_with("v=0\r\n") && sdp.contains("m=audio ") && sdp.ends_with("\r\n"));
    let terminate = values
        .iter()
        .find(|value| value["calls"][0]["event"] == "terminate")
        .unwrap();
    assert_eq!(terminate["calls"][0]["status"], "COMPLETED");
    assert!(terminate["calls"][0].get("duration").is_none());
    assert!(terminate["calls"][0].get("session").is_none());
    for capture in webhooks.as_array().unwrap() {
        assert_eq!(capture["endpoint"], "http://receiver.test/phone");
    }
}

#[tokio::test]
async fn business_call_and_permission_samples_follow_the_calling_reference() {
    let (app, _, _) = app();
    configure(&app).await;
    let preview = |field: &'static str, scenario: &'static str| {
        let app = app.clone();
        async move {
            let response = call(
                &app,
                "POST",
                "/_palomar/webhook-tests/preview",
                command(field, scenario),
            )
            .await;
            assert_eq!(response.0, StatusCode::OK, "{scenario}");
            let body: Value = serde_json::from_str(response.1["body"].as_str().unwrap()).unwrap();
            body["entry"][0]["changes"][0]["value"].clone()
        }
    };
    let connect = preview("calls", "business_connect").await;
    let event = &connect["calls"][0];
    assert_eq!(event["direction"], "BUSINESS_INITIATED");
    assert_eq!(event["to"], "15551230001");
    assert_eq!(event["from"], connect["metadata"]["display_phone_number"]);
    assert_eq!(event["to_user_id"], connect["contacts"][0]["user_id"]);
    assert_eq!(event["session"]["sdp_type"], "answer");
    for (scenario, status) in [
        ("ringing", "RINGING"),
        ("accepted", "ACCEPTED"),
        ("rejected", "REJECTED"),
    ] {
        let value = preview("calls", scenario).await;
        let entry = &value["statuses"][0];
        assert_eq!(
            (entry["type"].as_str(), entry["status"].as_str()),
            (Some("call"), Some(status))
        );
        assert_eq!(entry["recipient_id"], "15551230001");
        assert!(entry["id"].as_str().unwrap().starts_with("wacid."));
        assert!(value.get("contacts").is_none());
    }
    let reply = preview("messages", "call_permission_reply").await;
    let message = &reply["messages"][0];
    assert_eq!(message["type"], "interactive");
    assert_eq!(
        message["context"]["id"],
        "wamid.test.call_permission_request"
    );
    let answer = &message["interactive"]["call_permission_reply"];
    assert_eq!(
        (
            answer["response"].as_str(),
            answer["response_source"].as_str()
        ),
        (Some("accept"), Some("user_action"))
    );
    let expires: u64 = answer["expiration_timestamp"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let sent: u64 = message["timestamp"].as_str().unwrap().parse().unwrap();
    assert_eq!(expires - sent, 7 * 24 * 60 * 60);
}

#[tokio::test]
async fn system_change_samples_obey_privacy_without_migrating_live_users() {
    let (app, state, receiver) = app();
    configure(&app).await;
    let before = snapshot(&app).await;
    for scenario in ["user_changed_number", "user_changed_user_id"] {
        let (status, preview) = call(
            &app,
            "POST",
            "/_palomar/webhook-tests/preview",
            command("messages", scenario),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        let body: Value = serde_json::from_str(preview["body"].as_str().unwrap()).unwrap();
        let value = &body["entry"][0]["changes"][0]["value"];
        assert!(value.get("contacts").is_none());
        let message = &value["messages"][0];
        assert_eq!(message["type"], "system");
        assert_eq!(message["system"]["type"], scenario);
        assert!(
            message["system"]["user_id"]
                .as_str()
                .unwrap()
                .starts_with("US.")
        );
        assert!(
            message["system"]["previous_user_id"]
                .as_str()
                .unwrap()
                .starts_with("US.")
        );
        if scenario == "user_changed_user_id" {
            assert!(message.get("from").is_none());
            assert!(message["system"].get("wa_id").is_none());
        } else {
            assert_eq!(message["from"], "15551230001");
            assert_eq!(message["system"]["wa_id"], "15551239999");
        }
        let (status, result) = call(
            &app,
            "POST",
            "/_palomar/webhook-tests",
            command("messages", scenario),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{result}");
    }
    tokio::task::yield_now().await;
    let after = snapshot(&app).await;
    assert_eq!(before["data"]["sessions"], after["data"]["sessions"]);
    assert_eq!(before["data"]["messages"], after["data"]["messages"]);
    for request in receiver
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|request| request.method == Method::Post)
    {
        assert!(
            request
                .headers
                .get("X-Hub-Signature-256")
                .unwrap()
                .starts_with("sha256=")
        );
        assert!(!request.body.contains("\"test\""));
    }
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test]
async fn preference_samples_use_app_routing_exact_integer_times_and_do_not_change_preferences() {
    use hmac::{Hmac, Mac};
    let (app, _, receiver) = app();
    configure(&app).await;
    for scope in ["waba", "phone"] {
        assert_eq!(
            call(
                &app,
                "PUT",
                "/_palomar/webhook",
                json!({"scope":scope,
            "phone_number_id":"1000000000000201", "callback_url":"http://receiver.test/override",
            "verify_token":"verify", "preserve_fields":true})
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    let before = snapshot(&app).await;
    for (scenario, detail) in [
        ("stop", "User requested to stop marketing messages"),
        ("resume", "User requested to resume marketing messages"),
    ] {
        let preview = call(
            &app,
            "POST",
            "/_palomar/webhook-tests/preview",
            command("user_preferences", scenario),
        )
        .await;
        assert_eq!(preview.0, StatusCode::OK, "{}", preview.1);
        assert_eq!(preview.1["endpoint"], "http://receiver.test/cb");
        let raw = preview.1["body"].as_str().unwrap();
        let body: Value = serde_json::from_str(raw).unwrap();
        let entry = &body["entry"][0];
        assert!(entry.get("time").is_none());
        assert_eq!(entry["changes"][0]["field"], "user_preferences");
        let value = &entry["changes"][0]["value"];
        assert_eq!(value["metadata"]["phone_number_id"], "1000000000000201");
        let preference = &value["user_preferences"][0];
        assert_eq!(preference["wa_id"], "15551230001");
        assert_eq!(preference["value"], scenario);
        assert_eq!(preference["detail"], detail);
        assert_eq!(preference["category"], "marketing_messages");
        assert_eq!(preference["timestamp"], 1_700_000_000_u64);
        assert!(preference.get("parent_user_id").is_none());
        assert_eq!(value["contacts"][0]["user_id"], preference["user_id"]);
        assert_eq!(
            call(
                &app,
                "POST",
                "/_palomar/webhook-tests",
                command("user_preferences", scenario)
            )
            .await
            .0,
            StatusCode::OK
        );
        tokio::task::yield_now().await;
    }
    let after = snapshot(&app).await;
    for hook in after["data"]["webhooks"].as_array().unwrap() {
        let mut signer = Hmac::<sha2::Sha256>::new_from_slice(b"emulator-app-secret").unwrap();
        signer.update(hook["body"].as_str().unwrap().as_bytes());
        assert_eq!(
            hook["headers"]["X-Hub-Signature-256"],
            format!("sha256={:x}", signer.finalize().into_bytes())
        );
    }
    for key in [
        "messages",
        "sessions",
        "phone_settings",
        "wabas",
        "templates",
    ] {
        assert_eq!(before["data"][key], after["data"][key], "{key}");
    }
    assert_eq!(after["data"]["webhooks"].as_array().unwrap().len(), 2);
    assert_eq!(
        receiver
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == Method::Post)
            .count(),
        2
    );
}

#[tokio::test]
async fn preference_samples_require_owned_phone_and_reject_interest_feedback() {
    let (app, _, _) = app();
    configure(&app).await;
    let mut missing = command("user_preferences", "stop");
    missing.as_object_mut().unwrap().remove("phone_number_id");
    let mut wrong = command("user_preferences", "stop");
    wrong["phone_number_id"] = json!("unknown");
    for value in [
        missing,
        wrong,
        command("user_preferences", "not_interested"),
        command("user_preferences", "interested"),
    ] {
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", value).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
}

#[tokio::test]
async fn coexistence_echo_samples_match_published_shapes_and_never_mutate_business_state() {
    use hmac::{Hmac, Mac};
    let samples: Vec<Value> = serde_json::from_str(include_str!(
        "fixtures/coexistence-echo-samples-values.json"
    ))
    .unwrap();
    let (app, _, receiver) = app();
    configure(&app).await;
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"phone","phone_number_id":"1000000000000201","callback_url":"http://receiver.test/coexistence","verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    let mut before = snapshot(&app).await["data"].clone();
    before.as_object_mut().unwrap().remove("webhooks");
    for sample in &samples {
        let command = command("smb_message_echoes", sample["scenario"].as_str().unwrap());
        let preview = call(
            &app,
            "POST",
            "/_palomar/webhook-tests/preview",
            command.clone(),
        )
        .await;
        assert_eq!(preview.0, StatusCode::OK, "{}", preview.1);
        assert_eq!(preview.1["endpoint"], "http://receiver.test/coexistence");
        let body: Value = serde_json::from_str(preview.1["body"].as_str().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"object":"whatsapp_business_account","entry":[{"id":"1000000000000101","changes":[{"field":"smb_message_echoes","value":sample["value"]}]}]})
        );
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", command)
                .await
                .0,
            StatusCode::OK
        );
        tokio::task::yield_now().await;
    }
    let mut after = snapshot(&app).await["data"].clone();
    let captures = after.as_object_mut().unwrap().remove("webhooks").unwrap();
    assert_eq!(after, before);
    assert_eq!(captures.as_array().unwrap().len(), samples.len());
    for hook in captures.as_array().unwrap() {
        let mut signer = Hmac::<sha2::Sha256>::new_from_slice(b"emulator-app-secret").unwrap();
        signer.update(hook["body"].as_str().unwrap().as_bytes());
        assert_eq!(
            hook["headers"]["X-Hub-Signature-256"],
            format!("sha256={:x}", signer.finalize().into_bytes())
        );
        assert_eq!(hook["test"]["phone_number_id"], "1000000000000201");
    }
    assert_eq!(
        receiver
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == Method::Post)
            .count(),
        samples.len()
    );
}
#[tokio::test]
async fn coexistence_echo_samples_reject_missing_foreign_phone_and_unknown_scenario() {
    let (app, _, _) = app();
    configure(&app).await;
    let owner = call(
        &app,
        "POST",
        "/_palomar/wabas",
        json!({"name":"Other owner"}),
    )
    .await
    .1["data"]["id"]
        .clone();
    let mut missing = command("smb_message_echoes", "text");
    missing.as_object_mut().unwrap().remove("phone_number_id");
    let mut foreign = command("smb_message_echoes", "text");
    foreign["waba_id"] = owner;
    for value in [
        missing,
        foreign,
        command("smb_message_echoes", "unsupported"),
    ] {
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", value).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
}

#[tokio::test]
async fn coexistence_contact_samples_match_published_shapes_and_never_mutate_business_state() {
    use hmac::{Hmac, Mac};
    let samples: Vec<Value> = serde_json::from_str(include_str!(
        "fixtures/coexistence-contact-samples-values.json"
    ))
    .unwrap();
    let (app, _, receiver) = app();
    configure(&app).await;
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"phone","phone_number_id":"1000000000000201","callback_url":"http://receiver.test/coexistence","verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    let mut before = snapshot(&app).await["data"].clone();
    before.as_object_mut().unwrap().remove("webhooks");
    for sample in &samples {
        let command = command("smb_app_state_sync", sample["scenario"].as_str().unwrap());
        let preview = call(
            &app,
            "POST",
            "/_palomar/webhook-tests/preview",
            command.clone(),
        )
        .await;
        assert_eq!(preview.0, StatusCode::OK, "{}", preview.1);
        assert_eq!(preview.1["endpoint"], "http://receiver.test/coexistence");
        let body: Value = serde_json::from_str(preview.1["body"].as_str().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"object":"whatsapp_business_account","entry":[{"id":"1000000000000101","changes":[{"field":"smb_app_state_sync","value":sample["value"]}]}]})
        );
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", command)
                .await
                .0,
            StatusCode::OK
        );
        tokio::task::yield_now().await;
    }
    let mut after = snapshot(&app).await["data"].clone();
    let captures = after.as_object_mut().unwrap().remove("webhooks").unwrap();
    assert_eq!(after, before);
    assert_eq!(captures.as_array().unwrap().len(), samples.len());
    for hook in captures.as_array().unwrap() {
        let mut signer = Hmac::<sha2::Sha256>::new_from_slice(b"emulator-app-secret").unwrap();
        signer.update(hook["body"].as_str().unwrap().as_bytes());
        assert_eq!(
            hook["headers"]["X-Hub-Signature-256"],
            format!("sha256={:x}", signer.finalize().into_bytes())
        );
        assert_eq!(hook["test"]["phone_number_id"], "1000000000000201");
    }
    assert_eq!(
        receiver
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == Method::Post)
            .count(),
        samples.len()
    );
}
#[tokio::test]
async fn coexistence_contact_samples_reject_missing_foreign_phone_and_unknown_scenario() {
    let (app, _, _) = app();
    configure(&app).await;
    let owner = call(
        &app,
        "POST",
        "/_palomar/wabas",
        json!({"name":"Other owner"}),
    )
    .await
    .1["data"]["id"]
        .clone();
    let mut missing = command("smb_app_state_sync", "add");
    missing.as_object_mut().unwrap().remove("phone_number_id");
    let mut foreign = command("smb_app_state_sync", "add");
    foreign["waba_id"] = owner;
    for value in [
        missing,
        foreign,
        command("smb_app_state_sync", "unsupported"),
    ] {
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", value).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
}

#[tokio::test]
async fn coexistence_history_samples_match_published_shapes_and_never_mutate_business_state() {
    use hmac::{Hmac, Mac};
    let samples: Vec<Value> = serde_json::from_str(include_str!(
        "fixtures/coexistence-history-samples-values.json"
    ))
    .unwrap();
    let (app, _, receiver) = app();
    configure(&app).await;
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"phone","phone_number_id":"1000000000000201","callback_url":"http://receiver.test/coexistence","verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    let mut before = snapshot(&app).await["data"].clone();
    before.as_object_mut().unwrap().remove("webhooks");
    for sample in &samples {
        let command = command("history", sample["scenario"].as_str().unwrap());
        let preview = call(
            &app,
            "POST",
            "/_palomar/webhook-tests/preview",
            command.clone(),
        )
        .await;
        assert_eq!(preview.0, StatusCode::OK, "{}", preview.1);
        assert_eq!(preview.1["endpoint"], "http://receiver.test/coexistence");
        let body: Value = serde_json::from_str(preview.1["body"].as_str().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"object":"whatsapp_business_account","entry":[{"id":"1000000000000101","changes":[{"field":"history","value":sample["value"]}]}]})
        );
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", command)
                .await
                .0,
            StatusCode::OK
        );
        tokio::task::yield_now().await;
    }
    let mut after = snapshot(&app).await["data"].clone();
    let captures = after.as_object_mut().unwrap().remove("webhooks").unwrap();
    assert_eq!(after, before);
    assert_eq!(captures.as_array().unwrap().len(), samples.len());
    for hook in captures.as_array().unwrap() {
        let mut signer = Hmac::<sha2::Sha256>::new_from_slice(b"emulator-app-secret").unwrap();
        signer.update(hook["body"].as_str().unwrap().as_bytes());
        assert_eq!(
            hook["headers"]["X-Hub-Signature-256"],
            format!("sha256={:x}", signer.finalize().into_bytes())
        );
        assert_eq!(hook["test"]["phone_number_id"], "1000000000000201");
    }
    assert_eq!(
        receiver
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == Method::Post)
            .count(),
        samples.len()
    );
}
#[tokio::test]
async fn coexistence_history_samples_reject_missing_foreign_phone_and_unknown_scenario() {
    let (app, _, _) = app();
    configure(&app).await;
    let owner = call(
        &app,
        "POST",
        "/_palomar/wabas",
        json!({"name":"Other owner"}),
    )
    .await
    .1["data"]["id"]
        .clone();
    let mut missing = command("history", "thread");
    missing.as_object_mut().unwrap().remove("phone_number_id");
    let mut foreign = command("history", "thread");
    foreign["waba_id"] = owner;
    for value in [missing, foreign, command("history", "unsupported")] {
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", value).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
}

#[tokio::test]
async fn account_review_samples_match_published_shapes_and_never_mutate_business_state() {
    use hmac::{Hmac, Mac};
    let samples: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/account-review-samples-values.json")).unwrap();
    let (app, _, receiver) = app();
    configure(&app).await;
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"phone","phone_number_id":"1000000000000201","callback_url":"http://receiver.test/coexistence","verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"waba","waba_id":"1000000000000101","callback_url":"http://receiver.test/waba","verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    let mut before = snapshot(&app).await["data"].clone();
    before.as_object_mut().unwrap().remove("webhooks");
    for sample in &samples {
        let mut command = command(
            "account_review_update",
            sample["scenario"].as_str().unwrap(),
        );
        command.as_object_mut().unwrap().remove("phone_number_id");
        let preview = call(
            &app,
            "POST",
            "/_palomar/webhook-tests/preview",
            command.clone(),
        )
        .await;
        assert_eq!(preview.0, StatusCode::OK, "{}", preview.1);
        assert_eq!(preview.1["endpoint"], "http://receiver.test/cb");
        let body: Value = serde_json::from_str(preview.1["body"].as_str().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"object":"whatsapp_business_account","entry":[{"id":"1000000000000101","time":1_700_000_000,"changes":[{"field":"account_review_update","value":sample["value"]}]}]})
        );
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", command)
                .await
                .0,
            StatusCode::OK
        );
        tokio::task::yield_now().await;
    }
    let mut after = snapshot(&app).await["data"].clone();
    let captures = after.as_object_mut().unwrap().remove("webhooks").unwrap();
    assert_eq!(after, before);
    assert_eq!(captures.as_array().unwrap().len(), samples.len());
    for hook in captures.as_array().unwrap() {
        let mut signer = Hmac::<sha2::Sha256>::new_from_slice(b"emulator-app-secret").unwrap();
        signer.update(hook["body"].as_str().unwrap().as_bytes());
        assert_eq!(
            hook["headers"]["X-Hub-Signature-256"],
            format!("sha256={:x}", signer.finalize().into_bytes())
        );
        assert!(hook["test"].get("phone_number_id").is_none());
    }
    assert_eq!(
        receiver
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == Method::Post)
            .count(),
        samples.len()
    );
}

#[tokio::test]
async fn account_review_samples_reject_unknown_waba_and_scenario() {
    let (app, _, _) = app();
    configure(&app).await;
    let mut unknown = command("account_review_update", "approved");
    unknown["waba_id"] = json!("unknown");
    for request in [unknown, command("account_review_update", "unsupported")] {
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", request)
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
}

#[tokio::test]
async fn account_alert_samples_match_published_shapes_and_never_mutate_business_state() {
    use hmac::{Hmac, Mac};
    let samples: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/account-alert-samples-values.json")).unwrap();
    let (app, _, receiver) = app();
    configure(&app).await;
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"phone","phone_number_id":"1000000000000201","callback_url":"http://receiver.test/coexistence","verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"waba","waba_id":"1000000000000101","callback_url":"http://receiver.test/waba","verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    let mut before = snapshot(&app).await["data"].clone();
    before.as_object_mut().unwrap().remove("webhooks");
    for sample in &samples {
        let mut command = command("account_alerts", sample["scenario"].as_str().unwrap());
        command.as_object_mut().unwrap().remove("phone_number_id");
        let preview = call(
            &app,
            "POST",
            "/_palomar/webhook-tests/preview",
            command.clone(),
        )
        .await;
        assert_eq!(preview.0, StatusCode::OK, "{}", preview.1);
        assert_eq!(preview.1["endpoint"], "http://receiver.test/cb");
        let body: Value = serde_json::from_str(preview.1["body"].as_str().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"object":"whatsapp_business_account","entry":[{"id":"1000000000000101","time":1_700_000_000,"changes":[{"field":"account_alerts","value":sample["value"]}]}]})
        );
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", command)
                .await
                .0,
            StatusCode::OK
        );
        tokio::task::yield_now().await;
    }
    let mut after = snapshot(&app).await["data"].clone();
    let captures = after.as_object_mut().unwrap().remove("webhooks").unwrap();
    assert_eq!(after, before);
    assert_eq!(captures.as_array().unwrap().len(), samples.len());
    for hook in captures.as_array().unwrap() {
        let mut signer = Hmac::<sha2::Sha256>::new_from_slice(b"emulator-app-secret").unwrap();
        signer.update(hook["body"].as_str().unwrap().as_bytes());
        assert_eq!(
            hook["headers"]["X-Hub-Signature-256"],
            format!("sha256={:x}", signer.finalize().into_bytes())
        );
        assert!(hook["test"].get("phone_number_id").is_none());
    }
    assert_eq!(
        receiver
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == Method::Post)
            .count(),
        samples.len()
    );
}

#[tokio::test]
async fn account_alert_samples_reject_unknown_waba_and_scenario() {
    let (app, _, _) = app();
    configure(&app).await;
    let mut unknown = command("account_alerts", "capabilities_deferred");
    unknown["waba_id"] = json!("unknown");
    for request in [unknown, command("account_alerts", "unsupported")] {
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", request)
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
}

#[tokio::test]
async fn account_alert_samples_use_the_selected_wabas_portfolio() {
    let (app, _, _) = app();
    let business = call(
        &app,
        "POST",
        "/_palomar/businesses",
        json!({"name":"Second portfolio"}),
    )
    .await
    .1["data"]["id"]
        .clone();
    assert!(business.is_string());
    let waba = call(
        &app,
        "POST",
        "/_palomar/wabas",
        json!({"name":"Second WABA","business_id":business}),
    )
    .await
    .1["data"]["id"]
        .clone();
    assert!(waba.is_string());
    let request = json!({"field":"account_alerts","version":"v26.0","scenario":"capabilities_deferred","waba_id":waba});
    let preview = call(&app, "POST", "/_palomar/webhook-tests/preview", request).await;
    assert_eq!(preview.0, StatusCode::OK);
    let body: Value = serde_json::from_str(preview.1["body"].as_str().unwrap()).unwrap();
    assert_eq!(body["entry"][0]["id"], waba);
    assert_eq!(
        body["entry"][0]["changes"][0]["value"]["entity_id"],
        business
    );
    assert_eq!(
        body["entry"][0]["changes"][0]["value"]["alert_info"]["alert_description"],
        "Limits cannot be increased for your business Second portfolio. Use WhatsApp Business platform actively for several days and follow our messaging policies."
    );
}

#[tokio::test]
async fn template_quality_samples_match_published_shapes_and_never_mutate_business_state() {
    use hmac::{Hmac, Mac};
    let samples: Vec<Value> = serde_json::from_str(include_str!(
        "fixtures/template-quality-samples-values.json"
    ))
    .unwrap();
    let (app, _, receiver) = app();
    configure(&app).await;
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"phone","phone_number_id":"1000000000000201","callback_url":"http://receiver.test/coexistence","verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"waba","waba_id":"1000000000000101","callback_url":"http://receiver.test/waba","verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    let mut before = snapshot(&app).await["data"].clone();
    before.as_object_mut().unwrap().remove("webhooks");
    for sample in &samples {
        let mut command = command(
            "message_template_quality_update",
            sample["scenario"].as_str().unwrap(),
        );
        command.as_object_mut().unwrap().remove("phone_number_id");
        let preview = call(
            &app,
            "POST",
            "/_palomar/webhook-tests/preview",
            command.clone(),
        )
        .await;
        assert_eq!(preview.0, StatusCode::OK, "{}", preview.1);
        assert_eq!(preview.1["endpoint"], "http://receiver.test/cb");
        let body: Value = serde_json::from_str(preview.1["body"].as_str().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"object":"whatsapp_business_account","entry":[{"id":"1000000000000101","time":1_700_000_000,"changes":[{"field":"message_template_quality_update","value":sample["value"]}]}]})
        );
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", command)
                .await
                .0,
            StatusCode::OK
        );
        tokio::task::yield_now().await;
    }
    let mut after = snapshot(&app).await["data"].clone();
    let captures = after.as_object_mut().unwrap().remove("webhooks").unwrap();
    assert_eq!(after, before);
    assert_eq!(captures.as_array().unwrap().len(), samples.len());
    for hook in captures.as_array().unwrap() {
        let mut signer = Hmac::<sha2::Sha256>::new_from_slice(b"emulator-app-secret").unwrap();
        signer.update(hook["body"].as_str().unwrap().as_bytes());
        assert_eq!(
            hook["headers"]["X-Hub-Signature-256"],
            format!("sha256={:x}", signer.finalize().into_bytes())
        );
        assert!(hook["test"].get("phone_number_id").is_none());
    }
    assert_eq!(
        receiver
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == Method::Post)
            .count(),
        samples.len()
    );
}

#[tokio::test]
async fn template_quality_samples_reject_unknown_waba_and_scenario() {
    let (app, _, _) = app();
    configure(&app).await;
    let mut unknown = command("message_template_quality_update", "green_to_yellow");
    unknown["waba_id"] = json!("unknown");
    for request in [
        unknown,
        command("message_template_quality_update", "unsupported"),
    ] {
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", request)
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
}

#[tokio::test]
async fn template_category_samples_match_published_shapes_and_never_mutate_business_state() {
    use hmac::{Hmac, Mac};
    let samples: Vec<Value> = serde_json::from_str(include_str!(
        "fixtures/template-category-samples-values.json"
    ))
    .unwrap();
    let (app, _, receiver) = app();
    configure(&app).await;
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"phone","phone_number_id":"1000000000000201","callback_url":"http://receiver.test/coexistence","verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"waba","waba_id":"1000000000000101","callback_url":"http://receiver.test/waba","verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    let mut before = snapshot(&app).await["data"].clone();
    before.as_object_mut().unwrap().remove("webhooks");
    for sample in &samples {
        let mut command = command(
            "template_category_update",
            sample["scenario"].as_str().unwrap(),
        );
        command.as_object_mut().unwrap().remove("phone_number_id");
        let preview = call(
            &app,
            "POST",
            "/_palomar/webhook-tests/preview",
            command.clone(),
        )
        .await;
        assert_eq!(preview.0, StatusCode::OK, "{}", preview.1);
        assert_eq!(preview.1["endpoint"], "http://receiver.test/cb");
        let body: Value = serde_json::from_str(preview.1["body"].as_str().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"object":"whatsapp_business_account","entry":[{"id":"1000000000000101","time":1_700_000_000,"changes":[{"field":"template_category_update","value":sample["value"]}]}]})
        );
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", command)
                .await
                .0,
            StatusCode::OK
        );
        tokio::task::yield_now().await;
    }
    let mut after = snapshot(&app).await["data"].clone();
    let captures = after.as_object_mut().unwrap().remove("webhooks").unwrap();
    assert_eq!(after, before);
    assert_eq!(captures.as_array().unwrap().len(), samples.len());
    for hook in captures.as_array().unwrap() {
        let mut signer = Hmac::<sha2::Sha256>::new_from_slice(b"emulator-app-secret").unwrap();
        signer.update(hook["body"].as_str().unwrap().as_bytes());
        assert_eq!(
            hook["headers"]["X-Hub-Signature-256"],
            format!("sha256={:x}", signer.finalize().into_bytes())
        );
        assert!(hook["test"].get("phone_number_id").is_none());
    }
    assert_eq!(
        receiver
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == Method::Post)
            .count(),
        samples.len()
    );
}

#[tokio::test]
async fn template_category_samples_reject_unknown_waba_and_scenario() {
    let (app, _, _) = app();
    configure(&app).await;
    let mut unknown = command("template_category_update", "impending");
    unknown["waba_id"] = json!("unknown");
    for request in [unknown, command("template_category_update", "unsupported")] {
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", request)
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
}

#[tokio::test]
async fn template_components_samples_match_published_shapes_and_never_mutate_business_state() {
    use hmac::{Hmac, Mac};
    let samples: Vec<Value> = serde_json::from_str(include_str!(
        "fixtures/template-components-samples-values.json"
    ))
    .unwrap();
    let (app, _, receiver) = app();
    configure(&app).await;
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"phone","phone_number_id":"1000000000000201","callback_url":"http://receiver.test/coexistence","verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    assert_eq!(call(&app,"PUT","/_palomar/webhook",json!({"scope":"waba","waba_id":"1000000000000101","callback_url":"http://receiver.test/waba","verify_token":"verify","preserve_fields":true})).await.0,StatusCode::OK);
    let mut before = snapshot(&app).await["data"].clone();
    before.as_object_mut().unwrap().remove("webhooks");
    for sample in &samples {
        let mut command = command(
            "message_template_components_update",
            sample["scenario"].as_str().unwrap(),
        );
        command.as_object_mut().unwrap().remove("phone_number_id");
        let preview = call(
            &app,
            "POST",
            "/_palomar/webhook-tests/preview",
            command.clone(),
        )
        .await;
        assert_eq!(preview.0, StatusCode::OK, "{}", preview.1);
        assert_eq!(preview.1["endpoint"], "http://receiver.test/cb");
        let body: Value = serde_json::from_str(preview.1["body"].as_str().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"object":"whatsapp_business_account","entry":[{"id":"1000000000000101","time":1_700_000_000,"changes":[{"field":"message_template_components_update","value":sample["value"]}]}]})
        );
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", command)
                .await
                .0,
            StatusCode::OK
        );
        tokio::task::yield_now().await;
    }
    let mut after = snapshot(&app).await["data"].clone();
    let captures = after.as_object_mut().unwrap().remove("webhooks").unwrap();
    assert_eq!(after, before);
    assert_eq!(captures.as_array().unwrap().len(), samples.len());
    for hook in captures.as_array().unwrap() {
        let mut signer = Hmac::<sha2::Sha256>::new_from_slice(b"emulator-app-secret").unwrap();
        signer.update(hook["body"].as_str().unwrap().as_bytes());
        assert_eq!(
            hook["headers"]["X-Hub-Signature-256"],
            format!("sha256={:x}", signer.finalize().into_bytes())
        );
        assert!(hook["test"].get("phone_number_id").is_none());
    }
    assert_eq!(
        receiver
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == Method::Post)
            .count(),
        samples.len()
    );
}

#[tokio::test]
async fn template_components_samples_reject_unknown_waba_and_scenario() {
    let (app, _, _) = app();
    configure(&app).await;
    let mut unknown = command("message_template_components_update", "body_only");
    unknown["waba_id"] = json!("unknown");
    for request in [
        unknown,
        command("message_template_components_update", "unsupported"),
    ] {
        assert_eq!(
            call(&app, "POST", "/_palomar/webhook-tests", request)
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(snapshot(&app).await["data"]["webhooks"], json!([]));
}
