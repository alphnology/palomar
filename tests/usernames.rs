//! Username ownership, transfers, change budgets and checkpoint integrity through the real router.
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tower::ServiceExt;
const PHONE: &str = "1000000000000201";
const WABA: &str = "1000000000000101";
const START: u64 = 1_800_000_000;
const WINDOW: u64 = 14 * 86_400;
#[derive(Debug)]
struct Time(AtomicU64);
impl Clock for Time {
    fn now_seconds(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}
fn application() -> (Router, AppState, Arc<Time>) {
    let args = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--auth-mode", "strict"]);
    let time = Arc::new(Time(AtomicU64::new(START)));
    let state = AppState::with_clock(Config::from_arg_matches(&args).unwrap(), time.clone());
    (router(state.clone()), state, time)
}
async fn request(
    app: &Router,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value, HeaderMap) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("host", "localhost:4590")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    (
        status,
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
        headers,
    )
}
async fn ok(app: &Router, method: Method, uri: &str, body: Option<Value>) -> Value {
    let (status, value, _) = request(app, method, uri, "EMULATOR_TOKEN", body).await;
    assert_eq!(status, StatusCode::OK, "{uri}: {value}");
    value
}
fn path(phone: &str) -> String {
    format!("/v26.0/{phone}/username")
}
async fn read(app: &Router, phone: &str) -> Value {
    ok(app, Method::GET, &path(phone), None).await
}
async fn set(app: &Router, phone: &str, name: &str) {
    assert_eq!(
        ok(
            app,
            Method::POST,
            &path(phone),
            Some(json!({"username":name}))
        )
        .await,
        json!({"status":"approved"})
    );
}
fn error(result: &(StatusCode, Value, HeaderMap), code: u32) {
    assert_eq!(
        result.0,
        if code == 130_429 {
            StatusCode::TOO_MANY_REQUESTS
        } else {
            StatusCode::BAD_REQUEST
        },
        "{}",
        result.1
    );
    let value = &result.1["error"];
    assert_eq!(value["code"], code);
    assert_eq!(value["type"], "OAuthException");
    assert_eq!(value["error_data"]["messaging_product"], "whatsapp");
    assert!(value["error_data"]["details"].is_string());
    if code == 130_429 {
        assert_eq!(value["error_subcode"], 2_655_131);
    } else {
        assert!(value.get("error_subcode").is_none());
    }
    assert!(!result.2.contains_key("retry-after"));
}
async fn phone(app: &Router, waba: &str, number: &str) -> String {
    let made = ok(
        app,
        Method::POST,
        "/_palomar/phone_numbers",
        Some(
            json!({"waba_id":waba,"display_phone_number":number,"verified_name":"Username tests"}),
        ),
    )
    .await;
    made["data"]["id"].as_str().unwrap().into()
}
async fn register(app: &Router, phone: &str) {
    ok(
        app,
        Method::POST,
        &format!("/v26.0/{phone}/register"),
        Some(json!({"messaging_product":"whatsapp","pin":"123456"})),
    )
    .await;
}
async fn sibling(app: &Router) -> String {
    let made = ok(
        app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Sibling account"})),
    )
    .await;
    let id = phone(app, made["data"]["id"].as_str().unwrap(), "15550100002").await;
    register(app, &id).await;
    id
}

#[tokio::test]
async fn usernames_set_read_delete_and_return_the_documented_suggestions_envelope() {
    let (app, _, _) = application();
    assert_eq!(read(&app, PHONE).await, json!({}));
    assert_eq!(
        ok(&app, Method::DELETE, &path(PHONE), None).await,
        json!({"success":false})
    );
    assert_eq!(
        ok(
            &app,
            Method::GET,
            &format!("/v26.0/{PHONE}/username_suggestions"),
            None
        )
        .await,
        json!({"data":[{"username_suggestions":[]}]})
    );
    set(&app, PHONE, "Acme_SUPPORT").await;
    assert_eq!(
        read(&app, PHONE).await,
        json!({"username":"acme_support","status":"approved"})
    );
    assert_eq!(
        ok(&app, Method::DELETE, &path(PHONE), None).await,
        json!({"success":true})
    );
    assert_eq!(read(&app, PHONE).await, json!({}));
    assert_eq!(
        ok(&app, Method::DELETE, &path(PHONE), None).await,
        json!({"success":false})
    );
}

#[tokio::test]
async fn deletion_preserves_limits_case_only_retries_are_noops_and_the_window_boundary_is_exact() {
    let (app, _, time) = application();
    set(&app, PHONE, "first_name").await;
    time.0.store(START + 10, Ordering::Relaxed);
    set(&app, PHONE, "FIRST_NAME").await;
    set(&app, PHONE, "second_name").await;
    ok(&app, Method::DELETE, &path(PHONE), None).await;
    time.0.store(START + WINDOW - 1, Ordering::Relaxed);
    error(
        &request(
            &app,
            Method::POST,
            &path(PHONE),
            "EMULATOR_TOKEN",
            Some(json!({"username":"third_name"})),
        )
        .await,
        130_429,
    );
    assert_eq!(read(&app, PHONE).await, json!({}));
    time.0.store(START + WINDOW, Ordering::Relaxed);
    set(&app, PHONE, "third_name").await;
    error(
        &request(
            &app,
            Method::POST,
            &path(PHONE),
            "EMULATOR_TOKEN",
            Some(json!({"username":"fourth_name"})),
        )
        .await,
        130_429,
    );
    time.0.store(START + WINDOW + 10, Ordering::Relaxed);
    set(&app, PHONE, "fourth_name").await;
    set(&app, PHONE, "FOURTH_NAME").await;
}

#[tokio::test]
async fn invalid_names_and_actions_fail_without_consuming_changes_or_mutating_other_phone_fields() {
    let (app, _, _) = application();
    for name in [
        "ab".into(),
        "a".repeat(36),
        "123".into(),
        ".abc".into(),
        "abc.".into(),
        "ab..cd".into(),
        "WWW.acme".into(),
        "acme.com".into(),
        "acme.xml".into(),
        "niño".into(),
        "acme-support".into(),
    ] {
        error(
            &request(
                &app,
                Method::POST,
                &path(PHONE),
                "EMULATOR_TOKEN",
                Some(json!({"username":name})),
            )
            .await,
            100,
        );
        assert_eq!(read(&app, PHONE).await, json!({}));
    }
    for body in [
        json!({}),
        json!({"username":true}),
        json!({"username":null}),
        json!({"username":"valid_name","transfer_action":"force"}),
        json!({"username":"valid_name","transfer_action":1}),
    ] {
        error(
            &request(
                &app,
                Method::POST,
                &path(PHONE),
                "EMULATOR_TOKEN",
                Some(body),
            )
            .await,
            100,
        );
    }
    let before = ok(&app, Method::GET, "/_palomar/state", None).await;
    error(
        &request(
            &app,
            Method::POST,
            &format!("/v26.0/{PHONE}"),
            "EMULATOR_TOKEN",
            Some(json!({"username":"valid_name","pin":"123456"})),
        )
        .await,
        100,
    );
    let after = ok(&app, Method::GET, "/_palomar/state", None).await;
    assert_eq!(
        before["data"]["phone_settings"],
        after["data"]["phone_settings"]
    );
    set(&app, PHONE, "my.id").await;
    set(&app, PHONE, "my_id").await;
    error(
        &request(
            &app,
            Method::POST,
            &path(PHONE),
            "EMULATOR_TOKEN",
            Some(json!({"username":"myid"})),
        )
        .await,
        130_429,
    );
}

#[tokio::test]
async fn same_portfolio_transfers_clear_the_donor_and_count_only_against_the_receiver() {
    let (app, _, _) = application();
    let receiver = sibling(&app).await;
    set(&app, PHONE, "shared_name").await;
    set(&app, &receiver, "old_receiver").await;
    error(
        &request(
            &app,
            Method::POST,
            &path(&receiver),
            "EMULATOR_TOKEN",
            Some(json!({"username":"SHARED_NAME"})),
        )
        .await,
        147_005,
    );
    assert_eq!(
        ok(
            &app,
            Method::POST,
            &path(&receiver),
            Some(json!({"username":"SHARED_NAME","transfer_action":"force_transfer"}))
        )
        .await,
        json!({"status":"approved"})
    );
    assert_eq!(read(&app, PHONE).await, json!({}));
    assert_eq!(
        read(&app, &receiver).await,
        json!({"username":"shared_name","status":"approved"})
    );
    error(
        &request(
            &app,
            Method::POST,
            &path(&receiver),
            "EMULATOR_TOKEN",
            Some(json!({"username":"receiver_third"})),
        )
        .await,
        130_429,
    );
    set(&app, PHONE, "donor_second").await;
    error(
        &request(
            &app,
            Method::POST,
            &path(PHONE),
            "EMULATOR_TOKEN",
            Some(json!({"username":"donor_third"})),
        )
        .await,
        130_429,
    );
}

#[tokio::test]
async fn a_transfer_rejected_by_the_receiver_budget_leaves_both_names_unchanged() {
    let (app, _, _) = application();
    let receiver = sibling(&app).await;
    set(&app, PHONE, "shared_name").await;
    set(&app, &receiver, "receiver_first").await;
    set(&app, &receiver, "receiver_second").await;
    error(
        &request(
            &app,
            Method::POST,
            &path(&receiver),
            "EMULATOR_TOKEN",
            Some(json!({"username":"shared_name","transfer_action":"force_transfer"})),
        )
        .await,
        130_429,
    );
    assert_eq!(read(&app, PHONE).await["username"], "shared_name");
    assert_eq!(read(&app, &receiver).await["username"], "receiver_second");
}

#[tokio::test]
async fn another_portfolio_cannot_claim_or_force_transfer_a_taken_name() {
    let (app, _, _) = application();
    let business = ok(
        &app,
        Method::POST,
        "/_palomar/businesses",
        Some(json!({"name":"Other portfolio"})),
    )
    .await;
    let waba = ok(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Other account","business_id":business["data"]["id"]})),
    )
    .await;
    let foreign = phone(&app, waba["data"]["id"].as_str().unwrap(), "15550100003").await;
    register(&app, &foreign).await;
    set(&app, PHONE, "unique_name").await;
    for action in ["none", "force_transfer"] {
        error(
            &request(
                &app,
                Method::POST,
                &path(&foreign),
                "EMULATOR_TOKEN",
                Some(json!({"username":"UNIQUE_NAME","transfer_action":action})),
            )
            .await,
            147_001,
        );
        assert_eq!(read(&app, &foreign).await, json!({}));
        assert_eq!(read(&app, PHONE).await["username"], "unique_name");
    }
}

#[tokio::test]
async fn setting_requires_registration_and_graph_access_controls_reads_and_writes() {
    let (app, _, _) = application();
    let new_phone = phone(&app, WABA, "15550100004").await;
    error(
        &request(
            &app,
            Method::POST,
            &path(&new_phone),
            "EMULATOR_TOKEN",
            Some(json!({"username":"registered_name"})),
        )
        .await,
        133_010,
    );
    assert_eq!(read(&app, &new_phone).await, json!({}));
    register(&app, &new_phone).await;
    set(&app, &new_phone, "registered_name").await;
    let reader = ok(
        &app,
        Method::POST,
        "/_palomar/credentials",
        Some(json!({"name":"Reader","waba_id":WABA,"access":"read_only"})),
    )
    .await;
    let token = reader["access_token"].as_str().unwrap();
    for edge in ["username", "username_suggestions"] {
        assert_eq!(
            request(
                &app,
                Method::GET,
                &format!("/v26.0/{new_phone}/{edge}"),
                token,
                None
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    for method in [Method::POST, Method::DELETE] {
        assert_eq!(
            request(
                &app,
                method,
                &path(&new_phone),
                token,
                Some(json!({"username":"other_name"}))
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
    }
    let waba = ok(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Foreign account"})),
    )
    .await;
    let foreign = ok(
        &app,
        Method::POST,
        "/_palomar/credentials",
        Some(json!({"name":"Foreign","waba_id":waba["data"]["id"],"access":"read_write"})),
    )
    .await;
    assert_eq!(
        request(
            &app,
            Method::GET,
            &path(&new_phone),
            foreign["access_token"].as_str().unwrap(),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(&app, Method::GET, &path(&new_phone), "wrong", None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(read(&app, &new_phone).await["username"], "registered_name");
}

struct Workspace(std::path::PathBuf);
impl Workspace {
    fn new() -> Self {
        // Windows clock resolution can repeat across parallel test allocations.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "palomar-usernames-{}-{unique}-{sequence}",
            std::process::id()
        ));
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
async fn deletion_limits_survive_checkpoints_old_checkpoints_start_empty_and_reset_clears_names() {
    let workspace = Workspace::new();
    let (app, state, _) = application();
    set(&app, PHONE, "first_name").await;
    set(&app, PHONE, "second_name").await;
    ok(&app, Method::DELETE, &path(PHONE), None).await;
    state.save_checkpoint(&workspace.file()).unwrap();
    let (restored, restored_state, time) = application();
    restored_state
        .restore_checkpoint(&workspace.file())
        .unwrap();
    assert_eq!(read(&restored, PHONE).await, json!({}));
    error(
        &request(
            &restored,
            Method::POST,
            &path(PHONE),
            "EMULATOR_TOKEN",
            Some(json!({"username":"third_name"})),
        )
        .await,
        130_429,
    );
    time.0.store(START + WINDOW, Ordering::Relaxed);
    set(&restored, PHONE, "third_name").await;
    let snapshot = ok(&restored, Method::GET, "/_palomar/state", None).await;
    assert!(snapshot["data"].get("usernames").is_none());
    let mut legacy: Value =
        serde_json::from_slice(&std::fs::read(workspace.file()).unwrap()).unwrap();
    legacy.as_object_mut().unwrap().remove("usernames");
    std::fs::write(workspace.file(), legacy.to_string()).unwrap();
    restored_state
        .restore_checkpoint(&workspace.file())
        .unwrap();
    assert_eq!(read(&restored, PHONE).await, json!({}));
    set(&restored, PHONE, "after_legacy").await;
    ok(&restored, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(read(&restored, PHONE).await, json!({}));
    set(&restored, PHONE, "after_reset").await;
}

#[tokio::test]
async fn corrupt_username_checkpoints_fail_before_replacing_live_state() {
    let workspace = Workspace::new();
    let (app, state, _) = application();
    let other = sibling(&app).await;
    set(&app, PHONE, "first_name").await;
    set(&app, &other, "second_name").await;
    state.save_checkpoint(&workspace.file()).unwrap();
    let saved: Value = serde_json::from_slice(&std::fs::read(workspace.file()).unwrap()).unwrap();
    for change in [
        "unknown_phone",
        "duplicate_name",
        "malformed_name",
        "oversized_history",
        "future_time",
        "unsorted_history",
        "missing_history",
    ] {
        let mut corrupt = saved.clone();
        match change {
            "unknown_phone" => {
                corrupt["usernames"]["missing-phone"] = corrupt["usernames"][PHONE].clone();
            }
            "duplicate_name" => corrupt["usernames"][&other] = corrupt["usernames"][PHONE].clone(),
            "malformed_name" => corrupt["usernames"][PHONE]["current"] = json!("bad..name"),
            "oversized_history" => {
                corrupt["usernames"][PHONE]["changes"] = json!([START, START, START]);
            }
            "future_time" => corrupt["usernames"][PHONE]["changes"] = json!([START + 1]),
            "unsorted_history" => {
                corrupt["usernames"][PHONE]["changes"] = json!([START, START - 1]);
            }
            "missing_history" => corrupt["usernames"][PHONE]["changes"] = json!([]),
            _ => unreachable!(),
        }
        std::fs::write(workspace.file(), corrupt.to_string()).unwrap();
        assert!(
            state.restore_checkpoint(&workspace.file()).is_err(),
            "{change}"
        );
        assert_eq!(read(&app, PHONE).await["username"], "first_name");
        assert_eq!(read(&app, &other).await["username"], "second_name");
    }
}

#[tokio::test]
async fn legacy_username_writes_are_rejected_before_webhook_configuration_dispatch() {
    let (app, _, _) = application();
    let result = request(
        &app,
        Method::POST,
        &format!("/v26.0/{PHONE}"),
        "EMULATOR_TOKEN",
        Some(json!({"username":"new_name","webhook_configuration":{}})),
    )
    .await;
    assert!(
        result.1["error"]["error_data"]["details"]
            .as_str()
            .unwrap()
            .contains("dedicated /{phone}/username")
    );
    error(&result, 100);
    assert_eq!(read(&app, PHONE).await, json!({}));
}
