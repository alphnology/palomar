//! Portfolio contact-book membership is independent of identifiers and retained history.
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
const USER: &str = "15551230001";
const BSUID: &str = "US.01002758161833993199";
const OTHER: &str = "US.01002759261345621410";
const OFFER: &str = "v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=setup:actpass\r\n";
fn application() -> (Router, AppState) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--auth-mode", "strict"]);
    let state = AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap();
    (router(state.clone()), state)
}
async fn request(
    app: &Router,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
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
    (
        status,
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
}
async fn ok(app: &Router, method: Method, uri: &str, body: Option<Value>) -> Value {
    let (status, value) = request(app, method, uri, "EMULATOR_TOKEN", body).await;
    assert_eq!(status, StatusCode::OK, "{uri}: {value}");
    value
}
fn path(phone: &str, bsuid: &str) -> String {
    format!("/v26.0/{phone}/contact_book?messaging_product=whatsapp&bsuid={bsuid}")
}
async fn present(app: &Router, phone: &str, bsuid: &str) -> bool {
    let value = ok(app, Method::GET, &path(phone, bsuid), None).await;
    let result = value["contacts"][0]["present"].as_bool().unwrap();
    assert_eq!(
        value,
        json!({"messaging_product":"whatsapp","contacts":[{"bsuid":bsuid,"present":result}]})
    );
    result
}
async fn delete(app: &Router, phone: &str, bsuid: &str) -> bool {
    let value = ok(app, Method::DELETE, &path(phone, bsuid), None).await;
    let result = value["deleted"].as_bool().unwrap();
    assert_eq!(
        value,
        json!({"messaging_product":"whatsapp","success":true,"deleted":result})
    );
    result
}
async fn send(app: &Router, phone: &str, addressing: Value) {
    let mut body = json!({"messaging_product":"whatsapp","text":{"body":"Hello"}});
    body.as_object_mut()
        .unwrap()
        .extend(addressing.as_object().unwrap().clone());
    ok(
        app,
        Method::POST,
        &format!("/v26.0/{phone}/messages"),
        Some(body),
    )
    .await;
}
async fn inbound(app: &Router, user: &str, phone: &str) {
    ok(
        app,
        Method::POST,
        &format!("/_palomar/sessions/{user}/messages"),
        Some(json!({"phone_number_id":phone,"text":{"body":"Hi"}})),
    )
    .await;
}
async fn phone(app: &Router, waba: &str, number: &str) -> String {
    let value = ok(
        app,
        Method::POST,
        "/_palomar/phone_numbers",
        Some(json!({"waba_id":waba,"display_phone_number":number,"verified_name":"Contact tests"})),
    )
    .await;
    let id = value["data"]["id"].as_str().unwrap();
    ok(
        app,
        Method::POST,
        &format!("/v26.0/{id}/register"),
        Some(json!({"messaging_product":"whatsapp","pin":"123456"})),
    )
    .await;
    id.into()
}
fn expected(scope: &str) -> String {
    let hash = [scope.as_bytes(), b"\0", USER.as_bytes()]
        .concat()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("US.{hash:020}")
}

#[tokio::test(start_paused = true)]
async fn phone_interactions_add_contacts_and_deletion_does_not_destroy_the_bsuid() {
    let (app, _) = application();
    assert!(!present(&app, PHONE, BSUID).await);
    assert!(!delete(&app, PHONE, BSUID).await);
    send(&app, PHONE, json!({"to":USER})).await;
    assert!(present(&app, PHONE, BSUID).await);
    assert!(delete(&app, PHONE, BSUID).await);
    assert!(!present(&app, PHONE, BSUID).await);
    assert!(!delete(&app, PHONE, BSUID).await);
    send(&app, PHONE, json!({"recipient":BSUID})).await;
    assert!(
        !present(&app, PHONE, BSUID).await,
        "a BSUID-only send does not disclose a phone number"
    );
    inbound(&app, USER, PHONE).await;
    assert!(present(&app, PHONE, BSUID).await);
    assert!(!present(&app, PHONE, OTHER).await);
    assert!(!present(&app, PHONE, "US.unknown123").await);
    assert!(!delete(&app, PHONE, "US.unknown123").await);
    assert!(
        ok(&app, Method::GET, "/_palomar/state", None).await["data"]
            .get("contact_book")
            .is_none()
    );
}

#[tokio::test(start_paused = true)]
async fn contacts_are_shared_within_a_portfolio_and_isolated_across_portfolios() {
    let (app, _) = application();
    let waba = ok(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Sibling"})),
    )
    .await;
    let sibling = phone(&app, waba["data"]["id"].as_str().unwrap(), "15550100002").await;
    let business = ok(
        &app,
        Method::POST,
        "/_palomar/businesses",
        Some(json!({"name":"Foreign portfolio"})),
    )
    .await;
    let portfolio = business["data"]["id"].as_str().unwrap();
    let waba = ok(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Foreign account","business_id":portfolio})),
    )
    .await;
    let foreign = phone(&app, waba["data"]["id"].as_str().unwrap(), "15550100003").await;
    send(&app, PHONE, json!({"to":USER})).await;
    assert!(present(&app, &sibling, BSUID).await);
    assert!(!present(&app, &foreign, BSUID).await);
    assert!(!delete(&app, &foreign, BSUID).await);
    let foreign_bsuid = expected(portfolio);
    assert!(!present(&app, &foreign, &foreign_bsuid).await);
    send(&app, &foreign, json!({"to":USER})).await;
    assert!(present(&app, &foreign, &foreign_bsuid).await);
    assert!(delete(&app, &sibling, BSUID).await);
    assert!(!present(&app, PHONE, BSUID).await);
    assert!(present(&app, &foreign, &foreign_bsuid).await);
}

#[tokio::test(start_paused = true)]
async fn rejected_sends_and_blocked_inbound_messages_do_not_add_contacts() {
    let (app, _) = application();
    let (status, _) = request(
        &app,
        Method::POST,
        &format!("/v26.0/{PHONE}/messages"),
        "EMULATOR_TOKEN",
        Some(json!({"messaging_product":"whatsapp","to":USER,"text":{"body":""}})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!present(&app, PHONE, BSUID).await);
    ok(
        &app,
        Method::POST,
        &format!("/v26.0/{PHONE}/block_users"),
        Some(json!({"messaging_product":"whatsapp","block_users":[{"user":USER}]})),
    )
    .await;
    inbound(&app, USER, PHONE).await;
    assert!(!present(&app, PHONE, BSUID).await);
    let (status, _) = request(
        &app,
        Method::POST,
        &format!("/v26.0/{PHONE}/messages"),
        "EMULATOR_TOKEN",
        Some(json!({"messaging_product":"whatsapp","to":USER,"text":{"body":"blocked"}})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!present(&app, PHONE, BSUID).await);
}

#[tokio::test(start_paused = true)]
async fn contact_book_rejects_invalid_requests_without_changing_membership() {
    let (app, _) = application();
    send(&app, PHONE, json!({"to":USER})).await;
    for query in [
        "",
        "messaging_product=whatsapp",
        "bsuid=US.123",
        "messaging_product=other&bsuid=US.123",
        "messaging_product=whatsapp&bsuid=15551230001",
        "messaging_product=whatsapp&bsuid=US.",
        "messaging_product=whatsapp&bsuid=US.ENT.123",
    ] {
        for method in [Method::GET, Method::DELETE] {
            let (status, value) = request(
                &app,
                method,
                &format!("/v26.0/{PHONE}/contact_book?{query}"),
                "EMULATOR_TOKEN",
                None,
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
            assert_eq!(
                value["error"]["code"],
                if query.contains("ENT") { 131_009 } else { 100 }
            );
            assert!(present(&app, PHONE, BSUID).await);
        }
    }
    assert_eq!(
        request(
            &app,
            Method::POST,
            &path(PHONE, BSUID),
            "EMULATOR_TOKEN",
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(start_paused = true)]
async fn contact_book_authorizes_the_phone_owner_and_requires_write_access_to_delete() {
    let (app, _) = application();
    send(&app, PHONE, json!({"to":USER})).await;
    let reader = ok(
        &app,
        Method::POST,
        "/_palomar/credentials",
        Some(json!({"name":"Reader","waba_id":WABA,"access":"read_only"})),
    )
    .await;
    let token = reader["access_token"].as_str().unwrap();
    assert_eq!(
        request(&app, Method::GET, &path(PHONE, BSUID), token, None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        request(&app, Method::DELETE, &path(PHONE, BSUID), token, None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let waba = ok(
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
        Some(json!({"name":"Foreign","waba_id":waba["data"]["id"],"access":"read_write"})),
    )
    .await;
    for method in [Method::GET, Method::DELETE] {
        assert_eq!(
            request(
                &app,
                method,
                &path(PHONE, BSUID),
                foreign["access_token"].as_str().unwrap(),
                None
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        request(&app, Method::GET, &path(PHONE, BSUID), "bad", None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert!(present(&app, PHONE, BSUID).await);
}

#[tokio::test(start_paused = true)]
async fn calls_record_phone_interactions_but_not_bsuid_only_business_calls() {
    let (app, _) = application();
    ok(
        &app,
        Method::POST,
        &format!("/v26.0/{PHONE}/settings"),
        Some(json!({"calling":{"status":"ENABLED","callback_permission_status":"ENABLED"}})),
    )
    .await;
    let call = ok(
        &app,
        Method::POST,
        &format!("/_palomar/sessions/{USER}/calls"),
        Some(json!({"phone_number_id":PHONE})),
    )
    .await;
    assert!(present(&app, PHONE, BSUID).await);
    ok(
        &app,
        Method::POST,
        &format!(
            "/_palomar/calls/{}/hangup",
            call["data"]["id"].as_str().unwrap()
        ),
        None,
    )
    .await;
    assert!(delete(&app, PHONE, BSUID).await);
    for addressing in [json!({"recipient":BSUID}), json!({"to":USER})] {
        let by_phone = addressing.get("to").is_some();
        let mut body = json!({"messaging_product":"whatsapp","action":"connect","session":{"sdp_type":"offer","sdp":OFFER}});
        body.as_object_mut()
            .unwrap()
            .extend(addressing.as_object().unwrap().clone());
        let call = ok(
            &app,
            Method::POST,
            &format!("/v26.0/{PHONE}/calls"),
            Some(body),
        )
        .await;
        assert_eq!(present(&app, PHONE, BSUID).await, by_phone);
        ok(&app, Method::POST, &format!("/v26.0/{PHONE}/calls"), Some(json!({"messaging_product":"whatsapp","action":"terminate","call_id":call["calls"][0]["id"]}))).await;
    }
}

struct Workspace(std::path::PathBuf);
impl Workspace {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "palomar-contact-book-{}-{unique}-{sequence}",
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

#[tokio::test(start_paused = true)]
async fn contact_entries_and_deletions_survive_restore_and_reset_clears_them() {
    let workspace = Workspace::new();
    let (app, state) = application();
    send(&app, PHONE, json!({"to":USER})).await;
    send(&app, PHONE, json!({"to":"15551230002"})).await;
    assert!(delete(&app, PHONE, OTHER).await);
    state.save_checkpoint(&workspace.file()).unwrap();
    let (restored, state) = application();
    state.restore_checkpoint(&workspace.file()).unwrap();
    assert!(present(&restored, PHONE, BSUID).await);
    assert!(
        !present(&restored, PHONE, OTHER).await,
        "history must not recreate a deleted contact"
    );
    ok(&restored, Method::POST, "/_palomar/reset", None).await;
    assert!(!present(&restored, PHONE, BSUID).await);
    // Old checkpoints have no book and must not backfill from retained messages.
    let mut manifest: Value =
        serde_json::from_slice(&std::fs::read(workspace.file()).unwrap()).unwrap();
    manifest.as_object_mut().unwrap().remove("contact_book");
    std::fs::write(workspace.file(), manifest.to_string()).unwrap();
    state.restore_checkpoint(&workspace.file()).unwrap();
    assert!(!present(&restored, PHONE, BSUID).await);
}

#[tokio::test(start_paused = true)]
async fn corrupt_contact_checkpoints_are_rejected_before_live_state_changes() {
    let workspace = Workspace::new();
    let (app, state) = application();
    send(&app, PHONE, json!({"to":USER})).await;
    state.save_checkpoint(&workspace.file()).unwrap();
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(workspace.file()).unwrap()).unwrap();
    let portfolio = "1000000000000000";
    for book in [
        json!({"missing-owner":{BSUID:USER}}),
        json!({portfolio:{"US.wrong":USER}}),
        json!({portfolio:{BSUID:"bad-number"}}),
    ] {
        let mut corrupt = manifest.clone();
        corrupt["contact_book"] = book;
        std::fs::write(workspace.file(), corrupt.to_string()).unwrap();
        assert!(state.restore_checkpoint(&workspace.file()).is_err());
        assert!(present(&app, PHONE, BSUID).await);
    }
    let mut corrupt = manifest;
    corrupt["contact_book"][portfolio] = json!(
        (0..2049)
            .map(|n| (format!("US.{n}"), json!(USER)))
            .collect::<serde_json::Map<_, _>>()
    );
    std::fs::write(workspace.file(), corrupt.to_string()).unwrap();
    assert!(state.restore_checkpoint(&workspace.file()).is_err());
    assert!(present(&app, PHONE, BSUID).await);
}

#[tokio::test(start_paused = true)]
async fn contact_knowledge_outlives_sessions_and_message_history() {
    let (app, _) = application();
    inbound(&app, USER, PHONE).await;
    ok(
        &app,
        Method::DELETE,
        &format!("/_palomar/sessions/{USER}"),
        None,
    )
    .await;
    for _ in 0..1024 {
        inbound(&app, "15551230002", PHONE).await;
    }
    let snapshot = ok(&app, Method::GET, "/_palomar/state", None).await;
    assert!(snapshot["data"]["sessions"].get(USER).is_none());
    assert!(
        snapshot["data"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|message| message["wa_id"] != USER)
    );
    assert!(present(&app, PHONE, BSUID).await);
    send(&app, PHONE, json!({"recipient":BSUID})).await;
    assert!(present(&app, PHONE, BSUID).await);
}
