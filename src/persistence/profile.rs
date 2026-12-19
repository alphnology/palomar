//! Manual isolated stage measurements; results are host observations, not CI gates.
use super::*;
use axum::{body::Body, http::Request};
use clap::{CommandFactory, FromArgMatches};
use serde_json::{Value, json};
use std::{sync::Arc, time::Instant};
use tower::ServiceExt;

#[derive(Debug)]
struct FixedClock;
impl crate::clock::Clock for FixedClock {
    fn now_seconds(&self) -> u64 {
        1_700_000_000
    }
}
fn state() -> AppState {
    let args = crate::config::Config::command()
        .mut_args(|a| a.env(None::<&str>))
        .get_matches_from(["palomar"]);
    AppState::with_clock(
        crate::config::Config::from_arg_matches(&args).unwrap(),
        Arc::new(FixedClock),
    )
}
fn timed<T>(operation: impl FnOnce() -> T) -> (T, f64) {
    let start = Instant::now();
    let value = std::hint::black_box(operation());
    (value, start.elapsed().as_secs_f64() * 1000.0)
}
struct Workspace(PathBuf);
impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
async fn seed(state: &AppState, media_mib: usize, body: &str) {
    let app = crate::router(state.clone());
    for _ in 0..1024 {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/_palomar/sessions/15551230001/messages")
                    .header("host", "localhost:4590")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"type":"text","text":{"body":body}}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
    }
    // Fixture creation is outside all measured intervals; use the regular metadata schema.
    let mut blobs = BTreeMap::new();
    state.mutate(|db, _| {
        for n in 0..media_mib / 16 {
            let bytes = Bytes::from(vec![u8::try_from(n).unwrap(); 16 * 1024 * 1024]);
            let id = format!("profile-media-{n}");
            db.media.insert(
                id.clone(),
                crate::media::Media {
                    id: id.clone(),
                    phone_number_id: "1000000000000201".into(),
                    filename: "synthetic.pdf".into(),
                    mime_type: "application/pdf".into(),
                    sha256: digest(&bytes),
                    file_size: bytes.len() as u64,
                    created_at: "1700000000".into(),
                    expires_at: Some(1_702_592_000),
                    use_case: None,
                },
            );
            blobs.insert(id, bytes);
        }
        state.inner.media.restore(blobs);
    });
}
async fn measure(media_mib: usize, unicode: bool) -> Value {
    let state = state();
    let root = std::env::temp_dir().join(format!(
        "palomar-profile-{}-{media_mib}-{unicode}",
        std::process::id()
    ));
    fs::create_dir(&root).unwrap();
    let workspace = Workspace(root);
    let path = workspace.0.join("state.json");
    let body = if unicode { "😀" } else { "x" }.repeat(4096);
    seed(&state, media_mib, &body).await;
    state.save_checkpoint(&path).unwrap();
    let mut samples = Vec::new();
    for n in 0..5 {
        state.mutate(|db, _| {
            db.sessions.get_mut("15551230001").unwrap().name = format!("Profile {n}");
        });
        let ((checkpoint, blobs), capture) = timed(|| Checkpoint::capture(&state));
        let (encoded, encode) = timed(|| serde_json::to_vec(&checkpoint).unwrap());
        let (_, manifest_hash) = timed(|| digest(&encoded));
        let ((), media_hash) = timed(|| {
            for (id, metadata) in &checkpoint.data.media {
                assert_eq!(digest(&blobs[id]), metadata.sha256);
            }
        });
        let ((), media_read_hash) = timed(|| {
            for media in checkpoint.data.media.values() {
                assert_eq!(
                    digest(
                        &read_bounded(&media_dir(&path).join(&media.sha256), media.file_size)
                            .unwrap()
                    ),
                    media.sha256
                );
            }
        });
        let ((), streaming_read_hash) = timed(|| {
            for media in checkpoint.data.media.values() {
                assert!(
                    verify_media(
                        &media_dir(&path).join(&media.sha256),
                        media.file_size,
                        &media.sha256
                    )
                    .unwrap()
                );
            }
        });
        let ((), save) = timed(|| state.save_checkpoint(&path).unwrap());
        let ((), unchanged) = timed(|| state.save_checkpoint(&path).unwrap());
        let restored = self::state();
        let ((), restore) = timed(|| restored.restore_checkpoint(&path).unwrap());
        let restored_blobs = restored.inner.media.snapshot();
        assert_eq!(restored_blobs.len(), checkpoint.data.media.len());
        for (id, media) in &checkpoint.data.media {
            assert_eq!(digest(&restored_blobs[id]), media.sha256);
        }
        assert_eq!(restored.inner.db.read().messages.len(), 1024);
        assert!(
            restored
                .inner
                .db
                .read()
                .messages
                .iter()
                .all(|message| message.content.body() == body)
        );
        samples.push(json!({"capture_ms":capture,"json_encode_ms":encode,"manifest_hash_ms":manifest_hash,
            "in_memory_media_hash_ms":media_hash,"existing_media_read_hash_ms":media_read_hash,"streaming_media_read_hash_ms":streaming_read_hash,
            "changed_save_ms":save,"unchanged_save_ms":unchanged,"restore_ms":restore,"manifest_bytes":encoded.len()}));
        restored.shutdown();
        restored.wait_for_shutdown().await;
    }
    state.shutdown();
    state.wait_for_shutdown().await;
    json!({"media_mib":media_mib,"body_characters":4096,"body_utf8_bytes":body.len(),"messages":1024,"samples":samples})
}
#[tokio::test]
#[ignore = "manual release profile, no timing assertions"]
async fn retained_media_stage_profile() {
    let mut cases = Vec::new();
    for unicode in [false, true] {
        for media in [0, 64] {
            cases.push(measure(media, unicode).await);
        }
    }
    let report = json!({"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"debug_assertions":cfg!(debug_assertions),
        "notes":"Warm-cache isolated operations followed by full production saves. Stages are measured independently, are not additive and exclude fixture creation. Restore validates every message body and media hash. No thresholds or RSS attribution.","cases":cases});
    println!("CHECKPOINT_PROFILE {report}");
    if let Some(path) = std::env::var_os("PALOMAR_CHECKPOINT_PROFILE_OUT") {
        fs::write(path, serde_json::to_string_pretty(&report).unwrap() + "\n").unwrap();
    }
}

#[test]
fn streaming_verification_preserves_file_integrity_checks() {
    let path = std::env::temp_dir().join(format!("palomar-media-verify-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let workspace = Workspace(path);
    let path = workspace.0.join("media");
    let bytes = vec![42; 150_000];
    fs::write(&path, &bytes).unwrap();
    let expected = digest(&bytes);
    assert!(verify_media(&path, bytes.len() as u64, &expected).unwrap());
    fs::write(&path, vec![43; bytes.len()]).unwrap();
    assert!(!verify_media(&path, bytes.len() as u64, &expected).unwrap());
    fs::write(&path, &bytes[..100]).unwrap();
    assert!(!verify_media(&path, bytes.len() as u64, &expected).unwrap());
    fs::write(&path, vec![42; bytes.len() + 1]).unwrap();
    assert!(verify_media(&path, bytes.len() as u64, &expected).is_err());
    assert!(verify_media(&workspace.0, 0, &expected).is_err());
    #[cfg(unix)]
    {
        let link = workspace.0.join("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(verify_media(&link, bytes.len() as u64, &expected).is_err());
    }
    fs::remove_file(&path).unwrap();
    assert!(verify_media(&path, bytes.len() as u64, &expected).is_err());
}

#[test]
fn corrupt_existing_media_prevents_replacing_the_manifest() {
    let state = state();
    let path = std::env::temp_dir().join(format!("palomar-save-integrity-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let workspace = Workspace(path);
    let path = workspace.0.join("state.json");
    let bytes = Bytes::from(vec![42; 150_000]);
    let hash = digest(&bytes);
    state.mutate(|db, _| {
        db.media.insert(
            "fixture".into(),
            crate::media::Media {
                id: "fixture".into(),
                phone_number_id: "1000000000000201".into(),
                filename: "fixture.pdf".into(),
                mime_type: "application/pdf".into(),
                sha256: hash.clone(),
                file_size: bytes.len() as u64,
                created_at: "1700000000".into(),
                expires_at: Some(1_702_592_000),
                use_case: None,
            },
        );
        state
            .inner
            .media
            .restore(BTreeMap::from([("fixture".into(), bytes)]));
    });
    state.save_checkpoint(&path).unwrap();
    let original = fs::read(&path).unwrap();
    fs::write(media_dir(&path).join(hash), vec![43; 150_000]).unwrap();
    state.mutate(|db, _| {
        db.sessions.get_mut("15551230001").unwrap().name = "Changed".into();
    });
    assert!(state.save_checkpoint(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
    state.shutdown();
}
