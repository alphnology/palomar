//! Exercise the assembled HTTP application; no external services or global env mutations.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches, Parser};
use http_body_util::BodyExt;
use palomar::{config::Config, router, state::AppState};
use serde_json::{Value, json};
use tower::ServiceExt;

const PHONE: &str = "/v26.0/1000000000000201";

fn app(args: &[&str]) -> Router {
    // Remove clap's env bindings without mutating process-global environment variables.
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .try_get_matches_from(std::iter::once("palomar").chain(args.iter().copied()))
        .unwrap();
    let config = Config::from_arg_matches(&matches).unwrap();
    router(AppState::new(config).unwrap())
}

async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<(&str, &str)>,
) -> (StatusCode, String, Value) {
    let mut request = Request::builder()
        .header("host", "localhost:4590")
        .method(method)
        .uri(uri);
    if let Some(token) = token {
        request = request.header("authorization", token);
    }
    let body = body.map_or_else(Body::empty, |(kind, text)| {
        request = std::mem::take(&mut request).header("content-type", kind);
        Body::from(text.to_owned())
    });
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let id = response.headers()["x-request-id"]
        .to_str()
        .unwrap()
        .to_owned();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, id, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn missing_auth_returns_exact_graph_error_with_correlation_id() {
    let (status, id, body) = call(&app(&[]), Method::GET, PHONE, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        body,
        json!({"error": {
            "message": "(#190) Invalid OAuth access token", "type": "OAuthException", "code": 190,
            "error_data": {"messaging_product": "whatsapp", "details": "Supply a valid Bearer token or access_token parameter."},
            "fbtrace_id": id
        }})
    );
}

#[tokio::test]
async fn lenient_auth_accepts_arbitrary_tokens_and_any_numeric_version() {
    let app = app(&[]);
    for version in ["v26.0", "v1.23", "v999.1"] {
        let uri = format!("/{version}/1000000000000201");
        let (status, _, body) =
            call(&app, Method::GET, &uri, Some("bEaReR local-token"), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            json!({"id": "1000000000000201", "display_phone_number": "+1 555-010-0001", "verified_name": "Emulator Business"})
        );
    }
}

#[tokio::test]
async fn strict_auth_rejects_invalid_tokens_and_header_overrides_parameters() {
    let app = app(&["--auth-mode", "strict"]);
    for token in [
        None,
        Some("Bearer wrong"),
        Some("Basic EMULATOR_TOKEN"),
        Some("Bearer "),
    ] {
        let uri = format!("{PHONE}?access_token=EMULATOR_TOKEN");
        let (status, _, _) = call(&app, Method::GET, &uri, token, None).await;
        assert_eq!(
            status,
            if token.is_none() {
                StatusCode::OK
            } else {
                StatusCode::UNAUTHORIZED
            }
        );
    }
    let (status, _, _) = call(
        &app,
        Method::GET,
        PHONE,
        Some("Bearer EMULATOR_TOKEN"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn form_and_json_parameters_override_query_parameters() {
    let app = app(&["--auth-mode", "strict"]);
    for body in [
        (
            "application/json; charset=utf-8",
            r#"{"access_token":"EMULATOR_TOKEN","fields":"verified_name"}"#,
        ),
        (
            "application/x-www-form-urlencoded",
            "access_token=EMULATOR_TOKEN&fields=verified_name",
        ),
    ] {
        let uri = format!("{PHONE}?access_token=wrong");
        let (status, _, value) = call(&app, Method::GET, &uri, None, Some(body)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            value,
            json!({"id": "1000000000000201", "verified_name": "Emulator Business"})
        );
    }
}

#[tokio::test]
async fn invalid_versions_unknown_nodes_fields_edges_and_writes_fail_explicitly() {
    let app = app(&[]);
    for (method, uri) in [
        (Method::GET, "/v26/1000000000000201"),
        (Method::GET, "/v26.0.1/1000000000000201"),
        (Method::GET, "/v26.0/%FF"),
        (Method::GET, "/v26.0/1000000000000201/%FF"),
        (Method::GET, "/v26.0/unknown"),
        (Method::GET, "/v26.0/1000000000000201?fields=unknown"),
        (Method::GET, "/v26.0/1000000000000201/unknown"),
        (Method::POST, "/v26.0/1000000000000201/unsupported"),
    ] {
        let (status, id, body) = call(&app, method, uri, Some("Bearer test"), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(body["error"]["code"], 100);
        assert_eq!(body["error"]["fbtrace_id"], id);
    }
}

#[tokio::test]
async fn malformed_unsupported_and_oversized_bodies_return_graph_errors() {
    let app = app(&[]);
    let large = "x".repeat(1024 * 1024 + 1);
    for body in [
        ("application/json", "[1,2]"),
        ("application/json", "{"),
        ("text/plain", "secret"),
        ("application/json", large.as_str()),
    ] {
        let (status, _, value) =
            call(&app, Method::POST, PHONE, Some("Bearer test"), Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(value["error"]["code"], 100);
        assert!(!value.to_string().contains("secret"));
    }
}

#[tokio::test]
async fn waba_dispatch_lists_seeded_phone_numbers() {
    let (status, _, body) = call(
        &app(&[]),
        Method::GET,
        "/v26.0/1000000000000101/phone_numbers",
        Some("Bearer test"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"].as_array().unwrap().len(), 1);
    assert_eq!(body["data"][0]["id"], "1000000000000201");
}

#[tokio::test]
async fn state_is_deterministic_and_reset_preserves_startup_auth_mode() {
    let app = app(&["--auth-mode", "strict"]);
    let (status, _, before) = call(&app, Method::GET, "/_palomar/state", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(before["settings"]["auth_mode"], "strict");
    assert_eq!(before["data"]["sessions"]["15551230001"]["name"], "Ana");
    assert_eq!(before["data"]["sessions"]["15551230002"]["name"], "Ben");
    let (status, _, reset) = call(&app, Method::POST, "/_palomar/reset", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reset, json!({"success": true}));
    let (_, _, after) = call(&app, Method::GET, "/_palomar/state", None, None).await;
    assert_eq!(before, after);
    assert!(!after.to_string().contains("EMULATOR_TOKEN"));
}

#[tokio::test]
async fn logs_are_bounded_isolated_and_do_not_capture_secrets() {
    let first = app(&[]);
    for _ in 0..260 {
        call(
            &first,
            Method::GET,
            "/v26.0/secret-path?access_token=secret-query",
            Some("Bearer secret-header"),
            None,
        )
        .await;
    }
    let (_, _, log) = call(&first, Method::GET, "/_palomar/requests", None, None).await;
    assert_eq!(log["data"].as_array().unwrap().len(), 256);
    let text = log.to_string();
    for secret in ["secret-path", "secret-query", "secret-header"] {
        assert!(!text.contains(secret));
    }
    assert_eq!(log["data"][0]["route"], "/{version}/{id}");
    let (_, _, isolated) = call(&app(&[]), Method::GET, "/_palomar/requests", None, None).await;
    assert_eq!(isolated, json!({"data": []}));
}

#[tokio::test]
async fn health_unknown_routes_and_wrong_methods_have_json_responses() {
    let app = app(&[]);
    for path in ["/health", "/_palomar/health"] {
        let (status, _, value) = call(&app, Method::GET, path, None, None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert_eq!(value["status"], "ok", "{path}");
        assert_eq!(value["service"], "palomar", "{path}");
    }
    // The root is for people: it opens the portal instead of answering as a probe.
    let root = app
        .clone()
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .uri("/")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(root.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(root.headers()["location"], "/portal");
    let (status, _, _) = call(&app, Method::GET, "/unknown", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = call(&app, Method::DELETE, "/_palomar/state", None, None).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
}

#[test]
fn configuration_validates_without_exposing_credentials() {
    let config = Config::try_parse_from(["palomar", "--port", "0", "--auth-mode", "strict"])
        .unwrap()
        .with_token("private-token".into())
        .unwrap();
    assert_eq!(config.address().port(), 0);
    assert!(!format!("{config:?}").contains("private-token"));
    assert!(config.clone().with_token(String::new()).is_err());
    assert!(config.with_token("bad token".into()).is_err());
    assert!(Config::try_parse_from(["palomar", "--port", "65536"]).is_err());
    assert!(Config::try_parse_from(["palomar", "--auth-mode", "unknown"]).is_err());
}

#[test]
fn invalid_environment_token_fails_before_listening_without_echoing_it() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_palomar"))
        .env_clear()
        .env("PALOMAR_TOKEN", "private invalid token")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("PALOMAR_TOKEN must be nonempty"));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("private invalid token"));
}

#[tokio::test(start_paused = true)]
async fn stalled_body_returns_a_graph_error_when_the_deadline_expires() {
    let pending_body = Body::empty().with_trailers(std::future::pending());
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(PHONE)
        .header("authorization", "Bearer test")
        .body(Body::new(pending_body))
        .unwrap();
    let response = app(&[]).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
    let id = response.headers()["x-request-id"]
        .to_str()
        .unwrap()
        .to_owned();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["error"]["fbtrace_id"], id);
    assert_eq!(value["error"]["code"], 100);
}

#[tokio::test]
async fn palomar_controls_replace_legacy_paths_without_changing_graph_or_resetting_state() {
    let application = app(&[]);
    let (_, _, created) = call(
        &application,
        Method::POST,
        "/_palomar/sessions",
        None,
        Some((
            "application/json",
            r#"{"wa_id":"15559990000","name":"Keep this user"}"#,
        )),
    )
    .await;
    assert_eq!(created["data"]["wa_id"], "15559990000");
    let before = call(&application, Method::GET, "/_palomar/state", None, None)
        .await
        .2;
    for suffix in [
        "health",
        "state",
        "settings",
        "requests",
        "sessions",
        "conversations",
        "webhooks",
        "webhook",
        "webhook-fields",
    ] {
        assert_eq!(
            call(
                &application,
                Method::GET,
                &format!("/_palomar/{suffix}"),
                None,
                None
            )
            .await
            .0,
            StatusCode::OK,
            "{suffix}"
        );
    }
    // Inspect statuses without collecting bodies: an accidental legacy SSE alias
    // must fail immediately rather than waiting for the stream to finish.
    for (method, path) in [
        (Method::GET, "/_emulator/health"),
        (Method::GET, "/_emulator/state"),
        (Method::GET, "/_emulator/events"),
        (Method::GET, "/_emulator/settings"),
        (Method::GET, "/_emulator/sessions"),
        (Method::GET, "/_emulator/webhooks"),
        (Method::GET, "/_emulator/webhook"),
        (Method::POST, "/_emulator/reset"),
        (Method::POST, "/_emulator/sessions/15551230001/messages"),
    ] {
        let response = application
            .clone()
            .oneshot(
                Request::builder()
                    .method(method.clone())
                    .uri(path)
                    .header("host", "localhost:4590")
                    .header("authorization", "Bearer local-test")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"text":{"body":"Must not be sent"}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(
            response.status().is_client_error(),
            "{method} {path}: {}",
            response.status()
        );
    }
    let after = call(&application, Method::GET, "/_palomar/state", None, None)
        .await
        .2;
    assert_eq!(before["data"], after["data"]);
    assert_eq!(before["settings"], after["settings"]);
    let graph = call(
        &application,
        Method::GET,
        PHONE,
        Some("Bearer local-test"),
        None,
    )
    .await;
    assert_eq!(graph.0, StatusCode::OK);
    assert_eq!(graph.2["id"], "1000000000000201");
}
