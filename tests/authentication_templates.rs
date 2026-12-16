//! Copy-code authentication templates follow Meta's creation, send, upsert and preview examples.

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
/// Meta's copy code example request.
fn copy_code(name: &str, language: &str) -> Value {
    json!({
        "name": name,
        "language": language,
        "category": "authentication",
        "message_send_ttl_seconds": 60,
        "components": [
            {"type":"body","add_security_recommendation":true},
            {"type":"footer","code_expiration_minutes":5},
            {"type":"buttons","buttons":[{"type":"otp","otp_type":"copy_code","text":"Copy Code"}]}
        ]
    })
}
async fn approved(app: &Router, body: Value) -> String {
    let (status, created) = call(app, Method::POST, WABA, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap().to_owned();
    review(app, &id, "APPROVED").await;
    id
}
/// Meta's send example: the code as the body parameter and the url button parameter.
fn otp(name: &str, language: &str, code: &str) -> Value {
    send(
        name,
        language,
        json!([
            component("body", &[code]),
            {"type":"button","sub_type":"url","index":"0","parameters":[{"type":"text","text":code}]}
        ]),
    )
}

#[tokio::test]
async fn copy_code_templates_are_created_pending_and_read_back_with_a_url_button() {
    let (app, _) = application(&[]);
    let (status, created) = call(
        &app,
        Method::POST,
        WABA,
        Some(copy_code("authentication_code_copy_code_button", "en_US")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(created["status"], "PENDING");
    assert_eq!(created["category"], "AUTHENTICATION");
    let id = created["id"].as_str().unwrap();
    let read = call(&app, Method::GET, &format!("/v26.0/{id}"), None)
        .await
        .1;
    assert_eq!(
        read["components"],
        json!([
            {"type":"BODY","add_security_recommendation":true},
            {"type":"FOOTER","code_expiration_minutes":5},
            {"type":"BUTTONS","buttons":[{"type":"URL","text":"Copy Code"}]}
        ])
    );
    assert_eq!(read["message_send_ttl_seconds"], 60);
    assert!(read.get("authentication").is_none(), "{read}");

    // Without a label, the localized default; without a footer, none.
    let (_, created) = call(
        &app,
        Method::POST,
        WABA,
        Some(json!({"name":"plain_code","language":"es_ES","category":"AUTHENTICATION","components":[{"type":"BODY"},{"type":"BUTTONS","buttons":[{"type":"OTP","otp_type":"COPY_CODE"}]}]})),
    )
    .await;
    let read = call(
        &app,
        Method::GET,
        &format!("/v26.0/{}", created["id"].as_str().unwrap()),
        None,
    )
    .await
    .1;
    assert_eq!(
        read["components"],
        json!([
            {"type":"BODY","add_security_recommendation":false},
            {"type":"BUTTONS","buttons":[{"type":"URL","text":"Copiar código"}]}
        ])
    );
}

#[tokio::test]
async fn invalid_authentication_components_are_refused_before_storing() {
    let (app, _) = application(&[]);
    let button = |extra: Value| {
        let mut button = json!({"type":"OTP","otp_type":"COPY_CODE"});
        button
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!([{"type":"BODY"},{"type":"BUTTONS","buttons":[button]}])
    };
    let cases = [
        (
            json!([{"type":"BODY"},{"type":"FOOTER","code_expiration_minutes":0},{"type":"BUTTONS","buttons":[{"type":"OTP","otp_type":"COPY_CODE"}]}]),
            100,
        ),
        (
            json!([{"type":"BODY"},{"type":"FOOTER","code_expiration_minutes":91},{"type":"BUTTONS","buttons":[{"type":"OTP","otp_type":"COPY_CODE"}]}]),
            100,
        ),
        (button(json!({"text":"x".repeat(26)})), 100),
        (button(json!({"autofill_text":"Autofill"})), 100),
        (
            json!([{"type":"BODY","text":"Your code is {{1}}"},{"type":"BUTTONS","buttons":[{"type":"OTP","otp_type":"COPY_CODE"}]}]),
            100,
        ),
        (json!([{"type":"BODY"}]), 100),
        (
            json!([{"type":"BODY"},{"type":"BUTTONS","buttons":[{"type":"OTP","otp_type":"MAGIC"}]}]),
            100,
        ),
        (
            json!([{"type":"BODY"},{"type":"BUTTONS","buttons":[{"type":"OTP","otp_type":"ONE_TAP","supported_apps":[{"package_name":"com.example.luckyshrub","signature_hash":"K8a/AINcGX7"}]}]}]),
            131_009,
        ),
        (
            json!([{"type":"BODY"},{"type":"BUTTONS","buttons":[{"type":"OTP","otp_type":"ZERO_TAP"}]}]),
            131_009,
        ),
    ];
    for (components, code) in cases {
        let (status, error) = call(
            &app,
            Method::POST,
            WABA,
            Some(json!({"name":"bad_code","language":"en_US","category":"AUTHENTICATION","components":components})),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{components}: {error}");
        assert_eq!(error["error"]["code"], code, "{components}: {error}");
    }
    for (ttl, ok) in [
        (29_i64, false),
        (30, true),
        (900, true),
        (901, false),
        (-1, true),
    ] {
        let mut body = copy_code(&format!("ttl_{}", ttl.unsigned_abs()), "en_US");
        body["message_send_ttl_seconds"] = json!(ttl);
        let status = call(&app, Method::POST, WABA, Some(body)).await.0;
        assert_eq!(status == StatusCode::OK, ok, "{ttl}");
    }
    let listed = call(&app, Method::GET, &format!("{WABA}?name=bad_code"), None)
        .await
        .1;
    assert_eq!(listed["data"], json!([]));
}

#[tokio::test(start_paused = true)]
async fn sending_renders_metas_preset_text_and_the_did_not_request_button() {
    let (app, _) = application(&[]);
    approved(&app, copy_code("verification_code", "en_US")).await;
    approved(&app, {
        let mut body = copy_code("verification_code", "es_ES");
        body["components"][2]["buttons"][0]
            .as_object_mut()
            .unwrap()
            .remove("text");
        body
    })
    .await;
    let (status, accepted) = call(
        &app,
        Method::POST,
        PHONE,
        Some(otp("verification_code", "en_US", "J$FpnYnP")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    let message_id = accepted["messages"][0]["id"].as_str().unwrap().to_owned();
    let stored = messages(&app).await;
    assert_eq!(
        stored[0]["body"],
        "*J$FpnYnP* is your verification code. For your security, do not share this code."
    );
    assert_eq!(
        stored[0]["template"]["footer"],
        "This code expires in 5 minutes."
    );
    assert_eq!(stored[0]["template"]["category"], "AUTHENTICATION");
    assert_eq!(
        stored[0]["template"]["buttons"],
        json!([
            {"type":"otp","text":"Copy Code","code":"J$FpnYnP"},
            {"type":"quick_reply","text":"I didn't request a code","payload":"DID_NOT_REQUEST_CODE"}
        ])
    );
    call(
        &app,
        Method::POST,
        PHONE,
        Some(otp("verification_code", "es_ES", "4821")),
    )
    .await;
    let stored = messages(&app).await;
    let spanish = stored
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["template"]["language"] == "es_ES")
        .unwrap();
    assert_eq!(
        spanish["body"],
        "Tu código de verificación es *4821*. Por tu seguridad, no lo compartas."
    );
    assert_eq!(
        spanish["template"]["footer"],
        "Este código caduca en 5 minutos."
    );
    assert_eq!(spanish["template"]["buttons"][0]["text"], "Copiar código");

    // Meta's "I didn't request a code" webhook.
    tick(100).await;
    tick(100).await;
    let (status, reply) = call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"phone_number_id":"1000000000000201","type":"button","button":{"payload":"DID_NOT_REQUEST_CODE","text":"I didn't request a code"},"context":{"message_id":message_id}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    let last = webhook_values(&app).await.pop().unwrap();
    assert_eq!(last["messages"][0]["type"], "button");
    assert_eq!(
        last["messages"][0]["button"],
        json!({"payload":"DID_NOT_REQUEST_CODE","text":"I didn't request a code"})
    );
    assert_eq!(last["messages"][0]["context"]["id"], message_id);
}

#[tokio::test]
async fn authentication_sends_need_the_code_twice_and_a_phone_number() {
    let (app, _) = application(&[]);
    approved(&app, copy_code("verification_code", "en_US")).await;
    let url = |code: &str| json!({"type":"button","sub_type":"url","index":0,"parameters":[{"type":"text","text":code}]});
    let cases = [
        (json!([component("body", &["123456"])]), 132_000),
        (json!([url("123456")]), 132_000),
        (
            json!([component("body", &["123456"]), url("654321")]),
            132_012,
        ),
        (
            json!([
                component("body", &["1234567890123456"]),
                url("1234567890123456")
            ]),
            132_012,
        ),
        (json!([component("body", &["1", "2"]), url("1")]), 132_012),
        (
            json!([
                component("header", &["x"]),
                component("body", &["1"]),
                url("1")
            ]),
            132_012,
        ),
    ];
    for (components, code) in cases {
        let (status, error) = call(
            &app,
            Method::POST,
            PHONE,
            Some(send("verification_code", "en_US", components.clone())),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{components}: {error}");
        assert_eq!(error["error"]["code"], code, "{components}: {error}");
    }
    let mut to_user = otp("verification_code", "en_US", "123456");
    to_user.as_object_mut().unwrap().remove("to");
    to_user["recipient"] = json!("US.01002758161833993199");
    let (status, error) = call(&app, Method::POST, PHONE, Some(to_user)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"]["code"], 131_062);
    assert_eq!(
        error["error"]["error_data"]["details"],
        "Business-scoped User ID (BSUID) recipients are not supported for this message."
    );
    assert_eq!(messages(&app).await, json!([]));
}

#[tokio::test]
async fn bulk_upsert_creates_or_updates_one_approved_template_per_language() {
    let (app, _) = application(&[]);
    let existing = approved(
        &app,
        copy_code("authentication_code_copy_code_button", "en_US"),
    )
    .await;
    let upsert = "/v26.0/1000000000000101/upsert_message_templates";
    let body = json!({
        "name":"authentication_code_copy_code_button",
        "languages":["en_US","es_ES","fr"],
        "category":"AUTHENTICATION",
        "components":[
            {"type":"BODY","add_security_recommendation":true},
            {"type":"FOOTER","code_expiration_minutes":10},
            {"type":"BUTTONS","buttons":[{"type":"OTP","otp_type":"COPY_CODE"}]}
        ]
    });
    let before = webhook_values(&app).await.len();
    let (status, answer) = call(&app, Method::POST, upsert, Some(body.clone())).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let data = answer["data"].as_array().unwrap();
    assert_eq!(data.len(), 3);
    assert_eq!(
        data[0],
        json!({"id":existing,"status":"APPROVED","language":"en_US"})
    );
    assert_eq!(data[1]["language"], "es_ES");
    assert_eq!(data[2]["language"], "fr");
    assert!(data.iter().all(|entry| entry["status"] == "APPROVED"));
    let updated = call(&app, Method::GET, &format!("/v26.0/{existing}"), None)
        .await
        .1;
    assert_eq!(updated["components"][1]["code_expiration_minutes"], 10);
    assert_eq!(updated["components"][2]["buttons"][0]["text"], "Copy code");
    let french = call(
        &app,
        Method::GET,
        &format!("/v26.0/{}", data[2]["id"].as_str().unwrap()),
        None,
    )
    .await
    .1;
    assert_eq!(french["status"], "APPROVED");
    let events = webhook_values(&app).await;
    assert_eq!(events.len(), before + 3);
    assert!(
        events[before..]
            .iter()
            .all(|value| value["event"] == "APPROVED")
    );

    let count = call(&app, Method::GET, WABA, None).await.1["data"]
        .as_array()
        .unwrap()
        .len();
    call(
        &app,
        Method::POST,
        WABA,
        Some(json!({"name":"taken","language":"de","category":"UTILITY","components":[{"type":"BODY","text":"Hello"}]})),
    )
    .await;
    let refusals = [
        json!({"language":"en_US"}),
        json!({"category":"UTILITY"}),
        json!({"languages":[]}),
        json!({"languages":["english"]}),
        json!({"components":[{"type":"BODY"},{"type":"BUTTONS","buttons":[{"type":"OTP","otp_type":"COPY_CODE","text":"Copy"}]}]}),
        json!({"name":"taken","languages":["it","de"]}),
    ];
    for change in refusals {
        let mut request = body.clone();
        request
            .as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        let (status, error) = call(&app, Method::POST, upsert, Some(request)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{change}: {error}");
        assert_eq!(error["error"]["code"], 100, "{change}: {error}");
    }
    let after = call(&app, Method::GET, WABA, None).await.1["data"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(after, count + 1, "only the utility template was added");
}

#[tokio::test]
async fn previews_return_metas_preset_text_for_en_us_and_es_es() {
    let (app, _) = application(&[]);
    let previews = "/v26.0/1000000000000101/message_template_previews";
    let (status, example) = call(
        &app,
        Method::GET,
        &format!("{previews}?category=AUTHENTICATION&languages=en_US,es_ES&add_security_recommendation=true&code_expiration_minutes=10&button_types=OTP"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{example}");
    assert_eq!(
        example,
        json!({"data":[
            {"body":"*{{1}}* is your verification code. For your security, do not share this code.","buttons":[{"autofill_text":"Autofill","text":"Copy code"}],"footer":"This code expires in 10 minutes.","language":"en_US"},
            {"body":"Tu código de verificación es *{{1}}*. Por tu seguridad, no lo compartas.","buttons":[{"autofill_text":"Autocompletar","text":"Copiar código"}],"footer":"Este código caduca en 10 minutos.","language":"es_ES"}
        ]})
    );
    let plain = call(
        &app,
        Method::GET,
        &format!("{previews}?category=AUTHENTICATION"),
        None,
    )
    .await
    .1;
    assert_eq!(
        plain["data"][0],
        json!({"body":"*{{1}}* is your verification code.","language":"en_US"})
    );
    assert_eq!(plain["data"].as_array().unwrap().len(), 2);
    let spanish = call(
        &app,
        Method::GET,
        &format!("{previews}?category=AUTHENTICATION&language=es_ES&button_types=OTP"),
        None,
    )
    .await
    .1;
    assert_eq!(spanish["data"].as_array().unwrap().len(), 1);
    assert_eq!(spanish["data"][0]["language"], "es_ES");
    for query in [
        "category=UTILITY",
        "",
        "category=AUTHENTICATION&code_expiration_minutes=0",
        "category=AUTHENTICATION&code_expiration_minutes=91",
        "category=AUTHENTICATION&button_types=QUICK_REPLY",
    ] {
        let (status, error) = call(&app, Method::GET, &format!("{previews}?{query}"), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}: {error}");
    }
}

#[tokio::test]
async fn authentication_templates_survive_a_checkpoint() {
    let (app, state) = application(&[]);
    let id = approved(&app, copy_code("kept_code", "en_US")).await;
    let file = std::env::temp_dir().join(format!(
        "palomar-auth-templates-{}.json",
        std::process::id()
    ));
    state.save_checkpoint(&file).unwrap();
    let (_, restored) = application(&[]);
    restored.restore_checkpoint(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    let _ = std::fs::remove_dir(file.with_extension("json.media"));
    let read = call(
        &router(restored),
        Method::GET,
        &format!("/v26.0/{id}"),
        None,
    )
    .await
    .1;
    assert_eq!(
        read["components"][2]["buttons"][0],
        json!({"type":"URL","text":"Copy Code"})
    );
}
