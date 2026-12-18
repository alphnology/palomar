//! Storage configuration follows the local-storage guide and preserves phone lifecycle rules.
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
const PHONE: &str = "1000000000000201";
const WABA: &str = "1000000000000101";
fn application() -> (Router, AppState) {
    let args = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--auth-mode", "strict"]);
    let state = AppState::new(Config::from_arg_matches(&args).unwrap()).unwrap();
    (router(state.clone()), state)
}
async fn request(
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
                .method(method)
                .uri(path)
                .header("host", "localhost:4590")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
                .unwrap(),
        )
        .await
        .unwrap();
    (
        response.status(),
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
}
async fn ok(app: &Router, method: Method, path: &str, body: Option<Value>) -> Value {
    let (status, value) = request(app, method, path, "EMULATOR_TOKEN", body).await;
    assert_eq!(status, StatusCode::OK, "{path}: {value}");
    value
}
fn path(phone: &str) -> String {
    format!("/v26.0/{phone}/settings")
}
fn enable(region: &str) -> Value {
    json!({"storage_configuration":{"status":"IN_COUNTRY_STORAGE_ENABLED","data_localization_region":region}})
}
fn disable() -> Value {
    json!({"storage_configuration":{"status":"IN_COUNTRY_STORAGE_DISABLED"}})
}
async fn read(app: &Router) -> Value {
    ok(app, Method::GET, &path(PHONE), None).await
}
async fn deregister(app: &Router) {
    ok(
        app,
        Method::POST,
        &format!("/v26.0/{PHONE}/deregister"),
        Some(json!({"messaging_product":"whatsapp"})),
    )
    .await;
}

#[tokio::test]
async fn storage_changes_require_deregistration_and_survive_registration_and_calling_updates() {
    let (app, _) = application();
    let initial = read(&app).await;
    assert!(initial.get("storage_configuration").is_none());
    let (status, value) = request(
        &app,
        Method::POST,
        &path(PHONE),
        "EMULATOR_TOKEN",
        Some(enable("IN")),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(value["error"]["code"], 100);
    assert_eq!(read(&app).await, initial);
    deregister(&app).await;
    for region in [
        "AU", "ID", "IN", "JP", "SG", "KR", "DE", "CH", "GB", "BR", "BH", "ZA", "AE", "CA",
    ] {
        assert_eq!(
            ok(&app, Method::POST, &path(PHONE), Some(enable(region))).await,
            json!({"success":true})
        );
        assert_eq!(
            read(&app).await["storage_configuration"],
            enable(region)["storage_configuration"]
        );
    }
    ok(
        &app,
        Method::POST,
        &format!("/v26.0/{PHONE}/register"),
        Some(json!({"messaging_product":"whatsapp","pin":"123456"})),
    )
    .await;
    ok(
        &app,
        Method::POST,
        &path(PHONE),
        Some(json!({"calling":{"status":"ENABLED"}})),
    )
    .await;
    let saved = read(&app).await;
    assert_eq!(
        saved["storage_configuration"],
        enable("CA")["storage_configuration"]
    );
    assert_eq!(
        request(
            &app,
            Method::POST,
            &path(PHONE),
            "EMULATOR_TOKEN",
            Some(disable())
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(read(&app).await, saved);
    deregister(&app).await;
    ok(&app, Method::POST, &path(PHONE), Some(disable())).await;
    assert!(read(&app).await.get("storage_configuration").is_none());
    assert_eq!(read(&app).await["calling"], saved["calling"]);
}

#[tokio::test]
async fn invalid_or_multiple_features_fail_atomically_and_old_api_versions_are_rejected() {
    let (app, _) = application();
    deregister(&app).await;
    ok(&app, Method::POST, &path(PHONE), Some(enable("IN"))).await;
    let saved = read(&app).await;
    for body in [
        json!({}),
        json!({"storage_configuration":null}),
        json!({"storage_configuration":false}),
        json!({"storage_configuration":{"status":"IN_COUNTRY_STORAGE_ENABLED"}}),
        enable("US"),
        enable("in"),
        json!({"storage_configuration":{"status":"in_country_storage_enabled","data_localization_region":"IN"}}),
        json!({"storage_configuration":{"status":"IN_COUNTRY_STORAGE_DISABLED","data_localization_region":"IN"}}),
        json!({"storage_configuration":{"enabled":true,"region":"IN"}}),
        json!({"storage_configuration":{"status":"NO_STORAGE_ENABLED","retention_minutes":60}}),
        json!({"calling":{"status":"ENABLED"},"storage_configuration":{"status":"IN_COUNTRY_STORAGE_DISABLED"}}),
        json!({"storage_configuration":{"status":"IN_COUNTRY_STORAGE_DISABLED"},"user_identity_change":{}}),
        json!({"payload_encryption":{}}),
        json!({"user_identity_change":{"enabled":true}}),
    ] {
        let (status, value) = request(
            &app,
            Method::POST,
            &path(PHONE),
            "EMULATOR_TOKEN",
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
        assert_eq!(value["error"]["code"], 100);
        assert_eq!(read(&app).await, saved);
    }
    ok(
        &app,
        Method::POST,
        &path(PHONE),
        Some(json!({"user_identity_change":{"enable_identity_key_check":true}})),
    )
    .await;
    assert_eq!(
        read(&app).await,
        saved,
        "Identity updates preserve storage and calling reads."
    );
    assert_eq!(
        request(
            &app,
            Method::POST,
            &format!("/v20.0/{PHONE}/settings"),
            "EMULATOR_TOKEN",
            Some(disable())
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    ok(
        &app,
        Method::POST,
        &format!("/v21.0/{PHONE}/settings"),
        Some(disable()),
    )
    .await;
}

#[tokio::test]
async fn storage_is_phone_scoped_and_obeys_graph_owner_and_write_permissions() {
    let (app, _) = application();
    deregister(&app).await;
    ok(&app, Method::POST, &path(PHONE), Some(enable("IN"))).await;
    let other = ok(
        &app,
        Method::POST,
        "/_palomar/phone_numbers",
        Some(json!({"display_phone_number":"15550100002","verified_name":"Second"})),
    )
    .await;
    assert!(
        ok(
            &app,
            Method::GET,
            &path(other["data"]["id"].as_str().unwrap()),
            None
        )
        .await
        .get("storage_configuration")
        .is_none()
    );
    let reader = ok(
        &app,
        Method::POST,
        "/_palomar/credentials",
        Some(json!({"name":"Reader","waba_id":WABA,"access":"read_only"})),
    )
    .await;
    let token = reader["access_token"].as_str().unwrap();
    assert_eq!(
        request(&app, Method::GET, &path(PHONE), token, None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        request(&app, Method::POST, &path(PHONE), token, Some(disable()))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let other = ok(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Foreign"})),
    )
    .await;
    let foreign = ok(
        &app,
        Method::POST,
        "/_palomar/credentials",
        Some(json!({"name":"Foreign","waba_id":other["data"]["id"],"access":"read_write"})),
    )
    .await;
    assert_eq!(
        request(
            &app,
            Method::GET,
            &path(PHONE),
            foreign["access_token"].as_str().unwrap(),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let encoded = enable("BR")["storage_configuration"].to_string();
    ok(
        &app,
        Method::POST,
        &path(PHONE),
        Some(json!({"storage_configuration":encoded})),
    )
    .await;
    assert_eq!(
        read(&app).await["storage_configuration"],
        enable("BR")["storage_configuration"]
    );
}

struct Workspace(std::path::PathBuf);
impl Workspace {
    fn new() -> Self {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("palomar-storage-{}-{unique}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn file(&self) -> std::path::PathBuf {
        self.0.join("state.json")
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
#[tokio::test]
async fn storage_persists_privately_resets_and_rejects_corrupt_or_foreign_checkpoints() {
    let workspace = Workspace::new();
    let (app, state) = application();
    deregister(&app).await;
    ok(&app, Method::POST, &path(PHONE), Some(enable("IN"))).await;
    state.save_checkpoint(&workspace.file()).unwrap();
    let saved: Value = serde_json::from_slice(&std::fs::read(workspace.file()).unwrap()).unwrap();
    let (restored, restored_state) = application();
    restored_state
        .restore_checkpoint(&workspace.file())
        .unwrap();
    assert_eq!(
        read(&restored).await["storage_configuration"],
        enable("IN")["storage_configuration"]
    );
    let snapshot = ok(&restored, Method::GET, "/_palomar/state", None).await;
    assert!(snapshot["data"].get("storage_configuration").is_none());
    for configuration in [json!({"missing-phone":"IN"}), json!({PHONE:"US"})] {
        let mut corrupt = saved.clone();
        corrupt["storage_configuration"] = configuration;
        std::fs::write(workspace.file(), corrupt.to_string()).unwrap();
        assert!(
            restored_state
                .restore_checkpoint(&workspace.file())
                .is_err()
        );
        assert_eq!(
            read(&restored).await["storage_configuration"],
            enable("IN")["storage_configuration"]
        );
    }
    let mut legacy = saved;
    legacy
        .as_object_mut()
        .unwrap()
        .remove("storage_configuration");
    std::fs::write(workspace.file(), legacy.to_string()).unwrap();
    restored_state
        .restore_checkpoint(&workspace.file())
        .unwrap();
    assert!(read(&restored).await.get("storage_configuration").is_none());
    ok(&restored, Method::POST, &path(PHONE), Some(enable("BR"))).await;
    ok(&restored, Method::POST, "/_palomar/reset", None).await;
    assert!(read(&restored).await.get("storage_configuration").is_none());
}
