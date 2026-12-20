//! Local observed status histories preserve time, ownership, recovery and retention.
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tower::ServiceExt;
const START: u64 = 1_700_000_000;
const SEND: &str = "/v26.0/1000000000000201/messages";
#[derive(Debug)]
struct TestClock(AtomicU64);
impl Clock for TestClock {
    fn now_seconds(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}
fn application() -> (Router, AppState, Arc<TestClock>) {
    let matches = Config::command()
        .mut_args(|a| a.env(None::<&str>))
        .get_matches_from([
            "palomar",
            "--sent-delay-ms",
            "100",
            "--delivered-delay-ms",
            "100",
            "--no-auto-review-templates",
        ]);
    let clock = Arc::new(TestClock(AtomicU64::new(START)));
    let state = AppState::with_clock(Config::from_arg_matches(&matches).unwrap(), clock.clone());
    (router(state.clone()), state, clock)
}
async fn call(app: &Router, method: Method, path: &str, body: Option<Value>) -> Value {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("host", "localhost:4590")
                .header("authorization", "Bearer EMULATOR_TOKEN")
                .header("content-type", "application/json")
                .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(status, StatusCode::OK, "{path}: {body}");
    body
}
async fn advance(clock: &TestClock, at: u64) {
    clock.0.store(at, Ordering::Relaxed);
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(100)).await;
    for _ in 0..3 {
        tokio::task::yield_now().await;
    }
}
async fn sent(app: &Router, body: Value) -> String {
    call(app, Method::POST, SEND, Some(body)).await["messages"][0]["id"]
        .as_str()
        .unwrap()
        .into()
}
fn text() -> Value {
    json!({"messaging_product":"whatsapp","to":"15551230001","type":"text","text":{"body":"Hello"}})
}
async fn stored(app: &Router, id: &str) -> Value {
    call(app, Method::GET, "/_palomar/conversations", None).await["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == id)
        .unwrap()
        .clone()
}
async fn hooks(app: &Router) -> Vec<Value> {
    call(app, Method::GET, "/_palomar/webhooks", None).await["data"]
        .as_array()
        .unwrap()
        .clone()
}
struct Workspace(std::path::PathBuf);
impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "palomar-journal-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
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
async fn actual_transition_times_match_status_webhooks_and_repeated_reads_add_nothing() {
    let (app, _, clock) = application();
    let id = sent(&app, text()).await;
    advance(&clock, START + 5).await;
    assert_eq!(stored(&app, &id).await["status"], "sent");
    advance(&clock, START + 9).await;
    assert_eq!(stored(&app, &id).await["status"], "delivered");
    clock.0.store(START + 12, Ordering::Relaxed);
    call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/read",
        None,
    )
    .await;
    let before = stored(&app, &id).await;
    assert_eq!(
        before["status_journal"],
        json!({"complete":true,"entries":[
  {"status":"accepted","timestamp":START,"origin":"transition"},
  {"status":"sent","timestamp":START+5,"origin":"transition"},
  {"status":"delivered","timestamp":START+9,"origin":"transition"},
  {"status":"read","timestamp":START+12,"origin":"transition"}]})
    );
    call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/read",
        None,
    )
    .await;
    assert_eq!(
        stored(&app, &id).await["status_journal"],
        before["status_journal"]
    );
    let values = hooks(&app)
        .await
        .into_iter()
        .map(|hook| serde_json::from_str::<Value>(hook["body"].as_str().unwrap()).unwrap())
        .collect::<Vec<_>>();
    let statuses = values
        .iter()
        .filter_map(|value| value["entry"][0]["changes"][0]["value"]["statuses"][0].as_object())
        .collect::<Vec<_>>();
    assert_eq!(
        statuses
            .iter()
            .map(|status| status["timestamp"]
                .as_str()
                .unwrap()
                .parse::<u64>()
                .unwrap())
            .collect::<Vec<_>>(),
        [START + 5, START + 9, START + 12]
    );
}
#[tokio::test(start_paused = true)]
async fn inbound_reads_use_observation_time_without_rewriting_reported_message_time() {
    let (app, _, clock) = application();
    let response = call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"type":"text","text":{"body":"Earlier"},"timestamp":START-20})),
    )
    .await;
    let id = response["data"]["id"].as_str().unwrap();
    let message = stored(&app, id).await;
    assert_eq!(message["timestamp"], (START - 20).to_string());
    assert_eq!(message["status_journal"]["entries"][0]["timestamp"], START);
    clock.0.store(START + 7, Ordering::Relaxed);
    call(
        &app,
        Method::POST,
        SEND,
        Some(json!({"messaging_product":"whatsapp","status":"read","message_id":id})),
    )
    .await;
    let journal = stored(&app, id).await["status_journal"].clone();
    assert_eq!(
        journal["entries"][1],
        json!({"status":"read","timestamp":START+7,"origin":"transition"})
    );
    assert_eq!(journal["entries"].as_array().unwrap().len(), 2);
}
#[tokio::test(start_paused = true)]
async fn failures_record_their_code_and_restart_records_local_recovery_once() {
    let (app, state, clock) = application();
    call(
        &app,
        Method::POST,
        "/_palomar/faults",
        Some(json!({"code":131_047,"mode":"async","count":1})),
    )
    .await;
    let failed = sent(&app, text()).await;
    advance(&clock, START + 1).await;
    assert_eq!(
        stored(&app, &failed).await["status_journal"]["entries"][1],
        json!({"status":"failed","timestamp":START+1,"origin":"transition","error_code":131_047})
    );
    let pending = sent(&app, text()).await;
    let workspace = Workspace::new();
    state.save_checkpoint(&workspace.file()).unwrap();
    let before = hooks(&app).await;
    let (restored_app, restored, restore_clock) = application();
    restore_clock.0.store(START + 20, Ordering::Relaxed);
    restored.restore_checkpoint(&workspace.file()).unwrap();
    let message = stored(&restored_app, &pending).await;
    assert_eq!(
        message["status_journal"]["entries"][1],
        json!({"status":"failed","timestamp":START+20,"origin":"recovery","error_code":131_000})
    );
    assert_eq!(hooks(&restored_app).await.len(), before.len());
    restored.save_checkpoint(&workspace.file()).unwrap();
    restored.restore_checkpoint(&workspace.file()).unwrap();
    assert_eq!(
        stored(&restored_app, &pending).await["status_journal"],
        message["status_journal"]
    );
}
#[tokio::test(start_paused = true)]
async fn legacy_messages_get_partial_journals_only_when_a_new_transition_occurs() {
    let (app, state, clock) = application();
    let id = sent(&app, text()).await;
    advance(&clock, START + 1).await;
    advance(&clock, START + 2).await;
    let workspace = Workspace::new();
    state.save_checkpoint(&workspace.file()).unwrap();
    let mut checkpoint: Value =
        serde_json::from_slice(&std::fs::read(workspace.file()).unwrap()).unwrap();
    for message in checkpoint["data"]["messages"].as_array_mut().unwrap() {
        message.as_object_mut().unwrap().remove("status_journal");
    }
    std::fs::write(workspace.file(), serde_json::to_vec(&checkpoint).unwrap()).unwrap();
    let (restored_app, restored, clock) = application();
    // Restored time must not precede the checkpoint's actual delivery observations.
    clock.0.store(START + 2, Ordering::Relaxed);
    restored.restore_checkpoint(&workspace.file()).unwrap();
    assert!(
        stored(&restored_app, &id)
            .await
            .get("status_journal")
            .is_none()
    );
    clock.0.store(START + 30, Ordering::Relaxed);
    call(
        &restored_app,
        Method::POST,
        "/_palomar/sessions/15551230001/read",
        None,
    )
    .await;
    assert_eq!(
        stored(&restored_app, &id).await["status_journal"],
        json!({"complete":false,"entries":[{"status":"read","timestamp":START+30,"origin":"transition"}]})
    );
}
#[tokio::test(start_paused = true)]
async fn invalid_checkpoint_histories_do_not_replace_live_state() {
    let (app, state, _) = application();
    let id = sent(&app, text()).await;
    let workspace = Workspace::new();
    state.save_checkpoint(&workspace.file()).unwrap();
    let base: Value = serde_json::from_slice(&std::fs::read(workspace.file()).unwrap()).unwrap();
    for journal in [
        json!({"complete":true,"entries":[]}),
        json!({"complete":true,"entries":[{"status":"read","timestamp":START,"origin":"transition"}]}),
        json!({"complete":true,"entries":[{"status":"accepted","timestamp":START,"origin":"recovery"}]}),
        json!({"complete":true,"entries":vec![json!({"status":"accepted","timestamp":START,"origin":"transition"});6]}),
    ] {
        let mut corrupt = base.clone();
        corrupt["data"]["messages"][0]["status_journal"] = journal;
        std::fs::write(workspace.file(), serde_json::to_vec(&corrupt).unwrap()).unwrap();
        assert!(state.restore_checkpoint(&workspace.file()).is_err());
        assert_eq!(stored(&app, &id).await["status"], "accepted");
    }
}
#[tokio::test(start_paused = true)]
async fn journal_retention_follows_messages_and_reset_removes_them() {
    let (app, _, _) = application();
    let mut first = String::new();
    for index in 0..1025 {
        let value = call(
            &app,
            Method::POST,
            "/_palomar/sessions/15551230001/messages",
            Some(json!({"type":"text","text":{"body":format!("{index}")}})),
        )
        .await;
        if index == 0 {
            first = value["data"]["id"].as_str().unwrap().into();
        }
    }
    let data = call(&app, Method::GET, "/_palomar/conversations", None).await;
    let messages = data["data"].as_array().unwrap();
    assert_eq!(messages.len(), 1024);
    assert!(messages.iter().all(|message| {
        message["id"] != first
            && message["status_journal"]["entries"]
                .as_array()
                .unwrap()
                .len()
                == 1
    }));
    call(&app, Method::POST, "/_palomar/reset", None).await;
    assert!(
        call(&app, Method::GET, "/_palomar/conversations", None).await["data"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test(start_paused = true)]
async fn journals_stay_with_the_accepted_template_and_owner_after_template_edits() {
    let (app, _, clock) = application();
    let created=call(&app,Method::POST,"/v26.0/1000000000000101/message_templates",Some(json!({"name":"journal_test","language":"en_US","category":"UTILITY","components":[{"type":"BODY","text":"Original"}]}))).await;
    let template = created["id"].as_str().unwrap();
    call(
        &app,
        Method::POST,
        &format!("/_palomar/templates/{template}/review"),
        Some(json!({"status":"APPROVED"})),
    )
    .await;
    let id=sent(&app,json!({"messaging_product":"whatsapp","to":"15551230001","type":"template","template":{"name":"journal_test","language":{"code":"en_US"}}})).await;
    call(
        &app,
        Method::POST,
        &format!("/v26.0/{template}"),
        Some(json!({"components":[{"type":"BODY","text":"Changed"}]})),
    )
    .await;
    advance(&clock, START + 1).await;
    advance(&clock, START + 2).await;
    let message = stored(&app, &id).await;
    assert_eq!(message["body"], "Original");
    assert_eq!(message["template"]["id"], template);
    assert_eq!(message["waba_id"], "1000000000000101");
    assert_eq!(message["phone_number_id"], "1000000000000201");
    assert_eq!(
        message["status_journal"]["entries"][2]["status"],
        "delivered"
    );
}
