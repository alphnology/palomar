//! Decode both image formats independently and exercise the authenticated download route.
use axum::{
    Router,
    body::{Body, Bytes},
    http::{HeaderMap, Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{config::Config, router, state::AppState};
use serde_json::{Value, json};
use tower::ServiceExt;
const PHONE: &str = "1000000000000201";
const WABA: &str = "1000000000000101";
fn app() -> Router {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--auth-mode", "strict"]);
    let config = Config::from_arg_matches(&matches)
        .unwrap()
        .with_public_url("https://palomar.example")
        .unwrap();
    router(AppState::new(config).unwrap())
}
async fn raw(
    app: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Bytes) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "localhost:4590")
        .header("content-type", "application/json");
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let response = app
        .clone()
        .oneshot(
            builder
                .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    (
        status,
        headers,
        response.into_body().collect().await.unwrap().to_bytes(),
    )
}
async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> Value {
    let (status, _, bytes) = raw(app, method, uri, Some("EMULATOR_TOKEN"), body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes).unwrap()
}
fn uri(value: &Value) -> String {
    let url = reqwest::Url::parse(value["qr_image_url"].as_str().unwrap()).unwrap();
    assert_eq!(url.host_str(), Some("palomar.example"));
    assert_eq!(url.scheme(), "https");
    assert!(url.query().is_none());
    url.path().to_owned()
}
fn decode(size: usize, pixels: &[u8]) -> String {
    let mut decoder = quircs::Quirc::default();
    let results = decoder
        .identify(size, size, pixels)
        .map(|code| code.unwrap().decode().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(results.len(), 1);
    String::from_utf8(results[0].payload.clone()).unwrap()
}
fn png_payload(bytes: &[u8]) -> String {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buffer).unwrap();
    assert_eq!(info.width, info.height);
    assert!(info.width <= 1024);
    assert_eq!(info.color_type, png::ColorType::Grayscale);
    decode(info.width as usize, &buffer[..info.buffer_size()])
}
fn svg_payload(bytes: &[u8]) -> String {
    let xml = std::str::from_utf8(bytes).unwrap();
    let doc = roxmltree::Document::parse(xml).unwrap();
    let root = doc.root_element();
    assert_eq!(root.tag_name().name(), "svg");
    let size: usize = root.attribute("width").unwrap().parse().unwrap();
    assert!(size <= 1024);
    let mut pixels = vec![255; size * size];
    for rect in root.children().filter(roxmltree::Node::is_element) {
        assert_eq!(rect.tag_name().name(), "rect");
        for attribute in rect.attributes() {
            assert!(["x", "y", "width", "height", "fill"].contains(&attribute.name()));
        }
        if rect.attribute("fill") == Some("white") {
            continue;
        }
        assert_eq!(rect.attribute("fill"), Some("black"));
        let x: usize = rect.attribute("x").unwrap().parse().unwrap();
        let y: usize = rect.attribute("y").unwrap().parse().unwrap();
        assert_eq!(rect.attribute("width"), Some("1"));
        assert_eq!(rect.attribute("height"), Some("1"));
        for dy in 0..8 {
            for dx in 0..8 {
                pixels[(y * 8 + dy) * size + x * 8 + dx] = 0;
            }
        }
    }
    decode(size, &pixels)
}

#[tokio::test]
async fn requested_png_and_svg_images_decode_to_the_saved_deep_link() {
    let app = app();
    for format in ["PNG", "SVG"] {
        let qr = call(&app, Method::POST, &format!("/v26.0/{PHONE}/message_qrdls"), Some(json!({"prefilled_message":"Hello <script>alert(1)</script> 🕊", "generate_qr_image":format}))).await;
        let (status, headers, bytes) =
            raw(&app, Method::GET, &uri(&qr), Some("EMULATOR_TOKEN"), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["cache-control"], "no-store");
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert!(bytes.len() < 128 * 1024);
        let payload = if format == "PNG" {
            assert_eq!(headers["content-type"], "image/png");
            png_payload(&bytes)
        } else {
            assert_eq!(headers["content-type"], "image/svg+xml");
            assert_eq!(
                headers["content-security-policy"],
                "default-src 'none'; sandbox"
            );
            svg_payload(&bytes)
        };
        assert_eq!(payload, qr["deep_link_url"].as_str().unwrap());
        let read = call(
            &app,
            Method::GET,
            &format!(
                "/v26.0/{PHONE}/message_qrdls/{}?fields=code,qr_image_url.format({format})",
                qr["code"].as_str().unwrap()
            ),
            None,
        )
        .await;
        assert_eq!(read["data"][0]["qr_image_url"], qr["qr_image_url"]);
        assert_eq!(read["data"][0]["code"], qr["code"]);
        assert_eq!(
            read["data"][0]["prefilled_message"],
            qr["prefilled_message"]
        );
        assert_eq!(read["data"][0]["deep_link_url"], qr["deep_link_url"]);
        let changed = call(
            &app,
            Method::POST,
            &format!("/v26.0/{PHONE}/message_qrdls"),
            Some(
                json!({"code":qr["code"],"prefilled_message":"Changed","generate_qr_image":format}),
            ),
        )
        .await;
        assert_eq!(changed["qr_image_url"], qr["qr_image_url"]);
        let plain = call(
            &app,
            Method::GET,
            &format!(
                "/v26.0/{PHONE}/message_qrdls/{}",
                qr["code"].as_str().unwrap()
            ),
            None,
        )
        .await;
        assert!(plain["data"][0].get("qr_image_url").is_none());
    }
    let list = call(
        &app,
        Method::GET,
        &format!("/v26.0/{PHONE}/message_qrdls?limit=1&fields=qr_image_url.format(SVG)"),
        None,
    )
    .await;
    assert!(list["data"][0]["qr_image_url"].is_string());
    assert!(list["data"][0]["code"].is_string());
    assert!(list["data"][0]["prefilled_message"].is_string());
    assert!(list["data"][0]["deep_link_url"].is_string());
    let next = reqwest::Url::parse(list["paging"]["next"].as_str().unwrap()).unwrap();
    assert!(
        next.query_pairs()
            .any(|(key, value)| key == "fields" && value == "qr_image_url.format(SVG)")
    );
}

#[tokio::test]
async fn invalid_image_requests_do_not_create_records() {
    let app = app();
    for format in [json!("JPEG"), json!("png"), json!(true), Value::Null] {
        let (status, _, _) = raw(
            &app,
            Method::POST,
            &format!("/v26.0/{PHONE}/message_qrdls"),
            Some("EMULATOR_TOKEN"),
            Some(json!({"prefilled_message":"invalid","generate_qr_image":format})),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    for fields in [
        "qr_image_url",
        "qr_image_url.format(JPEG)",
        "qr_image_url.format(PNG),qr_image_url.format(SVG)",
        "qr_image_url.format(PNG),unknown",
    ] {
        assert_eq!(
            raw(
                &app,
                Method::GET,
                &format!("/v26.0/{PHONE}/message_qrdls?fields={fields}"),
                Some("EMULATOR_TOKEN"),
                None
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("/v26.0/{PHONE}/message_qrdls"),
            None
        )
        .await,
        json!({"data":[]})
    );
}

#[tokio::test]
async fn image_downloads_enforce_auth_ownership_and_revocation() {
    let app = app();
    let qr = call(
        &app,
        Method::POST,
        &format!("/v26.0/{PHONE}/message_qrdls"),
        Some(json!({"prefilled_message":"Hello","generate_qr_image":"PNG"})),
    )
    .await;
    let path = uri(&qr);
    let credential = call(
        &app,
        Method::POST,
        "/_palomar/credentials",
        Some(json!({"name":"Reader","waba_id":WABA,"access":"read_only"})),
    )
    .await;
    let reader = credential["access_token"].as_str().unwrap();
    assert_eq!(
        raw(&app, Method::GET, &path, Some(reader), None).await.0,
        StatusCode::OK
    );
    for token in [None, Some("wrong")] {
        assert_eq!(
            raw(&app, Method::GET, &path, token, None).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    let other = call(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Other"})),
    )
    .await;
    let foreign = call(
        &app,
        Method::POST,
        "/_palomar/credentials",
        Some(json!({"name":"Foreign","waba_id":other["data"]["id"],"access":"read_write"})),
    )
    .await;
    assert_eq!(
        raw(
            &app,
            Method::GET,
            &path,
            foreign["access_token"].as_str(),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let phone = call(
        &app,
        Method::POST,
        "/_palomar/phone_numbers",
        Some(json!({"display_phone_number":"15550100002","verified_name":"Other number"})),
    )
    .await;
    let mismatched = path.replace(PHONE, phone["data"]["id"].as_str().unwrap());
    assert_eq!(
        raw(&app, Method::GET, &mismatched, Some("EMULATOR_TOKEN"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        raw(
            &app,
            Method::GET,
            &path.replace("PNG", "JPEG"),
            Some(reader),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    call(
        &app,
        Method::DELETE,
        &format!(
            "/_palomar/credentials/{}",
            credential["data"]["id"].as_str().unwrap()
        ),
        None,
    )
    .await;
    assert_eq!(
        raw(&app, Method::GET, &path, Some(reader), None).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn deleted_and_reset_qr_images_are_no_longer_downloadable() {
    let app = app();
    let qr = call(
        &app,
        Method::POST,
        &format!("/v26.0/{PHONE}/message_qrdls"),
        Some(json!({"prefilled_message":"deleted","generate_qr_image":"PNG"})),
    )
    .await;
    let path = uri(&qr);
    call(
        &app,
        Method::DELETE,
        &format!(
            "/v26.0/{PHONE}/message_qrdls?code={}",
            qr["code"].as_str().unwrap()
        ),
        None,
    )
    .await;
    assert_eq!(
        raw(&app, Method::GET, &path, Some("EMULATOR_TOKEN"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let qr = call(
        &app,
        Method::POST,
        &format!("/v26.0/{PHONE}/message_qrdls"),
        Some(json!({"prefilled_message":"reset","generate_qr_image":"SVG"})),
    )
    .await;
    call(&app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(
        raw(&app, Method::GET, &uri(&qr), Some("EMULATOR_TOKEN"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}
