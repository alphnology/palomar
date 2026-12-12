//! Blocking and QR management use real HTTP routes without external services.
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

const PHONE: &str = "/v26.0/1000000000000201";
fn app(args: &[&str]) -> Router {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(std::iter::once("palomar").chain(args.iter().copied()));
    router(AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap())
}
async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(method)
        .uri(uri)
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
async fn post(app: &Router, edge: &str, body: Value) -> (StatusCode, Value) {
    call(app, Method::POST, &format!("{PHONE}/{edge}"), Some(body)).await
}
async fn block(app: &Router, method: Method, users: &[&str]) -> (StatusCode, Value) {
    call(app,method,&format!("{PHONE}/block_users"),Some(json!({"messaging_product":"whatsapp","block_users":users.iter().map(|user|json!({"user":user})).collect::<Vec<_>>()}))).await
}
async fn blocked(app: &Router) -> Value {
    call(app, Method::GET, &format!("{PHONE}/block_users"), None)
        .await
        .1
}
fn text() -> Value {
    json!({"messaging_product":"whatsapp","to":"15551230001","type":"text","text":{"body":"hello"}})
}

#[tokio::test]
async fn blocks_normalize_deduplicate_and_unblock_idempotently() {
    let app = app(&[]);
    let (status, added) = block(
        &app,
        Method::POST,
        &["+15551230001", "15551230001", "15551230002"],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        added,
        json!({"messaging_product":"whatsapp","block_users":{"added_users":[{"input":"+15551230001","wa_id":"15551230001"},{"input":"15551230002","wa_id":"15551230002"}]}})
    );
    assert_eq!(
        blocked(&app).await,
        json!({"data":[
            {"messaging_product":"whatsapp","wa_id":"15551230001","user_id":"US.01002758161833993199"},
            {"messaging_product":"whatsapp","wa_id":"15551230002","user_id":"US.01002759261345621410"}
        ]})
    );
    assert_eq!(
        block(&app, Method::POST, &["15551230001"]).await.0,
        StatusCode::OK
    );
    assert_eq!(blocked(&app).await["data"].as_array().unwrap().len(), 2);
    let removed = block(&app, Method::DELETE, &["+15551230001"]).await.1;
    assert_eq!(
        removed["block_users"]["removed_users"][0],
        json!({"input":"+15551230001","wa_id":"15551230001"})
    );
    assert_eq!(
        block(&app, Method::DELETE, &["15551230001"]).await.0,
        StatusCode::OK
    );
    assert_eq!(blocked(&app).await["data"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn invalid_block_batches_fail_atomically() {
    let app = app(&[]);
    for body in [
        json!({"messaging_product":"wrong","block_users":[{"user":"15551230001"}]}),
        json!({"messaging_product":"whatsapp","block_users":[]}),
        json!({"messaging_product":"whatsapp","block_users":[{"user":"15551230001"},{"user":"bad"}]}),
        json!({"messaging_product":"whatsapp","block_users":[{"user":42}]}),
        json!({"messaging_product":"whatsapp","block_users":vec![json!({"user":"15551230001"});101]}),
    ] {
        assert_eq!(
            post(&app, "block_users", body).await.0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(blocked(&app).await, json!({"data":[]}));
    }
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("{PHONE}/block_users?limit=2"),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(start_paused = true)]
async fn blocked_inbound_is_stored_without_webhooks_or_service_window() {
    let app = app(&["--enforce-window"]);
    block(&app, Method::POST, &["15551230001"]).await;
    let (status, error) = post(&app, "messages", text()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error["error"]["code"], 131_026);
    let inbound = call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"text":{"body":"blocked hello"}})),
    )
    .await;
    assert_eq!(inbound.0, StatusCode::OK);
    let state = call(&app, Method::GET, "/_palomar/state", None).await.1;
    assert_eq!(state["data"]["messages"][0]["body"], "blocked hello");
    assert_eq!(state["data"]["webhooks"], json!([]));
    block(&app, Method::DELETE, &["15551230001"]).await;
    assert_eq!(post(&app, "messages", text()).await.0, StatusCode::OK);
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
    let messages = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1;
    assert_eq!(messages["data"][1]["status"], "failed");
    assert_eq!(messages["data"][1]["error"]["code"], 131_047);
    call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"text":{"body":"unblocked hello"}})),
    )
    .await;
    let state = call(&app, Method::GET, "/_palomar/state", None).await.1;
    assert_eq!(state["data"]["webhooks"].as_array().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn blocking_pending_messages_emits_terminal_failure_once() {
    let app = app(&[]);
    post(&app, "messages", text()).await;
    block(&app, Method::POST, &["15551230001"]).await;
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
    let state = call(&app, Method::GET, "/_palomar/state", None).await.1;
    assert_eq!(state["data"]["messages"][0]["status"], "failed");
    assert_eq!(state["data"]["messages"][0]["error"]["code"], 131_026);
    assert_eq!(state["data"]["webhooks"].as_array().unwrap().len(), 1);
    block(&app, Method::DELETE, &["15551230001"]).await;
    tokio::time::advance(std::time::Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    let state = call(&app, Method::GET, "/_palomar/state", None).await.1;
    assert_eq!(state["data"]["webhooks"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn block_storage_budget_recovers_after_removal_and_reset() {
    let app = app(&[]);
    for start in (0..1024).step_by(100) {
        let users = (start..(start + 100).min(1024))
            .map(|n| format!("1555{n:07}"))
            .collect::<Vec<_>>();
        assert_eq!(
            block(
                &app,
                Method::POST,
                &users.iter().map(String::as_str).collect::<Vec<_>>()
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    assert_eq!(
        block(&app, Method::POST, &["19999999999"]).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(blocked(&app).await["data"].as_array().unwrap().len(), 1024);
    block(&app, Method::DELETE, &["15550000000"]).await;
    assert_eq!(
        block(&app, Method::POST, &["19999999999"]).await.0,
        StatusCode::OK
    );
    call(&app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(blocked(&app).await, json!({"data":[]}));
}

#[tokio::test]
async fn qr_create_update_individual_read_delete_and_reset_use_meta_codes_and_links() {
    let app = app(&[]);
    let (status, qr) = post(
        &app,
        "message_qrdls",
        json!({"prefilled_message":"Hello 🕊 <script>"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let code = qr["code"].as_str().unwrap();
    assert_eq!(code.len(), 14, "Meta's 14-character code: {code}");
    assert!(
        code.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    );
    assert_eq!(qr["deep_link_url"], format!("https://wa.me/message/{code}"));
    let individual = format!("{PHONE}/message_qrdls/{code}");
    assert_eq!(
        call(&app, Method::GET, &individual, None).await.1,
        json!({"data":[qr]})
    );
    let (status, changed) = post(
        &app,
        "message_qrdls",
        json!({"code":code,"prefilled_message":"Changed"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(changed["code"], code);
    assert_eq!(
        call(&app, Method::GET, &individual, None).await.1["data"][0]["prefilled_message"],
        "Changed"
    );
    assert_eq!(
        call(&app, Method::GET, &format!("{individual}?code=wrong"), None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, Method::DELETE, &individual, None).await.1,
        json!({"success":true})
    );
    assert_eq!(
        call(&app, Method::GET, &individual, None).await.0,
        StatusCode::BAD_REQUEST
    );
    let second = post(&app, "message_qrdls", json!({"prefilled_message":""}))
        .await
        .1;
    call(&app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(
        call(&app, Method::GET, &format!("{PHONE}/message_qrdls"), None)
            .await
            .1,
        json!({"data":[]})
    );
    let third = post(&app, "message_qrdls", json!({"prefilled_message":""}))
        .await
        .1;
    assert_ne!(second["code"], third["code"]);
}

#[tokio::test]
async fn qr_limits_fail_explicitly_without_creating_partial_records() {
    let app = app(&[]);
    for body in [
        json!({"prefilled_message":"x".repeat(141)}),
        json!({"prefilled_message":null}),
        json!({"prefilled_message":"Hello","generate_qr_image":"PNG"}),
        json!({"prefilled_message":"hello","code":"missing"}),
    ] {
        assert_eq!(
            post(&app, "message_qrdls", body).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("{PHONE}/message_qrdls?fields=qr_image_url.format(SVG)"),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("{PHONE}/message_qrdls?limit=2"),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    for n in 0..64 {
        assert_eq!(
            post(
                &app,
                "message_qrdls",
                json!({"prefilled_message":format!("{n}")})
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    assert_eq!(
        post(
            &app,
            "message_qrdls",
            json!({"prefilled_message":"overflow"})
        )
        .await
        .0,
        StatusCode::TOO_MANY_REQUESTS
    );
    let list = call(&app, Method::GET, &format!("{PHONE}/message_qrdls"), None)
        .await
        .1;
    assert_eq!(list["data"].as_array().unwrap().len(), 64);
    assert_eq!(list["data"][0]["prefilled_message"], "63");
    let code = list["data"][0]["code"].as_str().unwrap();
    call(
        &app,
        Method::DELETE,
        &format!("{PHONE}/message_qrdls?code={code}"),
        None,
    )
    .await;
    assert_eq!(
        post(
            &app,
            "message_qrdls",
            json!({"prefilled_message":"recovered"})
        )
        .await
        .0,
        StatusCode::OK
    );
}

#[tokio::test(start_paused = true)]
async fn blocking_a_sent_offline_message_fails_it_without_replaying_after_unblock() {
    let app = app(&[]);
    call(
        &app,
        Method::PATCH,
        "/_palomar/sessions/15551230001",
        Some(json!({"online":false})),
    )
    .await;
    post(&app, "messages", text()).await;
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
    let messages = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1;
    assert_eq!(messages["data"][0]["status"], "sent");
    block(&app, Method::POST, &["15551230001"]).await;
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
    let messages = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1;
    assert_eq!(messages["data"][0]["status"], "failed");
    block(&app, Method::DELETE, &["15551230001"]).await;
    call(
        &app,
        Method::PATCH,
        "/_palomar/sessions/15551230001",
        Some(json!({"online":true})),
    )
    .await;
    let state = call(&app, Method::GET, "/_palomar/state", None).await.1;
    assert_eq!(state["data"]["messages"][0]["status"], "failed");
    assert_eq!(state["data"]["webhooks"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn individual_qr_routes_enforce_auth_version_and_phone_ownership() {
    let app = app(&["--auth-mode", "strict"]);
    let qr = post(&app, "message_qrdls", json!({"prefilled_message":"hello"}))
        .await
        .1;
    let code = qr["code"].as_str().unwrap();
    let uri = format!("{PHONE}/message_qrdls/{code}");
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .uri(&uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("/bad/1000000000000201/message_qrdls/{code}"),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("/v26.0/unknown/message_qrdls/{code}"),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(call(&app, Method::GET, &uri, None).await.0, StatusCode::OK);
}

async fn event(stream: &mut Body) -> Value {
    let frame = tokio::time::timeout(std::time::Duration::from_secs(5), stream.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    let text = std::str::from_utf8(&frame).unwrap();
    serde_json::from_str(
        text.lines()
            .find_map(|line| line.strip_prefix("data:"))
            .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn contact_and_qr_events_follow_commits_and_precede_request_logs() {
    let app = app(&[]);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .uri("/_palomar/events")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let mut stream = response.into_body();
    assert_eq!(event(&mut stream).await["type"], "snapshot");
    assert_eq!(event(&mut stream).await["type"], "request_recorded");
    block(&app, Method::POST, &["+15551230001"]).await;
    let changed = event(&mut stream).await;
    assert_eq!(changed["type"], "blocklist_changed");
    assert_eq!(
        changed["data"],
        json!({"phone_number_id":"1000000000000201","users":["15551230001"]})
    );
    assert_eq!(event(&mut stream).await["type"], "request_recorded");
    let qr = post(&app, "message_qrdls", json!({"prefilled_message":"Hello"}))
        .await
        .1;
    let changed = event(&mut stream).await;
    assert_eq!(changed["type"], "qr_changed");
    assert_eq!(changed["data"]["code"], qr["code"]);
    assert_eq!(changed["data"]["prefilled_message"], "Hello");
    assert_eq!(event(&mut stream).await["type"], "request_recorded");
    call(
        &app,
        Method::DELETE,
        &format!(
            "{PHONE}/message_qrdls?code={}",
            qr["code"].as_str().unwrap()
        ),
        None,
    )
    .await;
    let deleted = event(&mut stream).await;
    assert_eq!(deleted["type"], "qr_deleted");
    assert_eq!(deleted["data"], qr["code"]);
}
