//! Media contracts run through the real router with no sockets or timing sleeps.

use axum::{
    Router,
    body::{Body, Bytes},
    http::{Method, Request, StatusCode},
    response::Response,
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tower::ServiceExt;

const PHONE: &str = "/v26.0/1000000000000201/media";
const TYPE: &str = "multipart/form-data; boundary=test-boundary";
#[derive(Debug)]
struct Time(AtomicU64);
impl Clock for Time {
    fn now_seconds(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}
fn config(args: &[&str]) -> Config {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .try_get_matches_from(std::iter::once("palomar").chain(args.iter().copied()))
        .unwrap();
    Config::from_arg_matches(&matches).unwrap()
}
fn app(args: &[&str]) -> Router {
    router(AppState::new(config(args)).unwrap())
}
fn form(data: &[u8], mime: &str, fields: &[(&str, &str)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (key, value) in fields {
        body.extend_from_slice(format!("--test-boundary\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n").as_bytes());
    }
    body.extend_from_slice(format!("--test-boundary\r\nContent-Disposition: form-data; name=\"file\"; filename=\"../sample.txt\"\r\nContent-Type: {mime}\r\n\r\n").as_bytes());
    body.extend_from_slice(data);
    body.extend_from_slice(b"\r\n--test-boundary--\r\n");
    body
}
fn upload(data: &[u8], mime: &str) -> Request<Body> {
    upload_with(
        data,
        mime,
        &[("messaging_product", "whatsapp")],
        Some("Bearer EMULATOR_TOKEN"),
    )
}
fn upload_with(
    data: &[u8],
    mime: &str,
    fields: &[(&str, &str)],
    token: Option<&str>,
) -> Request<Body> {
    let mut request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(PHONE)
        .header("content-type", TYPE);
    if let Some(token) = token {
        request = request.header("authorization", token);
    }
    request.body(Body::from(form(data, mime, fields))).unwrap()
}
async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone().oneshot(request).await.unwrap()
}
async fn json(response: Response) -> Value {
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}
fn resource(method: Method, uri: &str, auth: bool) -> Request<Body> {
    let mut request = Request::builder()
        .header("host", "localhost:4590")
        .method(method)
        .uri(uri);
    if auth {
        request = request.header("authorization", "Bearer EMULATOR_TOKEN");
    }
    request.body(Body::empty()).unwrap()
}
async fn path(app: &Router, id: &str) -> String {
    let response = send(app, resource(Method::GET, &format!("/v26.0/{id}"), true)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let metadata = json(response).await;
    let url = reqwest::Url::parse(metadata["url"].as_str().unwrap()).unwrap();
    format!("{}?{}", url.path(), url.query().unwrap())
}

#[tokio::test]
async fn binary_round_trip_metadata_delete_and_reset() {
    let app = app(&["--auth-mode", "strict"]);
    let bytes = b"%PDF-1.7\n\0\xff\x80\r\n--test-boundary-is-file-content\nsecret-content";
    let response = send(&app, upload(bytes, "application/pdf")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let id = json(response).await["id"].as_str().unwrap().to_owned();
    let metadata =
        json(send(&app, resource(Method::GET, &format!("/v26.0/{id}"), true)).await).await;
    assert_eq!(metadata["sha256"], format!("{:x}", Sha256::digest(bytes)));
    assert_eq!(metadata["file_size"], bytes.len());
    assert_eq!(metadata["mime_type"], "application/pdf");
    let url = path(&app, &id).await;
    assert_eq!(
        send(&app, resource(Method::GET, &url, false))
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let response = send(&app, resource(Method::GET, &url, true)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "application/pdf");
    assert_eq!(
        response.headers()["content-length"],
        bytes.len().to_string()
    );
    assert_eq!(response.headers()["content-disposition"], "attachment");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert_eq!(
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .as_ref(),
        bytes
    );
    let head = send(&app, resource(Method::HEAD, &url, true)).await;
    assert_eq!(head.status(), StatusCode::OK);
    assert_eq!(head.headers()["content-length"], bytes.len().to_string());
    assert!(
        head.into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .is_empty()
    );
    let state = json(send(&app, resource(Method::GET, "/_palomar/state", false)).await).await;
    assert_eq!(state["data"]["media"][&id]["filename"], "sample.txt");
    assert!(!state.to_string().contains("secret-content"));
    let list = json(send(&app, resource(Method::GET, "/_palomar/media", false)).await).await;
    assert_eq!(list["data"].as_array().unwrap().len(), 1);
    assert_eq!(
        send(
            &app,
            resource(
                Method::DELETE,
                &format!("/v26.0/{id}?phone_number_id=wrong"),
                true
            )
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(&app, resource(Method::GET, &url, true)).await.status(),
        StatusCode::OK
    );
    let deleted = send(
        &app,
        resource(Method::DELETE, &format!("/v26.0/{id}"), true),
    )
    .await;
    assert_eq!(json(deleted).await, serde_json::json!({"success":true}));
    assert_eq!(
        send(&app, resource(Method::GET, &url, true)).await.status(),
        StatusCode::NOT_FOUND
    );
    let id2 = json(send(&app, upload(b"hello", "text/plain")).await).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let url2 = path(&app, &id2).await;
    send(&app, resource(Method::POST, "/_palomar/reset", false)).await;
    assert_eq!(
        send(&app, resource(Method::GET, &url2, true))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let id3 = json(send(&app, upload(b"hello", "text/plain")).await).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(id2, id3);
}

#[tokio::test]
async fn real_formdata_client_wire_payload_uploads_unchanged() {
    let app = app(&[]);
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(PHONE)
        .header("authorization", "Bearer test")
        .header(
            "content-type",
            include_str!("fixtures/browser-upload-content-type.txt"),
        )
        .body(Body::from(
            include_bytes!("fixtures/browser-upload.bin").as_slice(),
        ))
        .unwrap();
    let response = send(&app, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let id = json(response).await["id"].as_str().unwrap().to_owned();
    let url = path(&app, &id).await;
    let response = send(&app, resource(Method::GET, &url, true)).await;
    assert_eq!(
        response.into_body().collect().await.unwrap().to_bytes(),
        Bytes::from_static(b"\x89PNG\r\n\x1a\n\0\xff\x80")
    );
}

#[tokio::test]
async fn upload_auth_precedence_matches_other_graph_routes() {
    let app = app(&["--auth-mode", "strict"]);
    for (token, body_token, status) in [
        (None, "EMULATOR_TOKEN", StatusCode::OK),
        (
            Some("Bearer wrong"),
            "EMULATOR_TOKEN",
            StatusCode::UNAUTHORIZED,
        ),
        (Some("Basic x"), "EMULATOR_TOKEN", StatusCode::UNAUTHORIZED),
        (Some("Bearer EMULATOR_TOKEN"), "wrong", StatusCode::OK),
        (None, "wrong", StatusCode::UNAUTHORIZED),
    ] {
        assert_eq!(
            send(
                &app,
                upload_with(
                    b"hello",
                    "text/plain",
                    &[
                        ("messaging_product", "whatsapp"),
                        ("access_token", body_token)
                    ],
                    token
                )
            )
            .await
            .status(),
            status
        );
    }
    let mut query = upload_with(
        b"hello",
        "text/plain",
        &[("messaging_product", "whatsapp")],
        None,
    );
    *query.uri_mut() = format!("{PHONE}?access_token=EMULATOR_TOKEN")
        .parse()
        .unwrap();
    assert_eq!(send(&app, query).await.status(), StatusCode::OK);
    // Bad headers fail without polling an unending body.
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(PHONE)
        .header("authorization", "Basic x")
        .body(Body::new(
            Body::empty().with_trailers(std::future::pending()),
        ))
        .unwrap();
    assert_eq!(send(&app, request).await.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn upload_validation_and_storage_budget_are_atomic() {
    let app = app(&["--media-store-bytes", "16"]);
    for (bytes, mime, fields) in [
        (
            b"bad".as_slice(),
            "image/png",
            vec![("messaging_product", "whatsapp")],
        ),
        (b"", "text/plain", vec![("messaging_product", "whatsapp")]),
        (b"x", "text/html", vec![("messaging_product", "whatsapp")]),
        (b"x", "text/plain", vec![("messaging_product", "wrong")]),
        (b"x", "text/plain", vec![]),
        (
            b"x",
            "text/plain",
            vec![("messaging_product", "whatsapp"), ("type", "image/png")],
        ),
    ] {
        let response = send(&app, upload_with(bytes, mime, &fields, Some("Bearer test"))).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(json(response).await["error"]["code"], 131_053);
    }
    let id = json(send(&app, upload(b"1234567890", "text/plain")).await).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        send(&app, upload(b"1234567", "text/plain")).await.status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    send(
        &app,
        resource(Method::DELETE, &format!("/v26.0/{id}"), true),
    )
    .await;
    assert_eq!(
        send(&app, upload(b"1234567", "text/plain")).await.status(),
        StatusCode::OK
    );
    send(&app, resource(Method::POST, "/_palomar/reset", false)).await;
    assert_eq!(
        send(&app, upload(b"1234567890123456", "text/plain"))
            .await
            .status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn signed_urls_expire_and_origin_ignores_host_header() {
    let time = Arc::new(Time(AtomicU64::new(1000)));
    let state = AppState::with_clock(
        config(&[])
            .with_public_url("https://emulator.example")
            .unwrap(),
        time.clone(),
    );
    let app = router(state);
    let id = json(send(&app, upload(b"hello", "text/plain")).await).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut request = resource(Method::GET, &format!("/v26.0/{id}"), true);
    request
        .headers_mut()
        .insert("host", "attacker.example".parse().unwrap());
    assert_eq!(send(&app, request).await.status(), StatusCode::FORBIDDEN);
    let metadata =
        json(send(&app, resource(Method::GET, &format!("/v26.0/{id}"), true)).await).await;
    assert!(
        metadata["url"]
            .as_str()
            .unwrap()
            .starts_with("https://emulator.example/_media/")
    );
    let url = path(&app, &id).await;
    let corrupt = url.replace("expires=1300", "expires=9999");
    assert_eq!(
        send(&app, resource(Method::GET, &corrupt, true))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    time.0.store(1300, Ordering::SeqCst);
    assert_eq!(
        send(&app, resource(Method::GET, &url, true)).await.status(),
        StatusCode::FORBIDDEN
    );
    let fresh = path(&app, &id).await;
    assert_eq!(
        send(&app, resource(Method::GET, &fresh, true))
            .await
            .status(),
        StatusCode::OK
    );
}

#[test]
fn public_url_rejects_credentials_paths_and_non_http_schemes() {
    for value in [
        "https://user:secret@example.com",
        "https://example.com/path",
        "https://example.com?token=x",
        "https://example.com/#x",
        "file:///etc/passwd",
        "invalid",
    ] {
        assert!(config(&[]).with_public_url(value).is_err());
    }
}

#[tokio::test]
async fn oversized_uploads_fail_before_storage() {
    let app = app(&[]);
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(PHONE)
        .header("authorization", "Bearer test")
        .header("content-length", "104923137")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        send(&app, request).await.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let mut png = vec![0; 5 * 1024 * 1024 + 1];
    png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    assert_eq!(
        send(&app, upload(&png, "image/png")).await.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let state = json(send(&app, resource(Method::GET, "/_palomar/media", false)).await).await;
    assert_eq!(state["data"], serde_json::json!([]));
}

#[tokio::test]
async fn reset_cancels_pending_uploads_and_releases_capacity() {
    let app = app(&[]);
    let (started, observed) = tokio::sync::oneshot::channel();
    let body = Body::new(Body::empty().with_trailers(async move {
        started.send(()).unwrap();
        std::future::pending().await
    }));
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(PHONE)
        .header("authorization", "Bearer test")
        .header("content-type", TYPE)
        .body(body)
        .unwrap();
    let other = app.clone();
    let pending = tokio::spawn(async move { send(&other, request).await });
    observed.await.unwrap();
    send(&app, resource(Method::POST, "/_palomar/reset", false)).await;
    assert_eq!(pending.await.unwrap().status(), StatusCode::CONFLICT);
    assert_eq!(
        send(&app, upload(b"hello", "text/plain")).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn limits_concurrent_uploads_without_reading_the_third_body() {
    let app = app(&[]);
    let mut pending = Vec::new();
    for _ in 0..2 {
        let (started, observed) = tokio::sync::oneshot::channel();
        let body = Body::new(Body::empty().with_trailers(async move {
            started.send(()).unwrap();
            std::future::pending().await
        }));
        let request = Request::builder()
            .header("host", "localhost:4590")
            .method(Method::POST)
            .uri(PHONE)
            .header("authorization", "Bearer test")
            .header("content-type", TYPE)
            .body(body)
            .unwrap();
        let other = app.clone();
        pending.push(tokio::spawn(async move { send(&other, request).await }));
        observed.await.unwrap();
    }
    assert_eq!(
        send(&app, upload(b"hello", "text/plain")).await.status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    send(&app, resource(Method::POST, "/_palomar/reset", false)).await;
    for upload in pending {
        assert_eq!(upload.await.unwrap().status(), StatusCode::CONFLICT);
    }
    assert_eq!(
        send(&app, upload(b"hello", "text/plain")).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn limits_file_count_and_supports_graph_fields() {
    let app = app(&[]);
    for _ in 0..128 {
        assert_eq!(
            send(&app, upload(b"x", "text/plain")).await.status(),
            StatusCode::OK
        );
    }
    assert_eq!(
        send(&app, upload(b"x", "text/plain")).await.status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    let list = json(send(&app, resource(Method::GET, "/_palomar/media", false)).await).await;
    let id = list["data"][0]["id"].as_str().unwrap();
    let selected = json(
        send(
            &app,
            resource(
                Method::GET,
                &format!("/v26.0/{id}?fields=mime_type,file_size"),
                true,
            ),
        )
        .await,
    )
    .await;
    assert_eq!(
        selected,
        serde_json::json!({"id":id,"mime_type":"text/plain","file_size":1})
    );
    assert_eq!(
        send(
            &app,
            resource(Method::GET, &format!("/v26.0/{id}?fields=unknown"), true)
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
    send(
        &app,
        resource(Method::DELETE, &format!("/v26.0/{id}"), true),
    )
    .await;
    assert_eq!(
        send(&app, upload(b"x", "text/plain")).await.status(),
        StatusCode::OK
    );
}

async fn live_event(stream: &mut Body) -> Value {
    let frame = tokio::time::timeout(std::time::Duration::from_secs(5), stream.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    let text = std::str::from_utf8(&frame).unwrap();
    serde_json::from_str(
        text.lines()
            .find_map(|line| line.strip_prefix("data:"))
            .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn media_events_publish_metadata_before_request_completion_without_file_bytes() {
    let app = app(&[]);
    let mut stream = send(&app, resource(Method::GET, "/_palomar/events", false))
        .await
        .into_body();
    assert_eq!(live_event(&mut stream).await["type"], "snapshot");
    assert_eq!(live_event(&mut stream).await["type"], "request_recorded");
    let response = send(
        &app,
        upload_with(
            b"private file content",
            "text/plain",
            &[
                ("messaging_product", "whatsapp"),
                ("access_token", "private-token"),
            ],
            None,
        ),
    )
    .await;
    let id = json(response).await["id"].as_str().unwrap().to_owned();
    let stored = live_event(&mut stream).await;
    assert_eq!(stored["type"], "media_stored");
    assert_eq!(stored["data"]["id"], id);
    assert!(!stored.to_string().contains("private"));
    assert_eq!(stored["data"]["file_size"], 20);
    let logged = live_event(&mut stream).await;
    assert_eq!(logged["type"], "request_recorded");
    assert!(stored["id"].as_u64().unwrap() < logged["id"].as_u64().unwrap());
    send(
        &app,
        resource(Method::DELETE, &format!("/v26.0/{id}"), true),
    )
    .await;
    let deleted = live_event(&mut stream).await;
    assert_eq!(deleted["type"], "media_deleted");
    assert_eq!(deleted["data"], id);
}

#[tokio::test]
async fn invalid_query_credentials_are_rejected_before_polling_upload_bytes() {
    let app = app(&["--auth-mode", "strict"]);
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("{PHONE}?access_token=wrong"))
        .header("content-type", TYPE)
        .body(Body::new(
            Body::empty().with_trailers(std::future::pending()),
        ))
        .unwrap();
    assert_eq!(send(&app, request).await.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test(start_paused = true)]
async fn body_authentication_is_bounded_and_must_precede_the_file() {
    let app = app(&["--auth-mode", "strict"]);
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(PHONE)
        .header("content-type", TYPE)
        .body(Body::new(
            Body::empty().with_trailers(std::future::pending()),
        ))
        .unwrap();
    // The bounded preamble deadline terminates a peer that never supplies credentials.
    assert_eq!(send(&app, request).await.status(), StatusCode::UNAUTHORIZED);
    let request = upload_with(
        b"hello",
        "text/plain",
        &[("messaging_product", "whatsapp")],
        None,
    );
    assert_eq!(send(&app, request).await.status(), StatusCode::UNAUTHORIZED);
    let request = upload_with(
        b"hello",
        "text/plain",
        &[("access_token", &"a".repeat(17000))],
        None,
    );
    assert_eq!(send(&app, request).await.status(), StatusCode::UNAUTHORIZED);
    // Normal authenticated uploads still have their full permits after failed preambles.
    assert_eq!(
        send(&app, upload(b"hello", "text/plain")).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn unauthenticated_file_parts_are_rejected_without_polling_file_bytes() {
    use futures_util::StreamExt;
    let app = app(&["--auth-mode", "strict"]);
    let polls = Arc::new(AtomicU64::new(0));
    let counter = polls.clone();
    let stream = futures_util::stream::iter([
        Bytes::from_static(b"--test-boundary\r\nContent-Disposition: form-data; name=\"file\"; filename=\"sample.txt\"\r\nContent-Type: text/plain\r\n\r\n"),
        Bytes::from_static(b"file bytes must not be polled\r\n--test-boundary--\r\n"),
    ]).map(move |chunk| {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok::<_, std::io::Error>(chunk)
    });
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(PHONE)
        .header("content-type", TYPE)
        .body(Body::from_stream(stream))
        .unwrap();
    assert_eq!(send(&app, request).await.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(polls.load(Ordering::SeqCst), 1);
    assert_eq!(
        send(&app, upload(b"hello", "text/plain")).await.status(),
        StatusCode::OK
    );
}

fn simulator_upload(query: &str, data: &[u8], mime: &str) -> Request<Body> {
    Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("/_palomar/media{query}"))
        .header("content-type", TYPE)
        .body(Body::from(form(data, mime, &[])))
        .unwrap()
}

#[tokio::test]
async fn simulator_uploads_inbound_media_without_a_graph_token() {
    let app = app(&["--auth-mode", "strict"]);
    let response = send(
        &app,
        simulator_upload("?phone_number_id=1000000000000201", b"hello", "text/plain"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let id = json(response).await["id"].as_str().unwrap().to_owned();
    assert!(id.bytes().all(|byte| byte.is_ascii_digit()));
    // The business downloads it with its own token, like any inbound media.
    let download = send(&app, resource(Method::GET, &path(&app, &id).await, true)).await;
    assert_eq!(download.status(), StatusCode::OK);
    assert_eq!(
        &download.into_body().collect().await.unwrap().to_bytes()[..],
        b"hello"
    );

    // The simulated user then sends it; the business receives the same media ID.
    let inbound = send(
        &app,
        Request::builder()
            .header("host", "localhost:4590")
            .method(Method::POST)
            .uri("/_palomar/sessions/15551230001/messages")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({
                    "phone_number_id": "1000000000000201",
                    "type": "document",
                    "document": {"id": id}
                })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(inbound.status(), StatusCode::OK);
    let message = json(inbound).await;
    assert_eq!(message["data"]["direction"], "inbound");
    assert_eq!(message["data"]["media"]["id"], id.as_str());
    assert_eq!(message["data"]["media"]["filename"], "sample.txt");

    let missing = send(&app, simulator_upload("", b"hello", "text/plain")).await;
    assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
    let unknown = send(
        &app,
        simulator_upload("?phone_number_id=999", b"hello", "text/plain"),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);
    let invalid = send(
        &app,
        simulator_upload(
            "?phone_number_id=1000000000000201",
            b"not a png",
            "image/png",
        ),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
}

const START: u64 = 1_700_000_000;
const DAY: u64 = 86_400;
fn timed_app() -> (Router, AppState, Arc<Time>) {
    let time = Arc::new(Time(AtomicU64::new(START)));
    let state = AppState::with_clock(config(&["--media-store-bytes", "16"]), time.clone());
    (router(state.clone()), state, time)
}
async fn media_message(app: &Router, id: &str, inbound: bool) -> Response {
    let uri = if inbound {
        "/_palomar/sessions/15551230001/messages"
    } else {
        "/v26.0/1000000000000201/messages"
    };
    let body = serde_json::json!({"messaging_product":"whatsapp","to":"15551230001",
        "phone_number_id":"1000000000000201","type":"document","document":{"id":id}});
    send(
        app,
        Request::builder()
            .method(Method::POST)
            .uri(uri)
            .header("host", "localhost:4590")
            .header("authorization", "Bearer EMULATOR_TOKEN")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await
}

#[tokio::test(start_paused = true)]
async fn api_media_expires_at_thirty_days_even_when_its_download_url_is_fresh() {
    let (app, _, time) = timed_app();
    let id = json(send(&app, upload(b"first file", "text/plain")).await).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    time.0.store(START + 30 * DAY - 1, Ordering::SeqCst);
    let fresh_url = path(&app, &id).await;
    assert_eq!(
        send(&app, resource(Method::GET, &fresh_url, true))
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        media_message(&app, &id, false).await.status(),
        StatusCode::OK
    );
    time.0.store(START + 30 * DAY, Ordering::SeqCst);
    let expired = send(&app, resource(Method::GET, &format!("/v26.0/{id}"), true)).await;
    assert_eq!(expired.status(), StatusCode::NOT_FOUND);
    assert_eq!(json(expired).await["error"]["code"], 100);
    assert_eq!(
        send(&app, resource(Method::GET, &fresh_url, true))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        media_message(&app, &id, false).await.status(),
        StatusCode::BAD_REQUEST
    );
    // Send/upload cleanup releases the expired bytes without deleting message history.
    let state = json(send(&app, resource(Method::GET, "/_palomar/state", false)).await).await;
    assert!(state["data"]["media"].get(&id).is_none());
    assert_eq!(state["data"]["messages"].as_array().unwrap().len(), 1);
    assert_eq!(
        send(&app, upload(b"replacement file", "text/plain"))
            .await
            .status(),
        StatusCode::OK
    );
}

#[tokio::test(start_paused = true)]
async fn simulator_media_uses_seven_days_and_cannot_be_reused_after_expiry() {
    let (app, _, time) = timed_app();
    let mut request = upload(b"user file", "text/plain");
    *request.uri_mut() = "/_palomar/media?phone_number_id=1000000000000201"
        .parse()
        .unwrap();
    let id = json(send(&app, request).await).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        media_message(&app, &id, true).await.status(),
        StatusCode::OK
    );
    let state = json(send(&app, resource(Method::GET, "/_palomar/state", false)).await).await;
    assert_eq!(state["data"]["media"][&id]["expires_at"], START + 7 * DAY);
    time.0.store(START + 7 * DAY - 1, Ordering::SeqCst);
    let url = path(&app, &id).await;
    assert_eq!(
        send(&app, resource(Method::GET, &url, true)).await.status(),
        StatusCode::OK
    );
    time.0.store(START + 7 * DAY, Ordering::SeqCst);
    assert_eq!(
        send(&app, resource(Method::GET, &url, true)).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        media_message(&app, &id, true).await.status(),
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn voicemail_announcements_keep_their_documented_lifetime_exemption() {
    let time = Arc::new(Time(AtomicU64::new(START)));
    let app = router(AppState::with_clock(config(&[]), time.clone()));
    let response = send(
        &app,
        upload_with(
            b"OggS\0\x02\0\0OpusHead\x01\x01",
            "audio/ogg",
            &[
                ("messaging_product", "whatsapp"),
                ("use_case", "call_voicemail_announcement"),
            ],
            Some("Bearer EMULATOR_TOKEN"),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let id = json(response).await["id"].as_str().unwrap().to_owned();
    time.0.store(START + 365 * DAY, Ordering::SeqCst);
    let url = path(&app, &id).await;
    assert_eq!(
        send(&app, resource(Method::GET, &url, true)).await.status(),
        StatusCode::OK
    );
    // An unrelated upload performs expiry cleanup; the announcement must remain.
    assert_eq!(
        send(&app, upload(b"x", "text/plain")).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        send(&app, resource(Method::GET, &format!("/v26.0/{id}"), true))
            .await
            .status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn manual_business_time_expires_signed_urls_and_retained_media() {
    let state = AppState::with_clock(
        config(&["--manual-time", "--manual-time-start", "1000"]),
        Arc::new(Time(AtomicU64::new(1000))),
    );
    let app = router(state.clone());
    let id = json(send(&app, upload(b"hello", "text/plain")).await).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let url = path(&app, &id).await;
    for (millis, expected) in [(299_000, StatusCode::OK), (300_000, StatusCode::FORBIDDEN)] {
        let response = send(
            &app,
            Request::builder()
                .method(Method::POST)
                .uri("/_palomar/time/advance")
                .header("host", "localhost:4590")
                .header("content-type", "application/json")
                .body(Body::from(format!("{{\"to_ms\":{millis}}}")))
                .unwrap(),
        )
        .await;
        assert_eq!(json(response).await["completed"], true);
        assert_eq!(
            send(&app, resource(Method::GET, &url, true)).await.status(),
            expected
        );
    }
    let response = send(
        &app,
        Request::builder()
            .method(Method::POST)
            .uri("/_palomar/time/advance")
            .header("host", "localhost:4590")
            .header("content-type", "application/json")
            .body(Body::from("{\"to_ms\":2592000000}"))
            .unwrap(),
    )
    .await;
    assert_eq!(json(response).await["completed"], true);
    assert_eq!(
        send(&app, resource(Method::GET, &format!("/v26.0/{id}"), true))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}
