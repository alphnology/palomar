//! Public key ownership, bounded encrypted diagnostics, cancellation and restart contracts.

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
use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};
type Cipher = AesGcm<Aes128, U16>;
const PHONE: &str = "1000000000000201";
const KEY: &str = "/v26.0/1000000000000201/whatsapp_business_encryption";
#[derive(Debug, Clone, Copy)]
enum Mode {
    Reply,
    Hold,
    Corrupt,
    Plaintext,
    Oversized,
    Status(u16),
}
#[derive(Debug)]
struct Receiver {
    mode: Mutex<Mode>,
    calls: AtomicUsize,
    started: tokio::sync::Notify,
    release: Arc<tokio::sync::Notify>,
    /// An expected request and the response to send instead of the fixture pair.
    script: Mutex<Option<(Value, Value)>>,
}
impl Default for Receiver {
    fn default() -> Self {
        Self {
            mode: Mutex::new(Mode::Reply),
            calls: AtomicUsize::new(0),
            started: tokio::sync::Notify::new(),
            release: Arc::new(tokio::sync::Notify::new()),
            script: Mutex::new(None),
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
        assert_eq!(request.method, palomar::transport::Method::PostWithResponse);
        assert!(!request.body.contains("fixture-token"));
        let mut signer =
            <hmac::Hmac<sha2::Sha256> as hmac::Mac>::new_from_slice(b"emulator-app-secret")
                .unwrap();
        hmac::Mac::update(&mut signer, request.body.as_bytes());
        assert_eq!(
            request.headers["X-Hub-Signature-256"],
            format!("sha256={:x}", hmac::Mac::finalize(signer).into_bytes())
        );
        let f = fixture();
        let pem: String = f["private_key"]
            .as_str()
            .unwrap()
            .lines()
            .filter(|line| !line.starts_with("-----"))
            .collect();
        let private = PrivateDecryptingKey::from_pkcs8(&STANDARD.decode(pem).unwrap()).unwrap();
        let rsa = OaepPrivateDecryptingKey::new(private).unwrap();
        let envelope: Value = serde_json::from_str(&request.body).unwrap();
        let mut buffer = [0; 256];
        let key = rsa
            .decrypt(
                &OAEP_SHA256_MGF1SHA256,
                &decode(&envelope["encrypted_aes_key"]),
                &mut buffer,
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
        let (expected, answer) = self
            .script
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| (f["request"].clone(), f["response"].clone()));
        assert_eq!(serde_json::from_slice::<Value>(&plain).unwrap(), expected);
        let mode = *self.mode.lock().unwrap();
        let release = self.release.clone();
        self.calls.fetch_add(1, Ordering::Relaxed);
        self.started.notify_one();
        Box::pin(async move {
            if matches!(mode, Mode::Hold) {
                release.notified().await;
            }
            if let Mode::Status(status) = mode {
                return Ok(TransportResponse {
                    status,
                    body: b"sensitive-endpoint-error".to_vec(),
                });
            }
            let mut encrypted = cipher
                .encrypt(&iv.map(|b| !b).into(), answer.to_string().as_bytes())
                .unwrap();
            if matches!(mode, Mode::Corrupt) {
                encrypted[0] ^= 1;
            }
            let body = match mode {
                Mode::Plaintext => answer.to_string().into_bytes(),
                Mode::Oversized => vec![b'x'; 32769],
                _ => STANDARD.encode(encrypted).into_bytes(),
            };
            Ok(TransportResponse { status: 200, body })
        })
    }
}
fn application() -> (Router, AppState, Arc<Receiver>) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let receiver = Arc::new(Receiver::default());
    let state = AppState::with_services(
        Config::from_arg_matches(&matches).unwrap(),
        Arc::new(FixedClock),
        receiver.clone(),
    );
    (router(state.clone()), state, receiver)
}
async fn setup(app: &Router) -> String {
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
    let (status,value)=call(app,Method::POST,"/v26.0/1000000000000101/flows",Some(json!({"name":"Endpoint","categories":["SURVEY"],"endpoint_uri":"https://LOCALHOST:9999/flow?credential=hidden"}))).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value["id"].as_str().unwrap().into()
}
async fn exchange(app: &Router, id: &str) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        &format!("/_palomar/flows/{id}/exchange"),
        Some(json!({"phone_number_id":PHONE,"request":fixture()["request"]})),
    )
    .await
}
#[tokio::test]
async fn encrypted_exchange_is_signed_authenticated_and_never_journaled() {
    let (app, _, receiver) = application();
    let id = setup(&app).await;
    let (status, value) = exchange(&app, &id).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert_eq!(value, json!({"data":fixture()["response"]}));
    assert_eq!(receiver.calls.load(Ordering::Relaxed), 1);
    let state = call(&app, Method::GET, "/_palomar/state", None).await.1;
    assert!(state["data"].get("flow_keys").is_none());
    // Only the Flow's own creation is journaled, never the exchange.
    let webhooks = state["data"]["webhooks"].as_array().unwrap();
    assert!(webhooks.iter().all(|hook| {
        hook["body"]
            .as_str()
            .unwrap()
            .contains("\"event\":\"FLOW_STATUS_CHANGE\"")
    }));
    assert_eq!(state["data"]["messages"], json!([]));
    // Meta's encryption guide shows a flat object.
    let read = call(&app, Method::GET, KEY, None).await.1;
    assert_eq!(
        read,
        json!({"business_public_key":fixture()["public_key"],"business_public_key_signature_status":"VALID"})
    );
}
#[tokio::test]
async fn endpoint_errors_bad_tags_plaintext_and_oversized_results_are_rejected_without_echoing() {
    let (app, _, receiver) = application();
    let id = setup(&app).await;
    for mode in [
        Mode::Corrupt,
        Mode::Plaintext,
        Mode::Oversized,
        Mode::Status(421),
        Mode::Status(432),
        Mode::Status(427),
        Mode::Status(302),
        Mode::Status(500),
    ] {
        *receiver.mode.lock().unwrap() = mode;
        let (status, value) = exchange(&app, &id).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
        assert!(!value.to_string().contains("sensitive-endpoint-error"));
        assert!(!value.to_string().contains("hidden"));
    }
}
#[tokio::test]
async fn diagnostics_follow_metas_request_shapes_and_check_documented_answers() {
    let (app, _, receiver) = application();
    let id = setup(&app).await;
    let ping = json!({"version":"3.0","action":"ping"});
    let back = json!({"version":"3.0","action":"BACK","flow_token":"t"});
    let error = json!({"version":"3.0","action":"data_exchange","flow_token":"t","data":{"error":"invalid-screen","error_message":"Screen missing"}});
    for (request, answer, ok) in [
        // Meta's health check answer, and one it would fail.
        (ping.clone(), json!({"data":{"status":"active"}}), true),
        (ping, json!({"data":{}}), false),
        // BACK may omit `screen`, but screen answers must name one.
        (back.clone(), json!({"screen":"WELCOME","data":{}}), true),
        (back.clone(), json!({"data":{}}), false),
        // Meta sends error notifications only for INIT and data_exchange.
        (
            json!({"version":"3.0","action":"BACK","flow_token":"t","data":{"error":"x"}}),
            json!({"data":{"acknowledged":true}}),
            false,
        ),
        // SUCCESS carries the Flow token in extension_message_response.params.
        (
            json!({"version":"3.0","action":"data_exchange","flow_token":"t","screen":"WELCOME","data":{}}),
            json!({"screen":"SUCCESS","data":{"extension_message_response":{"params":{"flow_token":"t"}}}}),
            true,
        ),
        (
            json!({"version":"3.0","action":"data_exchange","flow_token":"t","screen":"WELCOME","data":{}}),
            json!({"screen":"SUCCESS","data":{}}),
            false,
        ),
        // As in simulator forms: the SUCCESS token is the request's, and screen
        // answers hold only version 3.0, screen and data.
        (
            json!({"version":"3.0","action":"data_exchange","flow_token":"t","screen":"WELCOME","data":{}}),
            json!({"screen":"SUCCESS","data":{"extension_message_response":{"params":{"flow_token":"forged"}}}}),
            false,
        ),
        (
            back.clone(),
            json!({"version":"3.0","screen":"WELCOME","data":{}}),
            true,
        ),
        (
            back.clone(),
            json!({"version":"2.0","screen":"WELCOME","data":{}}),
            false,
        ),
        (
            back.clone(),
            json!({"screen":"WELCOME","data":{},"extra":1}),
            false,
        ),
        // Error notifications are acknowledged, and need no `screen`.
        (error.clone(), json!({"data":{"acknowledged":true}}), true),
        (error, json!({"data":{}}), false),
    ] {
        *receiver.script.lock().unwrap() = Some((request.clone(), answer.clone()));
        let (status, value) = call(
            &app,
            Method::POST,
            &format!("/_palomar/flows/{id}/exchange"),
            Some(json!({"phone_number_id":PHONE,"request":request})),
        )
        .await;
        assert_eq!(
            status == StatusCode::OK,
            ok,
            "{request} -> {answer}: {value}"
        );
        if ok {
            assert_eq!(value, json!({"data":answer}));
        }
    }
}
async fn raw(
    app: &Router,
    path: &str,
    content_type: &str,
    body: Vec<u8>,
    bearer: bool,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(path)
        .header("content-type", content_type);
    if bearer {
        request = request.header("authorization", "Bearer EMULATOR_TOKEN");
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = response.status();
    (
        status,
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
}
fn form_data(parts: &[(&str, Option<&str>, &str)]) -> Vec<u8> {
    let mut body = String::new();
    for (name, filename, value) in parts {
        body.push_str("--key-test\r\nContent-Disposition: form-data; name=\"");
        body.push_str(name);
        body.push('"');
        if let Some(filename) = filename {
            body.push_str("; filename=\"");
            body.push_str(filename);
            body.push('"');
        }
        body.push_str("\r\n\r\n");
        body.push_str(value);
        body.push_str("\r\n");
    }
    body.push_str("--key-test--\r\n");
    body.into_bytes()
}
const FORM_DATA: &str = "multipart/form-data; boundary=key-test";
#[tokio::test]
async fn key_upload_accepts_the_multipart_and_url_encoded_bodies_meta_documents() {
    let (app, _, _) = application();
    let key = fixture()["public_key"].as_str().unwrap().to_owned();
    let stored = json!({"business_public_key":key,"business_public_key_signature_status":"VALID"});
    // Meta's reference page documents multipart/form-data for this edge.
    let (status, value) = raw(
        &app,
        KEY,
        FORM_DATA,
        form_data(&[("business_public_key", None, &key)]),
        true,
    )
    .await;
    assert_eq!((status, value), (StatusCode::OK, json!({"success":true})));
    assert_eq!(call(&app, Method::GET, KEY, None).await.1, stored);
    // A multipart access_token field authenticates, as on the media edge.
    let (status, value) = raw(
        &app,
        KEY,
        FORM_DATA,
        form_data(&[
            ("business_public_key", None, &key),
            ("access_token", None, "EMULATOR_TOKEN"),
        ]),
        false,
    )
    .await;
    assert_eq!((status, value), (StatusCode::OK, json!({"success":true})));
    // Meta's guide documents URL-encoded form data.
    let encoded = serde_urlencoded::to_string([("business_public_key", key.as_str())]).unwrap();
    let (status, value) = raw(
        &app,
        KEY,
        "application/x-www-form-urlencoded",
        encoded.into_bytes(),
        true,
    )
    .await;
    assert_eq!((status, value), (StatusCode::OK, json!({"success":true})));
    assert_eq!(call(&app, Method::GET, KEY, None).await.1, stored);
}
#[tokio::test]
async fn multipart_key_uploads_refuse_files_unknown_fields_and_missing_keys() {
    let (app, _, _) = application();
    let key = fixture()["public_key"].as_str().unwrap().to_owned();
    for (parts, code) in [
        (
            vec![("business_public_key", Some("key.pem"), key.as_str())],
            100,
        ),
        (
            vec![
                ("business_public_key", None, key.as_str()),
                ("other", None, "x"),
            ],
            100,
        ),
        (vec![("file", Some("key.pem"), key.as_str())], 100),
        // The same missing-parameter error as a URL-encoded body without the key.
        (vec![("access_token", None, "EMULATOR_TOKEN")], 131_008),
    ] {
        let (status, value) = raw(&app, KEY, FORM_DATA, form_data(&parts), true).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
        assert_eq!(value["error"]["code"], code, "{value}");
    }
    let (status, value) = raw(&app, KEY, FORM_DATA, b"not multipart".to_vec(), true).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    assert_eq!(call(&app, Method::GET, KEY, None).await.1, json!({}));
    // Other non-upload edges still refuse multipart bodies.
    let (status, value) = raw(
        &app,
        "/v26.0/1000000000000201/whatsapp_business_profile",
        FORM_DATA,
        form_data(&[("about", None, "Hello")]),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
}
#[tokio::test]
async fn invalid_and_cross_owned_requests_do_not_reach_the_endpoint() {
    let (app, _, receiver) = application();
    let id = setup(&app).await;
    for bad in [
        "not-a-key".into(),
        fixture()["private_key"].as_str().unwrap().to_owned(),
        "x".repeat(4097),
    ] {
        assert_eq!(
            call(
                &app,
                Method::POST,
                KEY,
                Some(json!({"business_public_key":bad}))
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }
    for request in [
        json!({"version":"3.0","action":"script"}),
        json!({"version":"3.0","action":"data_exchange","flow_token":"x"}),
        json!({"version":"3.0","action":"INIT","flow_token":"x","data":{"large":"x".repeat(8192)}}),
    ] {
        assert_eq!(
            call(
                &app,
                Method::POST,
                &format!("/_palomar/flows/{id}/exchange"),
                Some(json!({"phone_number_id":PHONE,"request":request}))
            )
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
    let foreign=call(&app,Method::POST,&format!("/v26.0/{other}/flows"),Some(json!({"name":"Foreign","categories":["SURVEY"],"endpoint_uri":"https://example.test/flow"}))).await.1["id"].as_str().unwrap().to_owned();
    assert_eq!(exchange(&app, &foreign).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(receiver.calls.load(Ordering::Relaxed), 0);
}
#[tokio::test]
async fn key_rotation_and_endpoint_edits_invalidate_pending_results() {
    for rotate in [false, true] {
        let (app, _, receiver) = application();
        let id = setup(&app).await;
        *receiver.mode.lock().unwrap() = Mode::Hold;
        let other = app.clone();
        let flow = id.clone();
        let pending = tokio::spawn(async move { exchange(&other, &flow).await });
        receiver.started.notified().await;
        if rotate {
            call(
                &app,
                Method::POST,
                KEY,
                Some(json!({"business_public_key":fixture()["other_public_key"]})),
            )
            .await;
        } else {
            call(
                &app,
                Method::POST,
                &format!("/v26.0/{id}"),
                Some(json!({"endpoint_uri":"https://different.test/flow"})),
            )
            .await;
        }
        receiver.release.notify_one();
        assert_eq!(pending.await.unwrap().0, StatusCode::BAD_REQUEST);
    }
}
#[tokio::test(start_paused = true)]
async fn reset_cancels_exchange_and_deadline_bounds_slow_endpoints() {
    let (app, _, receiver) = application();
    let id = setup(&app).await;
    *receiver.mode.lock().unwrap() = Mode::Hold;
    let other = app.clone();
    let flow = id.clone();
    let pending = tokio::spawn(async move { exchange(&other, &flow).await });
    receiver.started.notified().await;
    tokio::time::advance(std::time::Duration::from_secs(10)).await;
    assert_eq!(pending.await.unwrap().0, StatusCode::BAD_REQUEST);
    let other = app.clone();
    let pending = tokio::spawn(async move { exchange(&other, &id).await });
    receiver.started.notified().await;
    call(&app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(pending.await.unwrap().0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(call(&app, Method::GET, KEY, None).await.1, json!({}));
}
#[tokio::test]
async fn checkpoint_public_keys_round_trip_and_invalid_restores_leave_state_unchanged() {
    let (app, state, _) = application();
    setup(&app).await;
    let path = std::env::temp_dir().join(format!("palomar-flow-keys-{}.json", std::process::id()));
    state.save_checkpoint(&path).unwrap();
    let (_, restored, _) = application();
    restored.restore_checkpoint(&path).unwrap();
    let restored_app = router(restored.clone());
    assert_eq!(
        call(&restored_app, Method::GET, KEY, None).await.1,
        call(&app, Method::GET, KEY, None).await.1
    );
    let mut checkpoint: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    checkpoint["flow_keys"][PHONE] = json!("invalid");
    std::fs::write(&path, checkpoint.to_string()).unwrap();
    assert!(restored.restore_checkpoint(&path).is_err());
    assert_eq!(
        call(&restored_app, Method::GET, KEY, None).await.1,
        call(&app, Method::GET, KEY, None).await.1
    );
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(path.with_extension("json.media")).unwrap();
}

#[tokio::test]
async fn read_only_and_foreign_credentials_cannot_register_keys_or_exchange() {
    let (app, _, receiver) = application();
    let id = setup(&app).await;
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
    for (owner, access, get) in [
        ("1000000000000101", "read_only", StatusCode::OK),
        (other.as_str(), "read_write", StatusCode::FORBIDDEN),
    ] {
        let issued = call(
            &app,
            Method::POST,
            "/_palomar/credentials",
            Some(json!({"name":"Key tester","waba_id":owner,"access":access})),
        )
        .await
        .1;
        let token = issued["access_token"].as_str().unwrap();
        for (method, path, body, expected) in [
            (Method::GET, KEY.to_owned(), None, get),
            (
                Method::POST,
                KEY.to_owned(),
                Some(json!({"business_public_key":fixture()["public_key"]})),
                StatusCode::FORBIDDEN,
            ),
            (
                Method::POST,
                format!("/_palomar/flows/{id}/exchange"),
                Some(json!({"phone_number_id":PHONE,"request":fixture()["request"]})),
                StatusCode::FORBIDDEN,
            ),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .header("host", "localhost:4590")
                        .header("authorization", format!("Bearer {token}"))
                        .header("content-type", "application/json")
                        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), expected);
        }
    }
    assert_eq!(receiver.calls.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn exchange_concurrency_is_bounded_and_reset_releases_capacity() {
    let (app, _, receiver) = application();
    let id = setup(&app).await;
    *receiver.mode.lock().unwrap() = Mode::Hold;
    let mut pending = Vec::new();
    for _ in 0..4 {
        let other = app.clone();
        let flow = id.clone();
        pending.push(tokio::spawn(async move { exchange(&other, &flow).await }));
        receiver.started.notified().await;
    }
    assert_eq!(exchange(&app, &id).await.0, StatusCode::TOO_MANY_REQUESTS);
    call(&app, Method::POST, "/_palomar/reset", None).await;
    for task in pending {
        assert_eq!(task.await.unwrap().0, StatusCode::SERVICE_UNAVAILABLE);
    }
    *receiver.mode.lock().unwrap() = Mode::Reply;
    let id = setup(&app).await;
    assert_eq!(exchange(&app, &id).await.0, StatusCode::OK);
}
