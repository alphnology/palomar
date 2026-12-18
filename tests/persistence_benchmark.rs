//! Manual, deterministic-shape checkpoint measurements; timings are not CI assertions.
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Instant};
use tower::ServiceExt;

const SAMPLES: usize = 5;
#[derive(Debug)]
struct FixedClock;
impl Clock for FixedClock {
    fn now_seconds(&self) -> u64 {
        1_700_000_000
    }
}
fn application() -> (Router, AppState) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let state = AppState::with_clock(
        Config::from_arg_matches(&matches).unwrap(),
        Arc::new(FixedClock),
    );
    (router(state.clone()), state)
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
                .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let value: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(status, StatusCode::OK, "{path}: {value}");
    value
}
struct Workspace(PathBuf);
impl Workspace {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "palomar-persistence-benchmark-{}-{stamp}-{sequence}",
            std::process::id()
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn file(&self) -> PathBuf {
        self.0.join("state.json")
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn summary(mut milliseconds: Vec<f64>) -> Value {
    milliseconds.sort_by(f64::total_cmp);
    json!({"min_ms":milliseconds[0],"median_ms":milliseconds[milliseconds.len()/2],"max_ms":milliseconds[milliseconds.len()-1]})
}
async fn measure(messages: usize, body_bytes: usize) -> Value {
    let workspace = Workspace::new();
    let file = workspace.file();
    let (app, state) = application();
    let body = "x".repeat(body_bytes);
    for _ in 0..messages {
        call(
            &app,
            Method::POST,
            "/_palomar/sessions/15551230001/messages",
            Some(json!({"type":"text","text":{"body":body}})),
        )
        .await;
    }
    // Warm caches and establish the first durable manifest before measured samples.
    state.save_checkpoint(&file).unwrap();
    let mut changed = Vec::new();
    let mut unchanged = Vec::new();
    let mut restore = Vec::new();
    for sample in 0..SAMPLES {
        call(
            &app,
            Method::PATCH,
            "/_palomar/sessions/15551230001",
            Some(json!({"name":format!("Benchmark {sample}")})),
        )
        .await;
        let started = Instant::now();
        state.save_checkpoint(&file).unwrap();
        changed.push(started.elapsed().as_secs_f64() * 1000.0);
        let started = Instant::now();
        state.save_checkpoint(&file).unwrap();
        unchanged.push(started.elapsed().as_secs_f64() * 1000.0);
        let (restored_app, restored) = application();
        let started = Instant::now();
        restored.restore_checkpoint(&file).unwrap();
        restore.push(started.elapsed().as_secs_f64() * 1000.0);
        let snapshot = call(&restored_app, Method::GET, "/_palomar/state", None).await;
        assert_eq!(
            snapshot["data"]["messages"].as_array().unwrap().len(),
            messages
        );
        assert!(
            snapshot["data"]["messages"]
                .as_array()
                .unwrap()
                .iter()
                .all(|message| message["body"] == body)
        );
        restored.shutdown();
        restored.wait_for_shutdown().await;
    }
    let manifest: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let result = json!({"messages":messages,"body_bytes":body_bytes,"webhooks":manifest["data"]["webhooks"].as_array().unwrap().len(),
        "manifest_bytes":std::fs::metadata(&file).unwrap().len(),"changed_save":summary(changed),"unchanged_save":summary(unchanged),"restore":summary(restore)});
    state.shutdown();
    state.wait_for_shutdown().await;
    result
}

#[tokio::test]
#[ignore = "manual checkpoint benchmark; run explicitly in release mode, not a timing gate"]
async fn checkpoint_size_and_latency_baseline() {
    let mut cases = Vec::new();
    for (messages, body_bytes) in [(0, 256), (128, 256), (512, 256), (1024, 256), (1024, 4096)] {
        cases.push(measure(messages, body_bytes).await);
    }
    let report = json!({"format":"json-checkpoint-v2","os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "debug_assertions":cfg!(debug_assertions),"samples_per_case":SAMPLES,"media_bytes":0,
        "notes":"Warm-cache, direct save/restore measurements; changed saves include capture, JSON encoding, hashing, file sync and rename. Unchanged saves include capture/encoding/hash checks but skip replacement. Restore includes validation and commit; HTTP setup, fixture generation and debounce delays are excluded. These are host-local observations, not latency guarantees.","cases":cases});
    println!(
        "PERSISTENCE_BENCHMARK {}",
        serde_json::to_string(&report).unwrap()
    );
    if let Some(path) = std::env::var_os("PALOMAR_PERSIST_BENCHMARK_OUT") {
        std::fs::write(path, serde_json::to_string_pretty(&report).unwrap() + "\n").unwrap();
    }
}
