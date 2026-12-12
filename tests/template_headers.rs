//! Media and location template headers use upload handles and real media over the router.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{config::Config, router, state::AppState};
use serde_json::{Value, json};
use tower::ServiceExt;

const MESSAGES: &str = "/v26.0/1000000000000201/messages";
const WABA: &str = "/v26.0/1000000000000101/message_templates";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nheader-image";
const PDF: &[u8] = b"%PDF-1.4 header";

fn application() -> Router {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--no-auto-review-templates"]);
    router(AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap())
}
async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    (
        status,
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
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
    send(app, request).await
}
/// Meta's two upload steps, returning the file handle.
async fn handle(app: &Router, file_type: &str, bytes: &[u8]) -> String {
    let path = format!(
        "/v26.0/1000000000000001/uploads?file_name=sample&file_length={}&file_type={file_type}",
        bytes.len()
    );
    let session = call(app, Method::POST, &path, None).await.1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("/v26.0/{session}"))
        .header("authorization", "OAuth EMULATOR_TOKEN")
        .header("file_offset", "0")
        .body(Body::from(bytes.to_vec()))
        .unwrap();
    send(app, request).await.1["h"].as_str().unwrap().to_owned()
}
/// Upload sendable media for the seeded business number.
async fn media(app: &Router, mime: &str, bytes: &[u8]) -> String {
    let mut body = format!("--media\r\nContent-Disposition: form-data; name=\"messaging_product\"\r\n\r\nwhatsapp\r\n--media\r\nContent-Disposition: form-data; name=\"file\"; filename=\"menu.pdf\"\r\nContent-Type: {mime}\r\n\r\n").into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\r\n--media--\r\n");
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri("/v26.0/1000000000000201/media")
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "multipart/form-data; boundary=media")
        .body(Body::from(body))
        .unwrap();
    let (status, value) = send(app, request).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value["id"].as_str().unwrap().to_owned()
}
async fn create(app: &Router, name: &str, header: Value) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        WABA,
        Some(json!({"name":name,"language":"en_US","category":"UTILITY","components":[header,{"type":"BODY","text":"Your order is ready."}]})),
    )
    .await
}
async fn approved(app: &Router, name: &str, header: Value) {
    let (status, created) = create(app, name, header).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let review = format!(
        "/_palomar/templates/{}/review",
        created["id"].as_str().unwrap()
    );
    call(
        app,
        Method::POST,
        &review,
        Some(json!({"status":"APPROVED"})),
    )
    .await;
}
async fn deliver(app: &Router, name: &str, header: Value) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        MESSAGES,
        Some(json!({"messaging_product":"whatsapp","to":"15551230001","type":"template","template":{"name":name,"language":{"code":"en_US"},"components":[{"type":"header","parameters":[header]}]}})),
    )
    .await
}
async fn last_template(app: &Router) -> Value {
    let messages = call(app, Method::GET, "/_palomar/conversations", None)
        .await
        .1["data"]
        .clone();
    messages.as_array().unwrap().last().unwrap()["template"].clone()
}

#[tokio::test]
async fn media_headers_need_an_upload_handle_of_their_type_and_location_headers_none() {
    let app = application();
    let image = handle(&app, "image/png", PNG).await;
    let pdf = handle(&app, "application/pdf", PDF).await;
    for (index, (header, ok)) in [
        (
            json!({"type":"HEADER","format":"IMAGE","example":{"header_handle":[image]}}),
            true,
        ),
        (
            json!({"type":"header","format":"document","example":{"header_handle":[pdf]}}),
            true,
        ),
        (json!({"type":"header","format":"location"}), true),
        (
            json!({"type":"HEADER","format":"IMAGE","example":{"header_handle":[pdf]}}),
            false,
        ),
        (
            json!({"type":"HEADER","format":"VIDEO","example":{"header_handle":[image]}}),
            false,
        ),
        (
            json!({"type":"HEADER","format":"IMAGE","example":{"header_handle":["4::unknown"]}}),
            false,
        ),
        (json!({"type":"HEADER","format":"IMAGE"}), false),
        (
            json!({"type":"HEADER","format":"IMAGE","example":{"header_handle":[image, image]}}),
            false,
        ),
        (
            json!({"type":"HEADER","format":"IMAGE","text":"Hi","example":{"header_handle":[image]}}),
            false,
        ),
        (
            json!({"type":"HEADER","format":"LOCATION","example":{"header_handle":[image]}}),
            false,
        ),
        (
            json!({"type":"HEADER","format":"GIF","example":{"header_handle":[image]}}),
            false,
        ),
        (json!({"type":"HEADER","format":"TEXT"}), false),
    ]
    .into_iter()
    .enumerate()
    {
        let (status, body) = create(&app, &format!("header_{index}"), header.clone()).await;
        assert_eq!(status == StatusCode::OK, ok, "{header}: {body}");
    }
}

#[tokio::test]
async fn media_headers_send_uploaded_ids_or_unfetched_links_and_reject_mismatches() {
    let app = application();
    let image = handle(&app, "image/png", PNG).await;
    approved(
        &app,
        "order_image",
        json!({"type":"HEADER","format":"IMAGE","example":{"header_handle":[image]}}),
    )
    .await;
    let uploaded = media(&app, "image/png", PNG).await;
    // Meta media IDs are numeric, which SDKs such as Pywa rely on to recognize them.
    assert!(
        uploaded.bytes().all(|byte| byte.is_ascii_digit()),
        "{uploaded}"
    );
    let document = media(&app, "application/pdf", PDF).await;
    for (header, code) in [
        (json!({"type":"video","video":{"id":uploaded}}), 132_012),
        (
            json!({"type":"image","image":{"id":uploaded,"link":"https://example.test/a.png"}}),
            132_012,
        ),
        (json!({"type":"image","image":{}}), 132_012),
        (
            json!({"type":"image","image":{"link":"javascript:alert(1)"}}),
            132_012,
        ),
        (json!({"type":"text","text":"Hi"}), 132_012),
    ] {
        let (status, body) = deliver(&app, "order_image", header.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{header}: {body}");
        assert_eq!(body["error"]["code"], code, "{header}");
    }
    let missing = call(
        &app,
        Method::POST,
        MESSAGES,
        Some(json!({"messaging_product":"whatsapp","to":"15551230001","type":"template","template":{"name":"order_image","language":{"code":"en_US"}}})),
    )
    .await;
    assert_eq!(missing.1["error"]["code"], 132_000, "{}", missing.1);
    // A PDF upload is not an image.
    assert_eq!(
        deliver(
            &app,
            "order_image",
            json!({"type":"image","image":{"id":document}})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let (status, body) = deliver(
        &app,
        "order_image",
        json!({"type":"image","image":{"id":uploaded}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let header = &last_template(&app).await["header_attachment"];
    assert_eq!(header["type"], "media");
    assert_eq!(header["media"]["id"], uploaded);
    assert_eq!(header["media"]["kind"], "image");
    // Meta's template-media example sends a public link, which is never fetched.
    let (status, body) = deliver(
        &app,
        "order_image",
        json!({"type":"image","image":{"link":"https://URL"}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        last_template(&app).await["header_attachment"],
        json!({"type":"link","kind":"image","link":"https://URL"})
    );
}

#[tokio::test]
async fn document_headers_keep_pywas_filename_and_location_headers_take_metas_location() {
    let app = application();
    let pdf = handle(&app, "application/pdf", PDF).await;
    approved(
        &app,
        "order_document",
        json!({"type":"HEADER","format":"DOCUMENT","example":{"header_handle":[pdf]}}),
    )
    .await;
    let (status, body) = deliver(
        &app,
        "order_document",
        json!({"type":"document","document":{"link":"https://example.test/menu.pdf","filename":"menu.pdf"}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        last_template(&app).await["header_attachment"],
        json!({"type":"link","kind":"document","link":"https://example.test/menu.pdf","filename":"menu.pdf"})
    );
    approved(
        &app,
        "order_delivery",
        json!({"type":"HEADER","format":"LOCATION"}),
    )
    .await;
    // Meta's location header parameter, with string coordinates.
    let (status, body) = deliver(
        &app,
        "order_delivery",
        json!({"type":"location","location":{"latitude":"37.44211676562361","longitude":"-122.16155960083124","name":"Philz Coffee","address":"101 Forest Ave, Palo Alto, CA 94301"}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        last_template(&app).await["header_attachment"],
        json!({"type":"location","location":{"latitude":37.442_116_765_623_61,"longitude":-122.161_559_600_831_24,"name":"Philz Coffee","address":"101 Forest Ave, Palo Alto, CA 94301"}})
    );
    assert_eq!(
        deliver(
            &app,
            "order_delivery",
            json!({"type":"image","image":{"link":"https://URL"}})
        )
        .await
        .1["error"]["code"],
        132_012
    );
}

#[tokio::test]
async fn invalid_location_headers_are_rejected_without_accepting_a_message() {
    let app = application();
    approved(
        &app,
        "delivery_location",
        json!({"type":"HEADER","format":"LOCATION"}),
    )
    .await;
    for location in [
        json!({"latitude":91,"longitude":0}),
        json!({"latitude":0,"longitude":-181}),
        json!({"latitude":"NaN","longitude":0}),
        json!({"latitude":0,"longitude":"inf"}),
        json!({"latitude":0,"longitude":0,"name":""}),
        json!({"latitude":0,"longitude":0,"address":"x".repeat(1001)}),
    ] {
        let (status, body) = deliver(
            &app,
            "delivery_location",
            json!({"type":"location","location":location}),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{location}: {body}");
        assert_eq!(body["error"]["code"], 132_012, "{body}");
    }
    let state = call(&app, Method::GET, "/_palomar/state", None).await.1;
    assert_eq!(state["data"]["messages"], json!([]));
}
