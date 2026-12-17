//! Flow reads derive owner, app, preview and health from real state, and Flow lifecycle
//! changes send `flows` status webhooks, following Meta's Flows API and Flows webhooks
//! guides.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use tower::ServiceExt;

const WABA: &str = "1000000000000101";
const COLLECTION: &str = "/v26.0/1000000000000101/flows";
const START: u64 = 1_800_000_000;

#[derive(Debug)]
struct Time(AtomicU64);
impl Clock for Time {
    fn now_seconds(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

fn application() -> (Router, Arc<Time>) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let time = Arc::new(Time(AtomicU64::new(START)));
    let state = AppState::with_clock(Config::from_arg_matches(&matches).unwrap(), time.clone());
    (router(state), time)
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
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn get(app: &Router, path: &str) -> Value {
    let (status, body) = call(app, Method::GET, path, None).await;
    assert_eq!(status, StatusCode::OK, "{path}: {body}");
    body
}

fn definition() -> String {
    json!({"version":"7.3","screens":[{"id":"WELCOME","terminal":true,"layout":{"type":"SingleColumnLayout","children":[
        {"type":"TextBody","text":"Welcome"},
        {"type":"Footer","label":"Done","on-click-action":{"name":"complete","payload":{}}}]}}]})
    .to_string()
}

async fn create(app: &Router, name: &str, extra: Value) -> String {
    let mut body = json!({"name": name, "categories": ["SURVEY"]});
    body.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let (status, value) = call(app, Method::POST, COLLECTION, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value["id"].as_str().unwrap().into()
}

/// The `flows` changes captured so far, oldest first.
async fn flow_events(app: &Router) -> Vec<Value> {
    let hooks = get(app, "/_palomar/webhooks").await["data"].clone();
    let mut events: Vec<Value> = hooks
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|hook| {
            let body: Value = serde_json::from_str(hook["body"].as_str().unwrap()).unwrap();
            let change = &body["entry"][0]["changes"][0];
            (change["field"] == "flows").then(|| {
                assert_eq!(body["object"], "whatsapp_business_account");
                assert_eq!(body["entry"][0]["id"], WABA);
                assert!(body["entry"][0]["time"].is_u64());
                (
                    hook["timestamp"].as_str().unwrap().to_owned(),
                    hook["id"].as_str().unwrap().to_owned(),
                    change["value"].clone(),
                )
            })
        })
        .map(|(_, id, value)| json!({"id": id, "value": value}))
        .collect();
    events.sort_by(|left, right| left["id"].as_str().cmp(&right["id"].as_str()));
    events
        .into_iter()
        .map(|event| event["value"].clone())
        .collect()
}

#[tokio::test]
async fn reads_name_the_owning_account_and_the_app() {
    let (app, _) = application();
    let id = create(&app, "Survey", json!({})).await;
    let read = get(
        &app,
        &format!("/v26.0/{id}?fields=whatsapp_business_account,application"),
    )
    .await;
    assert_eq!(
        read,
        json!({"id": id, "whatsapp_business_account": {"id": WABA, "name": "Emulator Business", "timezone_id": "1"},
            "application": {"id": get(&app, "/v26.0/app").await["id"], "name": "Palomar", "link": "http://127.0.0.1:4590/portal"}})
    );
    let listed = get(
        &app,
        &format!("{COLLECTION}?fields=name,whatsapp_business_account"),
    )
    .await;
    assert_eq!(listed["data"][0]["whatsapp_business_account"]["id"], WABA);
    let listed = get(
        &app,
        &format!("{COLLECTION}?fields=preview,health_status.phone_number(1000000000000201)"),
    )
    .await;
    assert!(listed["data"][0]["preview"]["preview_url"].is_string());
    assert_eq!(
        listed["data"][0]["health_status"]["entities"][1]["id"],
        "1000000000000201"
    );
    assert!(
        get(&app, &format!("/v26.0/{id}"))
            .await
            .get("application")
            .is_none()
    );
}

#[tokio::test]
async fn a_preview_link_opens_the_flow_until_it_expires_or_is_invalidated() {
    let (app, time) = application();
    let id = create(&app, "Survey", json!({"flow_json": definition()})).await;
    let preview = get(&app, &format!("/v26.0/{id}?fields=preview")).await["preview"].clone();
    assert_eq!(preview["expires_at"], "2027-02-14T08:00:00+0000");
    let url: reqwest::Url = preview["preview_url"].as_str().unwrap().parse().unwrap();
    assert_eq!(url.path(), format!("/portal/flows/{id}/preview"));
    let token = url
        .query_pairs()
        .find(|(key, _)| key == "token")
        .unwrap()
        .1
        .into_owned();
    assert_eq!(token.len(), 32);
    // The link is stable while valid.
    assert_eq!(
        get(&app, &format!("/v26.0/{id}?fields=preview")).await["preview"],
        preview
    );

    let opened = get(&app, &format!("/_palomar/flows/{id}/preview?token={token}")).await;
    assert_eq!(
        opened,
        json!({"id": id, "name": "Survey", "asset": definition(), "expires_at": START + 30 * 86_400})
    );
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/_palomar/flows/{id}/preview?token=0123"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // invalidate(true) issues a new link and the old one stops working.
    let fresh = get(
        &app,
        &format!("/v26.0/{id}?fields=preview.invalidate(true)"),
    )
    .await["preview"]
        .clone();
    assert_ne!(fresh["preview_url"], preview["preview_url"]);
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/_palomar/flows/{id}/preview?token={token}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        get(
            &app,
            &format!("/v26.0/{id}?fields=preview.invalidate(false)")
        )
        .await["preview"],
        fresh
    );

    // An expired link stops working, and the next read issues a new one.
    let url: reqwest::Url = fresh["preview_url"].as_str().unwrap().parse().unwrap();
    let token = url
        .query_pairs()
        .find(|(key, _)| key == "token")
        .unwrap()
        .1
        .into_owned();
    time.0.store(START + 30 * 86_400, Ordering::SeqCst);
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/_palomar/flows/{id}/preview?token={token}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let renewed = get(&app, &format!("/v26.0/{id}?fields=preview")).await["preview"].clone();
    assert_ne!(renewed["preview_url"], fresh["preview_url"]);
    assert_eq!(renewed["expires_at"], "2027-03-16T08:00:00+0000");
}

#[tokio::test]
async fn health_follows_publishing_checks_and_the_flow_status() {
    let (app, _) = application();
    let draft = create(&app, "Empty", json!({})).await;
    let health =
        get(&app, &format!("/v26.0/{draft}?fields=health_status")).await["health_status"].clone();
    assert_eq!(health["can_send_message"], "BLOCKED");
    let entities = health["entities"].as_array().unwrap();
    assert_eq!(
        entities[0],
        json!({"entity_type": "FLOW", "id": draft, "can_send_message": "BLOCKED", "errors": [{
            "error_code": 131_000,
            "error_description": "You need to verify that the Flow has a valid Flow JSON before publishing.",
            "possible_solution": "/documentation/business-messaging/whatsapp/flows/guides/healthmonitoring#publishing-checks"}]})
    );
    let kinds: Vec<_> = entities
        .iter()
        .map(|entity| entity["entity_type"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["FLOW", "WABA", "BUSINESS", "APP"]);

    // A draft that passes the checks can be sent in draft mode.
    let ready = create(&app, "Ready", json!({"flow_json": definition()})).await;
    let health =
        get(&app, &format!("/v26.0/{ready}?fields=health_status")).await["health_status"].clone();
    assert_eq!(health["can_send_message"], "AVAILABLE");

    let published = create(
        &app,
        "Live",
        json!({"flow_json": definition(), "publish": true}),
    )
    .await;
    let path = format!("/v26.0/{published}?fields=health_status.phone_number(1000000000000201)");
    let health = get(&app, &path).await["health_status"].clone();
    assert_eq!(health["can_send_message"], "AVAILABLE");
    let kinds: Vec<_> = health["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| entity["entity_type"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(kinds, ["FLOW", "PHONE_NUMBER", "WABA", "BUSINESS", "APP"]);

    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v26.0/{published}/deprecate"),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    let health =
        get(&app, &format!("/v26.0/{published}?fields=health_status")).await["health_status"]
            .clone();
    assert_eq!(health["entities"][0]["can_send_message"], "BLOCKED");
    assert_eq!(
        health["entities"][0]["errors"][0]["error_description"],
        "The Flow is deprecated, so it can no longer be sent or opened."
    );

    let (status, body) = call(
        &app,
        Method::GET,
        &format!("/v26.0/{draft}?fields=health_status.phone_number(999)"),
        None,
    )
    .await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::BAD_REQUEST, &json!(100))
    );
}

#[tokio::test]
async fn lifecycle_changes_send_flow_status_webhooks() {
    let (app, _) = application();
    let id = create(&app, "Webhook", json!({})).await;
    assert_eq!(
        flow_events(&app).await,
        [
            json!({"event": "FLOW_STATUS_CHANGE", "message": "Flow Webhook has been created with DRAFT status",
            "flow_id": id, "new_status": "DRAFT"})
        ]
    );
    // A refused publish sends nothing.
    assert_eq!(
        call(&app, Method::POST, &format!("/v26.0/{id}/publish"), None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(flow_events(&app).await.len(), 1);

    let live = create(
        &app,
        "Live",
        json!({"flow_json": definition(), "publish": true}),
    )
    .await;
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v26.0/{live}/deprecate"),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::DELETE, &format!("/v26.0/{id}"), None)
            .await
            .0,
        StatusCode::OK
    );
    let events = flow_events(&app).await;
    assert_eq!(
        events[1..],
        [
            json!({"event": "FLOW_STATUS_CHANGE", "message": "Flow Live has been created with DRAFT status",
                "flow_id": live, "new_status": "DRAFT"}),
            json!({"event": "FLOW_STATUS_CHANGE", "message": "Flow Live changed status from DRAFT to PUBLISHED",
                "flow_id": live, "old_status": "DRAFT", "new_status": "PUBLISHED"}),
            json!({"event": "FLOW_STATUS_CHANGE", "message": "Flow Live changed status from PUBLISHED to DEPRECATED",
                "flow_id": live, "old_status": "PUBLISHED", "new_status": "DEPRECATED"}),
        ]
    );
    // A clone is a new Flow.
    let clone = create(&app, "Copy", json!({"clone_flow_id": live})).await;
    assert_eq!(
        flow_events(&app).await.last().unwrap(),
        &json!({"event": "FLOW_STATUS_CHANGE", "message": "Flow Copy has been created with DRAFT status",
            "flow_id": clone, "new_status": "DRAFT"})
    );
}

#[tokio::test]
async fn flow_webhooks_go_to_the_app_callback_and_the_console_offers_alert_samples() {
    let (app, _) = application();
    let id = create(&app, "Alerts", json!({})).await;
    let catalog = get(&app, "/_palomar/webhook-fields").await;
    let flows = catalog["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|field| field["name"] == "flows")
        .unwrap()
        .clone();
    assert_eq!(flows["live"], true);
    assert_eq!(flows["requires_flow"], true);

    let command = |scenario: &str, flow: &str| json!({"field": "flows", "version": "v26.0", "scenario": scenario, "waba_id": WABA, "flow_id": flow});
    for (scenario, event) in [
        ("client_error_rate", "CLIENT_ERROR_RATE"),
        ("endpoint_error_rate", "ENDPOINT_ERROR_RATE"),
        ("endpoint_latency", "ENDPOINT_LATENCY"),
        ("endpoint_availability", "ENDPOINT_AVAILABILITY"),
        ("version_expiry_warning", "FLOW_VERSION_EXPIRY_WARNING"),
    ] {
        let (status, preview) = call(
            &app,
            Method::POST,
            "/_palomar/webhook-tests/preview",
            Some(command(scenario, &id)),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        let body: Value = serde_json::from_str(preview["body"].as_str().unwrap()).unwrap();
        let change = &body["entry"][0]["changes"][0];
        assert_eq!(
            (
                &change["field"],
                &change["value"]["event"],
                &change["value"]["flow_id"]
            ),
            (&json!("flows"), &json!(event), &json!(id))
        );
    }
    for flow in ["", "9999999999999999"] {
        let (status, _) = call(
            &app,
            Method::POST,
            "/_palomar/webhook-tests/preview",
            Some(command("endpoint_latency", flow)),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = call(
        &app,
        Method::POST,
        "/_palomar/webhook-tests/preview",
        Some(command("flow_status_change", &id)),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn invalid_field_and_health_selections_do_not_invalidate_preview_links() {
    let (app, _) = application();
    let id = create(&app, "Selection", json!({})).await;
    let preview = get(&app, &format!("/v26.0/{id}?fields=preview")).await["preview"].clone();
    for node in [format!("/v26.0/{id}"), COLLECTION.into()] {
        for fields in [
            "preview.invalidate(true),unsupported",
            "preview.invalidate(true),health_status.phone_number(999)",
            "preview.invalidate(yes)",
            "health_status.phone_number()",
        ] {
            let (status, _) =
                call(&app, Method::GET, &format!("{node}?fields={fields}"), None).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{node}?fields={fields}");
            assert_eq!(
                get(&app, &format!("/v26.0/{id}?fields=preview")).await["preview"],
                preview
            );
        }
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
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/v26.0/{other}/flows?fields=unknown"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[derive(Debug)]
struct Receiver(tokio::sync::mpsc::Sender<palomar::transport::TransportRequest>);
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
            self.0.try_send(request).unwrap();
            Vec::new()
        };
        Box::pin(async move { Ok(palomar::transport::TransportResponse { status: 200, body }) })
    }
}

#[tokio::test(start_paused = true)]
async fn lifecycle_delivery_is_signed_gated_and_uses_the_app_not_callback_overrides() {
    use hmac::{Hmac, Mac};
    let config = Config::from_arg_matches(
        &Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from(["palomar"]),
    )
    .unwrap();
    let (sender, mut receiver) = tokio::sync::mpsc::channel(8);
    let state = AppState::with_services(
        config,
        Arc::new(Time(AtomicU64::new(START))),
        Arc::new(Receiver(sender)),
    );
    let app = router(state.clone());
    for (scope, callback) in [
        ("app", "https://receiver.test/app"),
        ("waba", "https://receiver.test/waba"),
        ("phone", "https://receiver.test/phone"),
    ] {
        assert_eq!(
            call(
                &app,
                Method::PUT,
                "/_palomar/webhook",
                Some(json!({
                    "scope":scope,"phone_number_id":"1000000000000201", "callback_url":callback,
                    "verify_token":"verify", "fields":[]
                }))
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    create(&app, "Unsubscribed", json!({})).await;
    assert!(receiver.try_recv().is_err());
    assert_eq!(
        get(&app, "/_palomar/webhooks").await["data"][0]["status"],
        "not_subscribed"
    );
    assert_eq!(
        call(
            &app,
            Method::PUT,
            "/_palomar/webhook-fields",
            Some(json!({"fields":["flows"]}))
        )
        .await
        .0,
        StatusCode::OK
    );
    let id = create(&app, "Signed", json!({})).await;
    let request = tokio::time::timeout(std::time::Duration::from_secs(1), receiver.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(request.url.as_str(), "https://receiver.test/app");
    let expected = json!({"object":"whatsapp_business_account", "entry":[{
        "id":WABA, "time": START, "changes":[{"field":"flows", "value":{
            "event":"FLOW_STATUS_CHANGE", "flow_id":id, "new_status":"DRAFT",
            "message":"Flow Signed has been created with DRAFT status"
        }}]
    }]})
    .to_string();
    assert_eq!(request.body, expected);
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(b"emulator-app-secret").unwrap();
    mac.update(expected.as_bytes());
    assert_eq!(
        request.headers["X-Hub-Signature-256"],
        format!("sha256={:x}", mac.finalize().into_bytes())
    );
    // A failed/no-op transition must not add another capture or send.
    call(&app, Method::POST, &format!("/v26.0/{id}/publish"), None).await;
    assert!(receiver.try_recv().is_err());
    assert_eq!(flow_events(&app).await.len(), 2);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test]
async fn flow_owner_timezone_tracks_the_owning_account_on_node_and_collection_reads() {
    let (app, _) = application();
    let id = create(&app, "Owner timezone", json!({})).await;
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/v26.0/{WABA}"),
        Some(json!({"timezone_id":"42"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, other) = call(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Other owner"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let other = other["data"]["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/v26.0/{other}"),
        Some(json!({"timezone_id":"43"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, other_flow) = call(
        &app,
        Method::POST,
        &format!("/v26.0/{other}/flows"),
        Some(json!({"name":"Other survey","categories":["SURVEY"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for (flow, owner, timezone) in [
        (id.as_str(), WABA, "42"),
        (other_flow["id"].as_str().unwrap(), other, "43"),
    ] {
        let expected = get(&app, &format!("/v26.0/{owner}?fields=id,name,timezone_id")).await;
        assert_eq!(expected["timezone_id"], timezone);
        let node = get(
            &app,
            &format!("/v26.0/{flow}?fields=whatsapp_business_account"),
        )
        .await;
        assert_eq!(node["whatsapp_business_account"], expected);
        let collection = get(
            &app,
            &format!("/v26.0/{owner}/flows?fields=whatsapp_business_account"),
        )
        .await;
        assert_eq!(collection["data"][0]["whatsapp_business_account"], expected);
    }
}
