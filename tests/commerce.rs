//! Product, product list and catalog messages use the linked catalog; commerce settings
//! are per-number flags with Meta's defaults.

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
async fn send(app: &Router, interactive: Value) -> (StatusCode, Value) {
    call(app, Method::POST, SEND, Some(json!({"messaging_product":"whatsapp","to":"15551230001","type":"interactive","interactive":interactive}))).await
}

fn changed(base: &Value, change: impl Fn(&mut Value)) -> Value {
    let mut value = base.clone();
    change(&mut value);
    value
}
async fn rejects(app: &Router, interactive: Value) {
    let (status, body) = send(app, interactive.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{interactive} -> {body}");
    assert_eq!(body["error"]["code"], 131_009, "{body}");
}
const CATALOG: &str = "1000000000000301";
fn product() -> Value {
    json!({"type":"product","action":{"catalog_id":CATALOG,"product_retailer_id":"sku1"}})
}
/// Meta's multi-product sample shape, with two titled sections.
fn product_list() -> Value {
    json!({"type":"product_list","header":{"type":"text","text":"Shop"},"body":{"text":"Our products"},"footer":{"text":"Footer"},"action":{"catalog_id":CATALOG,"sections":[
        {"title":"Top","product_items":[{"product_retailer_id":"sku1"},{"product_retailer_id":"sku2"}]},
        {"title":"New","product_items":[{"product_retailer_id":"sku3"}]}
    ]}})
}
fn catalog() -> Value {
    json!({"type":"catalog_message","body":{"text":"Hello! Thanks for your interest. Ordering is easy. Just visit our catalog and add items to purchase."},"action":{"name":"catalog_message","parameters":{"thumbnail_product_retailer_id":"sku1"}},"footer":{"text":"Best grocery deals on WhatsApp!"}})
}

#[tokio::test(start_paused = true)]
async fn product_list_and_catalog_messages_follow_metas_shapes() {
    let (app, _) = application(&[]);
    let bare_catalog = json!({"type":"catalog_message","body":{"text":"See our catalog"},"action":{"name":"catalog_message"}});
    let with_body = changed(&product(), |value| {
        value["body"] = json!({"text":"Our pick"});
        value["footer"] = json!({"text":"Footer"});
    });
    for interactive in [
        product(),
        with_body,
        product_list(),
        catalog(),
        bare_catalog,
    ] {
        let (status, body) = send(&app, interactive.clone()).await;
        assert_eq!(status, StatusCode::OK, "{interactive} -> {body}");
    }
    let messages = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1["data"]
        .clone();
    assert_eq!(messages[0]["rich"]["data"], product());
    assert_eq!(messages[0]["body"], "Product");
    assert_eq!(messages[2]["rich"]["data"], product_list());
    let items = |count: usize| {
        changed(&product_list(), move |value| {
            value["action"]["sections"] = json!([{"title":"All","product_items":(0..count).map(|index| json!({"product_retailer_id":format!("sku{index}")})).collect::<Vec<_>>()}]);
        })
    };
    assert_eq!(send(&app, items(30)).await.0, StatusCode::OK);
    for interactive in [
        changed(&product(), |value| {
            value["header"] = json!({"type":"text","text":"Header"});
        }),
        changed(&product(), |value| {
            value["action"]["product_retailer_id"] = json!("");
        }),
        changed(&product(), |value| {
            value["action"]["catalog_id"] = json!("999");
        }),
        changed(&product_list(), |value| {
            value.as_object_mut().unwrap().remove("header");
        }),
        changed(&product_list(), |value| {
            value["header"] = json!({"type":"image","image":{"link":"https://a.test/x.png"}});
        }),
        changed(&product_list(), |value| {
            value.as_object_mut().unwrap().remove("body");
        }),
        changed(&product_list(), |value| {
            value["action"]["sections"][1]["product_items"] = json!([]);
        }),
        changed(&product_list(), |value| {
            value["action"]["sections"][1]
                .as_object_mut()
                .unwrap()
                .remove("title");
        }),
        changed(&product_list(), |value| {
            value["action"]["sections"][0]["title"] = json!("x".repeat(25));
        }),
        changed(&product_list(), |value| {
            value["action"]["catalog_id"] = json!("999");
        }),
        items(31),
        changed(&catalog(), |value| {
            value["footer"]["text"] = json!("x".repeat(61));
        }),
        changed(&catalog(), |value| {
            value.as_object_mut().unwrap().remove("body");
        }),
        changed(&catalog(), |value| {
            value["action"]["name"] = json!("cta_url");
        }),
        changed(&catalog(), |value| {
            value["header"] = json!({"type":"text","text":"Header"});
        }),
    ] {
        rejects(&app, interactive).await;
    }
}

const SETTINGS: &str = "/v26.0/1000000000000201/whatsapp_commerce_settings";

async fn commerce(app: &Router) -> (Value, Value, Value) {
    let (status, body) = call(app, Method::GET, SETTINGS, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let data = body["data"].as_array().unwrap().clone();
    assert_eq!(data.len(), 1, "{body}");
    (
        data[0]["is_cart_enabled"].clone(),
        data[0]["is_catalog_visible"].clone(),
        data[0]["id"].clone(),
    )
}

#[tokio::test]
async fn commerce_settings_default_and_change_only_the_named_flags() {
    let (app, _) = application(&[]);
    let (cart, catalog, id) = commerce(&app).await;
    assert_eq!((cart, catalog), (json!(true), json!(false)));
    assert_eq!(id.as_str().unwrap().len(), 15, "{id}");
    for (query, expected) in [
        ("?is_cart_enabled=false", (json!(false), json!(false))),
        ("?is_catalog_visible=true", (json!(false), json!(true))),
        (
            "?is_cart_enabled=true&is_catalog_visible=false",
            (json!(true), json!(false)),
        ),
        ("", (json!(true), json!(false))),
    ] {
        let (status, body) = call(&app, Method::POST, &format!("{SETTINGS}{query}"), None).await;
        assert_eq!(status, StatusCode::OK, "{query} -> {body}");
        assert_eq!(body, json!({"success":true}));
        let (cart, catalog, same) = commerce(&app).await;
        assert_eq!((cart, catalog), expected, "{query}");
        assert_eq!(same, id, "the id is stable");
    }
    let (status, body) = call(
        &app,
        Method::POST,
        &format!("{SETTINGS}?is_cart_enabled=maybe&is_catalog_visible=true"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], 100, "{body}");
    let (cart, catalog, _) = commerce(&app).await;
    assert_eq!((cart, catalog), (json!(true), json!(false)));
}
