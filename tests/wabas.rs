//! Account boundaries are exercised through the real Graph/control routers and injected HTTP delivery.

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
    let state = AppState::with_services(
        Config::from_arg_matches(&matches).unwrap(),
        Arc::new(FixedClock),
        Arc::new(Receiver::default()),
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

#[tokio::test]
async fn field_expressions_are_validated_without_fabricating_analytics() {
    let (app, _) = application(&[]);
    for fields in [
        "id,analytics.start(1).country_codes([\"US\",\"IN\"])",
        "id,analytics.start(1",
        "id,analytics.country_codes([\"US\",\"IN\"))",
    ] {
        let query = serde_urlencoded::to_string([("fields", fields)]).unwrap();
        let (status, body) = call(
            &app,
            Method::GET,
            &format!("/v26.0/1000000000000101?{query}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["code"], 100);
        assert!(body.get("analytics").is_none());
    }
    let (status, body) = call(
        &app,
        Method::GET,
        "/v26.0/1000000000000101?fields=id,name",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["id"], "1000000000000101");
    assert!(body["name"].is_string());
    assert_eq!(body.as_object().unwrap().len(), 2);
}

#[derive(Debug, Default)]
struct Receiver {
    posts: std::sync::Mutex<Vec<(String, String)>>,
}
impl palomar::transport::WebhookTransport for Receiver {
    fn execute(
        &self,
        request: palomar::transport::TransportRequest,
    ) -> palomar::transport::TransportFuture {
        let body = if request.method == palomar::transport::Method::Get {
            request
                .url
                .query_pairs()
                .find(|(key, _)| key == "hub.challenge")
                .unwrap()
                .1
                .as_bytes()
                .to_vec()
        } else {
            self.posts
                .lock()
                .unwrap()
                .push((request.url.to_string(), request.body));
            Vec::new()
        };
        Box::pin(async move { Ok(palomar::transport::TransportResponse { status: 200, body }) })
    }
}
const A: &str = "1000000000000101";
const PHONE_A: &str = "1000000000000201";
async fn create(app: &Router, name: &str) -> String {
    let result = call(
        app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":name})),
    )
    .await;
    assert_eq!(result.0, StatusCode::OK, "{result:?}");
    result.1["data"]["id"].as_str().unwrap().into()
}
async fn phone(app: &Router, waba: &str) -> String {
    let result=call(app,Method::POST,"/_palomar/phone_numbers",Some(json!({"waba_id":waba,"display_phone_number":"15550100002","verified_name":"Account B"}))).await;
    assert_eq!(result.0, StatusCode::OK, "{result:?}");
    let id = result.1["data"]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        call(
            app,
            Method::POST,
            &format!("/v26.0/{id}/register"),
            Some(json!({"messaging_product":"whatsapp","pin":"123456"}))
        )
        .await
        .0,
        StatusCode::OK
    );
    id
}
async fn send(app: &Router, phone: &str, body: Value) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        &format!("/v26.0/{phone}/messages"),
        Some(body),
    )
    .await
}
fn text() -> Value {
    json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":"Hello"}})
}
async fn tick() {
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
}
async fn template(app: &Router, waba: &str, body: &str) -> String {
    let result=call(app,Method::POST,&format!("/v26.0/{waba}/message_templates"),Some(json!({"name":"same_name","language":"en_US","category":"UTILITY","components":[{"type":"BODY","text":body}]}))).await;
    assert_eq!(result.0, StatusCode::OK, "{result:?}");
    let id = result.1["id"].as_str().unwrap().to_owned();
    assert_eq!(
        call(
            app,
            Method::POST,
            &format!("/_palomar/templates/{id}/review"),
            Some(json!({"status":"APPROVED"}))
        )
        .await
        .0,
        StatusCode::OK
    );
    id
}

#[tokio::test]
async fn accounts_keep_seed_compatibility_validate_owners_and_do_not_cascade_deletion() {
    let (app, _) = application(&[]);
    let b = create(&app, "Account B").await;
    assert_ne!(b, A);
    assert_eq!(
        call(&app, Method::GET, &format!("/v26.0/{b}"), None)
            .await
            .1,
        json!({"id":b,"name":"Account B"})
    );
    assert_eq!(
        call(
            &app,
            Method::GET,
            "/v26.0/1000000000000000/owned_whatsapp_business_accounts",
            None
        )
        .await
        .1["data"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    for body in [
        json!({"name":" "}),
        json!({"name":"x".repeat(101)}),
        json!({"name":"Unknown","business_id":"missing"}),
        json!({"name":"Wrong","id":A}),
    ] {
        assert_eq!(
            call(&app, Method::POST, "/_palomar/wabas", Some(body))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    let id = phone(&app, &b).await;
    let numbers = call(
        &app,
        Method::GET,
        &format!("/v26.0/{b}/phone_numbers"),
        None,
    )
    .await
    .1;
    assert_eq!(numbers["data"].as_array().unwrap().len(), 1);
    assert_eq!(numbers["data"][0]["id"], id);
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("/v26.0/{A}/phone_numbers"),
            None
        )
        .await
        .1["data"][0]["id"],
        PHONE_A
    );
    assert_eq!(
        call(&app, Method::DELETE, &format!("/_palomar/wabas/{b}"), None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &app,
            Method::PATCH,
            &format!("/_palomar/wabas/{b}"),
            Some(json!({"name":"Renamed"}))
        )
        .await
        .1["data"]["name"],
        "Renamed"
    );
    assert_eq!(
        call(
            &app,
            Method::PATCH,
            &format!("/_palomar/wabas/{b}"),
            Some(json!({"name":"Moved","business_id":"other"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(start_paused = true)]
async fn templates_with_identical_names_are_resolved_listed_and_deleted_within_their_owner() {
    let (app, _) = application(&["--no-auto-review-templates"]);
    let b = create(&app, "B").await;
    let phone_b = phone(&app, &b).await;
    let alpha = template(&app, A, "Alpha").await;
    let beta = template(&app, &b, "Beta").await;
    assert_ne!(alpha, beta);
    let all = call(
        &app,
        Method::GET,
        &format!("/v26.0/{A}/message_templates"),
        None,
    )
    .await
    .1;
    assert_eq!(all["data"].as_array().unwrap().len(), 1);
    assert_eq!(all["data"][0]["id"], alpha);
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("/v26.0/{A}/message_templates"),
            Some(json!({"name":"same_name","hsm_id":beta}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    for (phone, body, id) in [(PHONE_A, "Alpha", alpha), (phone_b.as_str(), "Beta", beta)] {
        let input = json!({"messaging_product":"whatsapp","to":"15551230001","type":"template","template":{"name":"same_name","language":{"code":"en_US"}}});
        assert_eq!(send(&app, phone, input).await.0, StatusCode::OK);
        tick().await;
        tick().await;
        let state = call(&app, Method::GET, "/_palomar/state", None).await.1;
        let message = state["data"]["messages"]
            .as_array()
            .unwrap()
            .last()
            .unwrap();
        assert_eq!(message["body"], body);
        assert_eq!(message["template"]["id"], id);
        assert_eq!(message["waba_id"], if phone == PHONE_A { A } else { &b });
    }
    let capture = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
    let body: Value = serde_json::from_str(
        capture["data"].as_array().unwrap().last().unwrap()["body"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(body["entry"][0]["id"], b);
}

#[tokio::test(start_paused = true)]
async fn callback_routing_activation_and_template_capture_owners_are_independent() {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--no-auto-review-templates"]);
    let receiver = Arc::new(Receiver::default());
    let state = AppState::with_services(
        Config::from_arg_matches(&matches).unwrap(),
        Arc::new(FixedClock),
        receiver.clone(),
    );
    let app = router(state);
    let b = create(&app, "B").await;
    let phone_b = phone(&app, &b).await;
    for (scope, waba, url) in [
        ("app", A, "https://app.test/cb"),
        ("waba", b.as_str(), "https://b.test/cb"),
    ] {
        assert_eq!(call(&app,Method::PUT,"/_palomar/webhook",Some(json!({"scope":scope,"waba_id":waba,"callback_url":url,"verify_token":"fixture","fields":["messages","message_template_status_update"]}))).await.0,StatusCode::OK);
    }
    assert_eq!(call(&app,Method::PUT,"/_palomar/webhook",Some(json!({"scope":"phone","waba_id":b,"phone_number_id":phone_b,"callback_url":"https://phone-b.test/cb","verify_token":"fixture","fields":["messages","message_template_status_update"]}))).await.0,StatusCode::OK);
    for phone in [PHONE_A, phone_b.as_str()] {
        assert_eq!(
            call(
                &app,
                Method::POST,
                "/_palomar/sessions/15551230001/messages",
                Some(json!({"phone_number_id":phone,"text":{"body":"Incoming"}}))
            )
            .await
            .0,
            StatusCode::OK
        );
        tokio::task::yield_now().await;
    }
    template(&app, &b, "Beta").await;
    tokio::task::yield_now().await;
    let posts = receiver.posts.lock().unwrap().clone();
    assert_eq!(posts.len(), 3);
    assert_eq!(posts[0].0, "https://app.test/cb");
    assert_eq!(posts[1].0, "https://phone-b.test/cb");
    // Template webhooks ignore WABA overrides and always use the app callback.
    assert_eq!(posts[2].0, "https://app.test/cb");
    for (index, (_, body)) in posts.iter().enumerate() {
        let body: Value = serde_json::from_str(body).unwrap();
        assert_eq!(body["entry"][0]["id"], if index == 0 { A } else { &b });
    }
    call(
        &app,
        Method::DELETE,
        &format!("/v26.0/{b}/subscribed_apps"),
        None,
    )
    .await;
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("/v26.0/{A}/subscribed_apps"),
            None
        )
        .await
        .1["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"phone_number_id":phone_b,"text":{"body":"Not subscribed"}})),
    )
    .await;
    tokio::task::yield_now().await;
    assert_eq!(receiver.posts.lock().unwrap().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn scoped_faults_and_request_attribution_do_not_leak_to_another_waba() {
    let (app, _) = application(&[]);
    let b = create(&app, "B").await;
    let phone_b = phone(&app, &b).await;
    let rule = call(
        &app,
        Method::POST,
        "/_palomar/faults",
        Some(json!({"waba_id":A,"code":131_049,"message_type":"text","mode":"sync"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(send(&app, &phone_b, text()).await.0, StatusCode::OK);
    tick().await;
    tick().await;
    assert_eq!(
        send(&app, PHONE_A, text()).await.1["error"]["code"],
        131_049
    );
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("/_palomar/faults/{rule}?waba_id={b}"),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let logs = call(&app, Method::GET, "/_palomar/requests", None).await.1;
    assert!(
        logs["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|log| log["waba_id"] == b && log["route"] == "/{version}/{id}/{edge}")
    );
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("/_palomar/faults?waba_id={b}"),
            None
        )
        .await
        .1["removed"],
        0
    );
    assert_eq!(
        call(&app, Method::GET, "/_palomar/faults", None).await.1["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn only_empty_nondefault_accounts_can_be_deleted() {
    let (app, _) = application(&[]);
    let empty = create(&app, "Empty").await;
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("/_palomar/wabas/{empty}"),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::DELETE, &format!("/_palomar/wabas/{A}"), None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(start_paused = true)]
async fn cross_waba_replies_and_media_are_rejected_before_accepted_messages_change() {
    let (app, _) = application(&[]);
    let b = create(&app, "B").await;
    let phone_b = phone(&app, &b).await;
    let inbound = call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"phone_number_id":phone_b,"text":{"body":"Beta message"}})),
    )
    .await
    .1;
    let id = inbound["data"]["id"].as_str().unwrap();
    let mut reply = text();
    reply["context"] = json!({"message_id":id});
    assert_eq!(send(&app, PHONE_A, reply).await.0, StatusCode::BAD_REQUEST);
    let reaction = json!({"messaging_product":"whatsapp","to":"15551230001","type":"reaction","reaction":{"message_id":id,"emoji":"👍"}});
    assert_eq!(send(&app, PHONE_A, reaction).await.0, StatusCode::OK);
    tick().await;
    let mut body=String::from("--file\r\nContent-Disposition: form-data; name=\"messaging_product\"\r\n\r\nwhatsapp\r\n--file\r\nContent-Disposition: form-data; name=\"file\"; filename=\"beta.txt\"\r\nContent-Type: text/plain\r\n\r\n").into_bytes();
    body.extend_from_slice(b"Beta media\r\n--file--\r\n");
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .method(Method::POST)
                .uri(format!("/v26.0/{phone_b}/media"))
                .header("authorization", "Bearer EMULATOR_TOKEN")
                .header("content-type", "multipart/form-data; boundary=file")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let media: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let payload = json!({"messaging_product":"whatsapp","to":"15551230001","type":"document","document":{"id":media["id"]}});
    assert_eq!(
        send(&app, PHONE_A, payload).await.0,
        StatusCode::BAD_REQUEST
    );
    let history = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1;
    assert_eq!(history["data"].as_array().unwrap().len(), 2);
    assert_eq!(history["data"][1]["error"]["code"], 131_009);
    let mut mismatch = json!({"scope":"phone","waba_id":A,"phone_number_id":phone_b,"callback_url":"https://wrong.test/cb","verify_token":"fixture"});
    assert_eq!(
        call(
            &app,
            Method::PUT,
            "/_palomar/webhook",
            Some(mismatch.clone())
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    mismatch["waba_id"] = json!(b);
    assert_eq!(
        call(&app, Method::PUT, "/_palomar/webhook", Some(mismatch))
            .await
            .0,
        StatusCode::OK
    );
}

async fn business(app: &Router, name: &str) -> String {
    let result = call(
        app,
        Method::POST,
        "/_palomar/businesses",
        Some(json!({"name":name})),
    )
    .await;
    assert_eq!(result.0, StatusCode::OK, "{result:?}");
    result.1["data"]["id"].as_str().unwrap().into()
}

#[tokio::test]
async fn business_ownership_edges_and_safe_deletion_preserve_other_owners() {
    let (app, _) = application(&[]);
    let owner = business(&app, "  Second business  ").await;
    let b = call(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Emulator Business","business_id":owner})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        call(&app, Method::GET, &format!("/v26.0/{owner}"), None)
            .await
            .1,
        json!({"id":owner,"name":"Second business"})
    );
    for (id, expected) in [("1000000000000000", A), (owner.as_str(), b.as_str())] {
        let list = call(
            &app,
            Method::GET,
            &format!("/v26.0/{id}/owned_whatsapp_business_accounts"),
            None,
        )
        .await
        .1;
        assert_eq!(list["data"].as_array().unwrap().len(), 1);
        assert_eq!(list["data"][0]["id"], expected);
    }
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("/_palomar/businesses/{owner}"),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &app,
            Method::PATCH,
            &format!("/_palomar/businesses/{owner}"),
            Some(json!({"name":"Renamed"}))
        )
        .await
        .1["data"]["name"],
        "Renamed"
    );
    assert_eq!(
        call(&app, Method::DELETE, &format!("/_palomar/wabas/{b}"), None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("/_palomar/businesses/{owner}"),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::GET, "/_palomar/businesses", None)
            .await
            .1["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let logs = call(&app, Method::GET, "/_palomar/requests", None).await.1;
    assert!(
        logs["data"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|log| log["route"]
                .as_str()
                .unwrap()
                .starts_with("/_palomar/businesses"))
            .all(|log| log["waba_id"].is_null())
    );
}

#[tokio::test]
async fn business_validation_capacity_and_reset_use_one_instance_budget() {
    let (app, _) = application(&[]);
    for body in [
        json!({"name":" "}),
        json!({"name":"a\nb"}),
        json!({"name":"x".repeat(101)}),
        json!({"name":"Valid","id":"forged"}),
    ] {
        assert_eq!(
            call(&app, Method::POST, "/_palomar/businesses", Some(body))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            "/_palomar/businesses/1000000000000000",
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &app,
            Method::PATCH,
            "/_palomar/businesses/1000000000000000",
            Some(json!({"name":"Other","id":"forged"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    for _ in 0..1023 {
        business(&app, "Same name allowed").await;
    }
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/_palomar/businesses",
            Some(json!({"name":"Full"}))
        )
        .await
        .0,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        call(&app, Method::POST, "/_palomar/reset", None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::GET, "/_palomar/businesses", None)
            .await
            .1["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    business(&app, "Capacity freed after reset").await;
}
