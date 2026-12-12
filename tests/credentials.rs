//! Exercise all Graph authentication entry points; local controls intentionally remain admin tooling.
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
const A: &str = "1000000000000101";
const PHONE: &str = "1000000000000201";
fn configuration(mode: &str) -> Config {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--auth-mode", mode]);
    Config::from_arg_matches(&matches).unwrap()
}
fn application(mode: &str) -> (Router, AppState) {
    let state = AppState::new(configuration(mode)).unwrap();
    (router(state.clone()), state)
}
async fn call(
    app: &Router,
    method: Method,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .method(method)
                .uri(path)
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}
async fn issue(app: &Router, access: &str) -> Value {
    let result = call(
        app,
        Method::POST,
        "/_palomar/credentials",
        "EMULATOR_TOKEN",
        Some(json!({"name":"Client","waba_id":A,"access":access})),
    )
    .await;
    assert_eq!(result.0, StatusCode::OK, "{result:?}");
    result.1
}
#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "Exercise the same complete authorization matrix in both legacy authentication modes."
)]
async fn issued_tokens_enforce_owners_and_methods_in_strict_and_lenient_modes() {
    for mode in ["strict", "lenient"] {
        let (app, _) = application(mode);
        let readonly = issue(&app, "read_only").await;
        let write = issue(&app, "read_write").await;
        let ro = readonly["access_token"].as_str().unwrap();
        let rw = write["access_token"].as_str().unwrap();
        assert_eq!(ro.len(), 79);
        assert_ne!(ro, rw);
        let b = call(
            &app,
            Method::POST,
            "/_palomar/wabas",
            "EMULATOR_TOKEN",
            Some(json!({"name":"Other"})),
        )
        .await
        .1["data"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        for path in [
            format!("/v26.0/{A}"),
            format!("/v26.0/{A}/phone_numbers"),
            format!("/v26.0/{PHONE}"),
        ] {
            assert_eq!(
                call(&app, Method::GET, &path, ro, None).await.0,
                StatusCode::OK
            );
        }
        for id in [
            &b,
            "1000000000000000",
            "1000000000000001",
            "1000000000000301",
        ] {
            let denied = call(&app, Method::GET, &format!("/v26.0/{id}"), rw, None).await;
            assert_eq!(denied.0, StatusCode::FORBIDDEN);
            assert_eq!(denied.1["error"]["code"], 200);
        }
        let payload = json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":"Scoped send"}});
        assert_eq!(
            call(
                &app,
                Method::POST,
                &format!("/v26.0/{PHONE}/messages"),
                ro,
                Some(payload.clone())
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            call(
                &app,
                Method::POST,
                &format!("/v26.0/{PHONE}/messages"),
                rw,
                Some(payload)
            )
            .await
            .0,
            StatusCode::OK
        );
        let qr = call(
            &app,
            Method::POST,
            &format!("/v26.0/{PHONE}/message_qrdls"),
            rw,
            Some(json!({"prefilled_message":"Hello"})),
        )
        .await
        .1;
        let path = format!(
            "/v26.0/{PHONE}/message_qrdls/{}",
            qr["code"].as_str().unwrap()
        );
        assert_eq!(
            call(&app, Method::GET, &path, ro, None).await.0,
            StatusCode::OK
        );
        assert_eq!(
            call(&app, Method::DELETE, &path, ro, None).await.0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            call(
                &app,
                Method::DELETE,
                &format!(
                    "/_palomar/credentials/{}",
                    write["data"]["id"].as_str().unwrap()
                ),
                "EMULATOR_TOKEN",
                None
            )
            .await
            .0,
            StatusCode::OK
        );
        assert_eq!(
            call(&app, Method::GET, &format!("/v26.0/{A}"), rw, None)
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            call(
                &app,
                Method::GET,
                &format!("/v26.0/{A}"),
                "palomar_scoped_unknown",
                None
            )
            .await
            .0,
            StatusCode::UNAUTHORIZED
        );
    }
}

async fn upload(app: &Router, phone: &str, token: &str) -> (StatusCode, Value) {
    let body = "--file\r\nContent-Disposition: form-data; name=\"messaging_product\"\r\n\r\nwhatsapp\r\n--file\r\nContent-Disposition: form-data; name=\"file\"; filename=\"sample.txt\"\r\nContent-Type: text/plain\r\n\r\nlocal bytes\r\n--file--\r\n";
    let response = app
        .clone()
        .oneshot(
            Request::post(format!("/v26.0/{phone}/media"))
                .header("host", "localhost:4590")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "multipart/form-data; boundary=file")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    (
        response.status(),
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
}
#[tokio::test]
async fn media_upload_metadata_download_and_deletion_require_owned_access() {
    let (app, _) = application("strict");
    let ro = issue(&app, "read_only").await["access_token"]
        .as_str()
        .unwrap()
        .to_owned();
    let rw = issue(&app, "read_write").await["access_token"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(upload(&app, PHONE, &ro).await.0, StatusCode::FORBIDDEN);
    let uploaded = upload(&app, PHONE, &rw).await;
    assert_eq!(uploaded.0, StatusCode::OK);
    let id = uploaded.1["id"].as_str().unwrap();
    let metadata = call(&app, Method::GET, &format!("/v26.0/{id}"), &ro, None).await;
    assert_eq!(metadata.0, StatusCode::OK);
    let url = reqwest::Url::parse(metadata.1["url"].as_str().unwrap()).unwrap();
    let uri = format!("{}?{}", url.path(), url.query().unwrap());
    let response = app
        .clone()
        .oneshot(
            Request::get(&uri)
                .header("host", "localhost:4590")
                .header("authorization", format!("Bearer {ro}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let b = call(
        &app,
        Method::POST,
        "/_palomar/wabas",
        "EMULATOR_TOKEN",
        Some(json!({"name":"B"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let other = call(
        &app,
        Method::POST,
        "/_palomar/credentials",
        "EMULATOR_TOKEN",
        Some(json!({"name":"Other","waba_id":b,"access":"read_write"})),
    )
    .await
    .1["access_token"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        call(&app, Method::GET, &uri, &other, None).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&app, Method::GET, &format!("/v26.0/{id}"), &other, None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(upload(&app, PHONE, &other).await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        call(&app, Method::DELETE, &format!("/v26.0/{id}"), &ro, None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&app, Method::DELETE, &format!("/v26.0/{id}"), &rw, None)
            .await
            .0,
        StatusCode::OK
    );
}
#[tokio::test]
async fn credentials_are_bounded_redacted_ephemeral_and_never_fall_back_after_reset() {
    let (app, state) = application("lenient");
    for body in [
        json!({"name":"x","waba_id":"missing","access":"read_only"}),
        json!({"name":"x","waba_id":A,"access":"admin"}),
        json!({"name":" ","waba_id":A,"access":"read_only"}),
        json!({"name":"x","waba_id":A,"access":"read_only","access_token":"forged"}),
    ] {
        assert_eq!(
            call(
                &app,
                Method::POST,
                "/_palomar/credentials",
                "EMULATOR_TOKEN",
                Some(body)
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }
    let issued = issue(&app, "read_only").await;
    let token = issued["access_token"].as_str().unwrap();
    for path in [
        "/_palomar/credentials",
        "/_palomar/state",
        "/_palomar/requests",
    ] {
        assert!(
            !call(&app, Method::GET, path, "EMULATOR_TOKEN", None)
                .await
                .1
                .to_string()
                .contains(token)
        );
    }
    assert!(!format!("{state:?}").contains(token));
    let (fresh, _) = application("lenient");
    assert_eq!(
        call(&fresh, Method::GET, &format!("/v26.0/{A}"), token, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    for _ in 1..64 {
        issue(&app, "read_only").await;
    }
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/_palomar/credentials",
            "EMULATOR_TOKEN",
            Some(json!({"name":"Full","waba_id":A,"access":"read_only"}))
        )
        .await
        .0,
        StatusCode::TOO_MANY_REQUESTS
    );
    call(
        &app,
        Method::POST,
        "/_palomar/reset",
        "EMULATOR_TOKEN",
        None,
    )
    .await;
    assert_eq!(
        call(&app, Method::GET, &format!("/v26.0/{A}"), token, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &app,
            Method::GET,
            "/_palomar/credentials",
            "EMULATOR_TOKEN",
            None
        )
        .await
        .1["data"],
        json!([])
    );
    issue(&app, "read_only").await;
}

#[tokio::test]
async fn checkpoints_exclude_issued_tokens_and_restore_does_not_restore_their_access() {
    let (app, state) = application("strict");
    let issued = issue(&app, "read_write").await;
    let token = issued["access_token"].as_str().unwrap();
    let workspace =
        std::env::temp_dir().join(format!("palomar-credentials-{}", std::process::id()));
    std::fs::create_dir_all(&workspace).unwrap();
    let checkpoint = workspace.join("state.json");
    state.save_checkpoint(&checkpoint).unwrap();
    let bytes = std::fs::read_to_string(&checkpoint).unwrap();
    assert!(!bytes.contains(token));
    assert!(!bytes.contains("palomar_scoped_"));
    state.restore_checkpoint(&checkpoint).unwrap();
    assert_eq!(
        call(&app, Method::GET, &format!("/v26.0/{A}"), token, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let (restored_app, restored) = application("strict");
    restored.restore_checkpoint(&checkpoint).unwrap();
    assert_eq!(
        call(
            &restored_app,
            Method::GET,
            &format!("/v26.0/{A}"),
            token,
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    std::fs::remove_dir_all(workspace).unwrap();
}

#[tokio::test]
async fn template_nodes_query_tokens_and_header_precedence_cannot_bypass_scope() {
    let (app, _) = application("strict");
    let ro = issue(&app, "read_only").await["access_token"]
        .as_str()
        .unwrap()
        .to_owned();
    let rw = issue(&app, "read_write").await["access_token"]
        .as_str()
        .unwrap()
        .to_owned();
    let template = call(&app,Method::POST,&format!("/v26.0/{A}/message_templates"),&rw,Some(json!({"name":"scoped","language":"en_US","category":"UTILITY","components":[{"type":"BODY","text":"Scoped template"}]}))).await;
    assert_eq!(template.0, StatusCode::OK);
    let id = template.1["id"].as_str().unwrap();
    assert_eq!(
        call(&app, Method::GET, &format!("/v26.0/{id}"), &ro, None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v26.0/{id}"),
            &ro,
            Some(json!({"access_token":rw,"category":"MARKETING"}))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let response = app
        .clone()
        .oneshot(
            Request::get(format!("/v26.0/{A}?access_token={ro}"))
                .header("host", "localhost:4590")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("/v26.0/{A}?access_token={rw}"),
            "palomar_scoped_invalid",
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    let b = call(
        &app,
        Method::POST,
        "/_palomar/wabas",
        "EMULATOR_TOKEN",
        Some(json!({"name":"B"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(call(&app,Method::POST,&format!("/v26.0/{b}/message_templates"),&rw,Some(json!({"name":"forged","language":"en_US","category":"UTILITY","components":[{"type":"BODY","text":"Must not be created"}]}))).await.0,StatusCode::FORBIDDEN);
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v26.0/{A}/subscribed_apps"),
            &ro,
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v26.0/{A}/subscribed_apps"),
            &rw,
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert!(
        configuration("strict")
            .with_token("palomar_scoped_reserved".into())
            .is_err()
    );
}

#[tokio::test]
async fn deleting_an_empty_waba_revokes_its_credentials_without_touching_other_accounts() {
    let (app, _) = application("lenient");
    let original = issue(&app, "read_only").await["access_token"]
        .as_str()
        .unwrap()
        .to_owned();
    let b = call(
        &app,
        Method::POST,
        "/_palomar/wabas",
        "EMULATOR_TOKEN",
        Some(json!({"name":"Temporary"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let issued = call(
        &app,
        Method::POST,
        "/_palomar/credentials",
        "EMULATOR_TOKEN",
        Some(json!({"name":"Temporary","waba_id":b,"access":"read_only"})),
    )
    .await
    .1;
    let token = issued["access_token"].as_str().unwrap();
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("/_palomar/wabas/{b}"),
            "EMULATOR_TOKEN",
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::GET, &format!("/v26.0/{b}"), token, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&app, Method::GET, &format!("/v26.0/{A}"), &original, None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app,
            Method::GET,
            "/_palomar/credentials",
            "EMULATOR_TOKEN",
            None
        )
        .await
        .1["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn me_permissions_lists_the_calling_tokens_granted_permissions() {
    let (app, _) = application("strict");
    let both = json!({"data":[
        {"permission":"whatsapp_business_management","status":"granted"},
        {"permission":"whatsapp_business_messaging","status":"granted"}
    ]});
    let admin = call(
        &app,
        Method::GET,
        "/v26.0/me/permissions",
        "EMULATOR_TOKEN",
        None,
    )
    .await;
    assert_eq!(admin, (StatusCode::OK, both));

    let issued = issue(&app, "read_only").await;
    let read_only = issued["access_token"].as_str().unwrap();
    let limited = call(&app, Method::GET, "/v26.0/me/permissions", read_only, None).await;
    assert_eq!(
        limited,
        (
            StatusCode::OK,
            json!({"data":[{"permission":"whatsapp_business_management","status":"granted"}]})
        )
    );

    let unknown = call(
        &app,
        Method::GET,
        "/v26.0/me/permissions",
        "not-a-token",
        None,
    )
    .await;
    assert_eq!(unknown.0, StatusCode::UNAUTHORIZED);
}

/// Graph resolves `app` to the app that owns the token; Chatwoot's calling health check
/// reads it with the channel token before checking the app's webhook subscriptions.
#[tokio::test]
async fn the_app_alias_resolves_to_the_tokens_app_for_any_valid_token() {
    let (app, _) = application("strict");
    let scoped = issue(&app, "read_only").await["access_token"]
        .as_str()
        .unwrap()
        .to_owned();
    let expected = json!({"id": "1000000000000001", "name": "Palomar"});
    for token in [
        "EMULATOR_TOKEN",
        scoped.as_str(),
        "1000000000000001|emulator-app-secret",
    ] {
        let (status, body) = call(&app, Method::GET, "/v22.0/app", token, None).await;
        assert_eq!((status, &body), (StatusCode::OK, &expected), "{token}");
    }
    let (status, body) = call(
        &app,
        Method::GET,
        "/v22.0/app?fields=id",
        "EMULATOR_TOKEN",
        None,
    )
    .await;
    assert_eq!(
        (status, body),
        (StatusCode::OK, json!({"id": "1000000000000001"}))
    );
    for token in [
        "unknown-token",
        "1000000000000001|wrong-secret",
        "palomar_scoped_missing",
    ] {
        let (status, _) = call(&app, Method::GET, "/v22.0/app", token, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{token}");
    }
    // Only reads resolve the alias.
    let (status, body) = call(
        &app,
        Method::POST,
        "/v22.0/app",
        "EMULATOR_TOKEN",
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["error"]["error_data"]["details"],
        "The requested object does not exist."
    );
}
