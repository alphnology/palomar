//! Meta's business-scoped user ID (BSUID) contract for sends, webhooks, and blocking.
//!
//! Expected IDs are FNV-1a of the business portfolio ID and phone number, computed
//! independently of the server: `"US.%020d" % fnv1a(scope + "\0" + wa_id)`.

use std::time::Duration;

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

const PHONE: &str = "1000000000000201";
const SEND: &str = "/v26.0/1000000000000201/messages";
const ANA: &str = "15551230001";
const ANA_ID: &str = "US.01002758161833993199";
const BEN: &str = "15551230002";
const BEN_ID: &str = "US.01002759261345621410";

/// Test-side FNV-1a, deliberately not shared with the server implementation.
fn expected(scope: &str, wa_id: &str) -> String {
    let hash = [scope.as_bytes(), b"\0", wa_id.as_bytes()]
        .concat()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("US.{hash:020}")
}

fn application() -> (Router, AppState) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let state = AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap();
    (router(state.clone()), state)
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(method)
        .uri(uri)
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn text(mut addressing: Value) -> Value {
    addressing["messaging_product"] = json!("whatsapp");
    addressing["type"] = json!("text");
    addressing["text"] = json!({"body":"Hello"});
    addressing
}

async fn deliver() {
    for _ in 0..2 {
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
}

async fn statuses(app: &Router, id: &str) -> Vec<Value> {
    let (_, journal) = call(app, Method::GET, "/_palomar/webhooks", None).await;
    journal["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hook| {
            serde_json::from_str::<Value>(hook["body"].as_str().unwrap()).unwrap()["entry"][0]
                ["changes"][0]["value"]
                .clone()
        })
        .filter(|value| value["statuses"][0]["id"] == id)
        .collect()
}

#[tokio::test(start_paused = true)]
async fn sends_to_a_bsuid_echo_user_id_and_statuses_carry_contacts() {
    let (app, state) = application();
    let (status, response) = call(
        &app,
        Method::POST,
        SEND,
        Some(text(
            json!({"recipient_type":"individual","recipient":ANA_ID}),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");
    let id = response["messages"][0]["id"].as_str().unwrap();
    assert_eq!(
        response["contacts"],
        json!([{"input":ANA_ID,"user_id":ANA_ID}])
    );
    deliver().await;
    let values = statuses(&app, id).await;
    assert_eq!(values.len(), 2);
    for (value, expected) in values.iter().zip(["sent", "delivered"]) {
        assert_eq!(
            value["contacts"],
            json!([{"profile":{"name":"Ana"},"wa_id":ANA,"user_id":ANA_ID}])
        );
        let status = &value["statuses"][0];
        assert_eq!(status["status"], expected);
        // Simulated users have no username, so the phone number is always shared.
        assert_eq!(status["recipient_id"], ANA);
        assert_eq!(status["recipient_user_id"], ANA_ID);
    }
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn the_phone_number_takes_precedence_over_a_bsuid() {
    let (app, state) = application();
    let (status, response) = call(
        &app,
        Method::POST,
        SEND,
        Some(text(json!({"to":format!("+{ANA}"),"recipient":BEN_ID}))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert_eq!(
        response["contacts"],
        json!([{"input":format!("+{ANA}"),"wa_id":ANA}])
    );
    let (_, history) = call(&app, Method::GET, "/_palomar/conversations", None).await;
    assert_eq!(history["data"][0]["wa_id"], ANA);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test]
async fn unresolvable_and_parent_bsuids_are_rejected_with_131009() {
    let (app, _) = application();
    for recipient in [
        "bsuid.15551230001",
        "US.ENT.11815799212886844830",
        "US.13491208655302741918",
        "CA.01002758161833993199",
    ] {
        let (status, response) = call(
            &app,
            Method::POST,
            SEND,
            Some(text(json!({"recipient":recipient}))),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{recipient}");
        assert_eq!(response["error"]["code"], 131_009, "{recipient}");
    }
    let (_, history) = call(&app, Method::GET, "/_palomar/conversations", None).await;
    assert_eq!(history["data"], json!([]));
}

#[tokio::test(start_paused = true)]
async fn failed_statuses_omit_contacts_and_keep_recipient_user_id_only_for_bsuid_sends() {
    let (app, state) = application();
    call(
        &app,
        Method::POST,
        "/_palomar/faults",
        Some(json!({"code":131_026,"count":2})),
    )
    .await;
    let mut failed = Vec::new();
    for addressing in [json!({"to":ANA}), json!({"recipient":ANA_ID})] {
        let (_, response) = call(&app, Method::POST, SEND, Some(text(addressing))).await;
        deliver().await;
        let id = response["messages"][0]["id"].as_str().unwrap().to_owned();
        let values = statuses(&app, &id).await;
        assert_eq!(values.len(), 1);
        assert_eq!(values[0]["statuses"][0]["status"], "failed");
        assert!(values[0].get("contacts").is_none());
        failed.push(values[0]["statuses"][0].clone());
    }
    assert!(failed[0].get("recipient_user_id").is_none());
    assert_eq!(failed[0]["recipient_id"], ANA);
    assert_eq!(failed[1]["recipient_user_id"], ANA_ID);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test]
async fn bsuids_are_shared_within_a_portfolio_and_differ_across_portfolios() {
    let (app, _) = application();
    let mut owners = vec!["1000000000000000".to_owned()];
    let (_, business) = call(
        &app,
        Method::POST,
        "/_palomar/businesses",
        Some(json!({"name":"Second portfolio"})),
    )
    .await;
    owners.push(business["data"]["id"].as_str().unwrap().into());
    let mut seen = Vec::new();
    for (index, owner) in owners.iter().enumerate() {
        let (_, waba) = call(
            &app,
            Method::POST,
            "/_palomar/wabas",
            Some(json!({"name":"Scope test","business_id":owner})),
        )
        .await;
        let (status, phone) = call(
            &app,
            Method::POST,
            "/_palomar/phone_numbers",
            Some(json!({"waba_id":waba["data"]["id"],"display_phone_number":format!("1555777000{index}"),"verified_name":"Scope"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{phone}");
        let path = format!(
            "/v26.0/{}/block_users",
            phone["data"]["id"].as_str().unwrap()
        );
        call(
            &app,
            Method::POST,
            &path,
            Some(json!({"messaging_product":"whatsapp","block_users":[{"user":ANA}]})),
        )
        .await;
        seen.push(call(&app, Method::GET, &path, None).await.1["data"][0]["user_id"].clone());
    }
    assert_eq!(expected(&owners[0], ANA), ANA_ID);
    assert_eq!(seen[0], ANA_ID, "a second WABA of the same business");
    assert_eq!(seen[1], expected(&owners[1], ANA), "a different business");
    assert_ne!(seen[1], ANA_ID);
}

#[tokio::test]
async fn blocks_accept_bsuids_and_echo_the_identifier_used() {
    let (app, _) = application();
    let path = format!("/v26.0/{PHONE}/block_users");
    let body = |users: Value| json!({"messaging_product":"whatsapp","block_users":users});
    let (status, added) = call(
        &app,
        Method::POST,
        &path,
        Some(body(
            json!([{"user_id":ANA_ID},{"user":BEN,"user_id":ANA_ID}]),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{added}");
    assert_eq!(
        added["block_users"]["added_users"],
        json!([{"input":ANA_ID,"user_id":ANA_ID},{"input":BEN,"wa_id":BEN}])
    );
    let (status, blocked) = call(&app, Method::POST, SEND, Some(text(json!({"to":ANA})))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{blocked}");
    let (status, rejected) = call(
        &app,
        Method::POST,
        &path,
        Some(body(json!([{"user_id":"US.ENT.11815799212886844830"}]))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(rejected["error"]["code"], 131_009);
    let (_, removed) = call(
        &app,
        Method::DELETE,
        &path,
        Some(body(json!([{"user_id":ANA_ID}]))),
    )
    .await;
    assert_eq!(
        removed["block_users"]["removed_users"],
        json!([{"input":ANA_ID,"user_id":ANA_ID}])
    );
}

#[tokio::test]
async fn simulated_users_need_a_phone_number_with_a_country() {
    let (app, _) = application();
    let (status, response) = call(
        &app,
        Method::POST,
        "/_palomar/sessions",
        Some(json!({"wa_id":"80012345678","name":"Toll free"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");
    let (status, response) = call(
        &app,
        Method::POST,
        SEND,
        Some(text(json!({"to":"80012345678"}))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");
    assert_eq!(response["error"]["code"], 131_009);
    let (status, created) = call(
        &app,
        Method::POST,
        "/_palomar/sessions",
        Some(json!({"wa_id":"447700900123","name":"London"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
}

#[tokio::test]
async fn every_bsuid_the_block_list_reports_can_unblock_that_user() {
    let (app, _) = application();
    let path = format!("/v26.0/{PHONE}/block_users");
    let body = |users: Value| json!({"messaging_product":"whatsapp","block_users":users});
    // Neither number needs a simulated user to be blocked; Ana's is deleted afterwards.
    call(
        &app,
        Method::POST,
        &path,
        Some(body(json!([{"user":"16505550000"},{"user":ANA}]))),
    )
    .await;
    call(
        &app,
        Method::DELETE,
        &format!("/_palomar/sessions/{ANA}"),
        None,
    )
    .await;
    let (_, blocked) = call(&app, Method::GET, &path, None).await;
    let ids = blocked["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|user| user["user_id"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&expected("1000000000000000", "16505550000")));
    for id in &ids {
        let (status, removed) = call(
            &app,
            Method::DELETE,
            &path,
            Some(body(json!([{"user_id":id}]))),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{removed}");
    }
    assert_eq!(
        call(&app, Method::GET, &path, None).await.1["data"],
        json!([])
    );
}

#[tokio::test(start_paused = true)]
async fn a_phone_number_wins_even_when_recipient_is_not_a_string() {
    let (app, state) = application();
    let (status, response) = call(
        &app,
        Method::POST,
        SEND,
        Some(text(json!({"to":ANA,"recipient":123}))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert_eq!(response["contacts"], json!([{"input":ANA,"wa_id":ANA}]));
    state.shutdown();
    state.wait_for_shutdown().await;
}
