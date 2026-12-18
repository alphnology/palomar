//! Uploaded media IDs enter the same atomic acceptance and delivery lifecycle as text.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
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
async fn messages(app: &Router) -> Value {
    call(app, Method::GET, "/_palomar/conversations", None)
        .await
        .1["data"]
        .clone()
}
async fn tick(ms: u64) {
    tokio::time::advance(Duration::from_millis(ms)).await;
    tokio::task::yield_now().await;
}

#[tokio::test(start_paused = true)]
async fn sends_all_uploaded_media_families_with_frozen_metadata_and_normal_statuses() {
    let (app, _) = application(&[]);
    for (kind, mime, bytes) in [
        ("image", "image/png", b"\x89PNG\r\n\x1a\n\0\xff".as_slice()),
        ("document", "application/pdf", b"%PDF-1.7\n\0\xff"),
        ("audio", "audio/aac", b"\xff\xf1\0\x80"),
        ("video", "video/mp4", b"\0\0\0\x18ftypisom\0\xff"),
        ("sticker", "image/webp", b"RIFF\x10\0\0\0WEBPVP8 \0\xff"),
    ] {
        let id = upload(&app, mime, bytes).await;
        let mut input = payload(kind, &id);
        if matches!(kind, "image" | "document" | "video") {
            input[kind]["caption"] = json!("<caption> 🕊");
        }
        if kind == "document" {
            input[kind]["filename"] = json!("invoice.pdf");
        }
        let (status, accepted) = send(&app, input).await;
        assert_eq!(status, StatusCode::OK, "{accepted}");
        assert_eq!(
            accepted["contacts"][0],
            json!({"input":"15551230001","wa_id":"15551230001"})
        );
        let all = messages(&app).await;
        let message = all.as_array().unwrap().last().unwrap();
        assert_eq!(message["media"]["id"], id);
        assert_eq!(message["media"]["kind"], kind);
        assert_eq!(message["media"]["mime_type"], mime);
        assert_eq!(message["media"]["file_size"], bytes.len());
        assert_eq!(message["status"], "accepted");
        assert!(message["media"].get("data").is_none());
        if kind == "document" {
            assert_eq!(message["media"]["filename"], "invoice.pdf");
        } else {
            assert_eq!(message["media"]["filename"], "sample.bin");
        }
        tick(100).await;
        tick(100).await;
    }
    let all = messages(&app).await;
    assert_eq!(all.as_array().unwrap().len(), 5);
    assert!(
        all.as_array()
            .unwrap()
            .iter()
            .all(|message| message["status"] == "delivered")
    );
    call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/read",
        Some(json!({})),
    )
    .await;
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1["data"].clone();
    assert_eq!(hooks.as_array().unwrap().len(), 15);
    for hook in hooks.as_array().unwrap() {
        let body: Value = serde_json::from_str(hook["body"].as_str().unwrap()).unwrap();
        assert_eq!(body["entry"][0]["changes"][0]["field"], "messages");
        assert!(
            body["entry"][0]["changes"][0]["value"]
                .get("media")
                .is_none()
        );
    }
}

#[tokio::test]
async fn missing_deleted_wrong_kind_and_malformed_references_fail_without_side_effects() {
    let (app, _) = application(&[]);
    let id = upload(&app, "text/plain", b"Document text").await;
    assert_eq!(
        send(&app, payload("image", &id)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(&app, payload("document", "missing")).await.0,
        StatusCode::BAD_REQUEST
    );
    for object in [
        // Links must be web URLs, and a send names exactly one of id or link.
        json!({"link":"ftp://external.example/secret"}),
        json!({"link":"https://user:pass@external.example/secret"}),
        json!({"id":id,"link":"https://external.example/secret"}),
        json!({"id":42}),
        json!({"id":id,"caption":"x".repeat(1025)}),
        json!({"id":id,"filename":"../escape.pdf"}),
        json!({"id":id,"filename":""}),
        json!({"id":id,"filename":"bad\0name"}),
        json!({"id":id,"extra":"ignored?"}),
    ] {
        let mut input = payload("document", &id);
        input["document"] = object;
        let result = send(&app, input).await;
        assert_eq!(result.0, StatusCode::BAD_REQUEST);
        assert!(!result.1.to_string().contains("external.example"));
    }
    call(&app, Method::DELETE, &format!("/v26.0/{id}"), None).await;
    assert_eq!(
        send(&app, payload("document", &id)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(messages(&app).await, json!([]));
    assert_eq!(
        call(&app, Method::GET, "/_palomar/sessions", None).await.1["data"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn captions_and_filename_are_restricted_by_message_type() {
    let (app, _) = application(&[]);
    for (kind, mime, bytes) in [
        ("audio", "audio/amr", b"#!AMR\nabc".as_slice()),
        ("sticker", "image/webp", b"RIFF\x10\0\0\0WEBPVP8 \0"),
        ("image", "image/png", b"\x89PNG\r\n\x1a\nabc"),
    ] {
        let id = upload(&app, mime, bytes).await;
        let mut input = payload(kind, &id);
        input[kind]["filename"] = json!("file.txt");
        assert_eq!(send(&app, input).await.0, StatusCode::BAD_REQUEST);
        if kind != "image" {
            let mut input = payload(kind, &id);
            input[kind]["caption"] = json!("");
            assert_eq!(send(&app, input).await.0, StatusCode::BAD_REQUEST);
        }
    }
    assert_eq!(messages(&app).await, json!([]));
}

#[tokio::test(start_paused = true)]
async fn deleted_media_does_not_change_accepted_messages_or_offline_delivery() {
    let (app, _) = application(&[]);
    let id = upload(&app, "application/pdf", b"%PDF-1.7\nprivate body").await;
    call(
        &app,
        Method::PATCH,
        "/_palomar/sessions/15551230001",
        Some(json!({"online":false})),
    )
    .await;
    let mut input = payload("document", &id);
    input["document"]["caption"] = json!("Saved caption");
    send(&app, input).await;
    let before = messages(&app).await[0]["media"].clone();
    call(&app, Method::DELETE, &format!("/v26.0/{id}"), None).await;
    tick(100).await;
    tick(100).await;
    assert_eq!(messages(&app).await[0]["status"], "sent");
    call(
        &app,
        Method::PATCH,
        "/_palomar/sessions/15551230001",
        Some(json!({"online":true})),
    )
    .await;
    let all = messages(&app).await;
    assert_eq!(all[0]["status"], "delivered");
    assert_eq!(all[0]["media"], before);
    assert_eq!(all[0]["body"], "Saved caption");
    assert_eq!(
        send(&app, payload("document", &id)).await.0,
        StatusCode::BAD_REQUEST
    );
    let snapshot = call(&app, Method::GET, "/_palomar/state", None).await.1;
    assert!(!snapshot.to_string().contains("private body"));
    assert_eq!(snapshot["data"]["media"], json!({}));
}

#[tokio::test(start_paused = true)]
async fn freeform_window_applies_and_media_sends_do_not_open_a_window() {
    let (app, _) = application(&["--enforce-window"]);
    let id = upload(&app, "text/plain", b"A document").await;
    send(&app, payload("document", &id)).await;
    tick(100).await;
    assert_eq!(messages(&app).await[0]["error"]["code"], 131_047);
    call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"text":{"body":"Open the window"}})),
    )
    .await;
    assert_eq!(send(&app, payload("document", &id)).await.0, StatusCode::OK);
    tick(100).await;
    tick(100).await;
    assert_eq!(messages(&app).await[2]["status"], "delivered");
}

#[tokio::test(start_paused = true)]
async fn faults_match_exact_media_kind_and_invalid_references_do_not_consume_rules() {
    let (app, _) = application(&[]);
    let image = upload(&app, "image/png", b"\x89PNG\r\n\x1a\nabc").await;
    let doc = upload(&app, "text/plain", b"Document").await;
    for (kind, mode, code) in [("image", "sync", 131_049), ("document", "async", 131_026)] {
        call(
            &app,
            Method::POST,
            "/_palomar/faults",
            Some(json!({"message_type":kind,"mode":mode,"code":code,"count":1})),
        )
        .await;
    }
    assert_eq!(
        send(&app, payload("image", &doc)).await.0,
        StatusCode::BAD_REQUEST
    );
    let result = send(&app, payload("image", &image)).await;
    assert_eq!(result.0, StatusCode::BAD_REQUEST);
    assert_eq!(result.1["error"]["code"], 131_049);
    assert_eq!(
        send(&app, payload("document", &doc)).await.0,
        StatusCode::OK
    );
    tick(100).await;
    assert_eq!(messages(&app).await[0]["error"]["code"], 131_026);
    let rules = call(&app, Method::GET, "/_palomar/faults", None).await.1;
    assert!(
        rules["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|rule| rule["remaining"] == 0)
    );
}

#[tokio::test]
async fn media_sends_require_registration_auth_and_unblocked_recipients() {
    let (app, _) = application(&["--auth-mode", "strict"]);
    let id = upload(&app, "text/plain", b"Document").await;
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("{PHONE}/messages"))
        .header("authorization", "Bearer wrong")
        .header("content-type", "application/json")
        .body(Body::from(payload("document", &id).to_string()))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(request).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    call(
        &app,
        Method::POST,
        &format!("{PHONE}/block_users"),
        Some(json!({"messaging_product":"whatsapp","block_users":[{"user":"15551230001"}]})),
    )
    .await;
    assert_eq!(
        send(&app, payload("document", &id)).await.1["error"]["code"],
        131_026
    );
    call(&app, Method::POST, &format!("{PHONE}/deregister"), None).await;
    assert_eq!(
        send(&app, payload("document", &id)).await.1["error"]["code"],
        133_010
    );
    assert_eq!(messages(&app).await, json!([]));
}

#[tokio::test(start_paused = true)]
async fn reset_and_shutdown_cancel_media_delivery_and_clear_blob_references() {
    let (app, state) = application(&[]);
    let id = upload(&app, "text/plain", b"Document").await;
    let old = send(&app, payload("document", &id)).await.1["messages"][0]["id"].clone();
    call(&app, Method::POST, "/_palomar/reset", None).await;
    tokio::task::yield_now().await;
    tick(1000).await;
    assert_eq!(messages(&app).await, json!([]));
    assert_eq!(
        send(&app, payload("document", &id)).await.0,
        StatusCode::BAD_REQUEST
    );
    let fresh = upload(&app, "text/plain", b"Document").await;
    let accepted = send(&app, payload("document", &fresh)).await.1;
    assert_ne!(old, accepted["messages"][0]["id"]);
    state.shutdown();
    state.wait_for_shutdown().await;
    tick(1000).await;
    assert_eq!(messages(&app).await[0]["status"], "accepted");
}

#[tokio::test]
async fn form_encoded_documents_support_reply_context_and_callback_data() {
    let (app, _) = application(&[]);
    let id = upload(&app, "text/plain", b"Document contents").await;
    let inbound = call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"text":{"body":"Send the document"}})),
    )
    .await
    .1;
    let reply = inbound["data"]["id"].as_str().unwrap();
    let document = json!({"id":id,"caption":"<caption> 🕊","filename":"report.txt"}).to_string();
    let context = json!({"message_id":reply}).to_string();
    let form = serde_urlencoded::to_string([
        ("messaging_product", "whatsapp"),
        ("recipient_type", "individual"),
        ("to", "+15551230001"),
        ("type", "document"),
        ("document", document.as_str()),
        ("context", context.as_str()),
        ("biz_opaque_callback_data", "document-correlation"),
    ])
    .unwrap();
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("{PHONE}/messages"))
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from(form))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(request).await.unwrap().status(),
        StatusCode::OK
    );
    let stored = messages(&app).await;
    assert_eq!(stored[1]["body"], "<caption> 🕊");
    assert_eq!(stored[1]["media"]["filename"], "report.txt");
    assert_eq!(stored[1]["reply_to"], reply);
    assert_eq!(stored[1]["callback_data"], "document-correlation");
    let mut invalid = payload("document", &id);
    invalid["to"] = json!("15551230002");
    invalid["context"] = json!({"message_id":reply});
    assert_eq!(send(&app, invalid).await.0, StatusCode::BAD_REQUEST);
}

async fn event(stream: &mut Body) -> Value {
    let frame = tokio::time::timeout(Duration::from_secs(5), stream.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    let text = std::str::from_utf8(&frame).unwrap();
    serde_json::from_str(
        text.lines()
            .find_map(|line| line.strip_prefix("data:"))
            .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn live_message_events_carry_metadata_and_captions_without_file_bytes() {
    let (app, _) = application(&["--sent-delay-ms", "60000"]);
    let id = upload(&app, "text/plain", b"private binary payload marker").await;
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .uri("/_palomar/events")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let mut stream = response.into_body();
    event(&mut stream).await;
    event(&mut stream).await;
    let mut input = payload("document", &id);
    input["document"]["caption"] = json!("Public caption");
    send(&app, input).await;
    let changed = event(&mut stream).await;
    assert_eq!(changed["type"], "message_changed");
    assert_eq!(changed["data"]["body"], "Public caption");
    assert_eq!(changed["data"]["media"]["id"], id);
    assert!(
        !changed
            .to_string()
            .contains("private binary payload marker")
    );
    assert!(changed["data"].get("content").is_none());
    assert_eq!(event(&mut stream).await["type"], "request_recorded");
}

#[tokio::test(start_paused = true)]
async fn inbound_media_emits_downloadable_cloud_payload_and_opens_service_window() {
    let (app, _) = application(&["--enforce-window"]);
    for (kind, mime, bytes) in [
        ("image", "image/png", b"\x89PNG\r\n\x1a\nabc".as_slice()),
        ("document", "text/plain", b"inbound document"),
        ("audio", "audio/amr", b"#!AMR\nabc"),
        ("video", "video/mp4", b"\0\0\0\x18ftypisom\0\xff"),
        ("sticker", "image/webp", b"RIFF\x10\0\0\0WEBPVP8 \0\xff"),
    ] {
        let id = upload(&app, mime, bytes).await;
        let mut input = payload(kind, &id);
        if kind == "document" {
            input[kind]["caption"] = json!("From the user");
        }
        let (status, message) = call(
            &app,
            Method::POST,
            "/_palomar/sessions/15551230001/messages",
            Some(input),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{message}");
        assert_eq!(message["data"]["direction"], "inbound");
        let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
        let hook = hooks["data"].as_array().unwrap().last().unwrap();
        let body: Value = serde_json::from_str(hook["body"].as_str().unwrap()).unwrap();
        let inbound = &body["entry"][0]["changes"][0]["value"]["messages"][0];
        assert_eq!(inbound["type"], kind);
        assert!(inbound.get("text").is_none());
        assert_eq!(inbound[kind]["id"], id);
        assert_eq!(inbound[kind]["mime_type"], mime);
        assert_eq!(inbound[kind]["sha256"], message["data"]["media"]["sha256"]);
        // Meta's media webhooks carry the download URL; Palomar's matches GET /{media-id}
        // at the same instant (the test clock is fixed).
        let metadata = call(&app, Method::GET, &format!("/v26.0/{id}"), None)
            .await
            .1;
        let url = inbound[kind]["url"].as_str().unwrap();
        assert_eq!(url, metadata["url"]);
        let download = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(url.strip_prefix("http://127.0.0.1:4590").unwrap_or(url))
                    .header("host", "localhost:4590")
                    .header("authorization", "Bearer EMULATOR_TOKEN")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(download.status(), StatusCode::OK);
        assert_eq!(
            download
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .as_ref(),
            bytes
        );
        if kind == "document" {
            assert_eq!(inbound[kind]["caption"], "From the user");
            assert_eq!(inbound[kind]["filename"], "sample.bin");
        }
        if kind == "sticker" {
            assert_eq!(inbound[kind]["animated"], false);
        }
        let metadata = call(&app, Method::GET, &format!("/v26.0/{id}"), None).await;
        assert_eq!(metadata.0, StatusCode::OK);
    }
    let doc = upload(&app, "text/plain", b"reply").await;
    send(&app, payload("document", &doc)).await;
    tick(100).await;
    tick(100).await;
    assert_eq!(messages(&app).await[5]["status"], "delivered");
}

#[tokio::test]
async fn invalid_offline_and_blocked_inbound_media_have_expected_side_effects() {
    let (app, _) = application(&[]);
    let id = upload(&app, "text/plain", b"document").await;
    let path = "/_palomar/sessions/15551230001/messages";
    for input in [
        payload("image", &id),
        payload("document", "missing"),
        json!({"type":"template","template":{"name":"x","language":{"code":"en_US"}}}),
        json!({"text":{"body":"x"},"biz_opaque_callback_data":"not inbound"}),
    ] {
        assert_eq!(
            call(&app, Method::POST, path, Some(input)).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    call(
        &app,
        Method::PATCH,
        "/_palomar/sessions/15551230001",
        Some(json!({"online":false})),
    )
    .await;
    assert_eq!(
        call(&app, Method::POST, path, Some(payload("document", &id)))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(messages(&app).await, json!([]));
    call(
        &app,
        Method::PATCH,
        "/_palomar/sessions/15551230001",
        Some(json!({"online":true})),
    )
    .await;
    call(
        &app,
        Method::POST,
        &format!("{PHONE}/block_users"),
        Some(json!({"messaging_product":"whatsapp","block_users":[{"user":"15551230001"}]})),
    )
    .await;
    assert_eq!(
        call(&app, Method::POST, path, Some(payload("document", &id)))
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(messages(&app).await.as_array().unwrap().len(), 1);
    assert_eq!(
        call(&app, Method::GET, "/_palomar/webhooks", None).await.1["data"],
        json!([])
    );
}

#[tokio::test(start_paused = true)]
async fn the_voice_flag_marks_audio_voice_messages_in_both_directions() {
    let (app, _) = application(&[]);
    let ogg = b"OggS\0\x02\0\0OpusHead\x01\x01";
    let voice = upload(&app, "audio/ogg; codecs=opus", ogg).await;
    // Business send, as Meta's audio messages example: {"id": ..., "voice": true}.
    let mut input = payload("audio", &voice);
    input["audio"]["voice"] = json!(true);
    let (status, sent) = send(&app, input).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert_eq!(messages(&app).await[0]["media"]["voice"], true);

    // Inbound: the signed webhook carries `voice` on the audio object, true or false.
    let inbound = "/_palomar/sessions/15551230001/messages";
    for flag in [Some(true), Some(false), None] {
        let mut input = payload("audio", &voice);
        if let Some(flag) = flag {
            input["audio"]["voice"] = json!(flag);
        }
        let (status, body) = call(&app, Method::POST, inbound, Some(input)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
        let hook = hooks["data"].as_array().unwrap().last().unwrap();
        let body: Value = serde_json::from_str(hook["body"].as_str().unwrap()).unwrap();
        let audio = &body["entry"][0]["changes"][0]["value"]["messages"][0]["audio"];
        assert_eq!(audio["voice"], flag.unwrap_or(false));
        assert_eq!(audio["mime_type"], "audio/ogg; codecs=opus");
    }

    // Only audio takes the flag, and it must be a boolean.
    let image = upload(&app, "image/png", b"\x89PNG\r\n\x1a\nabc").await;
    let mut input = payload("image", &image);
    input["image"]["voice"] = json!(true);
    assert_eq!(send(&app, input).await.0, StatusCode::BAD_REQUEST);
    let mut input = payload("audio", &voice);
    input["audio"]["voice"] = json!("yes");
    assert_eq!(send(&app, input).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test(start_paused = true)]
async fn playing_a_delivered_voice_message_reads_it_then_reports_played_once() {
    let (app, _) = application(&[]);
    let ogg = b"OggS\0\x02\0\0OpusHead\x01\x01";
    let media = upload(&app, "audio/ogg; codecs=opus", ogg).await;
    let mut voice = payload("audio", &media);
    voice["audio"]["voice"] = json!(true);
    let id = send(&app, voice).await.1["messages"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let basic = send(&app, payload("audio", &media)).await.1["messages"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let play = |message: &str| json!({"message_id": message});
    let path = "/_palomar/sessions/15551230001/play";
    // Not delivered yet.
    assert_eq!(
        call(&app, Method::POST, path, Some(play(&id))).await.0,
        StatusCode::BAD_REQUEST
    );
    tick(100).await;
    tick(100).await;
    tick(100).await;
    let (status, body) = call(&app, Method::POST, path, Some(play(&id))).await;
    assert_eq!(
        (status, body),
        (StatusCode::OK, json!({"success": true, "played": true}))
    );
    let hooks = call(&app, Method::GET, "/_palomar/webhooks", None).await.1;
    let statuses: Vec<_> = hooks["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|hook| {
            let body: Value = serde_json::from_str(hook["body"].as_str().unwrap()).unwrap();
            let status = body["entry"][0]["changes"][0]["value"]["statuses"][0].clone();
            (status["id"] == id).then_some(status)
        })
        .collect();
    let names: Vec<_> = statuses
        .iter()
        .map(|status| status["status"].clone())
        .collect();
    assert_eq!(
        names,
        [
            json!("sent"),
            json!("delivered"),
            json!("read"),
            json!("played")
        ]
    );
    // Meta prices only sent and delivered/read; played carries no pricing.
    assert!(statuses[3].get("pricing").is_none());
    // A second play emits nothing.
    assert_eq!(
        call(&app, Method::POST, path, Some(play(&id))).await.1,
        json!({"success": true, "played": false})
    );
    assert_eq!(
        call(&app, Method::GET, "/_palomar/webhooks", None).await.1["data"]
            .as_array()
            .unwrap()
            .len(),
        hooks["data"].as_array().unwrap().len()
    );
    // Basic audio cannot be played.
    assert_eq!(
        call(&app, Method::POST, path, Some(play(&basic))).await.0,
        StatusCode::BAD_REQUEST
    );
    let recorded = messages(&app).await;
    let voice = recorded
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["id"] == id)
        .unwrap();
    assert_eq!(voice["status"], "played");
    assert_eq!(voice["status_journal"]["complete"], true);
    assert_eq!(
        voice["status_journal"]["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["status"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["accepted", "sent", "delivered", "read", "played"]
    );
}

async fn assert_play_rejected(app: &Router, path: &str, body: Value) {
    let before = messages(app).await;
    let hooks = call(app, Method::GET, "/_palomar/webhooks", None).await.1;
    assert_eq!(
        call(app, Method::POST, path, Some(body)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(messages(app).await, before);
    assert_eq!(
        call(app, Method::GET, "/_palomar/webhooks", None).await.1,
        hooks
    );
}

#[tokio::test(start_paused = true)]
async fn voice_playback_rejects_other_conversations_and_offline_users_without_effects() {
    let (app, _) = application(&[]);
    let media = upload(
        &app,
        "audio/ogg; codecs=opus",
        b"OggS\0\x02\0\0OpusHead\x01\x01",
    )
    .await;
    let mut input = payload("audio", &media);
    input["audio"]["voice"] = json!(true);
    let id = send(&app, input.clone()).await.1["messages"][0]["id"].clone();
    let phone = call(
        &app,
        Method::POST,
        "/_palomar/phone_numbers",
        Some(json!({"display_phone_number":"+15550100002","verified_name":"Other number"})),
    )
    .await
    .1["data"]["id"]
        .clone();
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v26.0/{}/register", phone.as_str().unwrap()),
            Some(json!({"messaging_product":"whatsapp","pin":"123456"}))
        )
        .await
        .0,
        StatusCode::OK
    );
    tick(100).await;
    tick(100).await;
    for (user, body) in [
        ("15551230002", json!({"message_id":id})),
        (
            "15551230001",
            json!({"message_id":id,"phone_number_id":phone}),
        ),
        ("15551230001", json!({"message_id":"missing"})),
    ] {
        assert_play_rejected(&app, &format!("/_palomar/sessions/{user}/play"), body).await;
    }
    let path = "/_palomar/sessions/15551230001";
    let play = format!("{path}/play");
    call(&app, Method::PATCH, path, Some(json!({"online":false}))).await;
    assert_play_rejected(&app, &play, json!({"message_id":id})).await;
    call(&app, Method::PATCH, path, Some(json!({"online":true}))).await;
    call(&app, Method::POST, &format!("{path}/read"), None).await;
    assert_eq!(
        call(&app, Method::POST, &play, Some(json!({"message_id":id})))
            .await
            .1["played"],
        true
    );
    // A failed voice message must never gain a read or played status.
    call(&app, Method::POST, "/_palomar/faults", Some(json!({"recipient":"15551230001","message_type":"audio","mode":"async","code":131_026,"count":1}))).await;
    let failed = send(&app, input).await.1["messages"][0]["id"].clone();
    tick(100).await;
    assert_play_rejected(&app, &play, json!({"message_id":failed})).await;
}
