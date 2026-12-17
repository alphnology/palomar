//! Interactive replies require a delivered parent and an exact immutable choice.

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

const SEND: &str = "/v26.0/1000000000000201/messages";
const INBOUND: &str = "/_palomar/sessions/15551230001/messages";
fn button() -> Value {
    json!({"type":"button","body":{"text":"Choose"},"header":{"type":"text","text":"Header"},"footer":{"text":"Footer"},"action":{"buttons":[{"type":"reply","reply":{"id":"yes","title":"Yes"}},{"type":"reply","reply":{"id":"no","title":"No"}}]}})
}
fn list() -> Value {
    json!({"type":"list","body":{"text":"Choose"},"action":{"button":"Options","sections":[{"title":"Group","rows":[{"id":"one","title":"One","description":"The first choice"},{"id":"two","title":"Two"}]}]}})
}
async fn send(app: &Router, interactive: Value) -> (StatusCode, Value) {
    call(app, Method::POST, SEND, Some(json!({"messaging_product":"whatsapp","to":"15551230001","type":"interactive","interactive":interactive}))).await
}
async fn tick() {
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
}
fn reply(parent: &str, kind: &str, choice: Value) -> Value {
    let mut value =
        json!({"type":"interactive","context":{"message_id":parent},"interactive":{"type":kind}});
    value["interactive"][kind] = choice;
    value
}

#[tokio::test(start_paused = true)]
async fn json_encoded_string_actions_are_accepted_like_objects() {
    let (app, _) = application(&[]);
    for mut interactive in [button(), list()] {
        interactive["action"] = Value::String(interactive["action"].to_string());
        let (status, accepted) = send(&app, interactive).await;
        assert_eq!(status, StatusCode::OK, "{accepted}");
    }
    let mut broken = button();
    broken["action"] = json!("{not json");
    assert_eq!(send(&app, broken).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test(start_paused = true)]
async fn button_and_list_choices_round_trip_with_context_and_exact_payloads() {
    let (app, _) = application(&[]);
    for (interactive, kind, choice) in [
        (button(), "button_reply", json!({"id":"yes","title":"Yes"})),
        (
            list(),
            "list_reply",
            json!({"id":"one","title":"One","description":"The first choice"}),
        ),
    ] {
        let (status, accepted) = send(&app, interactive.clone()).await;
        assert_eq!(status, StatusCode::OK, "{accepted}");
        let id = accepted["messages"][0]["id"].as_str().unwrap();
        tick().await;
        tick().await;
        let (status, received) = call(
            &app,
            Method::POST,
            INBOUND,
            Some(reply(id, kind, choice.clone())),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{received}");
        assert_eq!(received["data"]["reply_to"], id);
        assert_eq!(received["data"]["rich"]["type"], "reply");
        let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
        let body: Value = serde_json::from_str(
            hooks["data"].as_array().unwrap().last().unwrap()["body"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        let message = &body["entry"][0]["changes"][0]["value"]["messages"][0];
        assert_eq!(message["interactive"], json!({"type":kind,kind:choice}));
        assert_eq!(message["context"]["id"], id);
        assert!(message.get("text").is_none());
    }
}

#[tokio::test(start_paused = true)]
async fn replies_reject_missing_undelivered_cross_conversation_and_forged_choices() {
    let (app, _) = application(&[]);
    let accepted = send(&app, button()).await.1;
    let id = accepted["messages"][0]["id"].as_str().unwrap();
    let valid = reply(id, "button_reply", json!({"id":"yes","title":"Yes"}));
    assert_eq!(
        call(&app, Method::POST, INBOUND, Some(valid.clone()))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    tick().await;
    tick().await;
    for body in [
        reply("missing", "button_reply", json!({"id":"yes","title":"Yes"})),
        reply(id, "button_reply", json!({"id":"yes","title":"Forged"})),
        reply(id, "list_reply", json!({"id":"yes","title":"Yes"})),
        json!({"type":"interactive","interactive":{"type":"button_reply","button_reply":{"id":"yes","title":"Yes"}}}),
        json!({"type":"interactive","interactive":button()}),
    ] {
        assert_eq!(
            call(&app, Method::POST, INBOUND, Some(body)).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/_palomar/sessions/15551230002/messages",
            Some(valid.clone())
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, Method::POST, INBOUND, Some(valid)).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn malformed_actions_and_bounds_fail_before_acceptance_or_rule_consumption() {
    let (app, _) = application(&[]);
    for interactive in [
        json!({"type":"button","body":{"text":"Choose"},"action":{"buttons":[]}}),
        json!({"type":"button","body":{"text":"Choose"},"action":{"buttons":[{"type":"reply","reply":{"id":"x","title":"X"}},{"type":"reply","reply":{"id":"x","title":"Y"}}]}}),
        json!({"type":"button","body":{"text":"Choose"},"action":{"buttons":[{"type":"reply","reply":{"id":"x","title":"X","description":"Not a button field"}}]}}),
        json!({"type":"list","body":{"text":"Choose"},"action":{"button":"Options","sections":[{"rows":[]}]}}),
        json!({"type":"button","body":{"text":"x".repeat(1025)},"action":{"buttons":[{"type":"reply","reply":{"id":"x","title":"X"}}]}}),
        // A media header must name media this number uploaded.
        json!({"type":"button","header":{"type":"image","image":{"id":"file"}},"body":{"text":"Choose"},"action":{"buttons":[{"type":"reply","reply":{"id":"x","title":"X"}}]}}),
    ] {
        assert_eq!(send(&app, interactive).await.0, StatusCode::BAD_REQUEST);
    }
    assert_eq!(
        call(&app, Method::GET, "/_palomar/conversations", None)
            .await
            .1["data"],
        json!([])
    );
    call(
        &app,
        Method::POST,
        "/_palomar/faults",
        Some(json!({"message_type":"interactive","mode":"sync","code":131_049})),
    )
    .await;
    assert_eq!(send(&app, button()).await.1["error"]["code"], 131_049);
}

#[tokio::test(start_paused = true)]
async fn interactive_messages_obey_freeform_window_and_offline_delivery() {
    let (app, _) = application(&["--enforce-window"]);
    send(&app, button()).await;
    tick().await;
    assert_eq!(
        call(&app, Method::GET, "/_palomar/conversations", None)
            .await
            .1["data"][0]["error"]["code"],
        131_047
    );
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
    send(&app, list()).await;
    tick().await;
    tick().await;
    assert_eq!(
        call(&app, Method::GET, "/_palomar/conversations", None)
            .await
            .1["data"][2]["status"],
        "sent"
    );
    call(
        &app,
        Method::PATCH,
        "/_palomar/sessions/15551230001",
        Some(json!({"online":true})),
    )
    .await;
    assert_eq!(
        call(&app, Method::GET, "/_palomar/conversations", None)
            .await
            .1["data"][2]["status"],
        "delivered"
    );
}

/// Meta's CTA URL example, verbatim apart from the recipient.
fn cta_url() -> Value {
    json!({"type":"cta_url","header":{"type":"image","image":{"link":"https://www.luckyshrub.com/assets/lucky-shrub-banner-logo-v1.png"}},"body":{"text":"Tap the button below to see available dates."},"action":{"name":"cta_url","parameters":{"display_text":"See Dates","url":"https://www.luckyshrub.com?clickID=kqDGWd24Q5TRwoEQTICY7W1JKoXvaZOXWAS7h1P76s0R7Paec4"}},"footer":{"text":"Dates subject to change."}})
}
/// Meta's location request example.
fn location_request() -> Value {
    json!({"type":"location_request_message","body":{"text":"Let's start with your pickup. You can either manually *enter an address* or *share your current location*."},"action":{"name":"send_location"}})
}

#[tokio::test(start_paused = true)]
async fn cta_url_messages_follow_metas_shape_and_keep_links_unfetched() {
    let (app, _) = application(&[]);
    let (status, accepted) = send(&app, cta_url()).await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    let messages = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1["data"]
        .clone();
    assert_eq!(messages[0]["rich"]["data"], cta_url());
    assert_eq!(
        messages[0]["body"],
        "Tap the button below to see available dates."
    );
    let mut text = cta_url();
    text["header"] = json!({"type":"text","text":"Available dates"});
    assert_eq!(send(&app, text).await.0, StatusCode::OK);
    let invalid = |change: fn(&mut Value)| {
        let mut value = cta_url();
        change(&mut value);
        value
    };
    for interactive in [
        invalid(|value| value["action"]["parameters"]["display_text"] = json!("x".repeat(21))),
        invalid(|value| value["action"]["parameters"]["url"] = json!("javascript:alert(1)")),
        invalid(|value| value["action"] = json!({"name":"cta_url"})),
        invalid(|value| value["action"]["name"] = json!("send_location")),
        invalid(|value| value["header"]["image"] = json!({"id":"1","link":"https://a.test/x.png"})),
        invalid(|value| value["header"] = json!({"type":"location"})),
        invalid(|value| {
            value["header"] = json!({"type":"image","video":{"link":"https://a.test/x.mp4"}});
        }),
        // An uploaded media ID must belong to the sending number.
        invalid(|value| value["header"]["image"] = json!({"id":"2000000000000999"})),
        invalid(|value| value["footer"]["text"] = json!("x".repeat(61))),
    ] {
        let (status, body) = send(&app, interactive.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{interactive}: {body}");
    }
    // Reply buttons take media headers too; lists do not (see the test below).
    let mut media_button = button();
    media_button["header"] = json!({"type":"image","image":{"link":"https://a.test/x.png"}});
    assert_eq!(send(&app, media_button).await.0, StatusCode::OK);
}

#[tokio::test(start_paused = true)]
async fn location_requests_are_answered_by_a_location_with_metas_context() {
    let (app, _) = application(&[]);
    for change in [
        json!({"header":{"type":"text","text":"Pickup"}}),
        json!({"footer":{"text":"Footer"}}),
        json!({"action":{"name":"cta_url"}}),
    ] {
        let mut value = location_request();
        for (key, field) in change.as_object().unwrap() {
            value[key] = field.clone();
        }
        assert_eq!(
            send(&app, value.clone()).await.0,
            StatusCode::BAD_REQUEST,
            "{value}"
        );
    }
    let (status, accepted) = send(&app, location_request()).await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    let request = accepted["messages"][0]["id"].as_str().unwrap();
    tick().await;
    tick().await;
    let location = json!({"address":"1071 5th Ave, New York, NY 10128","latitude":40.782_910_059_774,"longitude":-73.959_075_808_525,"name":"Solomon R. Guggenheim Museum"});
    let (status, received) = call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"type":"location","location":location,"context":{"message_id":request}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{received}");
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
    let body: Value = serde_json::from_str(
        hooks["data"].as_array().unwrap().last().unwrap()["body"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let value = &body["entry"][0]["changes"][0]["value"];
    let message = &value["messages"][0];
    assert_eq!(message["type"], "location");
    assert_eq!(message["location"], location);
    assert_eq!(
        message["context"],
        json!({"from":value["metadata"]["display_phone_number"],"id":request})
    );
}

#[tokio::test(start_paused = true)]
async fn reply_buttons_take_a_media_header_and_lists_only_text() {
    let (app, _) = application(&[]);
    let image = json!({"type":"image","image":{"link":"https://www.luckyshrub.com/media/workshop-banner.png"}});
    let (status, body) = send(
        &app,
        json!({"type":"button","header":image,"body":{"text":"Choose"},"footer":{"text":"Footer"},"action":{"buttons":[{"type":"reply","reply":{"id":"x","title":"X"}}]}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = send(
        &app,
        json!({"type":"list","header":image,"body":{"text":"Choose"},"action":{"button":"Options","sections":[{"rows":[{"id":"x","title":"X"}]}]}}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}
