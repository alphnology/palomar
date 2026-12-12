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
async fn configured_schemes_sharing_an_authority_allow_mutations_in_either_order() {
    for aliases in [
        "http://alias.test:4590,https://alias.test:4590,http://devbox:4590",
        "http://devbox:4590,https://alias.test:4590,http://alias.test:4590",
    ] {
        let matches = Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from(["palomar"]);
        let config = Config::from_arg_matches(&matches)
            .unwrap()
            .with_public_url("https://devbox:4590")
            .unwrap()
            .with_allowed_origins(aliases)
            .unwrap();
        let app = router(AppState::new(config).unwrap());
        for (host, origin, allowed) in [
            ("devbox:4590", "http://devbox:4590", true),
            ("devbox:4590", "https://devbox:4590", true),
            ("alias.test:4590", "http://alias.test:4590", true),
            ("alias.test:4590", "https://alias.test:4590", true),
            ("alias.test:4590", "https://devbox:4590", true),
            ("devbox:4590", "https://alias.test:4590", false),
            ("devbox:4591", "http://devbox:4591", false),
            ("devbox:4590", "http://devbox:4591", false),
            ("devbox.attacker.test:4590", "http://devbox:4590", false),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::PATCH)
                        .uri("/_palomar/sessions/15551230001")
                        .header("host", host)
                        .header("origin", origin)
                        .header("content-type", "application/json")
                        .body(Body::from(if allowed {
                            r#"{"online":false}"#
                        } else {
                            r#"{"online":true}"#
                        }))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                if allowed {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                },
                "{host} {origin}"
            );
            assert_eq!(
                snapshot(&app).await["data"]["sessions"]["15551230001"]["online"],
                false
            );
        }
    }
}
#[tokio::test]
async fn hostile_requests_cannot_mutate_or_open_sensitive_streams() {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let app = router(AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap());
    let before = snapshot(&app).await;
    for (method, path) in [
        (Method::POST, "/_palomar/reset"),
        (Method::POST, "/_palomar/sessions/15551230001/messages"),
        (Method::GET, "/_palomar/events"),
        (Method::GET, "/_palomar/state"),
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
                .uri("/_palomar/state")
                .header("host", "localhost:4590")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}
