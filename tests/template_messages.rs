//! Template sends use the real router and controlled lifecycle time without external services.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tower::ServiceExt;

const PHONE: &str = "/v26.0/1000000000000201/messages";
const WABA: &str = "/v26.0/1000000000000101/message_templates";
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
        .get_matches_from(
            ["palomar", "--no-auto-review-templates"]
                .into_iter()
                .chain(args.iter().copied()),
        );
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
async fn create(app: &Router, name: &str, language: &str, components: Value) -> String {
    let (status, body) = call(
        app,
        Method::POST,
        WABA,
        Some(json!({"name":name,"language":language,"category":"UTILITY","components":components})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["id"].as_str().unwrap().into()
}
async fn review(app: &Router, id: &str, status: &str) {
    assert_eq!(
        call(
            app,
            Method::POST,
            &format!("/_palomar/templates/{id}/review"),
            Some(json!({"status":status}))
        )
        .await
        .0,
        StatusCode::OK
    );
}
fn plain() -> Value {
    json!([{"type":"BODY","text":"Hello world"}])
}
fn component(kind: &str, values: &[&str]) -> Value {
    json!({"type":kind,"parameters":values.iter().map(|text|json!({"type":"text","text":text})).collect::<Vec<_>>()})
}
fn send(name: &str, language: &str, components: Value) -> Value {
    let mut payload = json!({"messaging_product":"whatsapp","recipient_type":"individual","to":"15551230001","type":"template","template":{"name":name,"language":{"code":language}}});
    payload["template"]["components"] = components;
    payload
}

async fn messages(app: &Router) -> Value {
    call(app, Method::GET, "/_palomar/conversations", None)
        .await
        .1["data"]
        .clone()
}
async fn tick(ms: u64) {
    tokio::time::advance(Duration::from_millis(ms)).await;
    tokio::task::yield_now().await;
}

#[tokio::test(start_paused = true)]
async fn approved_templates_render_header_body_footer_and_emit_normal_delivery_statuses() {
    let (app, _) = application(&[]);
    let id=create(&app,"order_update","en_US",json!([{"type":"HEADER","format":"TEXT","text":"Hello {{1}}","example":{"header_text":["Ana"]}},{"type":"BODY","text":"Order {{2}} for {{1}}. Again {{1}}.","example":{"body_text":[["Ana","42"]]}},{"type":"FOOTER","text":"Thank you"}])).await;
    review(&app, &id, "APPROVED").await;
    let (status, accepted) = call(
        &app,
        Method::POST,
        PHONE,
        Some(send(
            "order_update",
            "en_US",
            json!([
                component("header", &["<Ana>"]),
                component("body", &["{{2}}", "$& order"])
            ]),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let message_id = accepted["messages"][0]["id"].as_str().unwrap();
    assert_eq!(
        accepted,
        json!({"messaging_product":"whatsapp","contacts":[{"input":"15551230001","wa_id":"15551230001"}],"messages":[{"id":message_id}]})
    );
    let stored = messages(&app).await;
    assert_eq!(stored[0]["body"], "Order $& order for {{2}}. Again {{2}}.");
    assert_eq!(
        stored[0]["template"],
        json!({"id":id,"name":"order_update","language":"en_US","category":"UTILITY","header":"Hello <Ana>","footer":"Thank you"})
    );
    assert_eq!(stored[0]["status"], "accepted");
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "sent");
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "delivered");
    call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/read",
        Some(json!({})),
    )
    .await;
    assert_eq!(messages(&app).await[0]["status"], "read");
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1["data"].clone();
    for (capture, expected) in
        hooks
            .as_array()
            .unwrap()
            .iter()
            .skip(1)
            .zip(["sent", "delivered", "read"])
    {
        let body: Value = serde_json::from_str(capture["body"].as_str().unwrap()).unwrap();
        assert_eq!(body["entry"][0]["changes"][0]["field"], "messages");
        let value = &body["entry"][0]["changes"][0]["value"];
        assert_eq!(value["statuses"][0]["status"], expected);
        assert_eq!(value["statuses"][0]["id"], message_id);
        assert!(value.get("template").is_none());
        let pricing = &value["statuses"][0]["pricing"];
        if expected == "read" {
            assert!(pricing.is_null(), "priced once, on sent and delivered");
        } else {
            assert_eq!(
                *pricing,
                json!({"billable":true,"pricing_model":"PMP","type":"regular","category":"utility"})
            );
        }
    }
}

#[tokio::test(start_paused = true)]
async fn templates_bypass_window_enforcement_without_opening_a_freeform_window() {
    let (app, _) = application(&["--enforce-window"]);
    let id = create(&app, "start_conversation", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    assert_eq!(
        call(
            &app,
            Method::POST,
            PHONE,
            Some(send("start_conversation", "en_US", json!([])))
        )
        .await
        .0,
        StatusCode::OK
    );
    tick(100).await;
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "delivered");
    call(&app,Method::POST,PHONE,Some(json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":"free-form still closed"}}))).await;
    tick(100).await;
    let stored = messages(&app).await;
    assert_eq!(stored[1]["status"], "failed");
    assert_eq!(stored[1]["error"]["code"], 131_047);
    assert!(stored[1].get("template").is_none());
}

#[tokio::test]
async fn exact_name_language_and_approval_are_required_before_any_message_is_stored() {
    let (app, _) = application(&[]);
    let id = create(&app, "approval", "en_US", plain()).await;
    for (name, language) in [
        ("missing", "en_US"),
        ("approval", "en"),
        ("approval", "en_US"),
    ] {
        let response = call(
            &app,
            Method::POST,
            PHONE,
            Some(send(name, language, json!([]))),
        )
        .await;
        assert_eq!(response.0, StatusCode::BAD_REQUEST);
        assert_eq!(response.1["error"]["code"], 132_001);
    }
    for (status, code) in [
        ("REJECTED", 132_001),
        ("PAUSED", 132_015),
        ("DISABLED", 132_016),
    ] {
        review(&app, &id, status).await;
        let result = call(
            &app,
            Method::POST,
            PHONE,
            Some(send("approval", "en_US", json!([]))),
        )
        .await;
        assert_eq!(result.0, StatusCode::BAD_REQUEST);
        assert_eq!(result.1["error"]["code"], code);
    }
    assert_eq!(messages(&app).await, json!([]));
    review(&app, &id, "APPROVED").await;
    assert_eq!(
        call(
            &app,
            Method::POST,
            PHONE,
            Some(send("approval", "en_US", json!([])))
        )
        .await
        .0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn validates_parameter_counts_types_duplicates_and_rendered_size_atomically() {
    let (app, _) = application(&[]);
    let id=create(&app,"variables","en_US",json!([{"type":"HEADER","format":"TEXT","text":"Hello {{1}}","example":{"header_text":["Ana"]}},{"type":"BODY","text":"Hi {{1}}","example":{"body_text":[["Ana"]]}}])).await;
    review(&app, &id, "APPROVED").await;
    for (components, code) in [
        (json!([]), 132_000),
        (json!([component("header", &["Ana"])]), 132_000),
        (
            json!([
                component("header", &["Ana"]),
                component("body", &["one", "extra"])
            ]),
            132_000,
        ),
        (
            json!([component("header", &["Ana"]), component("body", &[""])]),
            132_012,
        ),
        (
            json!([
                component("header", &["Ana"]),
                component("body", &["line\nbreak"])
            ]),
            132_012,
        ),
        (
            json!([
                component("header", &["Ana"]),
                component("body", &["x"]),
                component("body", &["x"])
            ]),
            132_012,
        ),
        (json!([{"type":"button","parameters":[]}]), 132_012),
        (
            json!([{"type":"body","parameters":[{"type":"currency","currency":{}}]}]),
            132_012,
        ),
        (
            json!([
                component("header", &[&"x".repeat(61)]),
                component("body", &["x"])
            ]),
            132_005,
        ),
        (
            json!([
                component("header", &["Ana"]),
                component("body", &[&"x".repeat(1024)])
            ]),
            132_005,
        ),
    ] {
        let result = call(
            &app,
            Method::POST,
            PHONE,
            Some(send("variables", "en_US", components)),
        )
        .await;
        assert_eq!(result.0, StatusCode::BAD_REQUEST, "{}", result.1);
        assert_eq!(result.1["error"]["code"], code);
    }
    assert_eq!(messages(&app).await, json!([]));
    let mut named = send(
        "variables",
        "en_US",
        json!([{"type":"header","parameters":[{"type":"text","text":"Ana","parameter_name":"name"}]}]),
    );
    named["template"]["language"]["policy"] = json!("fallback");
    assert_eq!(
        call(&app, Method::POST, PHONE, Some(named)).await.0,
        StatusCode::BAD_REQUEST
    );
}

fn named(kind: &str, values: &[(&str, &str)]) -> Value {
    json!({"type":kind,"parameters":values.iter().map(|(name, text)|json!({"type":"text","parameter_name":name,"text":text})).collect::<Vec<_>>()})
}

#[tokio::test(start_paused = true)]
async fn named_templates_match_parameters_by_name_in_any_order() {
    let (app, _) = application(&[]);
    let (status, created) = call(
        &app,
        Method::POST,
        WABA,
        Some(json!({"name":"order_confirmation","language":"en_US","category":"UTILITY","parameter_format":"NAMED","components":[{"type":"HEADER","format":"TEXT","text":"Hi {{first_name}}","example":{"header_text_named_params":[{"param_name":"first_name","example":"Pablo"}]}},{"type":"BODY","text":"Thank you, {{first_name}}! Your order number is {{order_number}}.","example":{"body_text_named_params":[{"param_name":"first_name","example":"Pablo"},{"param_name":"order_number","example":"860198-230332"}]}}]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    review(&app, created["id"].as_str().unwrap(), "APPROVED").await;
    for (components, code) in [
        (
            json!([
                named("header", &[("first_name", "Jessica")]),
                component("body", &["Jessica", "SKBUP2-4CPIG9"])
            ]),
            132_012,
        ),
        (
            json!([
                named("header", &[("first_name", "Jessica")]),
                named("body", &[("first_name", "Jessica")])
            ]),
            132_000,
        ),
        (
            json!([
                named("header", &[("first_name", "Jessica")]),
                named("body", &[("first_name", "Jessica"), ("first_name", "Ana")])
            ]),
            132_012,
        ),
        (
            json!([
                named("header", &[("first_name", "Jessica")]),
                named("body", &[("first_name", "Jessica"), ("order", "1")])
            ]),
            132_012,
        ),
        (
            json!([
                named("header", &[("first_name", "Jessica")]),
                named("body", &[("first_name", ""), ("order_number", "1")])
            ]),
            132_012,
        ),
    ] {
        let result = call(
            &app,
            Method::POST,
            PHONE,
            Some(send("order_confirmation", "en_US", components)),
        )
        .await;
        assert_eq!(result.0, StatusCode::BAD_REQUEST, "{}", result.1);
        assert_eq!(result.1["error"]["code"], code);
    }
    assert_eq!(messages(&app).await, json!([]));
    // Meta's named send example, with the values in reverse order.
    let (status, accepted) = call(
        &app,
        Method::POST,
        PHONE,
        Some(send(
            "order_confirmation",
            "en_US",
            json!([
                named("header", &[("first_name", "{{order_number}}")]),
                named(
                    "body",
                    &[("order_number", "SKBUP2-4CPIG9"), ("first_name", "Jessica")]
                )
            ]),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    let stored = messages(&app).await;
    assert_eq!(
        stored[0]["body"],
        "Thank you, Jessica! Your order number is SKBUP2-4CPIG9."
    );
    assert_eq!(stored[0]["template"]["header"], "Hi {{order_number}}");
}

async fn tap(app: &Router, message_id: &str, button: Value) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"phone_number_id":"1000000000000201","type":"button","button":button,"context":{"message_id":message_id}})),
    )
    .await
}

async fn button_template(app: &Router) {
    let id = create(
        app,
        "seasonal_promotion",
        "en_US",
        json!([
            {"type":"BODY","text":"Shop now and use code {{1}}.","example":{"body_text":[["25OFF"]]}},
            {"type":"BUTTONS","buttons":[
                {"type":"QUICK_REPLY","text":"Unsubscribe"},
                {"type":"QUICK_REPLY","text":"Stop promotions"},
                {"type":"URL","text":"Shop Now","url":"https://www.luckyshrub.com/shop?promo={{1}}","example":["summer2023"]},
                {"type":"PHONE_NUMBER","text":"Call","phone_number":"15550051310"},
                {"type":"COPY_CODE","example":"250FF"}
            ]}
        ]),
    )
    .await;
    review(app, &id, "APPROVED").await;
}
fn url_button() -> Value {
    json!({"type":"button","sub_type":"url","index":"2","parameters":[{"type":"text","text":"Gon%C3%A7alves"}]})
}
fn coupon_button() -> Value {
    json!({"type":"button","sub_type":"copy_code","index":4,"parameters":[{"type":"coupon_code","coupon_code":"WINTER25"}]})
}
/// Pywa's quick-reply shape: an integer index with a payload parameter, and its
/// uppercase component and sub-type spellings.
async fn send_buttons(app: &Router) -> String {
    let quick = json!({"type":"button","sub_type":"QUICK_REPLY","index":1,"parameters":[{"type":"payload","payload":"stop-promos"}]});
    let components = json!([
        component("BODY", &["25OFF"]),
        url_button(),
        coupon_button(),
        quick
    ]);
    let (status, accepted) = call(
        app,
        Method::POST,
        PHONE,
        Some(send("seasonal_promotion", "en_US", components)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    accepted["messages"][0]["id"].as_str().unwrap().to_owned()
}

#[tokio::test(start_paused = true)]
async fn template_button_components_match_their_buttons_and_render_with_the_message() {
    let (app, _) = application(&[]);
    button_template(&app).await;
    let (body, url, coupon) = (component("body", &["25OFF"]), url_button(), coupon_button());
    for (components, code) in [
        (json!([body, url]), 132_000),
        (json!([body, coupon]), 132_000),
        (
            json!([body, url, coupon, {"type":"button","sub_type":"url","index":3,"parameters":[]}]),
            132_012,
        ),
        (
            json!([body, url, coupon, {"type":"button","sub_type":"copy_code","index":2,"parameters":[]}]),
            132_012,
        ),
        (
            json!([body, url, coupon, {"type":"button","sub_type":"quick_reply","index":9,"parameters":[]}]),
            132_012,
        ),
        (json!([body, url, url, coupon]), 132_012),
        (
            json!([body, url, {"type":"button","sub_type":"copy_code","index":4,"parameters":[{"type":"coupon_code","coupon_code":"x".repeat(21)}]}]),
            132_012,
        ),
        (
            json!([body, coupon, {"type":"button","sub_type":"url","index":2,"parameters":[{"type":"payload","payload":"x"}]}]),
            132_012,
        ),
        (
            json!([body, url, coupon, {"type":"button","sub_type":"flow","index":0,"parameters":[]}]),
            132_012,
        ),
    ] {
        let result = call(
            &app,
            Method::POST,
            PHONE,
            Some(send("seasonal_promotion", "en_US", components.clone())),
        )
        .await;
        assert_eq!(
            result.0,
            StatusCode::BAD_REQUEST,
            "{components}: {}",
            result.1
        );
        assert_eq!(result.1["error"]["code"], code, "{components}");
    }
    assert_eq!(messages(&app).await, json!([]));
    send_buttons(&app).await;
    assert_eq!(
        messages(&app).await[0]["template"]["buttons"],
        json!([
            {"type":"quick_reply","text":"Unsubscribe","payload":"Unsubscribe"},
            {"type":"quick_reply","text":"Stop promotions","payload":"stop-promos"},
            {"type":"url","text":"Shop Now","url":"https://www.luckyshrub.com/shop?promo=Gon%C3%A7alves"},
            {"type":"phone_number","text":"Call","phone_number":"15550051310"},
            {"type":"copy_code","code":"WINTER25"}
        ])
    );
}

#[tokio::test(start_paused = true)]
async fn quick_reply_taps_answer_delivered_templates_with_metas_button_webhook() {
    let (app, _) = application(&[]);
    button_template(&app).await;
    let message_id = send_buttons(&app).await;
    // A tap needs a delivered template message offering that exact button.
    assert_eq!(
        tap(
            &app,
            &message_id,
            json!({"payload":"Unsubscribe","text":"Unsubscribe"})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    tick(100).await;
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "delivered");
    for button in [
        json!({"payload":"stop-promos","text":"Unsubscribe"}),
        json!({"payload":"Shop Now","text":"Shop Now"}),
        json!({"text":"Unsubscribe"}),
    ] {
        assert_eq!(
            tap(&app, &message_id, button).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    let (status, reply) = tap(
        &app,
        &message_id,
        json!({"payload":"stop-promos","text":"Stop promotions"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1["data"].clone();
    let last = hooks.as_array().unwrap().last().unwrap();
    let body: Value = serde_json::from_str(last["body"].as_str().unwrap()).unwrap();
    let value = &body["entry"][0]["changes"][0]["value"];
    // Meta's quick-reply button webhook shape, plus Palomar's business-scoped user ID.
    assert_eq!(
        value["messages"][0],
        json!({
            "context":{"from":value["metadata"]["display_phone_number"],"id":message_id},
            "from":"15551230001",
            "from_user_id":value["contacts"][0]["user_id"],
            "id":reply["data"]["id"],
            "timestamp":"1700000000",
            "type":"button",
            "button":{"payload":"stop-promos","text":"Stop promotions"}
        })
    );
    assert_eq!(messages(&app).await[1]["body"], "Stop promotions");
}

#[tokio::test(start_paused = true)]
async fn currency_and_date_time_parameters_render_their_fallback_values() {
    let (app, _) = application(&[]);
    let id = create(
        &app,
        "payment_due",
        "en_US",
        json!([
            {"type":"HEADER","format":"TEXT","text":"Due {{1}}","example":{"header_text":["June 1"]}},
            {"type":"BODY","text":"Pay {{1}} by {{2}}.","example":{"body_text":[["$10.00","June 1"]]}}
        ]),
    )
    .await;
    review(&app, &id, "APPROVED").await;
    let currency = json!({"type":"currency","currency":{"fallback_value":"$100.99","code":"USD","amount_1000":100_990}});
    let date = json!({"type":"date_time","date_time":{"fallback_value":"February 25, 1977"}});
    for (bad, code) in [
        (
            json!({"type":"currency","currency":{"fallback_value":"$1","code":"usd","amount_1000":1000}}),
            132_012,
        ),
        (
            json!({"type":"currency","currency":{"fallback_value":"$1","code":"USD"}}),
            132_012,
        ),
        (
            json!({"type":"currency","currency":{"fallback_value":"$1","code":"USD","amount_1000":1.5}}),
            132_012,
        ),
        (
            json!({"type":"date_time","date_time":{"fallback_value":""}}),
            132_012,
        ),
        (
            json!({"type":"date_time","date_time":{"fallback_value":"Today","calendar":"GREGORIAN"}}),
            132_012,
        ),
    ] {
        let components = json!([
            {"type":"header","parameters":[date]},
            {"type":"body","parameters":[bad, date]}
        ]);
        let result = call(
            &app,
            Method::POST,
            PHONE,
            Some(send("payment_due", "en_US", components)),
        )
        .await;
        assert_eq!(result.0, StatusCode::BAD_REQUEST, "{bad}: {}", result.1);
        assert_eq!(result.1["error"]["code"], code, "{bad}");
    }
    let components = json!([
        {"type":"header","parameters":[date]},
        {"type":"body","parameters":[currency, date]}
    ]);
    let (status, accepted) = call(
        &app,
        Method::POST,
        PHONE,
        Some(send("payment_due", "en_US", components)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    let stored = &messages(&app).await[0];
    assert_eq!(stored["body"], "Pay $100.99 by February 25, 1977.");
    assert_eq!(stored["template"]["header"], "Due February 25, 1977");
}

#[tokio::test(start_paused = true)]
async fn accepted_messages_survive_template_edits_deletion_and_offline_queueing() {
    let (app, _) = application(&[]);
    let id = create(&app, "frozen", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    call(
        &app,
        Method::PATCH,
        "/_palomar/sessions/15551230001",
        Some(json!({"online":false})),
    )
    .await;
    call(
        &app,
        Method::POST,
        PHONE,
        Some(send("frozen", "en_US", json!([]))),
    )
    .await;
    call(
        &app,
        Method::POST,
        &format!("/v26.0/{id}"),
        Some(json!({"components":[{"type":"BODY","text":"new version"}]})),
    )
    .await;
    call(&app, Method::DELETE, &format!("{WABA}?name=frozen"), None).await;
    tick(100).await;
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "sent");
    call(
        &app,
        Method::PATCH,
        "/_palomar/sessions/15551230001",
        Some(json!({"online":true})),
    )
    .await;
    let stored = messages(&app).await;
    assert_eq!(stored[0]["status"], "delivered");
    assert_eq!(stored[0]["body"], "Hello world");
    assert_eq!(stored[0]["template"]["id"], id);
}

#[tokio::test(start_paused = true)]
async fn text_and_template_faults_are_independent_and_invalid_sends_do_not_consume_them() {
    let (app, _) = application(&[]);
    let id = create(&app, "faults", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    for (kind, mode, code) in [("text", "sync", 131_049), ("template", "async", 131_026)] {
        assert_eq!(
            call(
                &app,
                Method::POST,
                "/_palomar/faults",
                Some(json!({"message_type":kind,"mode":mode,"code":code,"count":1}))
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
            PHONE,
            Some(send(
                "faults",
                "en_US",
                json!([component("body", &["extra"])])
            ))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            PHONE,
            Some(send("faults", "en_US", json!([])))
        )
        .await
        .0,
        StatusCode::OK
    );
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "failed");
    assert_eq!(messages(&app).await[0]["error"]["code"], 131_026);
    let result=call(&app,Method::POST,PHONE,Some(json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":"matches text rule"}}))).await;
    assert_eq!(result.0, StatusCode::BAD_REQUEST);
    assert_eq!(result.1["error"]["code"], 131_049);
    let faults = call(&app, Method::GET, "/_palomar/faults", None).await.1;
    assert!(
        faults["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|rule| rule["remaining"] == 0)
    );
}

#[tokio::test]
async fn blocking_registration_and_context_apply_to_template_sends() {
    let (app, _) = application(&[]);
    let id = create(&app, "guarded", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    call(
        &app,
        Method::POST,
        "/v26.0/1000000000000201/block_users",
        Some(json!({"messaging_product":"whatsapp","block_users":[{"user":"15551230001"}]})),
    )
    .await;
    let blocked = call(
        &app,
        Method::POST,
        PHONE,
        Some(send("guarded", "en_US", json!([]))),
    )
    .await;
    assert_eq!(blocked.1["error"]["code"], 131_026);
    call(
        &app,
        Method::DELETE,
        "/v26.0/1000000000000201/block_users",
        Some(json!({"messaging_product":"whatsapp","block_users":[{"user":"15551230001"}]})),
    )
    .await;
    call(
        &app,
        Method::POST,
        "/v26.0/1000000000000201/deregister",
        None,
    )
    .await;
    let unregistered = call(
        &app,
        Method::POST,
        PHONE,
        Some(send("guarded", "en_US", json!([]))),
    )
    .await;
    assert_eq!(unregistered.1["error"]["code"], 133_010);
    assert_eq!(messages(&app).await, json!([]));
}

#[tokio::test(start_paused = true)]
async fn reset_and_shutdown_cancel_template_delivery_without_reusing_message_ids() {
    let (app, state) = application(&[]);
    let id = create(&app, "reset", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    let old = call(
        &app,
        Method::POST,
        PHONE,
        Some(send("reset", "en_US", json!([]))),
    )
    .await
    .1["messages"][0]["id"]
        .clone();
    call(&app, Method::POST, "/_palomar/reset", None).await;
    tokio::task::yield_now().await;
    tick(1000).await;
    assert_eq!(messages(&app).await, json!([]));
    assert_eq!(
        call(&app, Method::GET, "/_palomar/webhooks", None).await.1["data"],
        json!([])
    );
    let id = create(&app, "reset", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    let fresh = call(
        &app,
        Method::POST,
        PHONE,
        Some(send("reset", "en_US", json!([]))),
    )
    .await
    .1["messages"][0]["id"]
        .clone();
    assert_ne!(old, fresh);
    state.shutdown();
    state.wait_for_shutdown().await;
    tick(1000).await;
    assert_eq!(messages(&app).await[0]["status"], "accepted");
    assert_eq!(
        call(
            &app,
            Method::POST,
            PHONE,
            Some(send("reset", "en_US", json!([])))
        )
        .await
        .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test(start_paused = true)]
async fn form_sends_support_sdk_defaults_reply_context_and_callback_data() {
    let (app, _) = application(&[]);
    let id = create(&app, "form_send", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    let inbound = call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"text":{"body":"Hello"}})),
    )
    .await
    .1;
    let reply = inbound["data"]["id"].as_str().unwrap();
    let template = json!({"name":"form_send","language":{"code":"en_US","policy":"deterministic"}})
        .to_string();
    let context = json!({"message_id":reply}).to_string();
    let form = serde_urlencoded::to_string([
        ("messaging_product", "whatsapp"),
        ("recipient_type", "individual"),
        ("to", "+15551230001"),
        ("type", "template"),
        ("template", template.as_str()),
        ("context", context.as_str()),
        ("biz_opaque_callback_data", "correlation-123"),
    ])
    .unwrap();
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(PHONE)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .body(Body::from(form))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let accepted: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(
        accepted["contacts"][0],
        json!({"input":"+15551230001","wa_id":"15551230001"})
    );
    let stored = messages(&app).await;
    assert_eq!(stored[1]["reply_to"], reply);
    assert_eq!(stored[1]["callback_data"], "correlation-123");
    let mut bad_context = send("form_send", "en_US", json!([]));
    bad_context["to"] = json!("15551230002");
    bad_context["context"] = json!({"message_id":reply});
    assert_eq!(
        call(&app, Method::POST, PHONE, Some(bad_context)).await.0,
        StatusCode::BAD_REQUEST
    );
    tick(100).await;
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1["data"].clone();
    let status: Value = serde_json::from_str(hooks[2]["body"].as_str().unwrap()).unwrap();
    assert_eq!(
        status["entry"][0]["changes"][0]["value"]["statuses"][0]["biz_opaque_callback_data"],
        "correlation-123"
    );
}

#[tokio::test(start_paused = true)]
async fn unknown_recipients_fail_asynchronously_and_auth_is_required() {
    let (app, _) = application(&["--no-auto-create-sessions", "--auth-mode", "strict"]);
    let id = create(&app, "unknown_recipient", "en_US", plain()).await;
    review(&app, &id, "APPROVED").await;
    let mut payload = send("unknown_recipient", "en_US", json!([]));
    payload["to"] = json!("19999999999");
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(PHONE)
        .header("content-type", "application/json")
        .header("authorization", "Bearer wrong")
        .body(Body::from(payload.to_string()))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(request).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(messages(&app).await, json!([]));
    assert_eq!(
        call(&app, Method::POST, PHONE, Some(payload)).await.0,
        StatusCode::OK
    );
    tick(100).await;
    let stored = messages(&app).await;
    assert_eq!(stored[0]["status"], "failed");
    assert_eq!(stored[0]["error"]["code"], 131_026);
    assert_eq!(stored[0]["template"]["name"], "unknown_recipient");
}

#[tokio::test(start_paused = true)]
async fn marketing_messages_reject_read_operations_without_mutating_messages_or_typing() {
    let (app, _) = application(&[]);
    let (status, inbound) = call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"phone_number_id":"1000000000000201","type":"text","text":{"body":"Hello"}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(inbound["data"]["status"], "delivered");
    let before = messages(&app).await;
    let payload = json!({
        "messaging_product":"whatsapp",
        "type":"template",
        "status":"read",
        "message_id":inbound["data"]["id"],
        "typing_indicator":{"type":"text"}
    });
    let (status, refused) = call(
        &app,
        Method::POST,
        "/v26.0/1000000000000201/marketing_messages",
        Some(payload),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    assert_eq!(refused["error"]["code"], 100);
    assert_eq!(messages(&app).await, before);
    let (status, state) = call(&app, Method::GET, "/_palomar/state", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(state["data"].get("typing").is_none());

    // The same message can still be marked read through the Cloud API endpoint.
    let (status, read) = call(
        &app,
        Method::POST,
        PHONE,
        Some(json!({"messaging_product":"whatsapp","status":"read","message_id":inbound["data"]["id"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(messages(&app).await[0]["status"], "read");
}

#[tokio::test(start_paused = true)]
async fn marketing_messages_accept_only_marketing_templates() {
    const MARKETING: &str = "/v26.0/1000000000000201/marketing_messages";
    let (app, _) = application(&[]);
    let utility = create(&app, "order_note", "en_US", plain()).await;
    review(&app, &utility, "APPROVED").await;
    let (status, body) = call(
        &app,
        Method::POST,
        WABA,
        Some(json!({"name":"spring_sale","language":"en_US","category":"MARKETING","components":plain()})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    review(&app, body["id"].as_str().unwrap(), "APPROVED").await;

    let mut payload = send("spring_sale", "en_US", json!([]));
    payload["product_policy"] = json!("STRICT");
    payload["message_activity_sharing"] = json!(false);
    let (status, accepted) = call(&app, Method::POST, MARKETING, Some(payload)).await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    assert_eq!(accepted["contacts"][0]["wa_id"], "15551230001");
    assert!(
        accepted["messages"][0]["id"]
            .as_str()
            .unwrap()
            .starts_with("wamid.")
    );

    let (status, refused) = call(
        &app,
        Method::POST,
        MARKETING,
        Some(send("order_note", "en_US", json!([]))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(refused["error"]["code"], 134_100);
    assert_eq!(
        refused["error"]["error_data"]["details"],
        "You're only able to send marketing messages on this API."
    );

    let (status, refused) = call(
        &app,
        Method::POST,
        MARKETING,
        Some(json!({"messaging_product":"whatsapp","to":"15551230001","type":"text","text":{"body":"hi"}})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(refused["error"]["code"], 100);
    assert_eq!(
        refused["error"]["error_data"]["details"],
        "Message must be a template message."
    );

    let mut payload = send("spring_sale", "en_US", json!([]));
    payload["product_policy"] = json!("SOMETIMES");
    assert_eq!(
        call(&app, Method::POST, MARKETING, Some(payload)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(messages(&app).await.as_array().unwrap().len(), 1);

    // Marketing Messages API sends are priced as marketing_lite.
    tick(100).await;
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1["data"].clone();
    let sent = hooks
        .as_array()
        .unwrap()
        .iter()
        .find_map(|capture| {
            let body: Value = serde_json::from_str(capture["body"].as_str()?).ok()?;
            let status = body["entry"][0]["changes"][0]["value"]["statuses"][0].clone();
            (status["id"] == accepted["messages"][0]["id"] && status["status"] == "sent")
                .then_some(status)
        })
        .expect("a sent status for the marketing message");
    assert_eq!(
        sent["pricing"],
        json!({"billable":true,"pricing_model":"PMP","type":"regular","category":"marketing_lite"})
    );
}
