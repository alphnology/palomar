//! Replay requests emitted by the actual Paloma CLI, without sockets or a sibling checkout.
//! This validates producer request contracts, not the client's live HTTP transport.

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{config::Config, router, state::AppState};
use serde_json::{Value, json};
use tower::ServiceExt;
const TOKEN: &str = "palomar-compatibility-only";
const PHONE: &str = "1000000000000201";
const WABA: &str = "1000000000000101";

fn app() -> (Router, AppState) {
    let config = Config::from_arg_matches(
        &Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from([
                "palomar",
                "--auth-mode",
                "strict",
                "--sent-delay-ms",
                "0",
                "--delivered-delay-ms",
                "0",
                "--no-auto-review-templates",
            ]),
    )
    .unwrap()
    .with_token(TOKEN.into())
    .unwrap();
    let state = AppState::new(config).unwrap();
    (router(state.clone()), state)
}
fn captured(name: &str) -> Value {
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/paloma-requests.json")).unwrap();
    fixture["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap()["request"]
        .clone()
}
async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
    token: &str,
) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("host", "localhost:4590")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&body).unwrap())
}
async fn replay(app: &Router, request: &Value, token: &str) -> (StatusCode, Value) {
    let url = reqwest::Url::parse(request["url"].as_str().unwrap()).unwrap();
    let uri = format!(
        "{}{}",
        url.path(),
        url.query()
            .map_or_else(String::new, |query| format!("?{query}"))
    );
    call(
        app,
        request["method"].as_str().unwrap(),
        &uri,
        request.get("body").cloned(),
        token,
    )
    .await
}
async fn settle() {
    tokio::task::yield_now().await;
    tokio::time::advance(std::time::Duration::from_millis(1)).await;
    tokio::task::yield_now().await;
    tokio::time::advance(std::time::Duration::from_millis(1)).await;
    tokio::task::yield_now().await;
}

#[tokio::test(start_paused = true)]
async fn paloma_text_location_and_resource_requests_match_the_supported_graph_contract() {
    let (app, state) = app();
    for name in [
        "number-get",
        "number-list",
        "profile-get",
        "text",
        "location",
    ] {
        let response = replay(&app, &captured(name), TOKEN).await;
        assert_eq!(response.0, StatusCode::OK, "{name}: {}", response.1);
        match name {
            "number-get" => assert_eq!(response.1["id"], PHONE),
            "number-list" => assert_eq!(response.1["data"][0]["id"], PHONE),
            "profile-get" => assert_eq!(response.1["data"][0]["messaging_product"], "whatsapp"),
            _ => assert!(
                response.1["messages"][0]["id"]
                    .as_str()
                    .unwrap()
                    .starts_with("wamid.")
            ),
        }
    }
    settle().await;
    let messages = call(&app, "GET", "/_palomar/conversations", None, TOKEN)
        .await
        .1;
    assert_eq!(messages["data"][0]["body"], "Hello from Paloma");
    assert_eq!(messages["data"][0]["status"], "delivered");
    assert_eq!(messages["data"][1]["rich"]["data"]["latitude"], 18.4861);
    let rejected = replay(&app, &captured("number-get"), "invalid-compatibility-token").await;
    assert_eq!(rejected.0, StatusCode::UNAUTHORIZED);
    assert_eq!(rejected.1["error"]["code"], 190);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn paloma_template_creation_and_send_render_client_variables_after_review() {
    let (app, state) = app();
    let created = replay(&app, &captured("template-create"), TOKEN).await;
    assert_eq!(created.0, StatusCode::OK, "{}", created.1);
    let pending = replay(&app, &captured("template-send"), TOKEN).await;
    assert_eq!(pending.0, StatusCode::BAD_REQUEST);
    assert_eq!(pending.1["error"]["code"], 132_001);
    let id = created.1["id"].as_str().unwrap();
    assert_eq!(
        call(
            &app,
            "POST",
            &format!("/_palomar/templates/{id}/review"),
            Some(json!({"status":"APPROVED"})),
            TOKEN
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        replay(&app, &captured("template-send"), TOKEN).await.0,
        StatusCode::OK
    );
    settle().await;
    let messages = call(&app, "GET", "/_palomar/conversations", None, TOKEN)
        .await
        .1;
    assert_eq!(messages["data"][0]["body"], "Hi Ana");
    assert_eq!(messages["data"][0]["status"], "delivered");
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn paloma_media_lookup_and_image_send_accept_the_uploaded_resource_id() {
    let (app, state) = app();
    // Upload setup uses the existing independent browser multipart fixture; the
    // actual Paloma multipart encoder is exercised only by the live runner.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/v26.0/{PHONE}/media"))
                .header("host", "localhost:4590")
                .header("authorization", format!("Bearer {TOKEN}"))
                .header(
                    "content-type",
                    include_str!("fixtures/browser-upload-content-type.txt").trim(),
                )
                .body(Body::from(
                    include_bytes!("fixtures/browser-upload.bin").to_vec(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let uploaded: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let id = uploaded["id"].as_str().unwrap();
    for name in ["media-get", "image-send"] {
        let request: Value =
            serde_json::from_str(&captured(name).to_string().replace("media-placeholder", id))
                .unwrap();
        let response = replay(&app, &request, TOKEN).await;
        assert_eq!(response.0, StatusCode::OK, "{name}: {}", response.1);
        if name == "media-get" {
            assert_eq!(response.1["id"], id);
        }
    }
    settle().await;
    let messages = call(&app, "GET", "/_palomar/conversations", None, TOKEN)
        .await
        .1;
    assert_eq!(messages["data"][0]["body"], "From Paloma");
    assert_eq!(messages["data"][0]["media"]["id"], id);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test]
async fn paloma_requests_obey_scoped_permissions_and_cross_waba_ownership() {
    let (app, _) = app();
    let owner = call(
        &app,
        "POST",
        "/_palomar/wabas",
        Some(json!({"name":"Client compatibility owner"})),
        TOKEN,
    )
    .await
    .1["data"]["id"]
        .clone();
    assert_ne!(owner, WABA);
    let phone = call(
        &app,
        "POST",
        "/_palomar/phone_numbers",
        Some(json!({
            "waba_id": owner,
            "verified_name": "Compatibility phone",
            "display_phone_number": "15559998888",
        })),
        TOKEN,
    )
    .await
    .1["data"]["id"]
        .clone();
    let credential = call(
        &app,
        "POST",
        "/_palomar/credentials",
        Some(json!({"name":"Compatibility reader","waba_id":owner,"access":"read_only"})),
        TOKEN,
    )
    .await
    .1;
    let token = credential["access_token"].as_str().unwrap();
    let replace = |name: &str| -> Value {
        serde_json::from_str(
            &captured(name)
                .to_string()
                .replace(PHONE, phone.as_str().unwrap()),
        )
        .unwrap()
    };
    let response = replay(&app, &replace("number-get"), token).await;
    assert_eq!(response.0, StatusCode::OK);
    assert_eq!(response.1["id"], phone);
    assert_eq!(
        replay(&app, &captured("number-get"), token).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        replay(&app, &replace("text"), token).await.0,
        StatusCode::FORBIDDEN
    );
    let id = credential["data"]["id"].as_str().unwrap();
    assert_eq!(
        call(
            &app,
            "DELETE",
            &format!("/_palomar/credentials/{id}"),
            None,
            TOKEN
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        replay(&app, &replace("number-get"), token).await.0,
        StatusCode::UNAUTHORIZED
    );
}
