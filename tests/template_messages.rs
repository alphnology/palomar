//! Template sends use the real router and controlled lifecycle time without external services.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tower::ServiceExt;

const PHONE: &str = "/v26.0/1000000000000201/messages";
const WABA: &str = "/v26.0/1000000000000101/message_templates";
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
        .get_matches_from(
            ["palomar", "--no-auto-review-templates"]
                .into_iter()
                .chain(args.iter().copied()),
        );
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
async fn create(app: &Router, name: &str, language: &str, components: Value) -> String {
    let (status, body) = call(
        app,
        Method::POST,
        WABA,
        Some(json!({"name":name,"language":language,"category":"UTILITY","components":components})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["id"].as_str().unwrap().into()
}
async fn review(app: &Router, id: &str, status: &str) {
    assert_eq!(
        call(
            app,
            Method::POST,
            &format!("/_emulator/templates/{id}/review"),
            Some(json!({"status":status}))
        )
        .await
        .0,
        StatusCode::OK
    );
}
fn plain() -> Value {
    json!([{"type":"BODY","text":"Hello world"}])
}
fn component(kind: &str, values: &[&str]) -> Value {
    json!({"type":kind,"parameters":values.iter().map(|text|json!({"type":"text","text":text})).collect::<Vec<_>>()})
}
fn send(name: &str, language: &str, components: Value) -> Value {
    let mut payload = json!({"messaging_product":"whatsapp","recipient_type":"individual","to":"15551230001","type":"template","template":{"name":name,"language":{"code":language}}});
    payload["template"]["components"] = components;
    payload
}

async fn messages(app: &Router) -> Value {
    call(app, Method::GET, "/_emulator/conversations", None)
        .await
        .1["data"]
        .clone()
}
async fn tick(ms: u64) {
    tokio::time::advance(Duration::from_millis(ms)).await;
    tokio::task::yield_now().await;
}

#[tokio::test(start_paused = true)]
async fn approved_templates_render_header_body_footer_and_emit_normal_delivery_statuses() {
    let (app, _) = application(&[]);
    let id=create(&app,"order_update","en_US",json!([{"type":"HEADER","format":"TEXT","text":"Hello {{1}}","example":{"header_text":["Ana"]}},{"type":"BODY","text":"Order {{2}} for {{1}}. Again {{1}}.","example":{"body_text":[["Ana","42"]]}},{"type":"FOOTER","text":"Thank you"}])).await;
    review(&app, &id, "APPROVED").await;
    let (status, accepted) = call(
        &app,
        Method::POST,
        PHONE,
        Some(send(
            "order_update",
            "en_US",
            json!([
                component("header", &["<Ana>"]),
                component("body", &["{{2}}", "$& order"])
            ]),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let message_id = accepted["messages"][0]["id"].as_str().unwrap();
    assert_eq!(
        accepted,
        json!({"messaging_product":"whatsapp","contacts":[{"input":"15551230001","wa_id":"15551230001"}],"messages":[{"id":message_id}]})
    );
    let stored = messages(&app).await;
    assert_eq!(stored[0]["body"], "Order $& order for {{2}}. Again {{2}}.");
    assert_eq!(
        stored[0]["template"],
        json!({"id":id,"name":"order_update","language":"en_US","category":"UTILITY","header":"Hello <Ana>","footer":"Thank you"})
    );
    assert_eq!(stored[0]["status"], "accepted");
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "sent");
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "delivered");
    call(
        &app,
        Method::POST,
        "/_emulator/sessions/15551230001/read",
        Some(json!({})),
    )
    .await;
    assert_eq!(messages(&app).await[0]["status"], "read");
    let hooks = call(&app, Method::GET, "/_emulator/webhooks", None).await.1["data"].clone();
    for (capture, expected) in
        hooks
            .as_array()
            .unwrap()
            .iter()
            .skip(1)
            .zip(["sent", "delivered", "read"])
    {
        let body: Value = serde_json::from_str(capture["body"].as_str().unwrap()).unwrap();
        assert_eq!(body["entry"][0]["changes"][0]["field"], "messages");
        let value = &body["entry"][0]["changes"][0]["value"];
        assert_eq!(value["statuses"][0]["status"], expected);
        assert_eq!(value["statuses"][0]["id"], message_id);
        assert!(value.get("template").is_none());
    }
}

#[tokio::test(start_paused = true)]
async fn templates_bypass_window_enforcement_without_opening_a_freeform_window() {
    let (app, _) = application(&["--enforce-window"]);
    let id = create(&app, "start_conversation", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    assert_eq!(
        call(
            &app,
            Method::POST,
            PHONE,
            Some(send("start_conversation", "en_US", json!([])))
        )
        .await
        .0,
        StatusCode::OK
    );
    tick(100).await;
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "delivered");
    call(&app,Method::POST,PHONE,Some(json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":"free-form still closed"}}))).await;
    tick(100).await;
    let stored = messages(&app).await;
    assert_eq!(stored[1]["status"], "failed");
    assert_eq!(stored[1]["error"]["code"], 131_047);
    assert!(stored[1].get("template").is_none());
}

#[tokio::test]
async fn exact_name_language_and_approval_are_required_before_any_message_is_stored() {
    let (app, _) = application(&[]);
    let id = create(&app, "approval", "en_US", plain()).await;
    for (name, language) in [
        ("missing", "en_US"),
        ("approval", "en"),
        ("approval", "en_US"),
    ] {
        let response = call(
            &app,
            Method::POST,
            PHONE,
            Some(send(name, language, json!([]))),
        )
        .await;
        assert_eq!(response.0, StatusCode::BAD_REQUEST);
        assert_eq!(response.1["error"]["code"], 132_001);
    }
    for (status, code) in [
        ("REJECTED", 132_001),
        ("PAUSED", 132_015),
        ("DISABLED", 132_016),
    ] {
        review(&app, &id, status).await;
        let result = call(
            &app,
            Method::POST,
            PHONE,
            Some(send("approval", "en_US", json!([]))),
        )
        .await;
        assert_eq!(result.0, StatusCode::BAD_REQUEST);
        assert_eq!(result.1["error"]["code"], code);
    }
    assert_eq!(messages(&app).await, json!([]));
    review(&app, &id, "APPROVED").await;
    assert_eq!(
        call(
            &app,
            Method::POST,
            PHONE,
            Some(send("approval", "en_US", json!([])))
        )
        .await
        .0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn validates_parameter_counts_types_duplicates_and_rendered_size_atomically() {
    let (app, _) = application(&[]);
    let id=create(&app,"variables","en_US",json!([{"type":"HEADER","format":"TEXT","text":"Hello {{1}}","example":{"header_text":["Ana"]}},{"type":"BODY","text":"Hi {{1}}","example":{"body_text":[["Ana"]]}}])).await;
    review(&app, &id, "APPROVED").await;
    for (components, code) in [
        (json!([]), 132_000),
        (json!([component("header", &["Ana"])]), 132_000),
        (
            json!([
                component("header", &["Ana"]),
                component("body", &["one", "extra"])
            ]),
            132_000,
        ),
        (
            json!([component("header", &["Ana"]), component("body", &[""])]),
            132_012,
        ),
        (
            json!([
                component("header", &["Ana"]),
                component("body", &["line\nbreak"])
            ]),
            132_012,
        ),
        (
            json!([
                component("header", &["Ana"]),
                component("body", &["x"]),
                component("body", &["x"])
            ]),
            132_012,
        ),
        (json!([{"type":"button","parameters":[]}]), 132_012),
        (
            json!([{"type":"body","parameters":[{"type":"currency","currency":{}}]}]),
            132_012,
        ),
        (
            json!([
                component("header", &[&"x".repeat(61)]),
                component("body", &["x"])
            ]),
            132_005,
        ),
        (
            json!([
                component("header", &["Ana"]),
                component("body", &[&"x".repeat(1024)])
            ]),
            132_005,
        ),
    ] {
        let result = call(
            &app,
            Method::POST,
            PHONE,
            Some(send("variables", "en_US", components)),
        )
        .await;
        assert_eq!(result.0, StatusCode::BAD_REQUEST, "{}", result.1);
        assert_eq!(result.1["error"]["code"], code);
    }
    assert_eq!(messages(&app).await, json!([]));
    let mut named = send(
        "variables",
        "en_US",
        json!([{"type":"header","parameters":[{"type":"text","text":"Ana","parameter_name":"name"}]}]),
    );
    named["template"]["language"]["policy"] = json!("fallback");
    assert_eq!(
        call(&app, Method::POST, PHONE, Some(named)).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(start_paused = true)]
async fn accepted_messages_survive_template_edits_deletion_and_offline_queueing() {
    let (app, _) = application(&[]);
    let id = create(&app, "frozen", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    call(
        &app,
        Method::PATCH,
        "/_emulator/sessions/15551230001",
        Some(json!({"online":false})),
    )
    .await;
    call(
        &app,
        Method::POST,
        PHONE,
        Some(send("frozen", "en_US", json!([]))),
    )
    .await;
    call(
        &app,
        Method::POST,
        &format!("/v26.0/{id}"),
        Some(json!({"components":[{"type":"BODY","text":"new version"}]})),
    )
    .await;
    call(&app, Method::DELETE, &format!("{WABA}?name=frozen"), None).await;
    tick(100).await;
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "sent");
    call(
        &app,
        Method::PATCH,
        "/_emulator/sessions/15551230001",
        Some(json!({"online":true})),
    )
    .await;
    let stored = messages(&app).await;
    assert_eq!(stored[0]["status"], "delivered");
    assert_eq!(stored[0]["body"], "Hello world");
    assert_eq!(stored[0]["template"]["id"], id);
}

#[tokio::test(start_paused = true)]
async fn text_and_template_faults_are_independent_and_invalid_sends_do_not_consume_them() {
    let (app, _) = application(&[]);
    let id = create(&app, "faults", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    for (kind, mode, code) in [("text", "sync", 131_049), ("template", "async", 131_026)] {
        assert_eq!(
            call(
                &app,
                Method::POST,
                "/_emulator/faults",
                Some(json!({"message_type":kind,"mode":mode,"code":code,"count":1}))
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    assert_eq!(
        call(
            &app,
            Method::POST,
            PHONE,
            Some(send(
                "faults",
                "en_US",
                json!([component("body", &["extra"])])
            ))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            PHONE,
            Some(send("faults", "en_US", json!([])))
        )
        .await
        .0,
        StatusCode::OK
    );
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "failed");
    assert_eq!(messages(&app).await[0]["error"]["code"], 131_026);
    let result=call(&app,Method::POST,PHONE,Some(json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":"matches text rule"}}))).await;
    assert_eq!(result.0, StatusCode::BAD_REQUEST);
    assert_eq!(result.1["error"]["code"], 131_049);
    let faults = call(&app, Method::GET, "/_emulator/faults", None).await.1;
    assert!(
        faults["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|rule| rule["remaining"] == 0)
    );
}

#[tokio::test]
async fn blocking_registration_and_context_apply_to_template_sends() {
    let (app, _) = application(&[]);
    let id = create(&app, "guarded", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    call(
        &app,
        Method::POST,
        "/v26.0/1000000000000201/block_users",
        Some(json!({"messaging_product":"whatsapp","block_users":[{"user":"15551230001"}]})),
    )
    .await;
    let blocked = call(
        &app,
        Method::POST,
        PHONE,
        Some(send("guarded", "en_US", json!([]))),
    )
    .await;
    assert_eq!(blocked.1["error"]["code"], 131_026);
    call(
        &app,
        Method::DELETE,
        "/v26.0/1000000000000201/block_users",
        Some(json!({"messaging_product":"whatsapp","block_users":[{"user":"15551230001"}]})),
    )
    .await;
    call(
        &app,
        Method::POST,
        "/v26.0/1000000000000201/deregister",
        None,
    )
    .await;
    let unregistered = call(
        &app,
        Method::POST,
        PHONE,
        Some(send("guarded", "en_US", json!([]))),
    )
    .await;
    assert_eq!(unregistered.1["error"]["code"], 133_010);
    assert_eq!(messages(&app).await, json!([]));
}

#[tokio::test(start_paused = true)]
async fn reset_and_shutdown_cancel_template_delivery_without_reusing_message_ids() {
    let (app, state) = application(&[]);
    let id = create(&app, "reset", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    let old = call(
        &app,
        Method::POST,
        PHONE,
        Some(send("reset", "en_US", json!([]))),
    )
    .await
    .1["messages"][0]["id"]
        .clone();
    call(&app, Method::POST, "/_emulator/reset", None).await;
    tokio::task::yield_now().await;
    tick(1000).await;
    assert_eq!(messages(&app).await, json!([]));
    assert_eq!(
        call(&app, Method::GET, "/_emulator/webhooks", None).await.1["data"],
        json!([])
    );
    let id = create(&app, "reset", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    let fresh = call(
        &app,
        Method::POST,
        PHONE,
        Some(send("reset", "en_US", json!([]))),
    )
    .await
    .1["messages"][0]["id"]
        .clone();
    assert_ne!(old, fresh);
    state.shutdown();
    state.wait_for_shutdown().await;
    tick(1000).await;
    assert_eq!(messages(&app).await[0]["status"], "accepted");
    assert_eq!(
        call(
            &app,
            Method::POST,
            PHONE,
            Some(send("reset", "en_US", json!([])))
        )
        .await
        .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test(start_paused = true)]
async fn form_sends_support_sdk_defaults_reply_context_and_callback_data() {
    let (app, _) = application(&[]);
    let id = create(&app, "form_send", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    let inbound = call(
        &app,
        Method::POST,
        "/_emulator/sessions/15551230001/messages",
        Some(json!({"text":{"body":"Hello"}})),
    )
    .await
    .1;
    let reply = inbound["data"]["id"].as_str().unwrap();
    let template = json!({"name":"form_send","language":{"code":"en_US","policy":"deterministic"}})
        .to_string();
    let context = json!({"message_id":reply}).to_string();
    let form = serde_urlencoded::to_string([
        ("messaging_product", "whatsapp"),
        ("recipient_type", "individual"),
        ("to", "+15551230001"),
        ("type", "template"),
        ("template", template.as_str()),
        ("context", context.as_str()),
        ("biz_opaque_callback_data", "correlation-123"),
    ])
    .unwrap();
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(PHONE)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .body(Body::from(form))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let accepted: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(
        accepted["contacts"][0],
        json!({"input":"+15551230001","wa_id":"15551230001"})
    );
    let stored = messages(&app).await;
    assert_eq!(stored[1]["reply_to"], reply);
    assert_eq!(stored[1]["callback_data"], "correlation-123");
    let mut bad_context = send("form_send", "en_US", json!([]));
    bad_context["to"] = json!("15551230002");
    bad_context["context"] = json!({"message_id":reply});
    assert_eq!(
        call(&app, Method::POST, PHONE, Some(bad_context)).await.0,
        StatusCode::BAD_REQUEST
    );
    tick(100).await;
    let hooks = call(&app, Method::GET, "/_emulator/webhooks", None).await.1["data"].clone();
    let status: Value = serde_json::from_str(hooks[2]["body"].as_str().unwrap()).unwrap();
    assert_eq!(
        status["entry"][0]["changes"][0]["value"]["statuses"][0]["biz_opaque_callback_data"],
        "correlation-123"
    );
}

#[tokio::test(start_paused = true)]
async fn unknown_recipients_fail_asynchronously_and_auth_is_required() {
    let (app, _) = application(&["--no-auto-create-sessions", "--auth-mode", "strict"]);
    let id = create(&app, "unknown_recipient", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    let mut payload = send("unknown_recipient", "en_US", json!([]));
    payload["to"] = json!("19999999999");
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(PHONE)
        .header("content-type", "application/json")
        .header("authorization", "Bearer wrong")
        .body(Body::from(payload.to_string()))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(request).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(messages(&app).await, json!([]));
    assert_eq!(
        call(&app, Method::POST, PHONE, Some(payload)).await.0,
        StatusCode::OK
    );
    tick(100).await;
    let stored = messages(&app).await;
    assert_eq!(stored[0]["status"], "failed");
    assert_eq!(stored[0]["error"]["code"], 131_026);
    assert_eq!(stored[0]["template"]["name"], "unknown_recipient");
}
