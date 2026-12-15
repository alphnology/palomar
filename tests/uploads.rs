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
    application_with_state().0
}
fn application_with_state() -> (Router, AppState) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let state = AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap();
    (router(state.clone()), state)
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

async fn stalled_upload(
    app: &Router,
    session: &str,
) -> tokio::task::JoinHandle<(StatusCode, Value)> {
    let (started, observed) = tokio::sync::oneshot::channel();
    let body = Body::new(Body::empty().with_trailers(async move {
        started.send(()).unwrap();
        std::future::pending().await
    }));
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("/v26.0/{session}"))
        .header("authorization", "OAuth EMULATOR_TOKEN")
        .header("file_offset", "0")
        .body(body)
        .unwrap();
    let other = app.clone();
    let pending = tokio::spawn(async move { send(&other, request).await });
    observed.await.unwrap();
    pending
}

#[tokio::test(start_paused = true)]
async fn resumable_uploads_bound_body_readers_and_reset_releases_them() {
    let app = application();
    let mut pending = Vec::new();
    for _ in 0..2 {
        let session = start(&app, &png_query()).await.1["id"]
            .as_str()
            .unwrap()
            .to_owned();
        pending.push(stalled_upload(&app, &session).await);
    }
    let session = start(&app, &png_query()).await.1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        upload(&app, &session, Some("OAuth EMULATOR_TOKEN"), "0", PNG)
            .await
            .0,
        StatusCode::TOO_MANY_REQUESTS
    );
    send(
        &app,
        Request::builder()
            .header("host", "localhost:4590")
            .method(Method::POST)
            .uri("/_palomar/reset")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    for task in pending {
        let result = tokio::time::timeout(std::time::Duration::from_secs(1), task)
            .await
            .expect("reset must cancel stalled body readers")
            .unwrap();
        assert_eq!(result.0, StatusCode::CONFLICT);
    }
    let session = start(&app, &png_query()).await.1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        upload(&app, &session, Some("OAuth EMULATOR_TOKEN"), "0", PNG)
            .await
            .0,
        StatusCode::OK
    );
}

#[tokio::test(start_paused = true)]
async fn shutdown_cancels_resumable_body_readers_and_rejects_new_sessions() {
    let (app, state) = application_with_state();
    let session = start(&app, &png_query()).await.1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let pending = stalled_upload(&app, &session).await;
    state.shutdown();
    let result = tokio::time::timeout(std::time::Duration::from_secs(1), pending)
        .await
        .expect("shutdown must cancel stalled body readers")
        .unwrap();
    assert_eq!(result.0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        start(&app, &png_query()).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    state.wait_for_shutdown().await;
}

#[tokio::test]
async fn restoring_a_checkpoint_discards_open_upload_sessions() {
    let (app, state) = application_with_state();
    let path = std::env::temp_dir().join(format!(
        "palomar-upload-restore-{}.json",
        std::process::id()
    ));
    state.save_checkpoint(&path).unwrap();
    let session = start(&app, &png_query()).await.1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    upload(&app, &session, Some("OAuth EMULATOR_TOKEN"), "0", &PNG[..8]).await;
    state.restore_checkpoint(&path).unwrap();
    assert_eq!(offset(&app, &session).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        upload(&app, &session, Some("OAuth EMULATOR_TOKEN"), "8", &PNG[8..])
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(path.with_extension("json.media")).unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_stalled_body_is_interrupted_and_resumes_after_the_bytes_that_arrived() {
    let app = application();
    let session = start(&app, &png_query()).await.1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let first = futures_util::stream::once(async {
        Ok::<_, std::io::Error>(axum::body::Bytes::from_static(&PNG[..8]))
    });
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("/v26.0/{session}"))
        .header("authorization", "OAuth EMULATOR_TOKEN")
        .header("file_offset", "0")
        .body(Body::from_stream(futures_util::StreamExt::chain(
            first,
            futures_util::stream::pending(),
        )))
        .unwrap();
    // The idle bound ends the read well before the 30-second request deadline.
    let (status, body) = send(&app, request).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(offset(&app, &session).await.1["file_offset"], 8);
    let (status, done) = upload(&app, &session, Some("OAuth EMULATOR_TOKEN"), "8", &PNG[8..]).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert!(done["h"].as_str().unwrap().starts_with("4::"), "{done}");
}

async fn handle_for(app: &Router, query: &str, bytes: &[u8]) -> String {
    let (status, created) = start(app, query).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let session = created["id"].as_str().unwrap();
    let (status, done) = upload(app, session, Some("OAuth EMULATOR_TOKEN"), "0", bytes).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    done["h"].as_str().unwrap().to_owned()
}
async fn profile(app: &Router, method: Method, body: Option<Value>) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .header("host", "localhost:4590")
        .method(method)
        .uri("/v26.0/1000000000000201/whatsapp_business_profile?fields=profile_picture_url")
        .header("authorization", "Bearer EMULATOR_TOKEN");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let body = body.map_or_else(Body::empty, |body| Body::from(body.to_string()));
    send(app, request.body(body).unwrap()).await
}

#[tokio::test]
async fn a_resumable_upload_handle_sets_the_business_profile_picture() {
    let app = application();
    let handle = handle_for(&app, &png_query(), PNG).await;
    let (status, body) = profile(
        &app,
        Method::POST,
        Some(json!({"messaging_product":"whatsapp","profile_picture_handle":handle})),
    )
    .await;
    assert_eq!((status, body), (StatusCode::OK, json!({"success":true})));
    let sha256 = format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(PNG));
    let read = profile(&app, Method::GET, None).await.1;
    assert_eq!(
        read["data"][0]["profile_picture_url"],
        format!("http://127.0.0.1:4590/_palomar/profile-pictures/{sha256}.png")
    );
    // Unknown handles, non-image uploads and URL writes leave the picture unchanged.
    let pdf = handle_for(
        &app,
        "file_name=menu.pdf&file_length=8&file_type=application/pdf",
        b"%PDF-1.7",
    )
    .await;
    for patch in [
        json!({"profile_picture_handle":"4::unknown"}),
        json!({"profile_picture_handle":pdf}),
        json!({"profile_picture_url":"https://example.com/picture.png"}),
    ] {
        let mut patch = patch;
        patch["messaging_product"] = json!("whatsapp");
        let (status, body) = profile(&app, Method::POST, Some(patch)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
    assert_eq!(profile(&app, Method::GET, None).await.1, read);
}
