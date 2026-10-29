//! Reject hostile browser requests before body polling, mutations, or opening streams.
use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{config::Config, router, state::AppState};
use tower::ServiceExt;
#[tokio::test]
async fn hostile_requests_cannot_mutate_or_open_sensitive_streams() {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let app = router(AppState::new(Config::from_arg_matches(&matches).unwrap()));
    let before = snapshot(&app).await;
    for (method, path) in [
        (Method::POST, "/_emulator/reset"),
        (Method::POST, "/_emulator/sessions/15551230001/messages"),
        (Method::GET, "/_emulator/events"),
        (Method::GET, "/_emulator/state"),
        (Method::POST, "/v26.0/1000000000000201/messages"),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("host", "localhost:4590")
                    .header("origin", "https://evil.test")
                    .header("sec-fetch-site", "cross-site")
                    .body(Body::new(
                        Body::empty().with_trailers(std::future::pending()),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(response.headers().contains_key("x-request-id"));
    }
    let after = snapshot(&app).await;
    assert_eq!(before["data"], after["data"]);
    assert_eq!(before["settings"], after["settings"]);
}
async fn snapshot(app: &axum::Router) -> serde_json::Value {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/_emulator/state")
                .header("host", "localhost:4590")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}
