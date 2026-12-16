//! Typed structured payloads share the delivery pipeline and exact inbound envelopes.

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

const PHONE: &str = "/v26.0/1000000000000201/messages";
fn location() -> Value {
    json!({"type":"location","location":{"latitude":"19.4326","longitude":-99.1332,"name":"<Centro>","address":"Mexico City"}})
}
fn contacts() -> Value {
    json!({"type":"contacts","contacts":[{"name":{"formatted_name":"Ana <A>","first_name":"Ana"},"phones":[{"phone":"+15551230001","type":"CELL","wa_id":"15551230001"}],"emails":[{"email":"ana@example.test","type":"WORK"}],"addresses":[{"city":"Chicago","country":"US"}],"urls":[{"url":"https://example.test","type":"WORK"}],"org":{"company":"Palomar"},"birthday":"2000-02-29"}]})
}

#[tokio::test(start_paused = true)]
async fn structured_messages_round_trip_and_match_inbound_envelopes() {
    let (app, _) = application(&["--enforce-window"]);
    for mut payload in [location(), contacts()] {
        let (status, inbound) = call(
            &app,
            Method::POST,
            "/_palomar/sessions/15551230001/messages",
            Some(payload.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{inbound}");
        let kind = payload["type"].as_str().unwrap();
        let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
        let body: Value = serde_json::from_str(
            hooks["data"].as_array().unwrap().last().unwrap()["body"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        let message = &body["entry"][0]["changes"][0]["value"]["messages"][0];
        assert_eq!(message["type"], kind);
        let mut expected = inbound["data"]["rich"]["data"].clone();
        // A contact the user shares directly carries Meta's origin and its vCard.
        if kind == "contacts" {
            for (contact, sent) in expected
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .zip(message[kind].as_array().unwrap())
            {
                assert_eq!(sent["origin"], "other");
                assert!(
                    sent["vcard"]
                        .as_str()
                        .unwrap()
                        .starts_with("BEGIN:VCARD\r\n")
                );
                contact["origin"] = sent["origin"].clone();
                contact["vcard"] = sent["vcard"].clone();
            }
        }
        assert_eq!(message[kind], expected);
        assert!(message.get("text").is_none());
        payload["messaging_product"] = json!("whatsapp");
        payload["to"] = json!("15551230001");
        payload["context"] = json!({"message_id":inbound["data"]["id"]});
        assert_eq!(
            call(&app, Method::POST, PHONE, Some(payload)).await.0,
            StatusCode::OK
        );
        tokio::time::advance(std::time::Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
        tokio::time::advance(std::time::Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    let messages = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1;
    assert_eq!(messages["data"][1]["status"], "delivered");
    assert_eq!(messages["data"][3]["status"], "delivered");
    assert_eq!(messages["data"][0]["rich"]["data"]["latitude"], 19.4326);
}

#[tokio::test]
async fn malformed_structured_payloads_fail_without_messages_or_webhooks() {
    let (app, _) = application(&[]);
    for value in [
        json!({"latitude":91,"longitude":0}),
        json!({"latitude":0,"longitude":181}),
        json!({"latitude":"NaN","longitude":0}),
        json!({"latitude":true,"longitude":0}),
        json!({"latitude":0,"longitude":0,"name":" "}),
        json!({"latitude":0,"longitude":0,"address":"bad\naddress"}),
        json!({"latitude":0,"longitude":0,"extra":true}),
    ] {
        let payload = json!({"type":"location","location":value});
        assert_eq!(
            call(
                &app,
                Method::POST,
                "/_palomar/sessions/15551230001/messages",
                Some(payload)
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }
    for value in [
        json!([]),
        json!([{"name":{"formatted_name":"Name"}}]),
        json!([{"name":{"formatted_name":"Name","first_name":"Name","unexpected":"x"}}]),
        json!([{"name":{"formatted_name":"Name","first_name":"Name"},"urls":[{"url":"javascript:alert(1)"}]}]),
        json!([{"name":{"formatted_name":"Name","first_name":"Name"},"birthday":"2001-02-29"}]),
        json!([{"name":{"formatted_name":"Name","first_name":"Name"},"phones":[{"phone":"x","unknown":"x"}]}]),
    ] {
        let payload = json!({"type":"contacts","contacts":value});
        assert_eq!(
            call(
                &app,
                Method::POST,
                "/_palomar/sessions/15551230001/messages",
                Some(payload)
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        call(&app, Method::GET, "/_palomar/conversations", None)
            .await
            .1["data"],
        json!([])
    );
    assert_eq!(
        call(&app, Method::GET, "/_palomar/webhooks", None).await.1["data"],
        json!([])
    );
}

#[tokio::test(start_paused = true)]
async fn location_faults_do_not_consume_contact_rules_and_freeform_window_applies() {
    let (app, _) = application(&["--enforce-window"]);
    call(
        &app,
        Method::POST,
        "/_palomar/faults",
        Some(json!({"message_type":"contacts","mode":"sync","code":131_049})),
    )
    .await;
    let mut input = location();
    input["messaging_product"] = json!("whatsapp");
    input["to"] = json!("15551230001");
    assert_eq!(
        call(&app, Method::POST, PHONE, Some(input)).await.0,
        StatusCode::OK
    );
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
    assert_eq!(
        call(&app, Method::GET, "/_palomar/conversations", None)
            .await
            .1["data"][0]["error"]["code"],
        131_047
    );
    let mut input = contacts();
    input["messaging_product"] = json!("whatsapp");
    input["to"] = json!("15551230001");
    assert_eq!(
        call(&app, Method::POST, PHONE, Some(input)).await.1["error"]["code"],
        131_049
    );
}
