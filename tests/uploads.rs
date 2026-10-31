//! Meta's Resumable Upload API issues handles over the real router without external services.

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

const START: &str = "/v26.0/1000000000000001/uploads";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0123456789";

fn application() -> Router {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    router(AppState::new(Config::from_arg_matches(&matches).unwrap()))
}
async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    (
        status,
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
}
async fn start(app: &Router, query: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("{START}?{query}&access_token=EMULATOR_TOKEN"))
        .body(Body::empty())
        .unwrap();
    send(app, request).await
}
async fn upload(
    app: &Router,
    session: &str,
    authorization: Option<&str>,
    offset: &str,
    bytes: &[u8],
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("/v26.0/{session}"))
        .header("file_offset", offset);
    if let Some(authorization) = authorization {
        request = request.header("authorization", authorization);
    }
    send(app, request.body(Body::from(bytes.to_vec())).unwrap()).await
}
async fn offset(app: &Router, session: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::GET)
        .uri(format!("/v26.0/{session}"))
        .header("authorization", "OAuth EMULATOR_TOKEN")
        .body(Body::empty())
        .unwrap();
    send(app, request).await
}
fn png_query() -> String {
    format!(
        "file_name=header.png&file_length={}&file_type=image/png",
        PNG.len()
    )
}

#[tokio::test]
async fn upload_sessions_follow_metas_steps_and_resume_from_the_reported_offset() {
    let app = application();
    let (status, created) = start(&app, &png_query()).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let session = created["id"].as_str().unwrap();
    assert!(session.starts_with("upload:"), "{session}");
    assert_eq!(
        offset(&app, session).await.1,
        json!({"id":session,"file_offset":0})
    );
    // Meta's step 2 uses `Authorization: OAuth`; the first part leaves the upload open.
    let (status, partial) =
        upload(&app, session, Some("OAuth EMULATOR_TOKEN"), "0", &PNG[..8]).await;
    assert_eq!(status, StatusCode::OK, "{partial}");
    assert_eq!(partial, json!({"id":session,"file_offset":8}));
    assert_eq!(offset(&app, session).await.1["file_offset"], 8);
    // A stale offset is refused without changing the session.
    assert_eq!(
        upload(&app, session, Some("OAuth EMULATOR_TOKEN"), "0", &PNG[8..])
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    // Pywa sends its usual Bearer header.
    let (status, done) = upload(&app, session, Some("Bearer EMULATOR_TOKEN"), "8", &PNG[8..]).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let handle = done["h"].as_str().unwrap();
    assert!(handle.starts_with("4::"), "{handle}");
    assert_eq!(done, json!({"h":handle}));
    // The completed session is gone; the handle is kept.
    assert_eq!(offset(&app, session).await.0, StatusCode::BAD_REQUEST);
    let state = send(
        &app,
        Request::builder()
            .header("host", "localhost:4590")
            .uri("/_palomar/state")
            .body(Body::empty())
            .unwrap(),
    )
    .await
    .1;
    assert_eq!(
        state["data"]["uploads"][handle],
        json!({"handle":handle,"file_name":"header.png","mime_type":"image/png","file_size":PNG.len(),"sha256":format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(PNG))})
    );
}

#[tokio::test]
async fn uploads_require_metas_file_types_matching_bytes_auth_and_offsets() {
    let app = application();
    for query in [
        "file_name=a.gif&file_length=10&file_type=image/gif",
        "file_name=a.png&file_length=0&file_type=image/png",
        "file_name=&file_length=10&file_type=image/png",
        "file_length=10&file_type=image/png",
        "file_name=a.png&file_length=104857601&file_type=application/pdf",
    ] {
        assert_eq!(
            start(&app, query).await.0,
            StatusCode::BAD_REQUEST,
            "{query}"
        );
    }
    let session = start(&app, &png_query()).await.1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        upload(&app, &session, None, "0", PNG).await.0,
        StatusCode::UNAUTHORIZED
    );
    for (offset, bytes) in [("x", PNG), ("0", &[PNG, b"!"].concat()[..])] {
        assert_eq!(
            upload(&app, &session, Some("OAuth EMULATOR_TOKEN"), offset, bytes)
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    // Bytes that are not a PNG fail when the file completes.
    let wrong = b"GIF89a-not-a-png!!";
    assert_eq!(wrong.len(), PNG.len());
    assert_eq!(
        upload(&app, &session, Some("OAuth EMULATOR_TOKEN"), "0", wrong)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    // Meta's `image/jpg` alias is accepted.
    let jpeg = b"\xff\xd8\xff-jpeg-bytes";
    let alias = start(
        &app,
        &format!(
            "file_name=a.jpg&file_length={}&file_type=image/jpg",
            jpeg.len()
        ),
    )
    .await
    .1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (status, done) = upload(&app, &alias, Some("OAuth EMULATOR_TOKEN"), "0", jpeg).await;
    assert_eq!(status, StatusCode::OK, "{done}");
}
