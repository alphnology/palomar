//! Check embedded SPA routing and asset semantics independently of a browser.

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{config::Config, router, state::AppState};
use tower::ServiceExt;

async fn fetch(path: &str) -> (StatusCode, axum::http::HeaderMap, String) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let app = router(AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap());
    let response = app
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .uri(path)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
}

#[tokio::test]
async fn ui_routes_resolve_without_being_interpreted_as_graph_nodes() {
    for path in [
        "/portal",
        "/portal/",
        "/portal/requests",
        "/simulator",
        "/simulator/",
        "/simulator/sessions/ana",
    ] {
        let (status, headers, body) = fetch(path).await;
        assert!(
            headers["content-type"]
                .to_str()
                .unwrap()
                .starts_with("text/html")
        );
        if cfg!(feature = "embed-ui") {
            assert_eq!(status, StatusCode::OK);
            assert!(body.contains("<div id=\"root\"></div>"));
            assert_eq!(headers["cache-control"], "no-cache");
        } else {
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            assert!(body.contains("cargo run --features embed-ui"));
        }
    }
}

#[tokio::test]
async fn missing_assets_return_404_instead_of_the_spa_document() {
    let (status, _, body) = fetch("/assets/missing.js").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!body.contains("<html"));
}

#[cfg(feature = "embed-ui")]
#[tokio::test]
async fn embedded_javascript_css_and_branding_are_served_with_correct_headers() {
    let (_, _, html) = fetch("/portal").await;
    let js = html
        .split('"')
        .find(|part| {
            part.starts_with("/assets/")
                && std::path::Path::new(part)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("js"))
        })
        .unwrap();
    let css = html
        .split('"')
        .find(|part| {
            part.starts_with("/assets/")
                && std::path::Path::new(part)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("css"))
        })
        .unwrap();
    for (path, content_type) in [
        (js, "text/javascript; charset=utf-8"),
        (css, "text/css; charset=utf-8"),
        ("/palomar-wordmark.svg", "image/svg+xml"),
    ] {
        let (status, headers, body) = fetch(path).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["content-type"], content_type);
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert!(!body.is_empty());
        if path.starts_with("/assets/") {
            assert_eq!(
                headers["cache-control"],
                "public, max-age=31536000, immutable"
            );
        }
    }
}

#[cfg(feature = "embed-ui")]
#[tokio::test]
async fn locally_bundled_fonts_and_license_are_available_without_cdn_requests() {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let app = router(AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap());
    for path in [
        "/fonts/inter-latin.woff2",
        "/fonts/jetbrains-mono-latin.woff2",
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .header("host", "localhost:4590")
                    .uri(path)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["content-type"], "font/woff2");
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        assert!(bytes.starts_with(b"wOF2"));
    }
    let (status, _, body) = fetch("/fonts/OFL.txt").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("SIL OPEN FONT LICENSE"));
}
