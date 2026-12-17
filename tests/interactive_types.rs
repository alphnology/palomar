//! Voice call, address, contact request and carousel messages follow Meta's documented
//! shapes; a contact request tap shares the user's own number.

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
async fn send(app: &Router, interactive: Value) -> (StatusCode, Value) {
    call(app, Method::POST, SEND, Some(json!({"messaging_product":"whatsapp","to":"15551230001","type":"interactive","interactive":interactive}))).await
}
async fn tick() {
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
}

fn last_webhook_value(hooks: &Value) -> Value {
    let body: Value = serde_json::from_str(
        hooks["data"].as_array().unwrap().last().unwrap()["body"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    body["entry"][0]["changes"][0]["value"].clone()
}
fn changed(base: &Value, change: impl Fn(&mut Value)) -> Value {
    let mut value = base.clone();
    change(&mut value);
    value
}
async fn rejects(app: &Router, interactive: Value) -> Value {
    let (status, body) = send(app, interactive.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{interactive} -> {body}");
    body["error"].clone()
}
async fn enable_calling(app: &Router) {
    let (status, body) = call(
        app,
        Method::POST,
        "/v26.0/1000000000000201/settings",
        Some(json!({"calling":{"status":"ENABLED"}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// Meta's call button sample, with all three optional parameters.
fn voice_call() -> Value {
    json!({"type":"voice_call","body":{"text":"You can call us on WhatsApp now for faster service!"},"action":{"name":"voice_call","parameters":{"display_text":"Call on WhatsApp","ttl_minutes":100,"payload":"payload data"}}})
}

#[tokio::test(start_paused = true)]
async fn voice_call_buttons_need_calling_and_keep_their_parameters() {
    let (app, _) = application(&[]);
    let (status, body) = send(&app, voice_call()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["error"]["code"], 138_000, "{body}");
    enable_calling(&app).await;
    let minimal =
        json!({"type":"voice_call","body":{"text":"Call us"},"action":{"name":"voice_call"}});
    for interactive in [minimal.clone(), voice_call()] {
        let (status, body) = send(&app, interactive).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let messages = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1["data"]
        .clone();
    assert_eq!(messages[0]["rich"]["data"], minimal);
    assert_eq!(messages[1]["rich"]["data"], voice_call());
    for ttl in [0, 43_201] {
        let error = rejects(
            &app,
            changed(&voice_call(), |value| {
                value["action"]["parameters"]["ttl_minutes"] = json!(ttl);
            }),
        )
        .await;
        assert_eq!(error["code"], 100, "{error}");
    }
    for interactive in [
        changed(&voice_call(), |value| {
            value["action"]["parameters"]["display_text"] = json!("x".repeat(21));
        }),
        changed(&voice_call(), |value| {
            value["action"]["parameters"]["payload"] = json!("x".repeat(513));
        }),
        changed(&voice_call(), |value| {
            value["action"]["parameters"]["phone_number"] = json!("15551230001");
        }),
        changed(&voice_call(), |value| {
            value["header"] = json!({"type":"text","text":"Call"});
        }),
        changed(&voice_call(), |value| {
            value["footer"] = json!({"text":"Footer"});
        }),
        changed(&voice_call(), |value| {
            value["action"] = json!({"name":"cta_url"});
        }),
    ] {
        assert_eq!(rejects(&app, interactive).await["code"], 131_009);
    }
}

/// Meta's address sample with the given action parameters.
fn address(parameters: &Value) -> Value {
    json!({"type":"address_message","body":{"text":"Thanks for your order! Tell us what address you'd like this order delivered to."},"action":{"name":"address_message","parameters":parameters}})
}

#[tokio::test(start_paused = true)]
async fn address_messages_accept_metas_samples_and_field_names() {
    let (app, _) = application(&[]);
    let samples = [
        json!({"country":"IN"}),
        json!({"country":"IN","values":{"name":"CUSTOMER_NAME","phone_number":"+91xxxxxxxxxx"}}),
        json!({"country":"IN","saved_addresses":[{"id":"address1","value":{"name":"CUSTOMER_NAME","phone_number":"+91xxxxxxxxxx","in_pin_code":"400063","floor_number":"8","building_name":"","address":"Wing A, Cello Triumph,IB Patel Rd","landmark_area":"Goregaon","city":"Mumbai"}}]}),
        json!({"country":"IN","values":{"name":"CUSTOMER_NAME","phone_number":"+91xxxxxxxxxx","in_pin_code":"666666","address":"Some other location","city":"Delhi"},"validation_errors":{"in_pin_code":"We could not locate this pin code."}}),
    ];
    for parameters in &samples {
        let (status, body) = send(&app, address(parameters)).await;
        assert_eq!(status, StatusCode::OK, "{parameters} -> {body}");
    }
    let parts = changed(&address(&json!({"country":"IN"})), |value| {
        value["header"] = json!({"type":"text","text":"Delivery"});
        value["footer"] = json!({"text":"Footer"});
    });
    assert_eq!(send(&app, parts).await.0, StatusCode::OK);
    let messages = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1["data"]
        .clone();
    assert_eq!(messages[2]["rich"]["data"], address(&samples[2]));
    for parameters in [
        json!({}),
        json!({"country":""}),
        json!({"country":"IN","values":{"pin_code":"400063"}}),
        json!({"country":"IN","values":{"in_pin_code":"4000630"}}),
        json!({"country":"IN","saved_addresses":[{"id":"","value":{}}]}),
        json!({"country":"IN","validation_errors":{"in_pin_code":""}}),
        json!({"country":"IN","region":"MH"}),
    ] {
        assert_eq!(rejects(&app, address(&parameters)).await["code"], 131_009);
    }
    assert_eq!(
        rejects(
            &app,
            changed(&address(&json!({"country":"IN"})), |value| {
                value["action"] = json!({"name":"send_location"});
            })
        )
        .await["code"],
        131_009
    );
}

fn contact_request() -> Value {
    json!({"type":"request_contact_info","body":{"text":"Share your contact"},"action":{"name":"request_contact_info"}})
}

#[tokio::test(start_paused = true)]
async fn a_contact_request_tap_shares_the_users_number_with_metas_origin() {
    let (app, _) = application(&[]);
    for interactive in [
        changed(&contact_request(), |value| {
            value["footer"] = json!({"text":"Footer"});
        }),
        changed(&contact_request(), |value| {
            value["header"] = json!({"type":"text","text":"Header"});
        }),
        changed(&contact_request(), |value| {
            value["action"]["parameters"] = json!({"display_text":"Share"});
        }),
        changed(&contact_request(), |value| {
            value["action"]["name"] = json!("send_location");
        }),
        json!({"type":"contact_request","body":{"text":"Share"},"action":{"name":"contact_request"}}),
    ] {
        assert_eq!(rejects(&app, interactive).await["code"], 131_009);
    }
    let (status, accepted) = send(&app, contact_request()).await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    let request = accepted["messages"][0]["id"].as_str().unwrap().to_owned();
    let tap = json!({"type":"share_contact_info","context":{"message_id":request}});
    assert_eq!(
        call(&app, Method::POST, INBOUND, Some(tap.clone())).await.0,
        StatusCode::BAD_REQUEST,
        "an undelivered request cannot be answered"
    );
    tick().await;
    tick().await;
    let (status, shared) = call(&app, Method::POST, INBOUND, Some(tap)).await;
    assert_eq!(status, StatusCode::OK, "{shared}");
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
    let message = last_webhook_value(&hooks)["messages"][0].clone();
    assert_eq!(message["type"], "contacts");
    assert_eq!(
        message["contacts"],
        json!([{"origin":"contact_request","phones":[{"phone":"+15551230001","wa_id":"15551230001","type":"CELL"}]}])
    );
    assert!(message.get("context").is_none(), "{message}");
    let (status, _) = call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"type":"share_contact_info"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::POST,
        SEND,
        Some(
            json!({"messaging_product":"whatsapp","to":"15551230001","type":"share_contact_info"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test(start_paused = true)]
async fn a_contact_shared_directly_carries_origin_other_and_a_vcard() {
    let (app, _) = application(&[]);
    let contact = json!({"name":{"formatted_name":"Ana Díaz","first_name":"Ana","last_name":"Díaz"},"phones":[{"phone":"+1 555 0100","type":"CELL","wa_id":"15550100"}],"emails":[{"email":"ana@example.com","type":"WORK"}],"org":{"company":"Acme, Inc.","title":"Buyer"}});
    let (status, body) = call(
        &app,
        Method::POST,
        INBOUND,
        Some(json!({"type":"contacts","contacts":[contact.clone()]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
    let shared = last_webhook_value(&hooks)["messages"][0]["contacts"][0].clone();
    assert_eq!(shared["origin"], "other");
    assert_eq!(shared["name"], contact["name"]);
    assert_eq!(
        shared["vcard"],
        "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ana Díaz\r\nN:Díaz;Ana;;;\r\nORG:Acme\\, Inc.;\r\nTITLE:Buyer\r\nTEL;TYPE=CELL:+1 555 0100\r\nEMAIL;TYPE=WORK:ana@example.com\r\nEND:VCARD\r\n"
    );
}

fn product_carousel(catalog: &str) -> Value {
    json!({"type":"carousel","body":{"text":"Products"},"action":{"cards":[
        {"card_index":0,"type":"product","action":{"product_retailer_id":"sku1","catalog_id":catalog}},
        {"card_index":1,"type":"product","action":{"product_retailer_id":"sku2","catalog_id":catalog}}
    ]}})
}
fn media_card(index: u32, action: &Value) -> Value {
    json!({"card_index":index,"type":"cta_url","header":{"type":"image","image":{"link":"https://www.luckyshrub.com/assets/blue-echeveria.jpeg"}},"body":{"text":"*Blue Echeveria*\n\nA rosette-shaped succulent."},"action":action})
}
fn media_carousel(action: &Value) -> Value {
    json!({"type":"carousel","body":{"text":"Of course! Here are our latest arrivals:"},"action":{"cards":[media_card(0, action), media_card(1, action)]}})
}

#[tokio::test(start_paused = true)]
async fn carousels_follow_metas_card_rules_and_the_linked_catalog() {
    let (app, _) = application(&[]);
    let url = json!({"name":"cta_url","parameters":{"display_text":"Buy now","url":"https://shop.luckyshrub.com/latest/blue-echeveria"}});
    let replies = json!({"buttons":[{"type":"quick_reply","quick_reply":{"id":"learn","title":"Learn more"}},{"type":"quick_reply","quick_reply":{"id":"buy","title":"Buy"}}]});
    for interactive in [
        product_carousel("1000000000000301"),
        media_carousel(&url),
        media_carousel(&replies),
    ] {
        let (status, body) = send(&app, interactive.clone()).await;
        assert_eq!(status, StatusCode::OK, "{interactive} -> {body}");
    }
    let messages = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1["data"]
        .clone();
    assert_eq!(
        messages[0]["rich"]["data"],
        product_carousel("1000000000000301")
    );
    let one_reply = json!({"buttons":[{"type":"quick_reply","quick_reply":{"id":"learn","title":"Learn more"}}]});
    let base = product_carousel("1000000000000301");
    let cards = |count: u32| {
        changed(&base, move |value| {
            value["action"]["cards"] = json!((0..count)
                .map(|index| json!({"card_index":index,"type":"product","action":{"product_retailer_id":"sku","catalog_id":"1000000000000301"}}))
                .collect::<Vec<_>>());
        })
    };
    for interactive in [
        product_carousel("999"),
        changed(&base, |value| {
            value["action"]["cards"][1]["action"]["catalog_id"] = json!("999");
        }),
        changed(&base, |value| {
            value["action"]["cards"][1]["action"]["product_retailer_id"] = json!("");
        }),
        cards(1),
        cards(11),
        changed(&base, |value| {
            value["action"]["cards"][1]["card_index"] = json!(0);
        }),
        changed(&base, |value| {
            value["action"]["cards"][1]["card_index"] = json!(10);
        }),
        changed(&base, |value| {
            value["header"] = json!({"type":"text","text":"Header"});
        }),
        changed(&base, |value| value["footer"] = json!({"text":"Footer"})),
        changed(&base, |value| {
            value["action"]["cards"][1] = media_card(1, &url);
        }),
        changed(&media_carousel(&url), |value| {
            value["action"]["cards"][0]
                .as_object_mut()
                .unwrap()
                .remove("header");
        }),
        changed(&media_carousel(&url), |value| {
            value["action"]["cards"][0]["header"] =
                json!({"type":"document","document":{"link":"https://a.test/x.pdf"}});
        }),
        changed(&media_carousel(&url), |value| {
            value["action"]["cards"][0]["header"] = json!({"type":"image","image":{"id":"1"}});
        }),
        changed(&media_carousel(&url), |value| {
            value["action"]["cards"][0]["body"]["text"] = json!("x".repeat(161));
        }),
        changed(&media_carousel(&url), |value| {
            value["action"]["cards"][0]["body"]["text"] = json!("a\nb\nc\nd");
        }),
        changed(&media_carousel(&url), |value| {
            value["action"]["cards"][0]["action"]["parameters"]["display_text"] =
                json!("x".repeat(21));
        }),
        changed(&media_carousel(&replies), |value| {
            value["action"]["cards"][1]["action"] = one_reply.clone();
        }),
        changed(&media_carousel(&replies), |value| {
            value["action"]["cards"][1]["action"] = url.clone();
        }),
    ] {
        assert_eq!(rejects(&app, interactive).await["code"], 131_009);
    }
}

/// Host a card image on a loopback port, since Palomar downloads header links before
/// delivering, and return its URL.
async fn card_image() -> String {
    let service = Router::new().route(
        "/card.png",
        axum::routing::get(|| async {
            (
                [(axum::http::header::CONTENT_TYPE, "image/png")],
                &b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..],
            )
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/card.png", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    url
}

#[tokio::test(flavor = "multi_thread")]
async fn a_carousel_quick_reply_tap_arrives_as_a_button_message() {
    let (app, _) = application(&[]);
    let image = card_image().await;
    let replies = json!({"buttons":[{"type":"quick_reply","quick_reply":{"id":"learn","title":"Learn more"}},{"type":"quick_reply","quick_reply":{"id":"buy","title":"Buy"}}]});
    let mut carousel = media_carousel(&replies);
    for card in carousel["action"]["cards"].as_array_mut().unwrap() {
        card["header"]["image"]["link"] = json!(image);
    }
    let mut events = app
        .clone()
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .uri("/_palomar/events")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
        .into_body();
    let (status, accepted) = send(&app, carousel).await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    let id = accepted["messages"][0]["id"].as_str().unwrap().to_owned();
    // Wait for the delivery event after Palomar downloads the card images.
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let frame = events.frame().await.unwrap().unwrap().into_data().unwrap();
            let text = std::str::from_utf8(&frame).unwrap();
            let Some(data) = text.lines().find_map(|line| line.strip_prefix("data:")) else {
                continue;
            };
            let event: Value = serde_json::from_str(data).unwrap();
            if event["type"] == "message_changed"
                && event["data"]["id"] == id
                && event["data"]["status"] == "delivered"
            {
                break;
            }
        }
    })
    .await
    .expect("the carousel was never delivered");
    // WhatsApp reports the tap like a template quick reply: type button, the id as payload.
    let tap = |payload: &str, text: &str| json!({"type":"button","context":{"message_id":id},"button":{"payload":payload,"text":text}});
    let (status, body) = call(&app, Method::POST, INBOUND, Some(tap("buy", "Buy"))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
    let message = last_webhook_value(&hooks)["messages"][0].clone();
    assert_eq!(message["type"], "button");
    assert_eq!(message["button"], json!({"payload":"buy","text":"Buy"}));
    assert_eq!(message["context"]["id"], id);
    // Only a button the carousel offers can be tapped.
    let (status, body) = call(&app, Method::POST, INBOUND, Some(tap("buy", "Buy it"))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}
