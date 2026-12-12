//! Media sent by `link` downloads before it is sent, and fails with Meta's `131053`
//! when the download or its file cannot be used. A loopback server hosts the files.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
    response::IntoResponse,
    routing::get,
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::net::TcpListener;
use tower::ServiceExt;

const PHONE: &str = "/v26.0/1000000000000201";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

fn application() -> Router {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    router(AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap())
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
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// Host the test files on a loopback port and return its base URL.
async fn files() -> String {
    let service = Router::new()
        .route(
            "/aloe.png",
            get(|| async { ([(header::CONTENT_TYPE, "image/png")], PNG) }),
        )
        .route("/untyped.png", get(|| async { PNG.to_vec() }))
        .route(
            "/fake.png",
            get(|| async { ([(header::CONTENT_TYPE, "image/jpeg")], PNG) }),
        )
        .route(
            "/notes.txt",
            get(|| async { ([(header::CONTENT_TYPE, "text/plain")], "Hello") }),
        )
        .route(
            "/missing.png",
            get(|| async { StatusCode::NOT_FOUND.into_response() }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    base
}

async fn send(app: &Router, kind: &str, object: Value) -> String {
    let (status, body) = call(
        app,
        Method::POST,
        &format!("{PHONE}/messages"),
        Some(json!({"messaging_product":"whatsapp","to":"15551230001","type":kind,kind:object})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["messages"][0]["id"].as_str().unwrap().into()
}

/// Wait for a message to leave `accepted`, and return it.
async fn settled(app: &Router, id: &str) -> Value {
    for _ in 0..200 {
        let (_, body) = call(app, Method::GET, "/_palomar/conversations", None).await;
        if let Some(message) = body["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|message| message["id"] == id && message["status"] != "accepted")
        {
            return message.clone();
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("message {id} never settled");
}

/// The `messages` status webhooks recorded for a message.
async fn statuses(app: &Router, id: &str) -> Vec<Value> {
    let (_, hooks) = call(app, Method::GET, "/_palomar/webhooks", None).await;
    hooks["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hook| serde_json::from_str::<Value>(hook["body"].as_str().unwrap()).unwrap())
        .filter_map(|body| {
            body["entry"][0]["changes"][0]["value"]["statuses"][0]
                .as_object()
                .cloned()
        })
        .filter(|status| status["id"] == id)
        .map(Value::Object)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires permission to bind and connect to a loopback socket; CI runs this explicitly"]
async fn linked_media_downloads_before_sending_and_records_its_file() {
    let (app, base) = (application(), files().await);
    let image = send(
        &app,
        "image",
        json!({"link": format!("{base}/aloe.png"), "caption": "Aloe"}),
    )
    .await;
    let message = settled(&app, &image).await;
    assert_ne!(message["status"], "failed", "{message}");
    let media = &message["media"];
    assert_eq!(media["link"], format!("{base}/aloe.png"));
    assert_eq!(media["id"], "");
    assert_eq!(media["mime_type"], "image/png");
    assert_eq!(media["file_size"], PNG.len());
    assert_eq!(media["sha256"].as_str().unwrap().len(), 64);

    // Without a Content-Type, the extension decides; documents take their name from the link.
    let untyped = send(
        &app,
        "image",
        json!({"link": format!("{base}/untyped.png")}),
    )
    .await;
    assert_ne!(settled(&app, &untyped).await["status"], "failed");
    let document = send(
        &app,
        "document",
        json!({"link": format!("{base}/notes.txt")}),
    )
    .await;
    let message = settled(&app, &document).await;
    assert_eq!(message["media"]["filename"], "notes.txt");
    assert_eq!(message["media"]["mime_type"], "text/plain");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires permission to bind and connect to a loopback socket; CI runs this explicitly"]
async fn unusable_links_fail_with_a_media_upload_error() {
    let (app, base) = (application(), files().await);
    for (kind, path, details) in [
        ("image", "missing.png", "The media link returned HTTP 404."),
        (
            "image",
            "fake.png",
            "File bytes do not match the declared media format.",
        ),
        (
            "video",
            "aloe.png",
            "The media link is image/png, which a video message does not support.",
        ),
    ] {
        let id = send(&app, kind, json!({"link": format!("{base}/{path}")})).await;
        let message = settled(&app, &id).await;
        assert_eq!(message["status"], "failed", "{path}");
        let failed = statuses(&app, &id).await;
        assert_eq!(failed.len(), 1, "{path}: {failed:?}");
        assert_eq!(failed[0]["status"], "failed");
        assert_eq!(
            failed[0]["errors"],
            json!([{"code":131_053,"title":"Media upload error","message":"Media upload error","error_data":{"details":details}}]),
            "{path}"
        );
    }
    // Interactive CTA URL headers download the same way.
    let id = send(
        &app,
        "interactive",
        json!({"type":"cta_url","header":{"type":"image","image":{"link":format!("{base}/missing.png")}},"body":{"text":"See dates"},"action":{"name":"cta_url","parameters":{"display_text":"See Dates","url":"https://example.com"}}}),
    )
    .await;
    assert_eq!(settled(&app, &id).await["status"], "failed");
    assert_eq!(statuses(&app, &id).await[0]["errors"][0]["code"], 131_053);
}
