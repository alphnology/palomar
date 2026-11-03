//! Static Flow sends freeze definitions and completions replay every validated screen.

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

const COLLECTION: &str = "/v26.0/1000000000000101/flows";
const SEND: &str = "/v26.0/1000000000000201/messages";
const INBOUND: &str = "/_palomar/sessions/15551230001/messages";
fn definition() -> Value {
    json!({"version":"7.3","screens":[
      {"id":"DETAILS","layout":{"type":"SingleColumnLayout","children":[
        {"type":"TextInput","name":"name","label":"Your name","required":true,"max-chars":80},
        {"type":"Footer","label":"Continue","on-click-action":{"name":"navigate","next":{"type":"screen","name":"CONFIRM"},"payload":{"name":"${form.name}"}}}]}},
      {"id":"CONFIRM","terminal":true,"data":{"name":{"type":"string","__example__":"Ana"}},"layout":{"type":"SingleColumnLayout","children":[
        {"type":"TextBody","text":"${data.name}"},{"type":"OptIn","name":"confirmed","label":"Confirm","required":true},
        {"type":"Footer","label":"Submit","on-click-action":{"name":"complete","payload":{"name":"${data.name}","confirmed":"${form.confirmed}"}}}]}}
    ]})
}
async fn create(app: &Router, definition: Value) -> String {
    let (status, value) = call(
        app,
        Method::POST,
        COLLECTION,
        Some(json!({"name":"Survey","categories":["SURVEY"],"flow_json":definition.to_string()})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value["id"].as_str().unwrap().into()
}
fn invitation(id: &str) -> Value {
    json!({"messaging_product":"whatsapp","to":"15551230001","type":"interactive","interactive":{"type":"flow","body":{"text":"A survey"},"header":{"type":"text","text":"Welcome"},"footer":{"text":"Thanks"},"action":{"name":"flow","parameters":{"flow_message_version":"3","flow_id":id,"mode":"draft","flow_cta":"Start","flow_token":"opaque-token","flow_action":"navigate","flow_action_payload":{"screen":"DETAILS","data":{}}}}}})
}
fn completion(id: &str, steps: &Value) -> Value {
    json!({"type":"flow_completion","context":{"message_id":id},"flow_completion":{"steps":steps}})
}
fn steps() -> Value {
    json!([{"screen":"DETAILS","form":{"name":"Ana"}},{"screen":"CONFIRM","form":{"confirmed":true}}])
}
async fn delivered(app: &Router, id: &str) -> String {
    let (status, value) = call(app, Method::POST, SEND, Some(invitation(id))).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    for _ in 0..3 {
        tokio::time::advance(std::time::Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    value["messages"][0]["id"].as_str().unwrap().into()
}
#[tokio::test(start_paused = true)]
async fn completion_replays_frozen_screens_after_source_deletion_and_emits_nfm_reply() {
    let (app, _) = application(&[]);
    let id = create(&app, definition()).await;
    let parent = delivered(&app, &id).await;
    assert_eq!(
        call(&app, Method::DELETE, &format!("/v26.0/{id}"), None)
            .await
            .0,
        StatusCode::OK
    );
    let (status, value) = call(
        &app,
        Method::POST,
        INBOUND,
        Some(completion(&parent, &steps())),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert_eq!(value["data"]["reply_to"], parent);
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
    let body: Value = serde_json::from_str(
        hooks["data"].as_array().unwrap().last().unwrap()["body"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let message = &body["entry"][0]["changes"][0]["value"]["messages"][0];
    assert_eq!(message["type"], "interactive");
    assert_eq!(message["context"]["id"], parent);
    assert_eq!(message["interactive"]["type"], "nfm_reply");
    assert_eq!(message["interactive"]["nfm_reply"]["name"], "flow");
    assert_eq!(message["interactive"]["nfm_reply"]["body"], "Sent");
    let response: Value = serde_json::from_str(
        message["interactive"]["nfm_reply"]["response_json"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        response,
        json!({"name":"Ana","confirmed":true,"flow_token":"opaque-token"})
    );
}
#[tokio::test(start_paused = true)]
async fn completions_reject_skipped_screens_forged_fields_and_foreign_conversations() {
    let (app, _) = application(&[]);
    let id = create(&app, definition()).await;
    let sent = call(&app, Method::POST, SEND, Some(invitation(&id)))
        .await
        .1;
    let pending = sent["messages"][0]["id"].as_str().unwrap();
    assert_eq!(
        call(
            &app,
            Method::POST,
            INBOUND,
            Some(completion(pending, &steps()))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let parent = delivered(&app, &id).await;
    for invalid in [
        json!([]),
        json!([{"screen":"CONFIRM","form":{"confirmed":true}}]),
        json!([{"screen":"DETAILS","form":{"name":""}},{"screen":"CONFIRM","form":{"confirmed":true}}]),
        json!([{"screen":"DETAILS","form":{"name":"Ana","injected":"yes"}},{"screen":"CONFIRM","form":{"confirmed":true}}]),
        json!([{"screen":"DETAILS","form":{"name":"Ana"}},{"screen":"CONFIRM","form":{"confirmed":false}}]),
        json!([{"screen":"DETAILS","form":{"name":"Ana"}}]),
    ] {
        let (status, value) = call(
            &app,
            Method::POST,
            INBOUND,
            Some(completion(&parent, &invalid)),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    }
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/_palomar/sessions/15551230002/messages",
            Some(completion(&parent, &steps()))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(call(&app,Method::POST,INBOUND,Some(json!({"type":"interactive","context":{"message_id":parent},"interactive":{"type":"nfm_reply","nfm_reply":{"name":"flow","body":"Sent","response_json":"{}"}}}))).await.0,StatusCode::BAD_REQUEST);
}
#[tokio::test]
async fn sends_require_matching_mode_owner_and_supported_static_schema() {
    let (app, _) = application(&[]);
    let id = create(&app, definition()).await;
    let mut wrong = invitation(&id);
    wrong["interactive"]["action"]["parameters"]["mode"] = json!("published");
    assert_eq!(
        call(&app, Method::POST, SEND, Some(wrong.clone())).await.0,
        StatusCode::BAD_REQUEST
    );
    call(&app, Method::POST, &format!("/v26.0/{id}/publish"), None).await;
    assert_eq!(
        call(&app, Method::POST, SEND, Some(wrong.clone())).await.0,
        StatusCode::OK
    );
    call(&app, Method::POST, &format!("/v26.0/{id}/deprecate"), None).await;
    assert_eq!(
        call(&app, Method::POST, SEND, Some(wrong)).await.0,
        StatusCode::BAD_REQUEST
    );
    for kind in ["Image", "EmbeddedLink", "data_exchange"] {
        let mut value = definition();
        value["screens"][0]["layout"]["children"][0]["type"] = json!(kind);
        let other = create(&app, value).await;
        assert_eq!(
            call(&app, Method::POST, SEND, Some(invitation(&other)))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    let other = call(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Other"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let flow = call(
        &app,
        Method::POST,
        &format!("/v26.0/{other}/flows"),
        Some(json!({"name":"Other","categories":["SURVEY"],"flow_json":definition().to_string()})),
    )
    .await
    .1;
    assert_eq!(
        call(
            &app,
            Method::POST,
            SEND,
            Some(invitation(flow["id"].as_str().unwrap()))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}
#[tokio::test(start_paused = true)]
async fn checkpoints_preserve_frozen_flows_and_reject_corrupted_definitions() {
    let (app, state) = application(&[]);
    let id = create(&app, definition()).await;
    let parent = delivered(&app, &id).await;
    call(&app, Method::DELETE, &format!("/v26.0/{id}"), None).await;
    let path =
        std::env::temp_dir().join(format!("palomar-frozen-flow-{}.json", std::process::id()));
    state.save_checkpoint(&path).unwrap();
    let (_, restored) = application(&[]);
    restored.restore_checkpoint(&path).unwrap();
    let restored_app = router(restored.clone());
    assert_eq!(
        call(
            &restored_app,
            Method::POST,
            INBOUND,
            Some(completion(&parent, &steps()))
        )
        .await
        .0,
        StatusCode::OK
    );
    let mut checkpoint: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    checkpoint["data"]["messages"][0]["flow"]["definition"]["screens"][0]["layout"]["children"]
        [0]["type"] = json!("Image");
    std::fs::write(&path, checkpoint.to_string()).unwrap();
    assert!(restored.restore_checkpoint(&path).is_err());
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(path.with_extension("json.media")).unwrap();
}

#[tokio::test(start_paused = true)]
async fn flow_form_choices_dates_and_response_limits_are_authoritative() {
    let (app, _) = application(&[]);
    let value = json!({"version":"7.3","screens":[{"id":"DETAILS","terminal":true,"layout":{"type":"SingleColumnLayout","children":[
      {"type":"CheckboxGroup","name":"choices","label":"Choices","required":true,"min-selected-items":0,"max-selected-items":2,"data-source":[{"id":"a","title":"A"},{"id":"b","title":"B"}]},
      {"type":"DatePicker","name":"date","label":"Date","required":true,"min-date":"2024-01-01","max-date":"2024-12-31"},
      {"type":"TextInput","name":"email","label":"Email","input-type":"email","required":true},
      {"type":"Footer","label":"Submit","on-click-action":{"name":"complete","payload":{"choices":"${form.choices}","date":"${form.date}","email":"${form.email}"}}}]}}]});
    let id = create(&app, value).await;
    let parent = delivered(&app, &id).await;
    let good = json!({"choices":["a"],"date":"2024-02-29","email":"ana@example.test"});
    for (field, invalid) in [
        ("choices", json!([])),
        ("choices", json!(["a", "a"])),
        ("choices", json!(["forged"])),
        ("date", json!("2024-02-30")),
        ("date", json!("2025-01-01")),
        ("email", json!("no-email")),
    ] {
        let mut form = good.clone();
        form[field] = invalid;
        let (status, body) = call(
            &app,
            Method::POST,
            INBOUND,
            Some(completion(
                &parent,
                &json!([{"screen":"DETAILS","form":form}]),
            )),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
    assert_eq!(
        call(
            &app,
            Method::POST,
            INBOUND,
            Some(completion(
                &parent,
                &json!([{"screen":"DETAILS","form":good}])
            ))
        )
        .await
        .0,
        StatusCode::OK
    );
    let id = create(&app, definition()).await;
    let mut oversized = invitation(&id);
    oversized["interactive"]["action"]["parameters"]["flow_action_payload"]["data"] =
        json!({"large":"x".repeat(8192)});
    assert_eq!(
        call(&app, Method::POST, SEND, Some(oversized)).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(start_paused = true)]
async fn flows_obey_service_windows_and_offline_delivery() {
    let (app, _) = application(&["--enforce-window"]);
    let id = create(&app, definition()).await;
    delivered(&app, &id).await;
    let stored = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1;
    assert_eq!(stored["data"][0]["error"]["code"], 131_047);
    call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"text":{"body":"hello"}})),
    )
    .await;
    call(
        &app,
        Method::PATCH,
        "/_palomar/sessions/15551230001",
        Some(json!({"online":false})),
    )
    .await;
    let parent = delivered(&app, &id).await;
    assert_eq!(
        call(
            &app,
            Method::POST,
            INBOUND,
            Some(completion(&parent, &steps()))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    call(
        &app,
        Method::PATCH,
        "/_palomar/sessions/15551230001",
        Some(json!({"online":true})),
    )
    .await;
    assert_eq!(
        call(
            &app,
            Method::POST,
            INBOUND,
            Some(completion(&parent, &steps()))
        )
        .await
        .0,
        StatusCode::OK
    );
}

#[tokio::test(start_paused = true)]
async fn rich_choices_reject_disabled_selections_and_malformed_rows() {
    let (app, _) = application(&[]);
    // Produced by pinned Pywa FlowJSON/DataSource, shared with UI and SDK contracts.
    let definition: Value =
        serde_json::from_str(include_str!("fixtures/choice-flow.json")).unwrap();
    let rows = definition["screens"][0]["data"]["options"]["__example__"].clone();
    let id = create(&app, definition).await;
    let mut offer = invitation(&id);
    offer["interactive"]["action"]["parameters"]["flow_action_payload"]["data"] =
        json!({"options": rows});
    let (status, sent) = call(&app, Method::POST, SEND, Some(offer.clone())).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    let parent = sent["messages"][0]["id"].as_str().unwrap();
    for _ in 0..3 {
        tokio::time::advance(std::time::Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    let good = json!({"delivery":"standard","service":"express","extras":["standard"]});
    for (field, invalid) in [
        ("delivery", json!("sold-out")),
        ("service", json!("sold-out")),
        ("extras", json!(["standard", "sold-out"])),
    ] {
        let mut form = good.clone();
        form[field] = invalid;
        let (status, body) = call(
            &app,
            Method::POST,
            INBOUND,
            Some(completion(
                parent,
                &json!([{"screen":"DETAILS","form":form}]),
            )),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
    assert_eq!(
        call(
            &app,
            Method::POST,
            INBOUND,
            Some(completion(
                parent,
                &json!([{"screen":"DETAILS","form":good}])
            ))
        )
        .await
        .0,
        StatusCode::OK
    );

    for (key, invalid) in [
        ("description", json!(42)),
        ("description", json!("x".repeat(301))),
        ("metadata", json!("x".repeat(21))),
        ("enabled", json!("false")),
        ("enabled", Value::Null),
        ("id", json!("standard")),
        ("image", json!("unsupported")),
        (
            "on-select-action",
            json!({"name":"data_exchange","payload":{}}),
        ),
    ] {
        let mut malformed = offer.clone();
        malformed["interactive"]["action"]["parameters"]["flow_action_payload"]["data"]["options"]
            [2][key] = invalid;
        let (status, body) = call(&app, Method::POST, SEND, Some(malformed)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{key}: {body}");
    }
}
