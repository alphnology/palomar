//! Faults fail only the next matching valid outbound sends and are isolated by reset.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::time::Duration;
use tower::ServiceExt;

fn application() -> (Router, AppState) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let state = AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap();
    (router(state.clone()), state)
}
async fn call(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .method(method)
                .uri(path)
                .header("authorization", "Bearer local")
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
fn text(to: &str) -> Value {
    json!({"messaging_product":"whatsapp","to":to,"text":{"body":"Hi"}})
}
const SEND: &str = "/v26.0/1000000000000201/messages";

#[tokio::test(start_paused = true)]
async fn sync_faults_match_recipients_and_do_not_consume_on_invalid_input() {
    let (app, state) = application();
    call(
        &app,
        Method::POST,
        "/_palomar/faults",
        Some(json!({"code":190,"mode":"sync","count":1,"recipient":"+15551230001"})),
    )
    .await;
    call(
        &app,
        Method::POST,
        SEND,
        Some(json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":""}})),
    )
    .await;
    assert_eq!(
        call(&app, Method::POST, SEND, Some(text("15551230002")))
            .await
            .0,
        StatusCode::OK
    );
    let (status, error) = call(&app, Method::POST, SEND, Some(text("15551230001"))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(error["error"]["code"], 190);
    // Injected faults reuse the emulator's title and Meta's documented description, and the
    // API log keeps the error.
    assert_eq!(
        error["error"]["message"],
        "(#190) Invalid OAuth access token"
    );
    assert_eq!(
        error["error"]["error_data"]["details"],
        "Your access token has expired."
    );
    let (_, log) = call(&app, Method::GET, "/_palomar/requests", None).await;
    let logged = log["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == error["error"]["fbtrace_id"])
        .unwrap();
    assert_eq!(logged["error"]["code"], 190);
    assert_eq!(logged["error"]["details"], "Your access token has expired.");
    // The log names the rule that fired; the Graph error body stays exactly Meta's shape.
    let (_, rules) = call(&app, Method::GET, "/_palomar/faults", None).await;
    assert_eq!(
        logged["fault"],
        json!({"waba_id":null,"id":rules["data"][0]["id"],"message_type":"text","recipient":"15551230001"})
    );
    let mut fields: Vec<_> = error["error"].as_object().unwrap().keys().collect();
    fields.sort();
    assert_eq!(
        fields,
        ["code", "error_data", "fbtrace_id", "message", "type"]
    );
    assert!(
        log["data"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["id"] != error["error"]["fbtrace_id"])
            .all(|entry| entry.get("fault").is_none()),
        "only fault-failed requests name a rule"
    );
    assert_eq!(
        call(&app, Method::POST, SEND, Some(text("15551230001")))
            .await
            .0,
        StatusCode::OK
    );
    let (_, rules) = call(&app, Method::GET, "/_palomar/faults", None).await;
    assert_eq!(rules["data"][0]["remaining"], 0);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn async_faults_emit_terminal_failure_webhooks_then_allow_normal_delivery() {
    let (app, state) = application();
    call(
        &app,
        Method::POST,
        "/_palomar/faults",
        Some(json!({"code":131_049,"count":1})),
    )
    .await;
    assert_eq!(
        call(&app, Method::POST, SEND, Some(text("15551230001")))
            .await
            .0,
        StatusCode::OK
    );
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
    let (_, history) = call(&app, Method::GET, "/_palomar/conversations", None).await;
    assert_eq!(history["data"][0]["status"], "failed");
    assert_eq!(history["data"][0]["error"]["code"], 131_049);
    assert_eq!(
        history["data"][0]["error"]["error_data"]["details"],
        "This message was not delivered to maintain healthy ecosystem engagement."
    );
    // 131049 has no title elsewhere in Palomar, so it keeps the fallback.
    assert_eq!(history["data"][0]["error"]["title"], "Injected error");
    let (_, journal) = call(&app, Method::GET, "/_palomar/webhooks", None).await;
    let body: Value = serde_json::from_str(journal["data"][0]["body"].as_str().unwrap()).unwrap();
    assert_eq!(
        body["entry"][0]["changes"][0]["value"]["statuses"][0]["errors"][0]["code"],
        131_049
    );
    call(&app, Method::POST, SEND, Some(text("15551230001"))).await;
    for _ in 0..2 {
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    let (_, history) = call(&app, Method::GET, "/_palomar/conversations", None).await;
    assert_eq!(history["data"][0]["status"], "failed");
    assert_eq!(history["data"][1]["status"], "delivered");
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn fault_rules_validate_limits_support_deletion_and_reset() {
    let (app, state) = application();
    for input in [
        json!({"code":0}),
        json!({"code":1,"count":0}),
        json!({"code":1,"count":-1}),
        json!({"code":1,"count":"bad"}),
        json!({"code":1,"mode":"bad"}),
        json!({"code":1,"message_type":"unknown"}),
    ] {
        assert_eq!(
            call(&app, Method::POST, "/_palomar/faults", Some(input))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    let (_, rule) = call(
        &app,
        Method::POST,
        "/_palomar/faults",
        Some(json!({"code":131_026})),
    )
    .await;
    let path = format!("/_palomar/faults/{}", rule["data"]["id"].as_str().unwrap());
    assert_eq!(
        call(&app, Method::DELETE, &path, None).await.0,
        StatusCode::OK
    );
    for _ in 0..64 {
        assert_eq!(
            call(
                &app,
                Method::POST,
                "/_palomar/faults",
                Some(json!({"code":131_026}))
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
            "/_palomar/faults",
            Some(json!({"code":131_026}))
        )
        .await
        .0,
        StatusCode::TOO_MANY_REQUESTS
    );
    call(&app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(
        call(&app, Method::GET, "/_palomar/faults", None).await.1["data"],
        json!([])
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}
