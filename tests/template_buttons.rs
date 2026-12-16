//! Template Flow, voice call and contact information buttons, call permission request
//! and limited-time offer components, and the send-time tap target override, following
//! Meta's creation and send examples.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tower::ServiceExt;

const WABA: &str = "/v26.0/1000000000000101/message_templates";
const FLOWS: &str = "/v26.0/1000000000000101/flows";
const SEND: &str = "/v26.0/1000000000000201/messages";
const INBOUND: &str = "/_palomar/sessions/15551230001/messages";
const START: u64 = 1_700_000_000;

#[derive(Debug)]
struct TestClock(AtomicU64);
impl Clock for TestClock {
    fn now_seconds(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}
fn application() -> (Router, AppState, Arc<TestClock>) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--no-auto-review-templates"]);
    let clock = Arc::new(TestClock(AtomicU64::new(START)));
    let state = AppState::with_clock(Config::from_arg_matches(&matches).unwrap(), clock.clone());
    (router(state.clone()), state, clock)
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
async fn tick() {
    for _ in 0..3 {
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
}
fn template(name: &str, category: &str, components: Value) -> Value {
    let mut body = json!({"name":name,"language":"en_US","category":category});
    body["components"] = components;
    body
}
/// Creates and approves a template, returning its ID.
async fn approved(app: &Router, body: Value) -> String {
    let (status, created) = call(app, Method::POST, WABA, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap().to_owned();
    let (status, reviewed) = call(
        app,
        Method::POST,
        &format!("/_palomar/templates/{id}/review"),
        Some(json!({"status":"APPROVED"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reviewed}");
    id
}
async fn refused(app: &Router, body: Value) -> Value {
    let (status, value) = call(app, Method::POST, WABA, Some(body)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    value["error"].clone()
}
fn send(name: &str, components: &Value) -> Value {
    json!({"messaging_product":"whatsapp","recipient_type":"individual","to":"15551230001","type":"template","template":{"name":name,"language":{"code":"en_US"},"components":components}})
}
/// Sends a template and lets it reach the user, returning the message ID.
async fn delivered(app: &Router, name: &str, components: &Value) -> String {
    let (status, value) = call(app, Method::POST, SEND, Some(send(name, components))).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    tick().await;
    value["messages"][0]["id"].as_str().unwrap().to_owned()
}
async fn send_error(app: &Router, name: &str, components: &Value) -> Value {
    let (status, value) = call(app, Method::POST, SEND, Some(send(name, components))).await;
    assert!(status.is_client_error(), "{value}");
    value["error"].clone()
}
async fn stored(app: &Router, id: &str) -> Value {
    call(app, Method::GET, "/_palomar/conversations", None)
        .await
        .1["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["id"] == id)
        .cloned()
        .unwrap()
}
async fn webhook_values(app: &Router) -> Vec<Value> {
    call(app, Method::GET, "/_palomar/webhooks", None).await.1["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hook| {
            let body: Value = serde_json::from_str(hook["body"].as_str().unwrap()).unwrap();
            body["entry"][0]["changes"][0]["value"].clone()
        })
        .collect()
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
fn body(text: &str) -> Value {
    json!({"type":"body","text":text})
}

/// A static two-screen Flow: a name, then a confirmation.
fn definition() -> Value {
    json!({"version":"7.3","screens":[
      {"id":"DETAILS","layout":{"type":"SingleColumnLayout","children":[
        {"type":"TextInput","name":"name","label":"Your name","required":true,"max-chars":80},
        {"type":"Footer","label":"Continue","on-click-action":{"name":"navigate","next":{"type":"screen","name":"CONFIRM"},"payload":{"name":"${form.name}"}}}]}},
      {"id":"CONFIRM","terminal":true,"data":{"name":{"type":"string","__example__":"Ana"}},"layout":{"type":"SingleColumnLayout","children":[
        {"type":"TextBody","text":"${data.name}"},
        {"type":"Footer","label":"Submit","on-click-action":{"name":"complete","payload":{"name":"${data.name}"}}}]}}
    ]})
}
async fn flow(app: &Router, name: &str, publish: bool) -> String {
    let (status, value) = call(
        app,
        Method::POST,
        FLOWS,
        Some(json!({"name":name,"categories":["SURVEY"],"flow_json":definition().to_string(),"publish":publish})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value["id"].as_str().unwrap().into()
}
fn flow_template(name: &str, button: &Value) -> Value {
    let mut button = button.clone();
    button["type"] = json!("FLOW");
    button["text"] = json!("Open flow!");
    template(
        name,
        "MARKETING",
        json!([body("This is a flows as template demo"),{"type":"BUTTONS","buttons":[button]}]),
    )
}

#[tokio::test(start_paused = true)]
#[allow(
    clippy::too_many_lines,
    reason = "one walk through Meta's create, send and tap steps"
)]
async fn flow_buttons_store_a_published_flow_id_and_open_it_on_send() {
    let (app, _, _) = application();
    let draft = flow(&app, "Draft survey", false).await;
    let published = flow(&app, "Survey", true).await;
    // Meta: one of flow_id, flow_name or flow_json, naming an already published Flow.
    for button in [
        json!({"flow_id":draft}),
        json!({"flow_name":"Draft survey"}),
        json!({"flow_id":"999"}),
        json!({"flow_id":published,"navigate_screen":"CONFIRM"}),
        json!({"flow_json":"{\"version\":\"7.3\"}"}),
    ] {
        assert_eq!(
            refused(&app, flow_template("refused", &button)).await["code"],
            100,
            "{button}"
        );
    }
    for button in [
        json!({}),
        json!({"flow_id":published,"flow_name":"Survey"}),
        json!({"flow_id":published,"text":"x".repeat(26)}),
        json!({"flow_id":published,"flow_action":"open"}),
    ] {
        let mut body = flow_template("refused", &button);
        if let Some(text) = button.get("text") {
            body["components"][1]["buttons"][0]["text"] = text.clone();
        }
        assert_eq!(refused(&app, body).await["code"], 131_009, "{button}");
    }
    let by_name = approved(
        &app,
        flow_template(
            "by_name",
            &json!({"flow_name":"Survey","flow_action":"navigate","navigate_screen":"DETAILS"}),
        ),
    )
    .await;
    let (_, read) = call(&app, Method::GET, &format!("/v26.0/{by_name}"), None).await;
    assert_eq!(
        read["components"][1]["buttons"][0],
        json!({"type":"FLOW","text":"Open flow!","flow_id":published,"flow_action":"navigate","navigate_screen":"DETAILS"})
    );
    // Inline Flow JSON becomes a new published Flow of the WABA.
    let inline = approved(
        &app,
        flow_template("inline", &json!({"flow_json":definition().to_string()})),
    )
    .await;
    let (_, read) = call(&app, Method::GET, &format!("/v26.0/{inline}"), None).await;
    let created = read["components"][1]["buttons"][0]["flow_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        read["components"][1]["buttons"][0]
            .get("flow_json")
            .is_none()
    );
    let (_, created_flow) = call(
        &app,
        Method::GET,
        &format!("/v26.0/{created}?fields=name,status"),
        None,
    )
    .await;
    assert_eq!(created_flow["name"], "inline_flow");
    assert_eq!(created_flow["status"], "PUBLISHED");

    // Meta's send: sub_type flow with an optional action; flow_token defaults to "unused".
    let action = json!([{"type":"button","sub_type":"flow","index":"0","parameters":[{"type":"action","action":{"flow_token":"FLOW_TOKEN"}}]}]);
    let message = delivered(&app, "by_name", &action).await;
    let sent = stored(&app, &message).await;
    assert_eq!(
        sent["template"]["buttons"],
        json!([{"type":"flow","text":"Open flow!"}])
    );
    assert_eq!(sent["template"]["flow"]["id"], published);
    assert_eq!(sent["template"]["flow"]["screen"], "DETAILS");
    assert_eq!(sent["template"]["flow"]["token"], "FLOW_TOKEN");
    let completion = json!({"type":"flow_completion","context":{"message_id":message},"flow_completion":{"steps":[
        {"screen":"DETAILS","form":{"name":"Ana"}},{"screen":"CONFIRM","form":{}}]}});
    let (status, value) = call(&app, Method::POST, INBOUND, Some(completion.clone())).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let reply = webhook_values(&app)
        .await
        .into_iter()
        .rev()
        .find_map(|value| {
            value["messages"][0]["interactive"]["nfm_reply"]
                .as_object()
                .cloned()
        })
        .unwrap();
    let response: Value = serde_json::from_str(reply["response_json"].as_str().unwrap()).unwrap();
    assert_eq!(response, json!({"name":"Ana","flow_token":"FLOW_TOKEN"}));
    let (status, _) = call(&app, Method::POST, INBOUND, Some(completion)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a Flow completes once");
    assert_eq!(
        stored(&app, &message).await["template"]["flow"]["completed"],
        true
    );

    let unused = delivered(&app, "inline", &json!([])).await;
    assert_eq!(
        stored(&app, &unused).await["template"]["flow"]["token"],
        "unused"
    );
    for components in [
        json!([{"type":"button","sub_type":"flow","index":"0","parameters":[{"type":"payload","payload":"x"}]}]),
        json!([{"type":"button","sub_type":"quick_reply","index":"0","parameters":[{"type":"payload","payload":"x"}]}]),
    ] {
        assert_eq!(
            send_error(&app, "inline", &components).await["code"],
            132_012
        );
    }
}

fn call_button_template(name: &str, button: &Value) -> Value {
    let mut button = button.clone();
    button["type"] = json!("voice_call");
    template(
        name,
        "UTILITY",
        json!([body("You can call us on WhatsApp now for faster service!"),{"type":"BUTTONS","buttons":[button,{"type":"URL","text":"Contact Support","url":"https://www.luckyshrub.com/support"}]}]),
    )
}

#[tokio::test(start_paused = true)]
#[allow(
    clippy::too_many_lines,
    reason = "one walk through Meta's create, send and tap steps"
)]
async fn call_buttons_keep_their_ttl_and_report_the_payload_as_cta_payload() {
    let (app, _, clock) = application();
    // Meta: text at most 20 characters, ttl_minutes 1440 to 43200 on creation.
    for button in [
        json!({"ttl_minutes":1439}),
        json!({"ttl_minutes":43_201}),
        json!({"text":"x".repeat(21)}),
    ] {
        assert_eq!(
            refused(&app, call_button_template("refused", &button)).await["code"],
            131_009,
            "{button}"
        );
    }
    approved(
        &app,
        call_button_template("call_now", &json!({"text":"Call Now","ttl_minutes":1440})),
    )
    .await;
    approved(&app, call_button_template("default_call", &json!({}))).await;
    // Meta's send example: no index, a ttl_minutes and a payload parameter.
    let parameters = json!([{"type":"button","sub_type":"voice_call","parameters":[
        {"type":"ttl_minutes","ttl_minutes":100},{"type":"payload","payload":"payload data"}]}]);
    assert_eq!(
        send_error(&app, "call_now", &parameters).await["code"],
        138_000,
        "a call button needs calling enabled"
    );
    enable_calling(&app).await;
    for ttl in [0, 43_201] {
        let wrong = json!([{"type":"button","sub_type":"voice_call","parameters":[{"type":"ttl_minutes","ttl_minutes":ttl}]}]);
        assert_eq!(send_error(&app, "call_now", &wrong).await["code"], 132_012);
    }
    let long = json!([{"type":"button","sub_type":"voice_call","parameters":[{"type":"payload","payload":"x".repeat(513)}]}]);
    assert_eq!(send_error(&app, "call_now", &long).await["code"], 132_012);

    let message = delivered(&app, "call_now", &parameters).await;
    assert_eq!(
        stored(&app, &message).await["template"]["buttons"][0],
        json!({"type":"voice_call","text":"Call Now","ttl_minutes":100,"payload":"payload data"})
    );
    let default = delivered(&app, "default_call", &json!([])).await;
    assert_eq!(
        stored(&app, &default).await["template"]["buttons"][0],
        json!({"type":"voice_call","text":"Call Now","ttl_minutes":10_080})
    );
    let templated = delivered(&app, "call_now", &json!([])).await;
    assert_eq!(
        stored(&app, &templated).await["template"]["buttons"][0]["ttl_minutes"],
        1440,
        "the template's ttl_minutes applies when the send gives none"
    );

    let start = "/_palomar/sessions/15551230001/calls";
    let (status, started) = call(
        &app,
        Method::POST,
        start,
        Some(json!({"message_id":message})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let connect = webhook_values(&app)
        .await
        .into_iter()
        .rev()
        .find(|value| value["calls"][0]["event"] == "connect")
        .unwrap();
    assert_eq!(connect["calls"][0]["cta_payload"], "payload data");
    let id = started["data"]["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/_palomar/calls/{id}/hangup"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let terminate = webhook_values(&app)
        .await
        .into_iter()
        .rev()
        .find(|value| value["calls"][0]["event"] == "terminate")
        .unwrap();
    assert_eq!(terminate["calls"][0]["cta_payload"], "payload data");

    // A call without a payload carries no cta_payload.
    let (status, started) = call(
        &app,
        Method::POST,
        start,
        Some(json!({"message_id":default})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let connect = webhook_values(&app)
        .await
        .into_iter()
        .rev()
        .find(|value| value["calls"][0]["event"] == "connect")
        .unwrap();
    assert!(
        connect["calls"][0].get("cta_payload").is_none(),
        "{connect}"
    );
    let id = started["data"]["id"].as_str().unwrap();
    call(
        &app,
        Method::POST,
        &format!("/_palomar/calls/{id}/hangup"),
        None,
    )
    .await;

    // The button lasts ttl_minutes from the send.
    clock.0.store(START + 100 * 60 + 1, Ordering::Relaxed);
    let (status, expired) = call(
        &app,
        Method::POST,
        start,
        Some(json!({"message_id":message})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{expired}");
    let other = delivered(&app, "default_call", &json!([])).await;
    let (status, _) = call(
        &app,
        Method::POST,
        start,
        Some(json!({"message_id":"wamid.unknown"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, started) =
        call(&app, Method::POST, start, Some(json!({"message_id":other}))).await;
    assert_eq!(status, StatusCode::OK, "{started}");
}

#[tokio::test(start_paused = true)]
async fn contact_info_buttons_share_the_users_number() {
    let (app, _, _) = application();
    // Meta's sample: a utility body with the one fixed button.
    approved(
        &app,
        template(
            "share_number",
            "UTILITY",
            json!([body("Share your number so we can reach you."),{"type":"BUTTONS","buttons":[{"type":"REQUEST_CONTACT_INFO"}]}]),
        ),
    )
    .await;
    assert_eq!(
        refused(
            &app,
            template(
                "labelled",
                "UTILITY",
                json!([body("Share"),{"type":"BUTTONS","buttons":[{"type":"REQUEST_CONTACT_INFO","text":"Share"}]}]),
            ),
        )
        .await["code"],
        131_009
    );
    let index = json!([{"type":"button","sub_type":"quick_reply","index":"0","parameters":[{"type":"payload","payload":"x"}]}]);
    assert_eq!(
        send_error(&app, "share_number", &index).await["code"],
        132_012
    );
    let message = delivered(&app, "share_number", &json!([])).await;
    assert_eq!(
        stored(&app, &message).await["template"]["buttons"],
        json!([{"type":"request_contact_info"}])
    );
    let tap = json!({"type":"share_contact_info","context":{"message_id":message}});
    let (status, value) = call(&app, Method::POST, INBOUND, Some(tap)).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let shared = webhook_values(&app).await.last().unwrap()["messages"][0].clone();
    assert_eq!(shared["type"], "contacts");
    assert_eq!(shared["contacts"][0]["origin"], "contact_request");
}

#[tokio::test(start_paused = true)]
async fn call_permission_request_templates_share_the_request_limits() {
    let (app, _, _) = application();
    // Meta: it cannot be combined with other interactive components.
    assert_eq!(
        refused(
            &app,
            template(
                "combined",
                "UTILITY",
                json!([body("Can we call you?"),{"type":"call_permission_request"},{"type":"BUTTONS","buttons":[{"type":"QUICK_REPLY","text":"No"}]}]),
            ),
        )
        .await["code"],
        131_009
    );
    // Meta's example: a header, a body, a footer and the request.
    approved(
        &app,
        template(
            "sample_cpr_template",
            "MARKETING",
            json!([
                {"type":"HEADER","format":"TEXT","text":"Support of Order No: {{1}}","example":{"header_text":["ON-12345"]}},
                {"type":"BODY","text":"We would like to call you to help support your query on Order No: {{1}} for the item {{2}}.","example":{"body_text":[["ON-12345","Avocados"]]}},
                {"type":"FOOTER","text":"Talk to you soon!"},
                {"type":"call_permission_request"}
            ]),
        ),
    )
    .await;
    let (_, read) = call(&app, Method::GET, WABA, None).await;
    assert_eq!(
        read["data"][0]["components"][3],
        json!({"type":"call_permission_request"})
    );
    let parameters = json!([
        {"type":"header","parameters":[{"type":"text","text":"ON-1"}]},
        {"type":"body","parameters":[{"type":"text","text":"ON-1"},{"type":"text","text":"Avocados"}]}
    ]);
    assert_eq!(
        send_error(&app, "sample_cpr_template", &parameters).await["code"],
        138_000,
        "a permission request needs calling enabled"
    );
    enable_calling(&app).await;
    let message = delivered(&app, "sample_cpr_template", &parameters).await;
    assert_eq!(
        stored(&app, &message).await["template"]["call_permission_request"],
        true
    );
    // Meta: at most one request in 24 hours, free-form or template.
    let free_form = json!({"messaging_product":"whatsapp","to":"15551230001","type":"interactive","interactive":{
        "type":"call_permission_request","action":{"name":"call_permission_request"},"body":{"text":"Again?"}}});
    let (status, limited) = call(&app, Method::POST, SEND, Some(free_form)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{limited}");
    let reply = json!({"type":"interactive","context":{"message_id":message},
        "interactive":{"type":"call_permission_reply","call_permission_reply":{"response":"accept"}}});
    let (status, value) = call(&app, Method::POST, INBOUND, Some(reply)).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let (_, permission) = call(
        &app,
        Method::GET,
        "/v26.0/1000000000000201/call_permissions?user_wa_id=15551230001",
        None,
    )
    .await;
    assert_eq!(permission["permission"]["status"], "temporary");
}

fn offer(name: &str, category: &str, change: impl Fn(&mut Value)) -> Value {
    // Meta's limited-time offer example, with a text body in place of the image header.
    let mut body = template(
        name,
        category,
        json!([
            {"type":"limited_time_offer","limited_time_offer":{"text":"Expiring offer!","has_expiration":true}},
            {"type":"body","text":"Good news, {{1}}! Use code {{2}} to get 25% off all Caribbean Destination packages!","example":{"body_text":[["Pablo","CARIBE25"]]}},
            {"type":"buttons","buttons":[
                {"type":"copy_code","example":"CARIBE25"},
                {"type":"url","text":"Book now!","url":"https://awesomedestinations.com/offers?code={{1}}","example":["https://awesomedestinations.com/offers?ref=n3mtql"]}
            ]}
        ]),
    );
    change(&mut body);
    body
}

#[tokio::test(start_paused = true)]
async fn limited_time_offers_are_marketing_and_carry_the_expiration() {
    let (app, _, _) = application();
    assert_eq!(
        refused(&app, offer("utility", "UTILITY", |_| {})).await["code"],
        131_009
    );
    for change in [
        (|body: &mut Value| {
            body["components"][0]["limited_time_offer"]["text"] = json!("x".repeat(17));
        }) as fn(&mut Value),
        |body| {
            body["components"]
                .as_array_mut()
                .unwrap()
                .push(json!({"type":"footer","text":"Terms apply"}));
        },
        |body| {
            body["components"][1]["text"] =
                json!(format!("{} {{{{1}}}} {{{{2}}}}", "x".repeat(600)));
        },
        |body| body["components"][2]["buttons"][0]["example"] = json!("x".repeat(16)),
        |body| {
            body["components"]
                .as_array_mut()
                .unwrap()
                .insert(0, json!({"type":"header","format":"TEXT","text":"Hello"}));
        },
    ] {
        assert_eq!(
            refused(&app, offer("refused", "MARKETING", change)).await["code"],
            131_009
        );
    }
    approved(&app, offer("caribbean", "MARKETING", |_| {})).await;
    let send_components = |expiration: Value, code: &str| {
        json!([
            {"type":"limited_time_offer","parameters":[{"type":"limited_time_offer","limited_time_offer":{"expiration_time_ms":expiration}}]},
            {"type":"body","parameters":[{"type":"text","text":"Pablo"},{"type":"text","text":"CARIBE25"}]},
            {"type":"button","sub_type":"copy_code","index":0,"parameters":[{"type":"coupon_code","coupon_code":code}]},
            {"type":"button","sub_type":"url","index":1,"parameters":[{"type":"text","text":"n3mtql"}]}
        ])
    };
    let mut missing = send_components(json!(1_698_562_800_000_i64), "CARIBE25");
    missing.as_array_mut().unwrap().remove(0);
    assert_eq!(
        send_error(&app, "caribbean", &missing).await["code"],
        132_000
    );
    for (expiration, code) in [
        (json!(0), "CARIBE25"),
        (json!(1_698_562_800_000_i64), &"x".repeat(16)),
    ] {
        assert_eq!(
            send_error(&app, "caribbean", &send_components(expiration, code)).await["code"],
            132_012
        );
    }
    let message = delivered(
        &app,
        "caribbean",
        &send_components(json!(1_698_562_800_000_i64), "CARIBE25"),
    )
    .await;
    let sent = stored(&app, &message).await;
    assert_eq!(
        sent["template"]["limited_time_offer"],
        json!({"text":"Expiring offer!","has_expiration":true,"expiration_time_ms":1_698_562_800_000_i64})
    );
    assert_eq!(
        sent["template"]["buttons"][0],
        json!({"type":"copy_code","code":"CARIBE25"})
    );
    approved(&app, template("plain", "MARKETING", json!([body("Hello")]))).await;
    assert_eq!(
        send_error(&app, "plain", &json!([{"type":"limited_time_offer","parameters":[{"type":"limited_time_offer","limited_time_offer":{"expiration_time_ms":1}}]}])).await["code"],
        132_012
    );
}

#[tokio::test(start_paused = true)]
async fn tap_targets_override_text_image_and_headerless_templates() {
    let (app, _, _) = application();
    approved(
        &app,
        template(
            "august_promotion",
            "MARKETING",
            json!([body("Hello Andy...")]),
        ),
    )
    .await;
    let target = |entries: Value| json!([{"type":"tap_target_configuration","parameters":[{"type":"tap_target_configuration","tap_target_configuration":entries}]}]);
    let message = delivered(
        &app,
        "august_promotion",
        &target(json!([{"url":"https://www.luckyshrubs.com/","title":"Offer Details"}])),
    )
    .await;
    assert_eq!(
        stored(&app, &message).await["template"]["tap_target_configuration"],
        json!([{"url":"https://www.luckyshrubs.com/","title":"Offer Details"}])
    );
    for entries in [
        json!([]),
        json!([{"url":"https://www.luckyshrubs.com/"}]),
        json!([{"url":"ftp://luckyshrubs.com","title":"Offer"}]),
        json!([{"url":"https://www.luckyshrubs.com/","title":""}]),
    ] {
        assert_eq!(
            send_error(&app, "august_promotion", &target(entries)).await["code"],
            132_012
        );
    }
    approved(
        &app,
        template(
            "located",
            "MARKETING",
            json!([{"type":"HEADER","format":"LOCATION"},body("Visit us")]),
        ),
    )
    .await;
    let mut components = target(json!([{"url":"https://www.luckyshrubs.com/","title":"Offer"}]));
    components.as_array_mut().unwrap().push(json!({"type":"header","parameters":[{"type":"location","location":{"latitude":1.0,"longitude":2.0,"name":"Shop","address":"Main St"}}]}));
    assert_eq!(
        send_error(&app, "located", &components).await["code"],
        132_012,
        "Meta lists image, text and header-less templates"
    );
}

#[tokio::test(start_paused = true)]
async fn a_free_form_call_button_tap_reports_its_payload() {
    let (app, _, _) = application();
    enable_calling(&app).await;
    let button = json!({"messaging_product":"whatsapp","to":"15551230001","type":"interactive","interactive":{
        "type":"voice_call","body":{"text":"Call us"},
        "action":{"name":"voice_call","parameters":{"display_text":"Call on WhatsApp","ttl_minutes":100,"payload":"payload data"}}}});
    let (status, sent) = call(&app, Method::POST, SEND, Some(button)).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    tick().await;
    let (status, started) = call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/calls",
        Some(json!({"message_id":sent["messages"][0]["id"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    assert_eq!(started["data"]["cta_payload"], "payload data");
    let connect = webhook_values(&app)
        .await
        .into_iter()
        .rev()
        .find(|value| value["calls"][0]["event"] == "connect")
        .unwrap();
    assert_eq!(connect["calls"][0]["cta_payload"], "payload data");
}

#[tokio::test(start_paused = true)]
async fn a_template_flow_survives_a_checkpoint() {
    let (app, state, _) = application();
    flow(&app, "Survey", true).await;
    approved(
        &app,
        flow_template("survey", &json!({"flow_name":"Survey"})),
    )
    .await;
    let message = delivered(&app, "survey", &json!([])).await;
    let file = std::env::temp_dir().join(format!(
        "palomar-template-buttons-{}.json",
        std::process::id()
    ));
    state.save_checkpoint(&file).unwrap();
    let (restored_app, restored, _) = application();
    restored.restore_checkpoint(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    let _ = std::fs::remove_dir(file.with_extension("json.media"));
    let completion = json!({"type":"flow_completion","context":{"message_id":message},"flow_completion":{"steps":[
        {"screen":"DETAILS","form":{"name":"Ana"}},{"screen":"CONFIRM","form":{}}]}});
    let (status, value) = call(&restored_app, Method::POST, INBOUND, Some(completion)).await;
    assert_eq!(status, StatusCode::OK, "{value}");
}
