//! Checkpoints preserve frozen content and private state without resuming external work.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;

const PHONE: &str = "/v26.0/1000000000000201";
#[derive(Debug)]
struct FixedClock;
impl Clock for FixedClock {
    fn now_seconds(&self) -> u64 {
        1_700_000_000
    }
}
fn application(args: &[&str]) -> (Router, AppState) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(std::iter::once("palomar").chain(args.iter().copied()));
    let state = AppState::with_clock(
        Config::from_arg_matches(&matches).unwrap(),
        Arc::new(FixedClock),
    );
    (router(state.clone()), state)
}
async fn call(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(method)
        .uri(path)
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    (
        status,
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
}
async fn upload(app: &Router, mime: &str, bytes: &[u8]) -> String {
    let mut body=format!("--media\r\nContent-Disposition: form-data; name=\"messaging_product\"\r\n\r\nwhatsapp\r\n--media\r\nContent-Disposition: form-data; name=\"file\"; filename=\"sample.bin\"\r\nContent-Type: {mime}\r\n\r\n").into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\r\n--media--\r\n");
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("{PHONE}/media"))
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "multipart/form-data; boundary=media")
        .body(Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let json: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    json["id"].as_str().unwrap().into()
}
fn payload(kind: &str, id: &str) -> Value {
    json!({"messaging_product":"whatsapp","recipient_type":"individual","to":"15551230001","type":kind,kind:{"id":id}})
}
async fn send(app: &Router, body: Value) -> (StatusCode, Value) {
    call(app, Method::POST, &format!("{PHONE}/messages"), Some(body)).await
}
static NEXT_WORKSPACE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
struct Workspace(std::path::PathBuf);
impl Workspace {
    fn new() -> Self {
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let sequence = NEXT_WORKSPACE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "palomar-checkpoint-{}-{id}-{sequence}",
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

async fn downloaded(app: &Router, file: &str) -> axum::body::Bytes {
    let metadata = call(app, Method::GET, &format!("/v26.0/{file}"), None)
        .await
        .1;
    let url = reqwest::Url::parse(metadata["url"].as_str().unwrap()).unwrap();
    let uri = format!("{}?{}", url.path(), url.query().unwrap());
    let download = app
        .clone()
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .uri(uri)
                .header("authorization", "Bearer EMULATOR_TOKEN")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(download.status(), StatusCode::OK);
    download.into_body().collect().await.unwrap().to_bytes()
}

#[tokio::test(start_paused = true)]
async fn played_voice_and_signed_history_survive_restore_without_replaying_statuses() {
    let workspace = Workspace::new();
    let (app, state) = application(&[]);
    let media = upload(
        &app,
        "audio/ogg; codecs=opus",
        b"OggS\0\x02\0\0OpusHead\x01\x01",
    )
    .await;
    let mut voice = payload("audio", &media);
    voice["audio"]["voice"] = json!(true);
    let id = send(&app, voice).await.1["messages"][0]["id"].clone();
    let basic = send(&app, payload("audio", &media)).await.1["messages"][0]["id"].clone();
    for _ in 0..3 {
        tokio::task::yield_now().await;
        tokio::time::advance(std::time::Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    let play = "/_palomar/sessions/15551230001/play";
    assert_eq!(
        call(&app, Method::POST, play, Some(json!({"message_id":id})))
            .await
            .1["played"],
        true
    );
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
    state.save_checkpoint(&workspace.file()).unwrap();
    let (restored_app, restored) = application(&[]);
    restored.restore_checkpoint(&workspace.file()).unwrap();
    tokio::task::yield_now().await;
    tokio::time::advance(std::time::Duration::from_secs(60)).await;
    let snapshot = call(&restored_app, Method::GET, "/_palomar/state", None)
        .await
        .1;
    let messages = snapshot["data"]["messages"].as_array().unwrap();
    let voice = messages.iter().find(|message| message["id"] == id).unwrap();
    assert_eq!(voice["media"]["voice"], true);
    assert_eq!(voice["status"], "played");
    assert!(
        messages
            .iter()
            .find(|message| message["id"] == basic)
            .unwrap()["media"]
            .get("voice")
            .is_none()
    );
    assert_eq!(
        call(&restored_app, Method::GET, "/_palomar/webhooks", None)
            .await
            .1,
        hooks
    );
    assert_eq!(
        call(
            &restored_app,
            Method::POST,
            play,
            Some(json!({"message_id":id}))
        )
        .await
        .1["played"],
        false
    );
    assert_eq!(
        call(&restored_app, Method::GET, "/_palomar/webhooks", None)
            .await
            .1,
        hooks
    );
    assert_eq!(
        downloaded(&restored_app, &media).await,
        b"OggS\0\x02\0\0OpusHead\x01\x01".as_slice()
    );
}

#[tokio::test(start_paused = true)]
async fn historical_message_id_namespaces_remain_readable_and_counters_never_rewind() {
    for run in ["", "deadbeef.", "000102030405060708090a0b0c0d0e0f."] {
        let workspace = Workspace::new();
        let (app, state) = application(&["--sent-delay-ms", "60000"]);
        let first = send(
            &app,
            json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":"Before restart"}}),
        )
        .await
        .1["messages"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        state.save_checkpoint(&workspace.file()).unwrap();
        let mut manifest: Value =
            serde_json::from_slice(&std::fs::read(workspace.file()).unwrap()).unwrap();
        let old_id = format!("wamid.palomar.{run}{}", first.rsplit('.').next().unwrap());
        manifest["data"]["messages"][0]["id"] = json!(old_id);
        std::fs::write(workspace.file(), serde_json::to_vec(&manifest).unwrap()).unwrap();
        let (restored_app, restored) = application(&["--sent-delay-ms", "60000"]);
        // Advance beyond the saved counter: loading must never rewind it.
        for _ in 0..3 {
            let (status, body) = send(&restored_app,
                json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":"Allocate"}})).await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
        restored.restore_checkpoint(&workspace.file()).unwrap();
        let snapshot = call(&restored_app, Method::GET, "/_palomar/state", None)
            .await
            .1;
        assert_eq!(snapshot["data"]["messages"][0]["id"], old_id);
        let next = send(
            &restored_app,
            json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":"After restart"}}),
        )
        .await
        .1["messages"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let sequence = |id: &str| u64::from_str_radix(id.rsplit('.').next().unwrap(), 16).unwrap();
        assert!(sequence(&next) > sequence(&old_id));
        assert!(sequence(&next) >= 4);
    }
}

#[tokio::test(start_paused = true)]
async fn checkpoints_restore_media_private_pins_structured_messages_and_unique_ids() {
    let workspace = Workspace::new();
    let (app, state) = application(&["--enforce-window", "--sent-delay-ms", "60000"]);
    let file = upload(&app, "text/plain", b"persisted bytes").await;
    call(&app, Method::POST, PHONE, Some(json!({"pin":"091827"}))).await;
    let inbound = "/_palomar/sessions/15551230001/messages";
    for body in [
        json!({"text":{"body":"hello"}}),
        json!({"type":"document","document":{"id":file,"caption":"saved caption"}}),
        json!({"type":"location","location":{"latitude":1.5,"longitude":2.5}}),
        json!({"type":"contacts","contacts":[{"name":{"formatted_name":"Ana","first_name":"Ana"}}]}),
    ] {
        assert_eq!(
            call(&app, Method::POST, inbound, Some(body)).await.0,
            StatusCode::OK
        );
    }
    let template = call(&app, Method::POST, "/v26.0/1000000000000101/message_templates", Some(json!({"name":"persisted_template","language":"en_US","category":"UTILITY","components":[{"type":"BODY","text":"Saved template"}]}))).await.1;
    let template_id = template["id"].as_str().unwrap();
    call(
        &app,
        Method::POST,
        &format!("/_palomar/templates/{template_id}/review"),
        Some(json!({"status":"APPROVED"})),
    )
    .await;
    let pending = send(&app, payload("document", &file)).await.1;
    let old_id = pending["messages"][0]["id"].clone();
    let result = call(&app, Method::POST, &format!("{PHONE}/messages"), Some(json!({"messaging_product":"whatsapp","to":"15551230001","type":"template","template":{"name":"persisted_template","language":{"code":"en_US"}}}))).await;
    assert_eq!(result.0, StatusCode::OK, "{result:?}");
    state.save_checkpoint(&workspace.file()).unwrap();
    let (restored_app, restored) = application(&["--enforce-window", "--sent-delay-ms", "60000"]);
    restored.restore_checkpoint(&workspace.file()).unwrap();
    let snapshot = call(&restored_app, Method::GET, "/_palomar/state", None)
        .await
        .1;
    assert!(!snapshot.to_string().contains("091827"));
    assert!(!snapshot.to_string().contains("persisted bytes"));
    assert_eq!(
        snapshot["data"]["phone_settings"]["1000000000000201"]["two_step_enabled"],
        true
    );
    assert_eq!(snapshot["data"]["messages"][1]["media"]["id"], file);
    assert_eq!(snapshot["data"]["messages"][2]["rich"]["type"], "location");
    assert_eq!(snapshot["data"]["messages"][3]["rich"]["type"], "contacts");
    assert_eq!(snapshot["data"]["messages"][4]["error"]["code"], 131_000);
    assert_eq!(
        snapshot["data"]["messages"][5]["template"]["name"],
        "persisted_template"
    );
    assert_eq!(
        snapshot["data"]["templates"][template_id]["status"],
        "APPROVED"
    );
    assert_eq!(downloaded(&restored_app, &file).await, "persisted bytes");
    assert_eq!(
        call(
            &restored_app,
            Method::POST,
            &format!("{PHONE}/register"),
            Some(json!({"messaging_product":"whatsapp","pin":"000000"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &restored_app,
            Method::POST,
            &format!("{PHONE}/register"),
            Some(json!({"messaging_product":"whatsapp","pin":"091827"}))
        )
        .await
        .0,
        StatusCode::OK
    );
    let fresh = send(&restored_app, payload("document", &file)).await.1;
    assert_ne!(fresh["messages"][0]["id"], old_id);
    restored.save_checkpoint(&workspace.file()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(workspace.file())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}

#[tokio::test]
async fn corrupt_unsupported_and_inconsistent_checkpoints_do_not_mutate_live_state() {
    let workspace = Workspace::new();
    let (app, state) = application(&[]);
    state.restore_checkpoint(&workspace.file()).unwrap();
    state.save_checkpoint(&workspace.file()).unwrap();
    let good = std::fs::read(workspace.file()).unwrap();
    let original = call(&app, Method::GET, "/_palomar/state", None).await.1;
    for (key, value) in [
        ("version", json!(999)),
        ("next_id", json!(0)),
        ("data", json!({})),
    ] {
        let mut snapshot: Value = serde_json::from_slice(&good).unwrap();
        snapshot[key] = value;
        std::fs::write(workspace.file(), snapshot.to_string()).unwrap();
        assert!(state.restore_checkpoint(&workspace.file()).is_err());
        assert_eq!(
            call(&app, Method::GET, "/_palomar/state", None).await.1,
            original
        );
    }
    std::fs::write(workspace.file(), b"{broken").unwrap();
    assert!(state.restore_checkpoint(&workspace.file()).is_err());
    std::fs::write(workspace.file(), good).unwrap();
    let id = upload(&app, "text/plain", b"media bytes").await;
    state.save_checkpoint(&workspace.file()).unwrap();
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(workspace.file()).unwrap()).unwrap();
    let hash = manifest["data"]["media"][&id]["sha256"].as_str().unwrap();
    std::fs::write(workspace.0.join("state.json.media").join(hash), b"corrupt").unwrap();
    let (_, empty) = application(&[]);
    assert!(empty.restore_checkpoint(&workspace.file()).is_err());
    // Corrupt media cannot be silently reused by a later save of changed state.
    upload(&app, "text/plain", b"later change").await;
    assert!(state.save_checkpoint(&workspace.file()).is_err());
}

#[tokio::test]
async fn checkpoint_lease_releases_on_drop_and_deleted_media_is_collected() {
    let workspace = Workspace::new();
    let lease = palomar::persistence::Persistence::open(workspace.file()).unwrap();
    assert!(palomar::persistence::Persistence::open(workspace.file()).is_err());
    drop(lease);
    let _lease = palomar::persistence::Persistence::open(workspace.file()).unwrap();
    let (app, state) = application(&[]);
    let id = upload(&app, "text/plain", b"obsolete bytes").await;
    state.save_checkpoint(&workspace.file()).unwrap();
    assert_eq!(
        std::fs::read_dir(workspace.0.join("state.json.media"))
            .unwrap()
            .count(),
        1
    );
    call(&app, Method::DELETE, &format!("/v26.0/{id}"), None).await;
    state.save_checkpoint(&workspace.file()).unwrap();
    assert_eq!(
        std::fs::read_dir(workspace.0.join("state.json.media"))
            .unwrap()
            .count(),
        0
    );
    let (_, restored) = application(&[]);
    restored.restore_checkpoint(&workspace.file()).unwrap();
}

#[tokio::test(start_paused = true)]
async fn final_checkpoint_runs_after_stop_without_waiting_for_periodic_tick() {
    let workspace = Workspace::new();
    let lease = palomar::persistence::Persistence::open(workspace.file()).unwrap();
    let (_, state) = application(&[]);
    let stop = tokio_util::sync::CancellationToken::new();
    stop.cancel();
    lease.run(state, stop).await.unwrap();
    assert!(workspace.file().is_file());
}

#[cfg(unix)]
#[tokio::test]
async fn unchanged_state_is_not_rewritten_but_any_change_is() {
    use std::os::unix::fs::MetadataExt;
    let workspace = Workspace::new();
    let (app, state) = application(&[]);
    let inode = || std::fs::metadata(workspace.file()).unwrap().ino();
    state.save_checkpoint(&workspace.file()).unwrap();
    let first = inode();
    state.save_checkpoint(&workspace.file()).unwrap();
    assert_eq!(
        inode(),
        first,
        "an identical manifest must not be rewritten"
    );
    upload(&app, "text/plain", b"changed").await;
    state.save_checkpoint(&workspace.file()).unwrap();
    assert_ne!(inode(), first);
    std::fs::write(workspace.file(), b"{}").unwrap();
    state.save_checkpoint(&workspace.file()).unwrap();
    assert_ne!(
        std::fs::read(workspace.file()).unwrap(),
        b"{}",
        "an externally replaced manifest is written again"
    );
    std::fs::remove_file(workspace.file()).unwrap();
    state.save_checkpoint(&workspace.file()).unwrap();
    assert!(
        workspace.file().is_file(),
        "a missing manifest is written again"
    );
}

#[tokio::test(start_paused = true)]
async fn idle_worker_writes_nothing_and_a_change_is_saved_after_a_short_pause() {
    let workspace = Workspace::new();
    let lease = palomar::persistence::Persistence::open(workspace.file()).unwrap();
    let (app, state) = application(&[]);
    let stop = tokio_util::sync::CancellationToken::new();
    let worker = tokio::spawn(lease.run(state, stop.clone()));
    tokio::time::sleep(palomar::persistence::MAX_DELAY * 4).await;
    assert!(
        !workspace.file().exists(),
        "an idle emulator must not write"
    );
    upload(&app, "text/plain", b"saved soon").await;
    let started = tokio::time::Instant::now();
    while !workspace.file().is_file() {
        assert!(started.elapsed() < palomar::persistence::MAX_DELAY);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(started.elapsed() >= palomar::persistence::QUIET);
    stop.cancel();
    worker.await.unwrap().unwrap();
}

#[derive(Debug, Default)]
struct Receiver {
    posts: std::sync::Mutex<Vec<String>>,
}
impl palomar::transport::WebhookTransport for Receiver {
    fn execute(
        &self,
        request: palomar::transport::TransportRequest,
    ) -> palomar::transport::TransportFuture {
        let response = if request.method == palomar::transport::Method::Get {
            request
                .url
                .query_pairs()
                .find(|(key, _)| key == "hub.challenge")
                .unwrap()
                .1
                .as_bytes()
                .to_vec()
        } else {
            self.posts.lock().unwrap().push(request.url.to_string());
            Vec::new()
        };
        Box::pin(async move {
            Ok(palomar::transport::TransportResponse {
                status: 200,
                body: response,
            })
        })
    }
}

#[tokio::test(start_paused = true)]
async fn private_callbacks_subscriptions_and_redelivery_survive_restart_without_automatic_network_work()
 {
    let workspace = Workspace::new();
    let config = || {
        let matches = Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from(["palomar"]);
        Config::from_arg_matches(&matches).unwrap()
    };
    let receiver = Arc::new(Receiver::default());
    let state = AppState::with_services(config(), Arc::new(FixedClock), receiver.clone());
    let app = router(state.clone());
    let result = call(&app, Method::PUT, "/_palomar/webhook", Some(json!({"scope":"app","callback_url":"https://receiver.test/cb?key=private-callback-marker","verify_token":"private-verify-marker","fields":["messages"]}))).await;
    assert_eq!(result.0, StatusCode::OK, "{result:?}");
    call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"text":{"body":"Saved event"}})),
    )
    .await;
    state.save_checkpoint(&workspace.file()).unwrap();
    let other = Arc::new(Receiver::default());
    let restored = AppState::with_services(config(), Arc::new(FixedClock), other.clone());
    restored.restore_checkpoint(&workspace.file()).unwrap();
    tokio::task::yield_now().await;
    assert!(other.posts.lock().unwrap().is_empty());
    let restored_app = router(restored);
    let snapshot = call(&restored_app, Method::GET, "/_palomar/state", None)
        .await
        .1;
    assert_eq!(snapshot["data"]["subscriptions"]["subscribed"], true);
    assert!(!snapshot.to_string().contains("private-callback-marker"));
    assert!(
        !std::fs::read_to_string(workspace.file())
            .unwrap()
            .contains("private-verify-marker")
    );
    let hook = snapshot["data"]["webhooks"][0]["id"].as_str().unwrap();
    assert_eq!(
        call(
            &restored_app,
            Method::POST,
            &format!("/_palomar/webhooks/{hook}/redeliver"),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    tokio::task::yield_now().await;
    assert_eq!(
        *other.posts.lock().unwrap(),
        vec!["https://receiver.test/cb?key=private-callback-marker"]
    );
}

#[tokio::test]
async fn restoring_keeps_meta_qr_links_and_never_rewinds_a_live_allocation_counter() {
    let workspace = Workspace::new();
    let (app, state) = application(&[]);
    let qr = call(
        &app,
        Method::POST,
        &format!("{PHONE}/message_qrdls"),
        Some(json!({"prefilled_message":"Hello"})),
    )
    .await
    .1;
    state.save_checkpoint(&workspace.file()).unwrap();
    let first = call(
        &app,
        Method::POST,
        "/_palomar/phone_numbers",
        Some(json!({"display_phone_number":"15550100002","verified_name":"First"})),
    )
    .await
    .1;
    state.restore_checkpoint(&workspace.file()).unwrap();
    let second = call(
        &app,
        Method::POST,
        "/_palomar/phone_numbers",
        Some(json!({"display_phone_number":"15550100002","verified_name":"Second"})),
    )
    .await
    .1;
    assert_ne!(first["data"]["id"], second["data"]["id"]);
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let config = Config::from_arg_matches(&matches)
        .unwrap()
        .with_public_url("https://new-origin.test")
        .unwrap();
    let restored = AppState::with_clock(config, Arc::new(FixedClock));
    restored.restore_checkpoint(&workspace.file()).unwrap();
    let snapshot = call(&router(restored), Method::GET, "/_palomar/state", None)
        .await
        .1;
    let code = qr["code"].as_str().unwrap();
    let link = snapshot["data"]["qr_codes"][code]["deep_link_url"]
        .as_str()
        .unwrap();
    // Meta's click-to-chat link does not depend on the emulator's public origin.
    assert_eq!(link, format!("https://wa.me/message/{code}"));
}

#[tokio::test(start_paused = true)]
async fn checkpoint_round_trips_reaction_history_without_replaying_reactions() {
    let workspace = Workspace::new();
    let (app, state) = application(&[]);
    let id = call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"text":{"body":"React to this"}})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for emoji in ["👍🏽", "❤️", ""] {
        assert_eq!(
            call(
                &app,
                Method::POST,
                "/_palomar/sessions/15551230001/messages",
                Some(json!({"type":"reaction","reaction":{"message_id":id,"emoji":emoji}}))
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    state.save_checkpoint(&workspace.file()).unwrap();
    let (other, restored) = application(&[]);
    restored.restore_checkpoint(&workspace.file()).unwrap();
    let before = call(&app, Method::GET, "/_palomar/conversations", None)
        .await
        .1;
    let after = call(&other, Method::GET, "/_palomar/conversations", None)
        .await
        .1;
    assert_eq!(after, before);
    assert_eq!(
        after["data"][3]["rich"],
        json!({"type":"reaction","data":{"message_id":id,"emoji":""}})
    );
}

#[tokio::test(start_paused = true)]
async fn checkpoints_keep_whether_a_message_was_sent_to_a_bsuid() {
    let workspace = Workspace::new();
    let (app, state) = application(&[]);
    let user_id = "US.01002758161833993199";
    for addressing in [json!({"to":"15551230002"}), json!({"recipient":user_id})] {
        let mut body = addressing;
        body["messaging_product"] = json!("whatsapp");
        body["type"] = json!("text");
        body["text"] = json!({"body":"Saved"});
        assert_eq!(send(&app, body).await.0, StatusCode::OK);
    }
    state.save_checkpoint(&workspace.file()).unwrap();
    let (other, restored) = application(&[]);
    restored.restore_checkpoint(&workspace.file()).unwrap();
    let messages = call(&other, Method::GET, "/_palomar/conversations", None)
        .await
        .1["data"]
        .clone();
    assert!(messages[0].get("to_user_id").is_none());
    assert_eq!(messages[1]["to_user_id"], true);
    assert_eq!(messages[1]["wa_id"], "15551230001");
}

#[tokio::test]
async fn version_one_fixture_from_the_original_binary_migrates_owners_and_preserves_signed_history()
{
    let workspace = Workspace::new();
    let legacy = include_bytes!("fixtures/checkpoint-v1.json");
    std::fs::write(workspace.file(), legacy).unwrap();
    let (app, state) = application(&[]);
    state.restore_checkpoint(&workspace.file()).unwrap();
    assert_eq!(std::fs::read(workspace.file()).unwrap(), legacy);
    let snapshot = call(&app, Method::GET, "/_palomar/state", None).await.1;
    let waba = "1000000000000101";
    assert_eq!(
        snapshot["data"]["phone_numbers"]["1000000000000201"]["waba_id"],
        waba
    );
    assert_eq!(
        snapshot["data"]["phone_settings"]["1000000000000201"]["two_step_enabled"],
        true
    );
    assert!(!snapshot.to_string().contains("091827"));
    assert_eq!(snapshot["data"]["messages"][0]["waba_id"], waba);
    let original: Value = serde_json::from_slice(legacy).unwrap();
    for (i, hook) in snapshot["data"]["webhooks"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        assert_eq!(hook["waba_id"], waba);
        assert_eq!(hook["body"], original["data"]["webhooks"][i]["body"]);
        assert_eq!(hook["headers"], original["data"]["webhooks"][i]["headers"]);
    }
    assert!(
        snapshot["data"]["templates"]
            .as_object()
            .unwrap()
            .values()
            .all(|template| template["waba_id"] == waba)
    );
    assert!(std::fs::read_dir(&workspace.0).unwrap().any(|file| {
        file.unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".bak")
    }));
    state.save_checkpoint(&workspace.file()).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&std::fs::read(workspace.file()).unwrap()).unwrap()["version"],
        2
    );
    let (_, other) = application(&[]);
    other.restore_checkpoint(&workspace.file()).unwrap();
}

#[tokio::test]
async fn ambiguous_legacy_ownership_is_rejected_before_live_mutation_or_backup_creation() {
    let workspace = Workspace::new();
    let (app, state) = application(&[]);
    let before = call(&app, Method::GET, "/_palomar/state", None).await.1;
    for kind in ["owner", "phone", "envelope"] {
        let mut legacy: Value =
            serde_json::from_slice(include_bytes!("fixtures/checkpoint-v1.json")).unwrap();
        match kind {
            "owner" => {
                legacy["data"]["phone_numbers"]["1000000000000201"]["waba_id"] = json!("other");
            }
            "phone" => legacy["data"]["messages"][0]["phone_number_id"] = json!("missing"),
            _ => {
                let mut body: Value =
                    serde_json::from_str(legacy["data"]["webhooks"][0]["body"].as_str().unwrap())
                        .unwrap();
                body["entry"][0]["id"] = json!("other");
                legacy["data"]["webhooks"][0]["body"] = json!(body.to_string());
            }
        }
        std::fs::write(workspace.file(), legacy.to_string()).unwrap();
        assert!(state.restore_checkpoint(&workspace.file()).is_err());
        assert_eq!(
            call(&app, Method::GET, "/_palomar/state", None).await.1,
            before
        );
    }
    assert!(!std::fs::read_dir(&workspace.0).unwrap().any(|file| {
        file.unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".bak")
    }));
}

#[tokio::test(start_paused = true)]
#[allow(
    clippy::too_many_lines,
    reason = "Keep the complete two-account restart and redelivery contract together."
)]
async fn multiple_account_owners_callbacks_and_historical_bytes_survive_restart() {
    let workspace = Workspace::new();
    let services = |receiver: Arc<Receiver>| {
        let matches = Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from(["palomar"]);
        AppState::with_services(
            Config::from_arg_matches(&matches).unwrap(),
            Arc::new(FixedClock),
            receiver,
        )
    };
    let receiver = Arc::new(Receiver::default());
    let state = services(receiver);
    let app = router(state.clone());
    let business = call(
        &app,
        Method::POST,
        "/_palomar/businesses",
        Some(json!({"name":"Second business"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let b = call(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Second account","business_id":business})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let phone = call(
        &app,
        Method::POST,
        "/_palomar/phone_numbers",
        Some(json!({"waba_id":b,"display_phone_number":"15550100002","verified_name":"Second"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v26.0/{phone}/register"),
            Some(json!({"messaging_product":"whatsapp","pin":"123456"}))
        )
        .await
        .0,
        StatusCode::OK
    );
    for (waba, name) in [("1000000000000101", "Original"), (b.as_str(), "Second")] {
        assert_eq!(call(&app, Method::POST, &format!("/v26.0/{waba}/message_templates"), Some(json!({"name":"same_name","language":"en_US","category":"UTILITY","components":[{"type":"BODY","text":name}]}))).await.0, StatusCode::OK);
    }
    for (scope, waba, url) in [
        (
            "app",
            "1000000000000101",
            "https://original.test/cb?key=alpha",
        ),
        ("waba", b.as_str(), "https://second.test/cb?key=beta"),
    ] {
        assert_eq!(call(&app, Method::PUT, "/_palomar/webhook", Some(json!({"scope":scope,"waba_id":waba,"callback_url":url,"verify_token":"fixture","fields":["messages"]}))).await.0, StatusCode::OK);
    }
    for id in ["1000000000000201", phone.as_str()] {
        assert_eq!(
            call(
                &app,
                Method::POST,
                "/_palomar/sessions/15551230001/messages",
                Some(json!({"phone_number_id":id,"text":{"body":"Preserve signed history"}}))
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    tokio::task::yield_now().await;
    let before = call(&app, Method::GET, "/_palomar/state", None).await.1;
    state.save_checkpoint(&workspace.file()).unwrap();
    let receiver = Arc::new(Receiver::default());
    let restored = services(receiver.clone());
    let other = router(restored.clone());
    restored.restore_checkpoint(&workspace.file()).unwrap();
    let after = call(&other, Method::GET, "/_palomar/state", None).await.1;
    for field in [
        "businesses",
        "wabas",
        "catalogs",
        "phone_numbers",
        "messages",
        "webhooks",
    ] {
        assert_eq!(after["data"][field], before["data"][field], "{field}");
    }
    assert_eq!(after["data"]["phone_numbers"][&phone]["waba_id"], b);
    assert_eq!(after["data"]["wabas"][&b]["business_id"], business);
    assert_eq!(
        call(
            &other,
            Method::GET,
            &format!("/v26.0/{b}/message_templates"),
            None
        )
        .await
        .1["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        call(
            &other,
            Method::GET,
            "/v26.0/1000000000000101/message_templates",
            None
        )
        .await
        .1["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(receiver.posts.lock().unwrap().is_empty());
    for hook in after["data"]["webhooks"].as_array().unwrap() {
        let id = hook["id"].as_str().unwrap();
        assert_eq!(
            call(
                &other,
                Method::POST,
                &format!("/_palomar/webhooks/{id}/redeliver"),
                None
            )
            .await
            .0,
            StatusCode::OK
        );
        tokio::task::yield_now().await;
    }
    let posts = receiver.posts.lock().unwrap().clone();
    assert_eq!(
        posts,
        [
            "https://original.test/cb?key=alpha",
            "https://second.test/cb?key=beta"
        ]
    );
    let after = call(&other, Method::GET, "/_palomar/state", None).await.1;
    let saved = std::fs::read(workspace.file()).unwrap();
    let mut forged: Value = serde_json::from_slice(&saved).unwrap();
    let mut body: Value =
        serde_json::from_str(forged["data"]["webhooks"][0]["body"].as_str().unwrap()).unwrap();
    body["entry"][0]["changes"][0]["value"]["metadata"]["phone_number_id"] = json!(phone);
    forged["data"]["webhooks"][0]["body"] = json!(body.to_string());
    std::fs::write(workspace.file(), forged.to_string()).unwrap();
    assert!(restored.restore_checkpoint(&workspace.file()).is_err());
    assert_eq!(
        call(&other, Method::GET, "/_palomar/state", None).await.1,
        after
    );
    std::fs::write(workspace.file(), saved).unwrap();
    // Malformed version-2 ownership must leave the already restored instance intact.
    let mut manifest: Value =
        serde_json::from_slice(&std::fs::read(workspace.file()).unwrap()).unwrap();
    manifest["data"]["phone_numbers"][&phone]["waba_id"] = json!("missing");
    std::fs::write(workspace.file(), manifest.to_string()).unwrap();
    assert!(restored.restore_checkpoint(&workspace.file()).is_err());
    assert_eq!(
        call(&other, Method::GET, "/_palomar/state", None).await.1,
        after
    );
}

#[tokio::test(start_paused = true)]
async fn restore_checks_present_content_references_but_preserves_deleted_history() {
    let workspace = Workspace::new();
    let (app, state) = application(&["--sent-delay-ms", "60000"]);
    let (file, template, waba, phone, other) = prepare_reference_checkpoint(&app).await;
    state.save_checkpoint(&workspace.file()).unwrap();
    let good: Value = serde_json::from_slice(&std::fs::read(workspace.file()).unwrap()).unwrap();
    for mutation in 0..3 {
        let mut forged = good.clone();
        match mutation {
            0 => forged["data"]["messages"][2]["reply_to"] = json!(other),
            1 => forged["data"]["media"][&file]["phone_number_id"] = json!(phone),
            _ => forged["data"]["templates"][&template]["waba_id"] = json!(waba),
        }
        std::fs::write(workspace.file(), forged.to_string()).unwrap();
        let (_, restored) = application(&[]);
        assert!(
            restored.restore_checkpoint(&workspace.file()).is_err(),
            "mutation {mutation}"
        );
    }
    let mut frozen = good;
    frozen["data"]["messages"].as_array_mut().unwrap().remove(0);
    frozen["data"]["media"]
        .as_object_mut()
        .unwrap()
        .remove(&file);
    frozen["data"]["templates"]
        .as_object_mut()
        .unwrap()
        .remove(&template);
    frozen["data"]["sessions"]
        .as_object_mut()
        .unwrap()
        .remove("15551230001");
    frozen["windows"]
        .as_array_mut()
        .unwrap()
        .retain(|window| window[1] != "15551230001");
    std::fs::write(workspace.file(), frozen.to_string()).unwrap();
    let (_, restored) = application(&[]);
    restored.restore_checkpoint(&workspace.file()).unwrap();
}

async fn prepare_reference_checkpoint(app: &Router) -> (String, String, String, String, String) {
    let inbound = "/_palomar/sessions/15551230001/messages";
    let parent = call(
        app,
        Method::POST,
        inbound,
        Some(json!({"text":{"body":"Parent"}})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let other = call(
        app,
        Method::POST,
        "/_palomar/sessions/15551230002/messages",
        Some(json!({"text":{"body":"Other conversation"}})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        call(
            app,
            Method::POST,
            inbound,
            Some(json!({"text":{"body":"Reply"},"context":{"message_id":parent}}))
        )
        .await
        .0,
        StatusCode::OK
    );
    let file = upload(app, "text/plain", b"reference bytes").await;
    assert_eq!(
        call(
            app,
            Method::POST,
            inbound,
            Some(json!({"type":"document","document":{"id":file}}))
        )
        .await
        .0,
        StatusCode::OK
    );
    let template = call(app, Method::POST, "/v26.0/1000000000000101/message_templates", Some(json!({"name":"reference_template","language":"en_US","category":"UTILITY","components":[{"type":"BODY","text":"Frozen"}]}))).await.1["id"].as_str().unwrap().to_owned();
    assert_eq!(
        call(
            app,
            Method::POST,
            &format!("/_palomar/templates/{template}/review"),
            Some(json!({"status":"APPROVED"}))
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(send(app, json!({"messaging_product":"whatsapp","to":"15551230001","type":"template","template":{"name":"reference_template","language":{"code":"en_US"}}})).await.0, StatusCode::OK);
    let waba = call(
        app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Other owner","business_id":"1000000000000000"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let phone = call(
        app,
        Method::POST,
        "/_palomar/phone_numbers",
        Some(json!({"waba_id":waba,"display_phone_number":"15550100009","verified_name":"Other"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    (file, template, waba, phone, other)
}

/// Observe completed failure logs so filesystem recovery happens after a failed
/// attempt, rather than racing the blocking checkpoint writer.
struct CheckpointFailureLog {
    message: String,
    failures: tokio::sync::mpsc::Sender<tokio::time::Instant>,
}
impl std::io::Write for CheckpointFailureLog {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.message.push_str(&String::from_utf8_lossy(bytes));
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl Drop for CheckpointFailureLog {
    fn drop(&mut self) {
        if self.message.contains("checkpoint failed") {
            let _ = self.failures.try_send(tokio::time::Instant::now());
        }
    }
}
fn checkpoint_failures() -> (
    tracing::Dispatch,
    tokio::sync::mpsc::Receiver<tokio::time::Instant>,
) {
    let (sender, receiver) = tokio::sync::mpsc::channel(8);
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_writer(move || CheckpointFailureLog {
            message: String::new(),
            failures: sender.clone(),
        })
        .finish();
    (tracing::Dispatch::new(subscriber), receiver)
}

async fn next_checkpoint_failure(
    failures: &mut tokio::sync::mpsc::Receiver<tokio::time::Instant>,
) -> tokio::time::Instant {
    tokio::time::timeout(palomar::persistence::MAX_DELAY * 2, failures.recv())
        .await
        .expect("checkpoint failure or retry did not arrive")
        .expect("checkpoint failure observer closed")
}

#[tokio::test(start_paused = true)]
async fn failed_autosaves_retry_with_capped_backoff_and_recover_without_new_changes() {
    let (dispatch, mut failures) = checkpoint_failures();
    let _guard = tracing::dispatcher::set_default(&dispatch);
    let workspace = Workspace::new();
    let lease = palomar::persistence::Persistence::open(workspace.file()).unwrap();
    let root = workspace.0.join("state.json.media");
    std::fs::write(&root, b"temporary obstruction").unwrap();
    let (app, state) = application(&[]);
    let stop = tokio_util::sync::CancellationToken::new();
    let worker = tokio::spawn(lease.run(state, stop.clone()));
    assert_eq!(
        call(
            &app,
            Method::PATCH,
            "/_palomar/sessions/15551230001",
            Some(json!({"name":"Saved after recovery"}))
        )
        .await
        .0,
        StatusCode::OK
    );
    let mut previous = next_checkpoint_failure(&mut failures).await;
    for delay in [500, 1000, 2000, 4000, 5000, 5000] {
        let next = next_checkpoint_failure(&mut failures).await;
        assert_eq!(next - previous, std::time::Duration::from_millis(delay));
        previous = next;
    }
    std::fs::remove_file(root).unwrap();
    let started = tokio::time::Instant::now();
    while !workspace.file().is_file() {
        assert!(started.elapsed() <= palomar::persistence::MAX_DELAY * 2);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let saved: Value = serde_json::from_slice(&std::fs::read(workspace.file()).unwrap()).unwrap();
    assert_eq!(
        saved["data"]["sessions"]["15551230001"]["name"],
        "Saved after recovery"
    );
    stop.cancel();
    worker.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn shutdown_bypasses_autosave_retry_backoff() {
    let (dispatch, mut failures) = checkpoint_failures();
    let _guard = tracing::dispatcher::set_default(&dispatch);
    let workspace = Workspace::new();
    let lease = palomar::persistence::Persistence::open(workspace.file()).unwrap();
    let root = workspace.0.join("state.json.media");
    std::fs::write(&root, b"temporary obstruction").unwrap();
    let (app, state) = application(&[]);
    let stop = tokio_util::sync::CancellationToken::new();
    let worker = tokio::spawn(lease.run(state, stop.clone()));
    call(
        &app,
        Method::PATCH,
        "/_palomar/sessions/15551230001",
        Some(json!({"name":"Final save"})),
    )
    .await;
    next_checkpoint_failure(&mut failures).await;
    std::fs::remove_file(root).unwrap();
    let stopped_at = tokio::time::Instant::now();
    stop.cancel();
    worker.await.unwrap().unwrap();
    assert_eq!(tokio::time::Instant::now(), stopped_at);
    assert!(workspace.file().is_file());
}

#[tokio::test]
async fn upload_handles_survive_restart_but_open_sessions_do_not() {
    let workspace = Workspace::new();
    let (app, state) = application(&[]);
    let png = b"\x89PNG\r\n\x1a\nheader";
    let mut sessions = Vec::new();
    for _ in 0..2 {
        let query = format!(
            "/v26.0/1000000000000001/uploads?file_name=a.png&file_length={}&file_type=image/png",
            png.len()
        );
        let (status, created) = call(&app, Method::POST, &query, None).await;
        assert_eq!(status, StatusCode::OK, "{created}");
        sessions.push(created["id"].as_str().unwrap().to_owned());
    }
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("/v26.0/{}", sessions[0]))
        .header("authorization", "OAuth EMULATOR_TOKEN")
        .header("file_offset", "0")
        .body(Body::from(png.to_vec()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let done: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let handle = done["h"].as_str().unwrap();
    state.save_checkpoint(&workspace.file()).unwrap();
    let (other, restored) = application(&[]);
    restored.restore_checkpoint(&workspace.file()).unwrap();
    let data = call(&other, Method::GET, "/_palomar/state", None).await.1["data"].clone();
    assert_eq!(data["uploads"][handle]["file_name"], "a.png");
    assert_eq!(
        call(
            &other,
            Method::GET,
            &format!("/v26.0/{}", sessions[1]),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn checkpoints_restore_hundreds_of_accounts_numbers_and_users() {
    let workspace = Workspace::new();
    let (app, state) = application(&[]);
    for n in 0..200 {
        let business = call(
            &app,
            Method::POST,
            "/_palomar/businesses",
            Some(json!({"name":format!("Business {n}")})),
        )
        .await;
        assert_eq!(business.0, StatusCode::OK);
        let waba = call(
            &app,
            Method::POST,
            "/_palomar/wabas",
            Some(json!({"name":format!("WABA {n}"),"business_id":business.1["data"]["id"]})),
        )
        .await;
        assert_eq!(waba.0, StatusCode::OK);
        let phone = call(
            &app,
            Method::POST,
            "/_palomar/phone_numbers",
            Some(json!({"waba_id":waba.1["data"]["id"],"display_phone_number":format!("1555777{n:04}"),"verified_name":"Seeded"})),
        )
        .await;
        assert_eq!(phone.0, StatusCode::OK);
        let user = call(
            &app,
            Method::POST,
            "/_palomar/sessions",
            Some(json!({"wa_id":format!("1555666{n:04}"),"name":format!("User {n}")})),
        )
        .await;
        assert_eq!(user.0, StatusCode::OK);
    }
    state.save_checkpoint(&workspace.file()).unwrap();
    let (restored_app, restored) = application(&[]);
    restored.restore_checkpoint(&workspace.file()).unwrap();
    let snapshot = call(&restored_app, Method::GET, "/_palomar/state", None)
        .await
        .1;
    let data = &snapshot["data"];
    assert_eq!(data["businesses"].as_object().unwrap().len(), 201);
    assert_eq!(data["wabas"].as_object().unwrap().len(), 201);
    assert_eq!(data["phone_numbers"].as_object().unwrap().len(), 201);
    assert_eq!(data["sessions"].as_object().unwrap().len(), 202);
}

#[tokio::test]
async fn conversational_automation_survives_restart() {
    let workspace = Workspace::new();
    let (app, state) = application(&[]);
    let automation = json!({
        "enable_welcome_message": true,
        "prompts": ["Plan a trip"],
        "commands": [{"command_name": "hotel", "command_description": "Book hotel"}]
    });
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("{PHONE}/conversational_automation"),
            Some(automation.clone()),
        )
        .await
        .0,
        StatusCode::OK
    );
    state.save_checkpoint(&workspace.file()).unwrap();
    let (restored_app, restored) = application(&[]);
    restored.restore_checkpoint(&workspace.file()).unwrap();
    let read = call(
        &restored_app,
        Method::GET,
        &format!("{PHONE}?fields=conversational_automation"),
        None,
    )
    .await
    .1;
    assert_eq!(read["conversational_automation"], automation);
}

#[tokio::test]
async fn flow_preview_credentials_persist_privately_and_invalid_restores_are_atomic() {
    let workspace = Workspace::new();
    let (app, state) = application(&[]);
    let created = call(
        &app,
        Method::POST,
        "/v26.0/1000000000000101/flows",
        Some(json!({"name":"Preview", "categories":["SURVEY"]})),
    )
    .await;
    assert_eq!(created.0, StatusCode::OK);
    let id = created.1["id"].as_str().unwrap();
    let preview = call(
        &app,
        Method::GET,
        &format!("/v26.0/{id}?fields=preview"),
        None,
    )
    .await
    .1["preview"]
        .clone();
    let url = reqwest::Url::parse(preview["preview_url"].as_str().unwrap()).unwrap();
    let token = url
        .query_pairs()
        .find(|(key, _)| key == "token")
        .unwrap()
        .1
        .into_owned();
    let snapshot = call(&app, Method::GET, "/_palomar/state", None).await.1;
    assert!(!snapshot.to_string().contains(&token));
    state.save_checkpoint(&workspace.file()).unwrap();
    let (restored_app, restored) = application(&[]);
    restored.restore_checkpoint(&workspace.file()).unwrap();
    assert_eq!(
        call(
            &restored_app,
            Method::GET,
            &format!("/v26.0/{id}?fields=preview"),
            None
        )
        .await
        .1["preview"],
        preview
    );
    assert_eq!(
        call(
            &restored_app,
            Method::GET,
            &format!("/_palomar/flows/{id}/preview?token={token}"),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    let valid: Value = serde_json::from_slice(&std::fs::read(workspace.file()).unwrap()).unwrap();
    for (key, value) in [
        ("token", json!("invalid")),
        ("expires_at", json!(253_402_300_800_u64)),
    ] {
        let mut invalid = valid.clone();
        invalid["flow_previews"][id][key] = value;
        std::fs::write(workspace.file(), invalid.to_string()).unwrap();
        assert!(restored.restore_checkpoint(&workspace.file()).is_err());
        assert_eq!(
            call(
                &restored_app,
                Method::GET,
                &format!("/v26.0/{id}?fields=preview"),
                None
            )
            .await
            .1["preview"],
            preview
        );
    }
}

#[derive(Debug)]
struct MediaClock(std::sync::atomic::AtomicU64);
impl Clock for MediaClock {
    fn now_seconds(&self) -> u64 {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[tokio::test]
async fn media_expiry_survives_restore_and_legacy_records_derive_a_deadline() {
    use std::sync::atomic::{AtomicU64, Ordering};
    let workspace = Workspace::new();
    let (app, state) = application(&[]);
    let api = upload(&app, "text/plain", b"API file").await;
    let form = "--user\r\nContent-Disposition: form-data; name=\"file\"; filename=\"user.txt\"\r\nContent-Type: text/plain\r\n\r\nUser file\r\n--user--\r\n";
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .header("host", "localhost:4590")
                .header("content-type", "multipart/form-data; boundary=user")
                .uri("/_palomar/media?phone_number_id=1000000000000201")
                .body(Body::from(form))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let user: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let user = user["id"].as_str().unwrap();
    state.save_checkpoint(&workspace.file()).unwrap();
    let valid: Value = serde_json::from_slice(&std::fs::read(workspace.file()).unwrap()).unwrap();
    let start = 1_700_000_000;
    assert_eq!(
        valid["data"]["media"][&api]["expires_at"],
        start + 30 * 86_400
    );
    assert_eq!(
        valid["data"]["media"][user]["expires_at"],
        start + 7 * 86_400
    );
    let time = Arc::new(MediaClock(AtomicU64::new(start + 7 * 86_400 - 1)));
    let args = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let restored = AppState::with_clock(Config::from_arg_matches(&args).unwrap(), time.clone());
    restored.restore_checkpoint(&workspace.file()).unwrap();
    let restored_app = router(restored.clone());
    assert_eq!(
        call(&restored_app, Method::GET, &format!("/v26.0/{user}"), None)
            .await
            .0,
        StatusCode::OK
    );
    time.0.store(start + 7 * 86_400, Ordering::SeqCst);
    assert_eq!(
        call(&restored_app, Method::GET, &format!("/v26.0/{user}"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&restored_app, Method::GET, &format!("/v26.0/{api}"), None)
            .await
            .0,
        StatusCode::OK
    );
    let mut invalid = valid.clone();
    invalid["data"]["media"][&api]["expires_at"] = json!(start + 31 * 86_400);
    std::fs::write(workspace.file(), invalid.to_string()).unwrap();
    assert!(restored.restore_checkpoint(&workspace.file()).is_err());
    // Legacy snapshots have no source/deadline; preserve readability with the API lifetime.
    let mut legacy = valid;
    for media in legacy["data"]["media"]
        .as_object_mut()
        .unwrap()
        .values_mut()
    {
        media.as_object_mut().unwrap().remove("expires_at");
    }
    std::fs::write(workspace.file(), legacy.to_string()).unwrap();
    restored.restore_checkpoint(&workspace.file()).unwrap();
    assert_eq!(
        call(&restored_app, Method::GET, &format!("/v26.0/{user}"), None)
            .await
            .0,
        StatusCode::OK
    );
    time.0.store(start + 30 * 86_400, Ordering::SeqCst);
    assert_eq!(
        call(&restored_app, Method::GET, &format!("/v26.0/{api}"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(start_paused = true)]
async fn portfolio_delivery_observations_survive_checkpoint_and_old_files_start_incomplete() {
    let workspace = Workspace::new();
    let (app, state) = application(&["--sent-delay-ms", "0", "--delivered-delay-ms", "0"]);
    let usage = |app: Router| async move {
        call(&app, Method::GET, "/_palomar/portfolio-usage", None)
            .await
            .1
    };
    assert_eq!(
        usage(app.clone()).await["owners"][0]["observed_unique_recipients"],
        0
    );
    for _ in 0..2 {
        assert_eq!(send(&app, json!({"messaging_product":"whatsapp", "to":"15551230001", "text":{"body":"observed"}})).await.0, StatusCode::OK);
        for _ in 0..5 {
            tokio::task::yield_now().await;
            tokio::time::advance(std::time::Duration::from_millis(1)).await;
        }
    }
    let before = usage(app.clone()).await;
    assert_eq!(before["owners"][0]["observed_unique_recipients"], 1);
    assert_eq!(before["owners"][0]["complete_local_window"], false);
    state.save_checkpoint(&workspace.file()).unwrap();
    let original = std::fs::read(workspace.file()).unwrap();
    let (other, restored) = application(&[]);
    restored.restore_checkpoint(&workspace.file()).unwrap();
    let mut expected = before.clone();
    expected["last_observation_gap_at"] = json!(1_700_000_000_u64);
    assert_eq!(usage(other.clone()).await, expected);
    let mut manifest: Value = serde_json::from_slice(&original).unwrap();
    manifest["portfolio_usage"]["ledger"]["portfolios"][0]["id"] = json!("foreign-owner");
    std::fs::write(workspace.file(), serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert!(restored.restore_checkpoint(&workspace.file()).is_err());
    assert_eq!(usage(other.clone()).await, expected);
    manifest = serde_json::from_slice(&original).unwrap();
    manifest.as_object_mut().unwrap().remove("portfolio_usage");
    std::fs::write(workspace.file(), serde_json::to_vec(&manifest).unwrap()).unwrap();
    restored.restore_checkpoint(&workspace.file()).unwrap();
    let legacy = usage(other.clone()).await;
    assert_eq!(legacy["owners"][0]["observed_unique_recipients"], 0);
    assert_eq!(legacy["owners"][0]["complete_local_window"], false);
    call(&app, Method::POST, "/_palomar/reset", Some(json!({}))).await;
    assert_eq!(
        usage(app).await["owners"][0]["observed_unique_recipients"],
        0
    );
    state.shutdown();
    restored.shutdown();
    state.wait_for_shutdown().await;
    restored.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn service_observations_persist_without_inventing_legacy_history_or_billing() {
    let workspace = Workspace::new();
    let (app, state) = application(&["--sent-delay-ms", "0", "--delivered-delay-ms", "0"]);
    let usage = |app: Router| async move {
        call(&app, Method::GET, "/_palomar/service-usage", None)
            .await
            .1
    };
    let unknown = usage(app.clone()).await;
    assert!(unknown["phones"][0]["month"].is_null());
    assert!(unknown["phones"][0]["observed_non_template_deliveries"].is_null());
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/v26.0/1000000000000101",
            Some(json!({"timezone_id":"474"}))
        )
        .await
        .0,
        StatusCode::OK
    );
    for _ in 0..2 {
        assert_eq!(send(&app, json!({"messaging_product":"whatsapp", "to":"15551230001", "text":{"body":"observed"}})).await.0, StatusCode::OK);
        for _ in 0..5 {
            tokio::task::yield_now().await;
            tokio::time::advance(std::time::Duration::from_millis(1)).await;
        }
    }
    let before = usage(app.clone()).await;
    assert_eq!(before["phones"][0]["observed_non_template_deliveries"], 2);
    assert_eq!(before["phones"][0]["complete_local_month"], false);
    state.save_checkpoint(&workspace.file()).unwrap();
    let original = std::fs::read(workspace.file()).unwrap();
    let (other, restored) = application(&[]);
    restored.restore_checkpoint(&workspace.file()).unwrap();
    assert_eq!(usage(other.clone()).await, before);
    let mut manifest: Value = serde_json::from_slice(&original).unwrap();
    let entry = manifest["service_usage"]["phones"]["1000000000000201"].clone();
    manifest["service_usage"]["phones"]["foreign-phone"] = entry;
    std::fs::write(workspace.file(), serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert!(restored.restore_checkpoint(&workspace.file()).is_err());
    assert_eq!(usage(other.clone()).await, before);
    manifest = serde_json::from_slice(&original).unwrap();
    manifest.as_object_mut().unwrap().remove("service_usage");
    std::fs::write(workspace.file(), serde_json::to_vec(&manifest).unwrap()).unwrap();
    restored.restore_checkpoint(&workspace.file()).unwrap();
    let legacy = usage(other.clone()).await;
    assert!(legacy["phones"][0]["observed_non_template_deliveries"].is_null());
    assert_eq!(legacy["phones"][0]["complete_local_month"], false);
    call(&app, Method::POST, "/_palomar/reset", Some(json!({}))).await;
    assert!(usage(app).await["phones"][0]["observed_non_template_deliveries"].is_null());
    state.shutdown();
    restored.shutdown();
    state.wait_for_shutdown().await;
    restored.wait_for_shutdown().await;
}
