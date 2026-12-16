//! Calling audio codecs and voicemail follow Meta's call settings guide: `calling.audio`
//! and `calling.voicemail` round trip through `POST/GET /{phone}/settings`, and a
//! voicemail announcement is audio uploaded with `use_case=call_voicemail_announcement`,
//! which cannot be sent as a message.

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

const PHONE: &str = "/v26.0/1000000000000201";
const OGG: &[u8] = b"OggS\0\x02\0\0OpusHead\x01\x01";

fn state() -> AppState {
    let args = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--auth-mode", "strict"]);
    AppState::new(Config::from_arg_matches(&args).unwrap()).unwrap()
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
        .uri(format!("{PHONE}{path}"))
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
        .unwrap();
    respond(app, request).await
}

async fn respond(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn update(app: &Router, calling: Value) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        "/settings",
        Some(json!({"calling": calling})),
    )
    .await
}

async fn calling(app: &Router) -> Value {
    let (status, value) = call(app, Method::GET, "/settings", None).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value["calling"].clone()
}

async fn upload(
    app: &Router,
    mime: &str,
    data: &[u8],
    fields: &[(&str, &str)],
) -> (StatusCode, Value) {
    let mut body = Vec::new();
    for (key, value) in fields {
        body.extend_from_slice(
            format!("--b\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!("--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"greeting.ogg\"\r\nContent-Type: {mime}\r\n\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(data);
    body.extend_from_slice(b"\r\n--b--\r\n");
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("{PHONE}/media"))
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "multipart/form-data; boundary=b")
        .body(Body::from(body))
        .unwrap();
    respond(app, request).await
}

/// Upload an announcement the way Meta's guide shows and return its ID.
async fn announcement(app: &Router) -> String {
    let (status, body) = upload(
        app,
        "audio/ogg",
        OGG,
        &[
            ("messaging_product", "whatsapp"),
            ("use_case", "call_voicemail_announcement"),
            ("description", "Default announcement (English)"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["id"].as_str().unwrap().to_owned()
}

fn assert_invalid(status: StatusCode, body: &Value, message: &str) {
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], 100, "{body}");
    assert!(
        body["error"]["error_data"]["details"]
            .as_str()
            .unwrap()
            .contains(message),
        "{body}"
    );
}

#[tokio::test]
async fn codecs_round_trip_and_clear_without_touching_other_settings() {
    let app = router(state());
    update(&app, json!({"status": "ENABLED"})).await;
    let (status, body) = update(
        &app,
        json!({"audio": {"additional_codecs": ["PCMA", "PCMU"]}}),
    )
    .await;
    assert_eq!((status, body), (StatusCode::OK, json!({"success": true})));
    let settings = calling(&app).await;
    assert_eq!(
        settings["audio"],
        json!({"additional_codecs": ["PCMA", "PCMU"]})
    );
    assert_eq!(settings["status"], "ENABLED");
    assert!(settings.get("voicemail").is_none());

    update(&app, json!({"audio": {"additional_codecs": []}})).await;
    assert_eq!(
        calling(&app).await["audio"],
        json!({"additional_codecs": []})
    );

    for codec in ["OPUS", "G722"] {
        let (status, body) = update(&app, json!({"audio": {"additional_codecs": [codec]}})).await;
        assert_invalid(
            status,
            &body,
            "audio additional_codecs accepts PCMA and PCMU.",
        );
    }
    assert_eq!(
        calling(&app).await["audio"],
        json!({"additional_codecs": []})
    );
}

#[tokio::test]
async fn voicemail_with_an_uploaded_announcement_round_trips() {
    let app = router(state());
    let id = announcement(&app).await;
    let voicemail = json!({
        "status": "ENABLED",
        "triggers": ["REJECT", "TIMEOUT"],
        "audio": {"default": {"announcement_media_id": id.parse::<u64>().unwrap(), "timeout_seconds": 20}}
    });
    let (status, body) = update(&app, json!({"voicemail": voicemail})).await;
    assert_eq!((status, body), (StatusCode::OK, json!({"success": true})));
    let settings = calling(&app).await;
    assert_eq!(settings["voicemail"], voicemail);
    assert_eq!(settings["status"], "DISABLED");

    // The ID as the upload returned it, a string, is accepted too.
    let (status, _) = update(
        &app,
        json!({"voicemail": {"status": "ENABLED", "triggers": ["REJECT"],
            "audio": {"default": {"announcement_media_id": id}}}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // A voicemail update replaces the stored object.
    update(&app, json!({"voicemail": {"status": "DISABLED"}})).await;
    assert_eq!(
        calling(&app).await["voicemail"],
        json!({"status": "DISABLED"})
    );
}

#[tokio::test]
async fn timeout_bounds_follow_the_guide() {
    let app = router(state());
    let id: u64 = announcement(&app).await.parse().unwrap();
    for seconds in [0, 30] {
        let (status, body) = update(
            &app,
            json!({"voicemail": {"status": "ENABLED", "triggers": ["TIMEOUT"],
                "audio": {"default": {"announcement_media_id": id, "timeout_seconds": seconds}}}}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    for seconds in [-1, 31] {
        let (status, body) = update(
            &app,
            json!({"voicemail": {"status": "ENABLED", "triggers": ["TIMEOUT"],
                "audio": {"default": {"announcement_media_id": id, "timeout_seconds": seconds}}}}),
        )
        .await;
        assert_invalid(status, &body, "timeout_seconds must be between 0 and 30.");
    }
    // Meta disables a TIMEOUT trigger without timeout_seconds instead of refusing it.
    let voicemail = json!({"status": "ENABLED", "triggers": ["TIMEOUT"],
        "audio": {"default": {"announcement_media_id": id}}});
    let (status, _) = update(&app, json!({"voicemail": voicemail})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(calling(&app).await["voicemail"], voicemail);
}

#[tokio::test]
async fn incomplete_voicemail_is_refused_and_changes_nothing() {
    let app = router(state());
    let id: u64 = announcement(&app).await.parse().unwrap();
    let cases = [
        (
            json!({"status": "ENABLED", "audio": {"default": {"announcement_media_id": id}}}),
            "needs at least one trigger",
        ),
        (
            json!({"status": "ENABLED", "triggers": [], "audio": {"default": {"announcement_media_id": id}}}),
            "needs at least one trigger",
        ),
        (
            json!({"status": "ENABLED", "triggers": ["REJECT"]}),
            "announcement_media_id is required",
        ),
        (
            json!({"status": "ENABLED", "triggers": ["REJECT"], "audio": {"default": {}}}),
            "announcement_media_id is required",
        ),
        (
            json!({"status": "ENABLED", "triggers": ["MISSED"], "audio": {"default": {"announcement_media_id": id}}}),
            "triggers accepts REJECT and TIMEOUT",
        ),
        (json!({"triggers": ["REJECT"]}), "with the documented types"),
    ];
    for (voicemail, message) in cases {
        let (status, body) = update(&app, json!({"voicemail": voicemail})).await;
        assert_invalid(status, &body, message);
    }
    assert!(calling(&app).await.get("voicemail").is_none());
}

#[tokio::test]
async fn the_announcement_must_be_an_announcement_upload_of_this_number() {
    let app = router(state());
    let (status, plain) =
        upload(&app, "audio/ogg", OGG, &[("messaging_product", "whatsapp")]).await;
    assert_eq!(status, StatusCode::OK);
    for id in [plain["id"].as_str().unwrap(), "2999999999999999"] {
        let (status, body) = update(
            &app,
            json!({"voicemail": {"status": "ENABLED", "triggers": ["REJECT"],
                "audio": {"default": {"announcement_media_id": id}}}}),
        )
        .await;
        assert_invalid(
            status,
            &body,
            "must be audio this number uploaded with use_case=call_voicemail_announcement",
        );
    }
    assert!(calling(&app).await.get("voicemail").is_none());
}

#[tokio::test]
async fn announcement_uploads_are_ogg_only_and_cannot_be_sent() {
    let app = router(state());
    let (status, body) = upload(
        &app,
        "audio/mpeg",
        b"ID3\x04\0\0\0\0\0\0",
        &[
            ("messaging_product", "whatsapp"),
            ("use_case", "call_voicemail_announcement"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"]["error_data"]["details"]
            .as_str()
            .unwrap()
            .contains("audio/ogg"),
        "{body}"
    );
    let (status, body) = upload(
        &app,
        "audio/ogg",
        OGG,
        &[("messaging_product", "whatsapp"), ("use_case", "ringtone")],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"]["error_data"]["details"]
            .as_str()
            .unwrap()
            .contains("use_case"),
        "{body}"
    );

    let id = announcement(&app).await;
    let (status, body) = call(
        &app,
        Method::POST,
        "/messages",
        Some(json!({"messaging_product": "whatsapp", "to": "15551230001",
            "type": "audio", "audio": {"id": id}})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], 131_009, "{body}");
    assert!(
        body["error"]["error_data"]["details"]
            .as_str()
            .unwrap()
            .contains("cannot be sent as a message"),
        "{body}"
    );
}

#[tokio::test]
async fn codecs_and_voicemail_survive_a_checkpoint_restore() {
    let state = state();
    let app = router(state.clone());
    let id: u64 = announcement(&app).await.parse().unwrap();
    update(&app, json!({"audio": {"additional_codecs": ["PCMU"]}})).await;
    update(
        &app,
        json!({"voicemail": {"status": "ENABLED", "triggers": ["REJECT"],
            "audio": {"default": {"announcement_media_id": id}}}}),
    )
    .await;
    let before = calling(&app).await;
    let file = std::env::temp_dir().join(format!(
        "palomar-calling-voicemail-{}.json",
        std::process::id()
    ));
    state.save_checkpoint(&file).unwrap();
    let restored = self::state();
    restored.restore_checkpoint(&file).unwrap();
    let restored = router(restored);
    assert_eq!(calling(&restored).await, before);
    // The restored upload is still recognized as an announcement.
    let (status, body) = call(
        &restored,
        Method::POST,
        "/messages",
        Some(json!({"messaging_product": "whatsapp", "to": "15551230001",
            "type": "audio", "audio": {"id": id.to_string()}})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    std::fs::remove_file(&file).unwrap();
    let _ = std::fs::remove_dir_all(file.with_extension("json.media"));
}
