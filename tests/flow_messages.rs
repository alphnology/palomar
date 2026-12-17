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
    json!({"messaging_product":"whatsapp","to":"15551230001","type":"interactive","interactive":{"type":"flow","body":{"text":"A survey"},"header":{"type":"text","text":"Welcome"},"footer":{"text":"Thanks"},"action":{"name":"flow","parameters":{"flow_message_version":"3","flow_id":id,"mode":"draft","flow_cta":"Start","flow_token":"opaque-token","flow_action":"navigate","flow_action_payload":{"screen":"DETAILS"}}}}})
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
    // Each rejection names its cause, so an unrelated 400 cannot pass for it.
    fn rejected((status, value): (StatusCode, Value), cause: &str) {
        assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
        let details = value["error"]["error_data"]["details"]
            .as_str()
            .unwrap_or_default();
        assert!(details.contains(cause), "expected {cause:?}, got {value}");
    }
    let (app, _) = application(&[]);
    let id = create(&app, definition()).await;
    let sent = call(&app, Method::POST, SEND, Some(invitation(&id)))
        .await
        .1;
    let pending = sent["messages"][0]["id"].as_str().unwrap();
    let undelivered = "must reference a retained, delivered Flow message";
    rejected(
        call(
            &app,
            Method::POST,
            INBOUND,
            Some(completion(pending, &steps())),
        )
        .await,
        undelivered,
    );
    let parent = delivered(&app, &id).await;
    for (invalid, cause) in [
        (json!([]), "Use a supported static Flow"),
        (
            json!([{"screen":"CONFIRM","form":{"confirmed":true}}]),
            "does not follow its offered screens",
        ),
        (
            json!([{"screen":"DETAILS","form":{"name":""}},{"screen":"CONFIRM","form":{"confirmed":true}}]),
            "Flow field value is missing",
        ),
        (
            json!([{"screen":"DETAILS","form":{"name":"Ana","injected":"yes"}},{"screen":"CONFIRM","form":{"confirmed":true}}]),
            "Use a supported static Flow",
        ),
        (
            json!([{"screen":"DETAILS","form":{"name":"Ana"}},{"screen":"CONFIRM","form":{"confirmed":false}}]),
            "Flow field value is missing",
        ),
        (
            json!([{"screen":"DETAILS","form":{"name":"Ana"}}]),
            "must reach a terminal complete action",
        ),
    ] {
        rejected(
            call(
                &app,
                Method::POST,
                INBOUND,
                Some(completion(&parent, &invalid)),
            )
            .await,
            cause,
        );
    }
    // Another user's conversation cannot complete this invitation: its reply
    // context fails the conversation ownership check.
    rejected(
        call(
            &app,
            Method::POST,
            "/_palomar/sessions/15551230002/messages",
            Some(completion(&parent, &steps())),
        )
        .await,
        "Reply context must reference a message in the same conversation.",
    );
    let forged = call(&app,Method::POST,INBOUND,Some(json!({"type":"interactive","context":{"message_id":parent},"interactive":{"type":"nfm_reply","nfm_reply":{"name":"flow","body":"Sent","response_json":"{}"}}}))).await;
    assert_eq!(forged.0, StatusCode::BAD_REQUEST, "{}", forged.1);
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
#[tokio::test]
async fn sends_follow_metas_start_payload_entry_screen_and_cta_rules() {
    let (app, _) = application(&[]);
    let id = create(&app, definition()).await;
    let parameters = |change: &dyn Fn(&mut Value)| {
        let mut body = invitation(&id);
        change(&mut body["interactive"]["action"]["parameters"]);
        body
    };
    for (body, ok) in [
        // Meta: data is optional, but a non-empty object (or one as a string).
        (
            parameters(&|p| p["flow_action_payload"]["data"] = json!({})),
            false,
        ),
        (
            parameters(&|p| p["flow_action_payload"]["data"] = json!("{}")),
            false,
        ),
        (
            parameters(&|p| p["flow_action_payload"]["data"] = json!(r#"{"name":"Ana"}"#)),
            true,
        ),
        // Meta: `screen` defaults to the first entry screen.
        (
            parameters(&|p| {
                p["flow_action_payload"] = json!({"data":{"name":"Ana"}});
            }),
            true,
        ),
        // Meta: the first screen "needs to be an entry screen".
        (
            parameters(&|p| p["flow_action_payload"]["screen"] = json!("CONFIRM")),
            false,
        ),
        // Meta advises CTAs of at most 30 characters.
        (parameters(&|p| p["flow_cta"] = json!("x".repeat(30))), true),
        (
            parameters(&|p| p["flow_cta"] = json!("x".repeat(31))),
            false,
        ),
    ] {
        let (status, value) = call(&app, Method::POST, SEND, Some(body.clone())).await;
        assert_eq!(status == StatusCode::OK, ok, "{body}: {value}");
    }
}
#[tokio::test(start_paused = true)]
async fn a_json_encoded_string_action_is_accepted_like_an_object() {
    let (app, _) = application(&[]);
    let id = create(&app, definition()).await;
    let mut body = invitation(&id);
    body["interactive"]["action"] = Value::String(body["interactive"]["action"].to_string());
    let (status, sent) = call(&app, Method::POST, SEND, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{sent}");

    let mut broken = invitation(&id);
    broken["interactive"]["action"] = json!("{not json");
    assert_eq!(
        call(&app, Method::POST, SEND, Some(broken)).await.0,
        StatusCode::BAD_REQUEST
    );
}
#[tokio::test(start_paused = true)]
async fn a_send_without_flow_token_completes_with_metas_unused_token() {
    let (app, _) = application(&[]);
    let id = create(&app, definition()).await;
    let mut body = invitation(&id);
    body["interactive"]["action"]["parameters"]
        .as_object_mut()
        .unwrap()
        .remove("flow_token");
    let (status, sent) = call(&app, Method::POST, SEND, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    for _ in 0..3 {
        tokio::time::advance(std::time::Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    let parent = sent["messages"][0]["id"].as_str().unwrap();
    let (status, value) = call(
        &app,
        Method::POST,
        INBOUND,
        Some(completion(parent, &steps())),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
    let hook: Value = serde_json::from_str(
        hooks["data"].as_array().unwrap().last().unwrap()["body"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let reply = &hook["entry"][0]["changes"][0]["value"]["messages"][0]["interactive"]["nfm_reply"];
    let response: Value = serde_json::from_str(reply["response_json"].as_str().unwrap()).unwrap();
    assert_eq!(response["flow_token"], "unused");
}
#[tokio::test(start_paused = true)]
async fn component_text_options_and_answers_follow_metas_limits() {
    let (app, _) = application(&[]);
    let with = |node: Value| {
        let mut value = definition();
        value["screens"][0]["layout"]["children"][0] = node;
        value
    };
    let options = |count: usize| {
        (0..count)
            .map(|i| json!({"id":format!("o{i}"),"title":format!("Option {i}")}))
            .collect::<Vec<_>>()
    };
    for (definition, ok) in [
        // TextBody allows 4096 characters; a TextInput label allows 20.
        (
            with(json!({"type":"TextBody","text":"x".repeat(2000)})),
            true,
        ),
        (
            with(json!({"type":"TextInput","name":"name","label":"x".repeat(21)})),
            false,
        ),
        (
            with(json!({"type":"TextInput","name":"name","label":"x".repeat(20)})),
            true,
        ),
        // Choice groups take 1 to 20 options with titles of up to 30 characters.
        (
            with(
                json!({"type":"RadioButtonsGroup","name":"name","label":"Pick","data-source":options(20)}),
            ),
            true,
        ),
        (
            with(
                json!({"type":"RadioButtonsGroup","name":"name","label":"Pick","data-source":options(21)}),
            ),
            false,
        ),
        (
            with(
                json!({"type":"Dropdown","name":"name","label":"Pick","data-source":options(200)}),
            ),
            true,
        ),
        (
            with(
                json!({"type":"RadioButtonsGroup","name":"name","label":"Pick","data-source":[{"id":"a","title":"x".repeat(31)}]}),
            ),
            false,
        ),
        // TextArea uses max-length; max-chars belongs to TextInput.
        (
            with(json!({"type":"TextArea","name":"name","label":"Notes","max-length":1000})),
            true,
        ),
        (
            with(json!({"type":"TextArea","name":"name","label":"Notes","max-chars":1000})),
            false,
        ),
        (
            with(json!({"type":"TextArea","name":"name","label":"Notes","min-chars":2})),
            false,
        ),
    ] {
        let id = create(&app, definition.clone()).await;
        let (status, value) = call(&app, Method::POST, SEND, Some(invitation(&id))).await;
        assert_eq!(status == StatusCode::OK, ok, "{definition}: {value}");
    }
    // Without max-chars, a TextInput answer is limited to Meta's default of 80.
    let mut value = definition();
    value["screens"][0]["layout"]["children"][0]
        .as_object_mut()
        .unwrap()
        .remove("max-chars");
    let id = create(&app, value).await;
    let parent = delivered(&app, &id).await;
    let long = json!([{"screen":"DETAILS","form":{"name":"x".repeat(81)}},{"screen":"CONFIRM","form":{"confirmed":true}}]);
    let (status, response) = call(
        &app,
        Method::POST,
        INBOUND,
        Some(completion(&parent, &long)),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");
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
#[tokio::test(start_paused = true)]
async fn flow_names_resolve_among_flows_in_the_requested_mode() {
    let (app, _) = application(&[]);
    let original = create(&app, definition()).await;
    call(
        &app,
        Method::POST,
        &format!("/v26.0/{original}/publish"),
        None,
    )
    .await;
    let clone = |app: &Router| {
        let app = app.clone();
        let original = original.clone();
        async move {
            let (status, value) = call(
                &app,
                Method::POST,
                COLLECTION,
                Some(json!({"name":"Survey","categories":["SURVEY"],"clone_flow_id":original})),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{value}");
            value["id"].as_str().unwrap().to_owned()
        }
    };
    // Meta's update path: clone under the same name, publish, deprecate the original.
    let updated = clone(&app).await;
    call(
        &app,
        Method::POST,
        &format!("/v26.0/{updated}/publish"),
        None,
    )
    .await;
    call(
        &app,
        Method::POST,
        &format!("/v26.0/{original}/deprecate"),
        None,
    )
    .await;
    // A draft with the same name does not shadow the published send either.
    let draft = clone(&app).await;
    let by_name = |mode: &str| {
        let mut body = invitation("unused");
        let parameters = body["interactive"]["action"]["parameters"]
            .as_object_mut()
            .unwrap();
        parameters.remove("flow_id");
        parameters.insert("flow_name".into(), json!("Survey"));
        parameters.insert("mode".into(), json!(mode));
        body
    };
    let flow_of = |app: &Router, mode: &'static str| {
        let app = app.clone();
        let body = by_name(mode);
        async move {
            let (status, sent) = call(&app, Method::POST, SEND, Some(body)).await;
            assert_eq!(status, StatusCode::OK, "{sent}");
            let id = sent["messages"][0]["id"].as_str().unwrap().to_owned();
            let messages = call(&app, Method::GET, "/_palomar/state", None).await.1;
            messages["data"]["messages"]
                .as_array()
                .unwrap()
                .iter()
                .find(|m| m["id"] == id)
                .unwrap()["flow"]["id"]
                .as_str()
                .unwrap()
                .to_owned()
        }
    };
    assert_eq!(flow_of(&app, "published").await, updated);
    assert_eq!(flow_of(&app, "draft").await, draft);
    // Two Flows with the same name in the same mode are still ambiguous.
    let second = clone(&app).await;
    call(
        &app,
        Method::POST,
        &format!("/v26.0/{second}/publish"),
        None,
    )
    .await;
    let (status, value) = call(&app, Method::POST, SEND, Some(by_name("published"))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    assert!(value.to_string().contains("ambiguous"), "{value}");
}
#[tokio::test(start_paused = true)]
async fn a_static_flow_invitation_completes_once() {
    let (app, _) = application(&[]);
    let id = create(&app, definition()).await;
    let parent = delivered(&app, &id).await;
    let submit = || {
        call(
            &app,
            Method::POST,
            INBOUND,
            Some(completion(&parent, &steps())),
        )
    };
    let (status, value) = submit().await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1["data"]
        .as_array()
        .unwrap()
        .len();
    let (status, value) = submit().await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    assert!(value.to_string().contains("already completed"), "{value}");
    assert_eq!(
        call(&app, Method::GET, "/_palomar/webhooks", None).await.1["data"]
            .as_array()
            .unwrap()
            .len(),
        hooks
    );
    let messages = call(&app, Method::GET, "/_palomar/state", None).await.1;
    let invitation = messages["data"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == parent.as_str())
        .unwrap();
    assert_eq!(invitation["flow"]["completed"], true, "{invitation}");
}
#[tokio::test(start_paused = true)]
async fn a_blank_optional_text_answer_leaves_the_field_unanswered() {
    let (app, _) = application(&[]);
    let mut value = definition();
    value["screens"][0]["layout"]["children"]
        .as_array_mut()
        .unwrap()
        .insert(
            1,
            json!({"type":"TextInput","name":"note","label":"Note","min-chars":3,"max-chars":5}),
        );
    let id = create(&app, value).await;
    let parent = delivered(&app, &id).await;
    let with_note = |note: &str| json!([{"screen":"DETAILS","form":{"name":"Ana","note":note}},{"screen":"CONFIRM","form":{"confirmed":true}}]);
    // Over max-chars is still rejected, even when blank.
    let (status, value) = call(
        &app,
        Method::POST,
        INBOUND,
        Some(completion(&parent, &with_note("      "))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    let (status, value) = call(
        &app,
        Method::POST,
        INBOUND,
        Some(completion(&parent, &with_note(" "))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
}
async fn form(app: &Router, parent: &str, body: Value) -> (StatusCode, Value) {
    let mut body = body;
    body["phone_number_id"] = json!("1000000000000201");
    body["wa_id"] = json!("15551230001");
    call(
        app,
        Method::POST,
        &format!("/_palomar/flow-messages/{parent}"),
        Some(body),
    )
    .await
}
async fn last_reply(app: &Router) -> Value {
    let hooks = call(app, Method::GET, "/_palomar/webhooks", None).await.1;
    let hook: Value = serde_json::from_str(
        hooks["data"].as_array().unwrap().last().unwrap()["body"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let reply = &hook["entry"][0]["changes"][0]["value"]["messages"][0]["interactive"]["nfm_reply"];
    serde_json::from_str(reply["response_json"].as_str().unwrap()).unwrap()
}
#[tokio::test(start_paused = true)]
async fn a_static_flow_is_opened_and_completed_through_the_form_api() {
    let (app, _) = application(&[]);
    let id = create(&app, definition()).await;
    let parent = delivered(&app, &id).await;
    // The conversation listing shows the frozen screen the invitation opens with.
    let listed = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1;
    let invitation = listed["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["id"] == parent)
        .unwrap();
    assert_eq!(invitation["flow"]["screen"], "DETAILS");
    let (status, opened) = form(&app, &parent, json!({"action":"open"})).await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    assert_eq!(opened["data"]["frame"]["screen"], "DETAILS");
    assert_eq!(opened["data"]["frame"]["data"], json!({}));
    let session = opened["data"]["session"].clone();
    let (status, next) = form(
        &app,
        &parent,
        json!({"action":"submit","session":session,"revision":0,"form":{"name":"Ana"}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{next}");
    // Navigation runs locally with the payload the footer builds.
    assert_eq!(next["data"]["frame"]["screen"], "CONFIRM");
    assert_eq!(next["data"]["frame"]["data"], json!({"name":"Ana"}));
    let (status, done) = form(
        &app,
        &parent,
        json!({"action":"submit","session":session,"revision":1,"form":{"confirmed":true}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["data"]["complete"], true);
    // The same nfm_reply flow_completion sends.
    assert_eq!(
        last_reply(&app).await,
        json!({"name":"Ana","confirmed":true,"flow_token":"opaque-token"})
    );
    let (status, again) = call(
        &app,
        Method::POST,
        INBOUND,
        Some(completion(&parent, &steps())),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{again}");
}
#[tokio::test(start_paused = true)]
async fn a_static_flow_form_without_a_token_reports_metas_unused_token() {
    let (app, _) = application(&[]);
    let id = create(&app, definition()).await;
    let mut body = invitation(&id);
    body["interactive"]["action"]["parameters"]
        .as_object_mut()
        .unwrap()
        .remove("flow_token");
    let (status, sent) = call(&app, Method::POST, SEND, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    for _ in 0..3 {
        tokio::time::advance(std::time::Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    let parent = sent["messages"][0]["id"].as_str().unwrap();
    let session = form(&app, parent, json!({"action":"open"})).await.1["data"]["session"].clone();
    form(
        &app,
        parent,
        json!({"action":"submit","session":session,"revision":0,"form":{"name":"Ana"}}),
    )
    .await;
    let (status, done) = form(
        &app,
        parent,
        json!({"action":"submit","session":session,"revision":1,"form":{"confirmed":true}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(last_reply(&app).await["flow_token"], "unused");
}
#[tokio::test(start_paused = true)]
async fn text_bound_to_empty_data_shows_nothing_instead_of_failing() {
    let (app, _) = application(&[]);
    // A profile confirmation: the optional email may be blank, as on WhatsApp.
    let definition = json!({"version":"7.3","screens":[
      {"id":"DETAILS","layout":{"type":"SingleColumnLayout","children":[
        {"type":"TextInput","name":"name","label":"Your name","required":true},
        {"type":"TextInput","name":"email","label":"Email","required":false},
        {"type":"Footer","label":"Continue","on-click-action":{"name":"navigate","next":{"type":"screen","name":"CONFIRM"},"payload":{"name":"${form.name}","email":"${form.email}"}}}]}},
      {"id":"CONFIRM","terminal":true,"data":{"name":{"type":"string","__example__":"Ana"},"email":{"type":"string","__example__":"ana@example.com"}},"layout":{"type":"SingleColumnLayout","children":[
        {"type":"TextBody","text":"${data.name}"},{"type":"TextCaption","text":"${data.email}"},
        {"type":"OptIn","name":"confirmed","label":"Confirm","required":true},
        {"type":"Footer","label":"Submit","on-click-action":{"name":"complete","payload":{"name":"${data.name}","confirmed":"${form.confirmed}"}}}]}}
    ]});
    let id = create(&app, definition).await;
    let parent = delivered(&app, &id).await;
    let (status, opened) = form(&app, &parent, json!({"action":"open"})).await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    let session = opened["data"]["session"].clone();
    let (status, next) = form(
        &app,
        &parent,
        json!({"action":"submit","session":session,"revision":0,"form":{"name":"Ana","email":""}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{next}");
    assert_eq!(next["data"]["frame"]["screen"], "CONFIRM");
    let (status, done) = form(
        &app,
        &parent,
        json!({"action":"submit","session":session,"revision":1,"form":{"confirmed":true}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["data"]["complete"], true);
}
