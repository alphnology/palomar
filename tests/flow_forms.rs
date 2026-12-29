//! Endpoint invitations own revisioned forms and emit one normal completion webhook.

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

use aes_gcm::{
    AesGcm, KeyInit,
    aead::{Aead, consts::U16},
    aes::Aes128,
};
use aws_lc_rs::rsa::{OAEP_SHA256_MGF1SHA256, OaepPrivateDecryptingKey, PrivateDecryptingKey};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use palomar::transport::{TransportFuture, TransportRequest, TransportResponse, WebhookTransport};
use std::sync::Mutex;
type Cipher = AesGcm<Aes128, U16>;
const PHONE: &str = "1000000000000201";
const KEY: &str = "/v26.0/1000000000000201/whatsapp_business_encryption";
#[derive(Debug, Clone, Copy)]
enum Mode {
    Normal,
    Unknown,
    WrongToken,
    BadData,
    Hold,
    /// INIT answers with a screen that is not an entry screen.
    InitConfirm,
    /// The first `data_exchange`, from a non-terminal screen, completes the Flow.
    EarlySuccess,
    /// Capture arbitrary data keys independently of the endpoint's response fields.
    FieldProbe,
}
#[derive(Debug)]
struct Receiver {
    mode: Mutex<Mode>,
    calls: Mutex<Vec<Value>>,
    started: tokio::sync::Notify,
    release: Arc<tokio::sync::Notify>,
}
impl Default for Receiver {
    fn default() -> Self {
        Self {
            mode: Mutex::new(Mode::Normal),
            calls: Mutex::new(Vec::new()),
            started: tokio::sync::Notify::new(),
            release: Arc::new(tokio::sync::Notify::new()),
        }
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/flow-crypto.json")).unwrap()
}
fn decode(value: &Value) -> Vec<u8> {
    STANDARD.decode(value.as_str().unwrap()).unwrap()
}
impl WebhookTransport for Receiver {
    fn execute(&self, request: TransportRequest) -> TransportFuture {
        assert_eq!(request.url.host_str(), Some("example.test"));
        let fixture = fixture();
        let pem: String = fixture["private_key"]
            .as_str()
            .unwrap()
            .lines()
            .filter(|line| !line.starts_with("-----"))
            .collect();
        let rsa = OaepPrivateDecryptingKey::new(
            PrivateDecryptingKey::from_pkcs8(&STANDARD.decode(pem).unwrap()).unwrap(),
        )
        .unwrap();
        let envelope: Value = serde_json::from_str(&request.body).unwrap();
        let mut out = [0; 256];
        let key = rsa
            .decrypt(
                &OAEP_SHA256_MGF1SHA256,
                &decode(&envelope["encrypted_aes_key"]),
                &mut out,
                None,
            )
            .unwrap();
        let cipher = Cipher::new_from_slice(key).unwrap();
        let iv: [u8; 16] = decode(&envelope["initial_vector"]).try_into().unwrap();
        let plain = cipher
            .decrypt(
                &iv.into(),
                decode(&envelope["encrypted_flow_data"]).as_ref(),
            )
            .unwrap();
        let input: Value = serde_json::from_slice(&plain).unwrap();
        self.calls.lock().unwrap().push(input.clone());
        self.started.notify_one();
        let mode = *self.mode.lock().unwrap();
        let release = self.release.clone();
        Box::pin(async move {
            if matches!(mode, Mode::Hold) {
                release.notified().await;
            }
            let mut response = match (input["action"].as_str().unwrap(), input["screen"].as_str()) {
                ("INIT" | "BACK", _) => json!({"screen":"DETAILS","data":{"name":""}}),
                ("data_exchange", Some("DETAILS")) => {
                    json!({"screen":"CONFIRM","data":{"name":input["data"]["name"],"summary":"Hello Ana"}})
                }
                ("data_exchange", Some("CONFIRM")) => {
                    json!({"screen":"SUCCESS","data":{"extension_message_response":{"params":{"flow_token":input["flow_token"],"name":input["data"]["name"]}}}})
                }
                _ => panic!("unexpected endpoint action"),
            };
            match mode {
                Mode::Unknown => response["screen"] = json!("UNKNOWN"),
                Mode::BadData => response["data"] = json!({"name":42}),
                Mode::InitConfirm if input["action"] == "INIT" => {
                    response =
                        json!({"screen":"CONFIRM","data":{"name":"Ana","summary":"Hello Ana"}});
                }
                Mode::EarlySuccess if input["screen"] == "DETAILS" => {
                    response = json!({"screen":"SUCCESS","data":{"extension_message_response":{"params":{"flow_token":input["flow_token"]}}}});
                }
                Mode::FieldProbe if input["action"] == "data_exchange" => {
                    response =
                        json!({"screen":"CONFIRM","data":{"name":"Captured","summary":"Captured"}});
                }
                Mode::WrongToken => {
                    response = json!({"screen":"SUCCESS","data":{"extension_message_response":{"params":{"flow_token":"forged"}}}});
                }
                _ => {}
            }
            let encrypted = cipher
                .encrypt(&iv.map(|b| !b).into(), response.to_string().as_bytes())
                .unwrap();
            Ok(TransportResponse {
                status: 200,
                body: STANDARD.encode(encrypted).into_bytes(),
            })
        })
    }
}
fn application() -> (Router, AppState, Arc<Receiver>) {
    application_clock(Arc::new(FixedClock))
}
fn application_clock(clock: Arc<dyn Clock>) -> (Router, AppState, Arc<Receiver>) {
    let config = Config::from_arg_matches(
        &Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from([
                "palomar",
                "--sent-delay-ms",
                "0",
                "--delivered-delay-ms",
                "0",
            ]),
    )
    .unwrap();
    let receiver = Arc::new(Receiver::default());
    let state = AppState::with_services(config, clock, receiver.clone());
    (router(state.clone()), state, receiver)
}
fn definition() -> Value {
    serde_json::from_str(include_str!("fixtures/endpoint-flow.json")).unwrap()
}
async fn setup(app: &Router) -> (String, String) {
    setup_definition(app, definition()).await
}
async fn setup_definition(app: &Router, definition: Value) -> (String, String) {
    assert_eq!(
        call(
            app,
            Method::POST,
            KEY,
            Some(json!({"business_public_key":fixture()["public_key"]}))
        )
        .await
        .0,
        StatusCode::OK
    );
    let (status,value)=call(app,Method::POST,"/v26.0/1000000000000101/flows",Some(json!({"name":"Dynamic","categories":["SURVEY"],"endpoint_uri":"https://example.test/flow?private=credential","flow_json":definition.to_string(),"publish":true}))).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let id = value["id"].as_str().unwrap().to_owned();
    let message = send_flow(app, &id, "published").await;
    (id, message)
}
async fn send_flow(app: &Router, id: &str, mode: &str) -> String {
    let (status,value)=call(app,Method::POST,"/v26.0/1000000000000201/messages",Some(json!({"messaging_product":"whatsapp","to":"15551230001","type":"interactive","interactive":{"type":"flow","body":{"text":"Complete this form"},"action":{"name":"flow","parameters":{"flow_id":id,"mode":mode,"flow_cta":"Open","flow_token":"form-token","flow_message_version":"3","flow_action":"data_exchange"}}}}))).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let message = value["messages"][0]["id"].as_str().unwrap().to_owned();
    for _ in 0..4 {
        tokio::task::yield_now().await;
    }
    message
}
async fn form(
    app: &Router,
    id: &str,
    action: &str,
    revision: Option<&Value>,
    values: Option<Value>,
) -> (StatusCode, Value) {
    let mut body = json!({"phone_number_id":PHONE,"wa_id":"15551230001","action":action});
    if let Some(revision) = revision {
        body["revision"] = revision["revision"].clone();
        body["session"] = revision["session"].clone();
    }
    if let Some(values) = values {
        body["form"] = values;
    }
    call(
        app,
        Method::POST,
        &format!("/_palomar/flow-messages/{id}"),
        Some(body),
    )
    .await
}
async fn open(app: &Router, id: &str) -> Value {
    let (status, value) = form(app, id, "open", None, None).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value["data"].clone()
}
async fn submit(app: &Router, id: &str, view: &Value, values: Value) -> Value {
    let (status, value) = form(app, id, "submit", Some(view), Some(values)).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value["data"].clone()
}

#[tokio::test(start_paused = true)]
async fn isolated_field_name_controls_preserve_data_without_overwriting_the_exchange_envelope() {
    let cases: Value =
        serde_json::from_str(include_str!("fixtures/flow-field-name-cases.json")).unwrap();
    for case in cases.as_array().unwrap() {
        let (app, _, receiver) = application();
        *receiver.mode.lock().unwrap() = Mode::FieldProbe;
        let mut definition = definition();
        let mut children = Vec::new();
        let mut payload = serde_json::Map::new();
        for key in case["input"].as_object().unwrap().keys() {
            children.push(json!({"type":"TextInput","name":key,"label":"Value","required":true}));
            payload.insert(key.clone(), json!(format!("${{form.{key}}}")));
        }
        children.push(json!({"type":"Footer","label":"Continue","on-click-action":{"name":"data_exchange","payload":payload}}));
        definition["screens"][0]["layout"]["children"] = json!(children);
        let (_, message) = setup_definition(&app, definition).await;
        let initial = open(&app, &message).await;
        let next = submit(&app, &message, &initial, case["input"].clone()).await;
        assert_eq!(next["frame"]["screen"], "CONFIRM", "{}", case["case"]);
        let calls = receiver.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[1],
            json!({
                "version":"3.0", "action":"data_exchange", "screen":"DETAILS",
                "flow_token":"form-token", "data":case["expected_data"]
            }),
            "{}",
            case["case"]
        );
    }
}
#[tokio::test(start_paused = true)]
async fn encrypted_init_back_submit_and_success_emit_exactly_one_normal_nfm_reply() {
    let (app, _, receiver) = application();
    let (flow, id) = setup(&app).await;
    let initial = open(&app, &id).await;
    assert_eq!(initial["frame"]["screen"], "DETAILS");
    assert_eq!(initial["step"], 1);
    let confirmed = submit(&app, &id, &initial, json!({"name":"Ana"})).await;
    assert_eq!(confirmed["frame"]["screen"], "CONFIRM");
    let (status, back) = form(&app, &id, "back", Some(&confirmed), None).await;
    assert_eq!(status, StatusCode::OK, "{back}");
    assert_eq!(back["data"]["frame"]["screen"], "DETAILS");
    let confirmed = submit(&app, &id, &back["data"], json!({"name":"Ana"})).await;
    call(
        &app,
        Method::POST,
        &format!("/v26.0/{flow}/deprecate"),
        None,
    )
    .await;
    let done = submit(&app, &id, &confirmed, json!({})).await;
    assert_eq!(done["complete"], true);
    assert_eq!(open(&app, &id).await["complete"], true);
    {
        let calls = receiver.calls.lock().unwrap();
        assert_eq!(calls.len(), 5);
        assert_eq!(calls[2]["action"], "BACK");
        assert_eq!(calls[2]["screen"], "CONFIRM");
    }
    let state = call(&app, Method::GET, "/_palomar/state", None).await.1;
    assert!(state["data"].get("flow_forms").is_none());
    assert!(!state["data"]["messages"].to_string().contains("credential"));
    let messages = state["data"]["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["flow"]["completed"], true);
    assert_eq!(messages[1]["reply_to"], id);
    let hooks = state["data"]["webhooks"].as_array().unwrap();
    let completions: Vec<Value> = hooks
        .iter()
        .filter_map(|h| serde_json::from_str::<Value>(h["body"].as_str().unwrap()).ok())
        .filter(|v| {
            v["entry"][0]["changes"][0]["value"]["messages"][0]["interactive"]["type"]
                == "nfm_reply"
        })
        .collect();
    assert_eq!(completions.len(), 1);
    let wire = &completions[0]["entry"][0]["changes"][0]["value"]["messages"][0];
    assert_eq!(
        serde_json::from_str::<Value>(
            wire["interactive"]["nfm_reply"]["response_json"]
                .as_str()
                .unwrap()
        )
        .unwrap(),
        json!({"flow_token":"form-token","name":"Ana"})
    );
}
#[tokio::test(start_paused = true)]
async fn invalid_forms_stale_revisions_foreign_users_and_unknown_screens_are_rejected() {
    let (app, _, receiver) = application();
    let (_, id) = setup(&app).await;
    let initial = open(&app, &id).await;
    for values in [json!({"name":""}), json!({"name":"Ana","forged":"x"})] {
        assert_eq!(
            form(&app, &id, "submit", Some(&initial), Some(values))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        form(
            &app,
            &id,
            "submit",
            Some(&json!({"revision":0,"session":"stale"})),
            Some(json!({"name":"Ana"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/_palomar/flow-messages/{id}"),
            Some(json!({"phone_number_id":PHONE,"wa_id":"15551230002","action":"open"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(receiver.calls.lock().unwrap().len(), 1);
    *receiver.mode.lock().unwrap() = Mode::Unknown;
    assert_eq!(
        form(
            &app,
            &id,
            "submit",
            Some(&initial),
            Some(json!({"name":"Ana"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    *receiver.mode.lock().unwrap() = Mode::Normal;
    let initial = open(&app, &id).await;
    let confirm = submit(&app, &id, &initial, json!({"name":"Ana"})).await;
    *receiver.mode.lock().unwrap() = Mode::WrongToken;
    assert_eq!(
        form(&app, &id, "submit", Some(&confirm), Some(json!({})))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, Method::GET, "/_palomar/conversations", None)
            .await
            .1["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
#[tokio::test(start_paused = true)]
async fn invalid_initial_data_and_overlapping_or_reset_steps_do_not_commit() {
    let (app, _, receiver) = application();
    let (_, id) = setup(&app).await;
    *receiver.mode.lock().unwrap() = Mode::BadData;
    assert_eq!(
        form(&app, &id, "open", None, None).await.0,
        StatusCode::BAD_REQUEST
    );
    *receiver.mode.lock().unwrap() = Mode::Normal;
    let initial = open(&app, &id).await;
    *receiver.mode.lock().unwrap() = Mode::Hold;
    let other = app.clone();
    let target = id.clone();
    let revision = initial.clone();
    let reserved = revision.clone();
    while receiver.started.notified().now_or_never().is_some() {}
    let pending = tokio::spawn(async move {
        form(
            &other,
            &target,
            "submit",
            Some(&reserved),
            Some(json!({"name":"Ana"})),
        )
        .await
    });
    receiver.started.notified().await;
    assert_eq!(
        form(
            &app,
            &id,
            "submit",
            Some(&revision),
            Some(json!({"name":"Ana"}))
        )
        .await
        .0,
        StatusCode::TOO_MANY_REQUESTS
    );
    call(&app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(pending.await.unwrap().0, StatusCode::SERVICE_UNAVAILABLE);
}
#[tokio::test(start_paused = true)]
async fn frozen_endpoint_survives_restart_and_completion_marker_prevents_replay() {
    let (app, state, receiver) = application();
    let (_, id) = setup(&app).await;
    let initial = open(&app, &id).await;
    let confirm = submit(&app, &id, &initial, json!({"name":"Ana"})).await;
    let path = std::env::temp_dir().join(format!(
        "palomar-endpoint-invitation-{}.json",
        std::process::id()
    ));
    state.save_checkpoint(&path).unwrap();
    let checkpoint: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        checkpoint["flow_message_endpoints"][&id],
        "https://example.test/flow?private=credential"
    );
    assert!(checkpoint["data"].get("flow_forms").is_none());
    let (_, restored, _) = application();
    restored.restore_checkpoint(&path).unwrap();
    let restored_app = router(restored.clone());
    let restart = open(&restored_app, &id).await;
    assert_ne!(restart["session"], initial["session"]);
    assert_eq!(
        form(
            &restored_app,
            &id,
            "submit",
            Some(&initial),
            Some(json!({"name":"Stale"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(restart["frame"]["screen"], "DETAILS");
    submit(&app, &id, &confirm, json!({})).await;
    state.save_checkpoint(&path).unwrap();
    restored.restore_checkpoint(&path).unwrap();
    assert_eq!(open(&restored_app, &id).await["complete"], true);
    assert_eq!(receiver.calls.lock().unwrap().len(), 3);
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(path.with_extension("json.media")).unwrap();
}
use futures_util::FutureExt;

#[tokio::test(start_paused = true)]
async fn accepted_draft_keeps_its_endpoint_after_source_edit_and_deletion() {
    let (app, _, _) = application();
    let (source, _) = setup(&app).await;
    let clone = call(
        &app,
        Method::POST,
        "/v26.0/1000000000000101/flows",
        Some(json!({"name":"Clone","categories":["SURVEY"],"clone_flow_id":source})),
    )
    .await
    .1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let invitation = send_flow(&app, &clone, "draft").await;
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v26.0/{clone}"),
            Some(json!({"endpoint_uri":"https://different.test/flow"}))
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::DELETE, &format!("/v26.0/{clone}"), None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(open(&app, &invitation).await["frame"]["screen"], "DETAILS");
}
#[tokio::test(start_paused = true)]
async fn cancelling_a_step_releases_its_lease_without_changing_the_screen() {
    let (app, _, receiver) = application();
    let (_, id) = setup(&app).await;
    let initial = open(&app, &id).await;
    while receiver.started.notified().now_or_never().is_some() {}
    *receiver.mode.lock().unwrap() = Mode::Hold;
    let other = app.clone();
    let target = id.clone();
    let pending = tokio::spawn(async move {
        form(
            &other,
            &target,
            "submit",
            Some(&initial),
            Some(json!({"name":"Ana"})),
        )
        .await
    });
    receiver.started.notified().await;
    pending.abort();
    assert!(pending.await.unwrap_err().is_cancelled());
    *receiver.mode.lock().unwrap() = Mode::Normal;
    let resumed = open(&app, &id).await;
    assert_eq!(resumed["frame"]["screen"], "DETAILS");
    assert_eq!(
        submit(&app, &id, &resumed, json!({"name":"Ana"})).await["frame"]["screen"],
        "CONFIRM"
    );
}
#[derive(Debug)]
struct Adjustable(std::sync::atomic::AtomicU64);
impl Clock for Adjustable {
    fn now_seconds(&self) -> u64 {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
}
#[tokio::test(start_paused = true)]
async fn form_budget_is_global_and_idle_forms_expire_without_losing_invitations() {
    let clock = Arc::new(Adjustable(std::sync::atomic::AtomicU64::new(1_700_000_000)));
    let (app, _, receiver) = application_clock(clock.clone());
    let (flow, first) = setup(&app).await;
    let first_view = open(&app, &first).await;
    for _ in 1..32 {
        let id = send_flow(&app, &flow, "published").await;
        open(&app, &id).await;
    }
    let last = send_flow(&app, &flow, "published").await;
    assert_eq!(
        form(&app, &last, "open", None, None).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(receiver.calls.lock().unwrap().len(), 32);
    clock
        .0
        .fetch_add(1800, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(open(&app, &last).await["frame"]["screen"], "DETAILS");
    assert_eq!(receiver.calls.lock().unwrap().len(), 33);
    let renewed = open(&app, &first).await;
    assert_ne!(renewed["session"], first_view["session"]);
    assert_eq!(renewed["revision"], first_view["revision"]);
    assert_eq!(
        form(
            &app,
            &first,
            "submit",
            Some(&first_view),
            Some(json!({"name":"Stale"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(receiver.calls.lock().unwrap().len(), 34);
}

#[tokio::test(start_paused = true)]
async fn invalid_form_actions_are_logged_for_the_invitation_owner() {
    let (app, _, _) = application();
    let (_, id) = setup(&app).await;
    assert_eq!(
        form(
            &app,
            &id,
            "submit",
            Some(&json!({"revision":0,"session":"stale"})),
            Some(json!({"name":"Ana"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let log = call(&app, Method::GET, "/_palomar/requests", None).await.1;
    let entry = log["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["route"] == "/_palomar/flow-messages/{id}" && r["status"] == 400)
        .unwrap();
    assert_eq!(entry["waba_id"], "1000000000000101");
}

#[tokio::test(start_paused = true)]
async fn an_expired_inflight_session_cannot_commit_or_release_a_newer_sessions_step() {
    let clock = Arc::new(Adjustable(std::sync::atomic::AtomicU64::new(1_700_000_000)));
    let (app, _, receiver) = application_clock(clock.clone());
    let (_, id) = setup(&app).await;
    let first = open(&app, &id).await;
    while receiver.started.notified().now_or_never().is_some() {}
    *receiver.mode.lock().unwrap() = Mode::Hold;
    let other = app.clone();
    let target = id.clone();
    let old = tokio::spawn(async move {
        form(
            &other,
            &target,
            "submit",
            Some(&first),
            Some(json!({"name":"Old"})),
        )
        .await
    });
    receiver.started.notified().await;
    clock
        .0
        .fetch_add(1800, std::sync::atomic::Ordering::Relaxed);
    *receiver.mode.lock().unwrap() = Mode::Normal;
    let renewed = open(&app, &id).await;
    while receiver.started.notified().now_or_never().is_some() {}
    *receiver.mode.lock().unwrap() = Mode::Hold;
    let other = app.clone();
    let target = id.clone();
    let newer = tokio::spawn(async move {
        form(
            &other,
            &target,
            "submit",
            Some(&renewed),
            Some(json!({"name":"New"})),
        )
        .await
    });
    receiver.started.notified().await;
    receiver.release.notify_one();
    assert_eq!(old.await.unwrap().0, StatusCode::BAD_REQUEST);
    receiver.release.notify_one();
    let (status, result) = newer.await.unwrap();
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["data"]["frame"]["data"]["name"], "New");
}

#[tokio::test(start_paused = true)]
async fn back_does_not_exchange_when_only_the_destination_requests_refresh() {
    let (app, _, receiver) = application();
    setup(&app).await;
    let mut definition = definition();
    definition["screens"][0]["refresh_on_back"] = json!(true);
    definition["screens"][1]["refresh_on_back"] = json!(false);
    let created=call(&app,Method::POST,"/v26.0/1000000000000101/flows",Some(json!({"name":"Local back","categories":["SURVEY"],"endpoint_uri":"https://example.test/flow","flow_json":definition.to_string(),"publish":true}))).await;
    assert_eq!(created.0, StatusCode::OK, "{}", created.1);
    let id = send_flow(&app, created.1["id"].as_str().unwrap(), "published").await;
    let first = open(&app, &id).await;
    let second = submit(&app, &id, &first, json!({"name":"Ana"})).await;
    let before = receiver.calls.lock().unwrap().len();
    let (status, back) = form(&app, &id, "back", Some(&second), None).await;
    assert_eq!(status, StatusCode::OK, "{back}");
    assert_eq!(back["data"]["frame"]["form"]["name"], "Ana");
    assert_eq!(receiver.calls.lock().unwrap().len(), before);
}

#[tokio::test(start_paused = true)]
async fn endpoint_flows_need_metas_routing_model_and_start_on_an_entry_screen() {
    let (app, _, receiver) = application();
    for routes in [
        Value::Null,
        json!({"DETAILS":["DETAILS"],"CONFIRM":[]}),
        json!({"DETAILS":["CONFIRM"],"CONFIRM":["DETAILS"]}),
        json!({"DETAILS":[],"CONFIRM":[]}),
        // Meta requires every screen in the model (screens A and B are unlisted).
        json!({"DETAILS":["CONFIRM"],"CONFIRM":[]}),
        // Routes to an unlisted, non-terminal screen never reach a terminal screen.
        json!({"CONFIRM":["DETAILS"]}),
        // Longer cycles are not forward routes either (screens A and B are added).
        json!({"DETAILS":["A"],"A":["B"],"B":["DETAILS"],"CONFIRM":[]}),
    ] {
        let mut flow = definition();
        for extra in ["A", "B"] {
            let mut screen = flow["screens"][0].clone();
            screen["id"] = json!(extra);
            flow["screens"].as_array_mut().unwrap().push(screen);
        }
        if routes.is_null() {
            flow.as_object_mut().unwrap().remove("routing_model");
        } else {
            flow["routing_model"] = routes.clone();
        }
        let (status, value) = call(&app, Method::POST, "/v26.0/1000000000000101/flows", Some(json!({"name":"Routes","categories":["SURVEY"],"endpoint_uri":"https://example.test/flow","flow_json":flow.to_string(),"publish":true}))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{routes}: {value}");
        assert_eq!(value["error"]["code"], 139_002, "{routes}");
        // The specific routing problem is reported, not only the generic detail.
        if routes == json!({"DETAILS":["CONFIRM"],"CONFIRM":[]}) {
            assert!(
                value
                    .to_string()
                    .contains("Every screen must appear in routing_model."),
                "{value}"
            );
        }
    }
    let (_, id) = setup(&app).await;
    *receiver.mode.lock().unwrap() = Mode::InitConfirm;
    let (status, value) = form(&app, &id, "open", None, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    assert!(
        value.to_string().contains("routing_model does not allow"),
        "{value}"
    );
}
#[tokio::test(start_paused = true)]
async fn failed_steps_retry_in_place_success_may_end_early_and_blocked_users_finish() {
    let (app, _, receiver) = application();
    let (_, id) = setup(&app).await;
    let initial = open(&app, &id).await;
    // A failed endpoint step keeps the revision, so the same form can be resent.
    *receiver.mode.lock().unwrap() = Mode::BadData;
    let (status, _) = form(
        &app,
        &id,
        "submit",
        Some(&initial),
        Some(json!({"name":"Ana"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // Meta lets any data_exchange answer SUCCESS, even from a non-terminal screen.
    *receiver.mode.lock().unwrap() = Mode::EarlySuccess;
    let block = json!({"messaging_product":"whatsapp","block_users":[{"user":"15551230001"}]});
    let (status, value) = call(
        &app,
        Method::POST,
        &format!("/v26.0/{PHONE}/block_users"),
        Some(block),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let done = submit(&app, &id, &initial, json!({"name":"Ana"})).await;
    assert_eq!(done["complete"], true, "{done}");
    // As with static Flows, a blocked user's completion is stored without a webhook.
    let conversation = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1;
    let last = conversation["data"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(last["direction"], "inbound", "{last}");
    assert_eq!(last["rich"]["type"], "nfm_reply", "{last}");
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
    assert!(!hooks.to_string().contains("nfm_reply"), "{hooks}");
}
#[tokio::test(start_paused = true)]
async fn failed_steps_count_toward_a_bounded_number_of_endpoint_requests() {
    let (app, _, receiver) = application();
    let (_, id) = setup(&app).await;
    // Opening sends INIT, the form's first attempt.
    let initial = open(&app, &id).await;
    *receiver.mode.lock().unwrap() = Mode::BadData;
    for _ in 1..64 {
        let (status, value) = form(
            &app,
            &id,
            "submit",
            Some(&initial),
            Some(json!({"name":"Ana"})),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    }
    let sent = receiver.calls.lock().unwrap().len();
    assert_eq!(sent, 64);
    // Retries are free of the step limit but not unlimited: the endpoint is no
    // longer called once the attempts are spent, even with a valid answer.
    *receiver.mode.lock().unwrap() = Mode::Normal;
    let (status, value) = form(
        &app,
        &id,
        "submit",
        Some(&initial),
        Some(json!({"name":"Ana"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    assert!(value.to_string().contains("64 step attempts"), "{value}");
    assert_eq!(receiver.calls.lock().unwrap().len(), sent);
}
#[tokio::test(start_paused = true)]
async fn endpoint_flows_publish_only_after_a_wabas_phone_has_a_public_key() {
    let (app, _, _) = application();
    let create = json!({"name":"Dynamic","categories":["SURVEY"],"endpoint_uri":"https://example.test/flow","flow_json":definition().to_string(),"publish":true});
    let (status, value) = call(
        &app,
        Method::POST,
        "/v26.0/1000000000000101/flows",
        Some(create.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    assert_eq!(value["error"]["code"], 139_002);
    assert!(
        value.to_string().contains("upload and sign a public key"),
        "{value}"
    );
    // A draft saves without a key; publishing it still needs one.
    let mut draft = create.clone();
    draft["publish"] = json!(false);
    let (status, value) = call(
        &app,
        Method::POST,
        "/v26.0/1000000000000101/flows",
        Some(draft),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let id = value["id"].as_str().unwrap().to_owned();
    let publish = format!("/v26.0/{id}/publish");
    assert_eq!(
        call(&app, Method::POST, &publish, None).await.0,
        StatusCode::BAD_REQUEST
    );
    let key = json!({"business_public_key":fixture()["public_key"]});
    assert_eq!(
        call(&app, Method::POST, KEY, Some(key)).await.0,
        StatusCode::OK
    );
    let (status, value) = call(&app, Method::POST, &publish, None).await;
    assert_eq!(status, StatusCode::OK, "{value}");
}
