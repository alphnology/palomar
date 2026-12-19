//! Synthetic bundles transport validated resources/media, never callback credentials or workers.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{config::Config, persistence::SharingPolicy, router, state::AppState};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const PHONE: &str = "/v26.0/1000000000000201";
fn application(args: &[&str]) -> (Router, AppState) {
    application_with_secret(args, "emulator-app-secret")
}
fn application_with_secret(args: &[&str], secret: &str) -> (Router, AppState) {
    let args = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(std::iter::once("palomar").chain(args.iter().copied()));
    let state = AppState::new(
        Config::from_arg_matches(&args)
            .unwrap()
            .with_app_secret(secret.into())
            .unwrap(),
    )
    .unwrap();
    (router(state.clone()), state)
}
async fn call(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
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
    (
        status,
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
}
async fn upload(app: &Router) -> String {
    let body = "--media\r\nContent-Disposition: form-data; name=\"messaging_product\"\r\n\r\nwhatsapp\r\n--media\r\nContent-Disposition: form-data; name=\"file\"; filename=\"fixture.txt\"\r\nContent-Type: text/plain\r\n\r\nsynthetic fixture\r\n--media--\r\n";
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("{PHONE}/media"))
                .header("host", "localhost:4590")
                .header("authorization", "Bearer EMULATOR_TOKEN")
                .header("content-type", "multipart/form-data; boundary=media")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let value: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    value["id"].as_str().unwrap().into()
}
fn export(state: &AppState) -> Value {
    serde_json::from_slice(
        &state
            .export_reproduction_bundle(SharingPolicy::SyntheticOnly)
            .unwrap(),
    )
    .unwrap()
}
fn rehash(bundle: &mut Value) {
    bundle["manifest_sha256"] = json!(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&bundle["manifest"]).unwrap())
    ));
}

#[tokio::test]
async fn export_requires_explicit_synthetic_consent_and_returns_a_private_attachment() {
    let (app, _) = application(&[]);
    for body in [
        json!({}),
        json!({"policy":"production"}),
        json!({"policy":"synthetic-only","include_secrets":true}),
    ] {
        assert_eq!(
            call(&app, Method::POST, "/_palomar/bundles/export", Some(body))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/_palomar/bundles/export")
                .header("host", "localhost:4590")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"policy":"synthetic-only"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert!(
        response.headers()["content-disposition"]
            .to_str()
            .unwrap()
            .contains("attachment")
    );
}

#[tokio::test]
async fn bundles_round_trip_media_to_an_isolated_instance_with_new_download_urls() {
    let (source, state) = application_with_secret(&[], "source-secret");
    let id = upload(&source).await;
    let old_metadata = call(&source, Method::GET, &format!("/v26.0/{id}"), None)
        .await
        .1;
    let bytes = state
        .export_reproduction_bundle(SharingPolicy::SyntheticOnly)
        .unwrap();
    let (target, target_state) = application_with_secret(&[], "target-secret");
    target_state.import_reproduction_bundle(&bytes).unwrap();
    let old_url = reqwest::Url::parse(old_metadata["url"].as_str().unwrap()).unwrap();
    let rejected = target
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("{}?{}", old_url.path(), old_url.query().unwrap()))
                .header("host", "localhost:4590")
                .header("authorization", "Bearer EMULATOR_TOKEN")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_ne!(rejected.status(), StatusCode::OK);
    let (status, metadata) = call(&target, Method::GET, &format!("/v26.0/{id}"), None).await;
    assert_eq!(status, StatusCode::OK);
    let url = reqwest::Url::parse(metadata["url"].as_str().unwrap()).unwrap();
    let response = target
        .oneshot(
            Request::builder()
                .uri(format!("{}?{}", url.path(), url.query().unwrap()))
                .header("host", "localhost:4590")
                .header("authorization", "Bearer EMULATOR_TOKEN")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.into_body().collect().await.unwrap().to_bytes(),
        "synthetic fixture"
    );
}

#[tokio::test]
async fn corrupt_duplicate_missing_or_unreferenced_blobs_leave_live_state_unchanged() {
    let (source, state) = application(&[]);
    upload(&source).await;
    let bundle = export(&state);
    let (target, target_state) = application(&[]);
    let before = call(&target, Method::GET, "/_palomar/state", None).await.1;
    let mut variants = Vec::new();
    let mut corrupt = bundle.clone();
    corrupt["blobs"][0]["base64"] = "Zm9yZ2Vk".into();
    variants.push(corrupt);
    let mut duplicate = bundle.clone();
    duplicate["blobs"]
        .as_array_mut()
        .unwrap()
        .push(bundle["blobs"][0].clone());
    variants.push(duplicate);
    let mut missing = bundle.clone();
    missing["blobs"] = json!([]);
    variants.push(missing);
    let mut path = bundle.clone();
    path["blobs"][0]["sha256"] = "../../state.json".into();
    variants.push(path);
    let mut orphan = bundle.clone();
    orphan["manifest"]["data"]["media"] = json!({});
    rehash(&mut orphan);
    variants.push(orphan);
    for variant in variants {
        assert!(
            target_state
                .import_reproduction_bundle(&serde_json::to_vec(&variant).unwrap())
                .is_err()
        );
        assert_eq!(
            call(&target, Method::GET, "/_palomar/state", None).await.1,
            before
        );
    }
}

#[tokio::test]
async fn manifests_reject_tampering_versions_unknown_fields_and_bad_owner_references_atomically() {
    let (_, source) = application(&[]);
    let bundle = export(&source);
    let (target, state) = application(&[]);
    let before = call(&target, Method::GET, "/_palomar/state", None).await.1;
    for variant in 0..5 {
        let mut changed = bundle.clone();
        match variant {
            0 => changed["manifest"]["next_id"] = 99.into(),
            1 => changed["version"] = 2.into(),
            2 => changed["unexpected"] = true.into(),
            3 => {
                changed["manifest"]["data"]["wabas"]["1000000000000101"]["business_id"] =
                    "foreign".into();
                rehash(&mut changed);
            }
            _ => {
                changed["manifest"]["unknown_legacy_field"] = true.into();
                rehash(&mut changed);
            }
        }
        assert!(
            state
                .import_reproduction_bundle(&serde_json::to_vec(&changed).unwrap())
                .is_err(),
            "accepted invalid variant {variant}"
        );
        assert_eq!(
            call(&target, Method::GET, "/_palomar/state", None).await.1,
            before
        );
    }
}

#[tokio::test]
async fn secrets_and_captures_are_omitted_and_import_revokes_issued_credentials() {
    let (app, source) = application(&[]);
    assert_eq!(
        call(&app, Method::POST, PHONE, Some(json!({"pin":"091827"})))
            .await
            .0,
        StatusCode::OK
    );
    let issued = call(
        &app,
        Method::POST,
        "/_palomar/credentials",
        Some(json!({"name":"test","waba_id":"1000000000000101","access":"read_write"})),
    )
    .await
    .1;
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/_palomar/sessions/15551230001/messages",
            Some(json!({"type":"text","text":{"body":"synthetic inbound"}}))
        )
        .await
        .0,
        StatusCode::OK
    );
    assert!(
        !call(&app, Method::GET, "/_palomar/state", None).await.1["data"]["webhooks"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let bundle = export(&source);
    assert_eq!(bundle["manifest"]["pins"], json!({}));
    assert_eq!(bundle["manifest"]["callbacks"], json!({}));
    assert_eq!(bundle["manifest"]["data"]["webhooks"], json!([]));
    assert!(!bundle.to_string().contains("091827"));
    assert!(
        !bundle
            .to_string()
            .contains(issued["access_token"].as_str().unwrap())
    );
    source
        .import_reproduction_bundle(&serde_json::to_vec(&bundle).unwrap())
        .unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .uri(PHONE)
                .header("host", "localhost:4590")
                .header(
                    "authorization",
                    format!("Bearer {}", issued["access_token"].as_str().unwrap()),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn import_rejects_private_pin_maps_even_with_a_recomputed_manifest_checksum() {
    let (_, state) = application(&[]);
    let mut bundle = export(&state);
    bundle["manifest"]["pins"] = json!({"1000000000000201":"091827"});
    rehash(&mut bundle);
    assert!(
        state
            .import_reproduction_bundle(&serde_json::to_vec(&bundle).unwrap())
            .is_err()
    );
}

#[tokio::test]
async fn pending_messages_are_recovered_without_resuming_callbacks_or_delivery() {
    let (app, source) = application(&["--sent-delay-ms", "60000"]);
    let (status, _) = call(&app,Method::POST,&format!("{PHONE}/messages"),Some(json!({"messaging_product":"whatsapp","to":"15551230001","type":"text","text":{"body":"pending"}}))).await;
    assert_eq!(status, StatusCode::OK);
    let (_, target) = application(&[]);
    target
        .import_reproduction_bundle(
            &source
                .export_reproduction_bundle(SharingPolicy::SyntheticOnly)
                .unwrap(),
        )
        .unwrap();
    let target_app = router(target.clone());
    let state = call(&target_app, Method::GET, "/_palomar/state", None)
        .await
        .1;
    assert_eq!(state["data"]["messages"][0]["status"], "failed");
    assert_eq!(state["data"]["messages"][0]["error"]["code"], 131_000);
    assert_eq!(state["data"]["webhooks"], json!([]));
}

#[tokio::test]
async fn truncated_oversized_and_non_bundle_inputs_are_rejected() {
    let (_, state) = application(&[]);
    for bytes in [b"{".as_slice(), b"[]", b"null", b"{}"] {
        assert!(state.import_reproduction_bundle(bytes).is_err());
    }
    assert!(
        state
            .import_reproduction_bundle(&vec![b' '; 64 * 1024 * 1024 + 1])
            .is_err()
    );
}

#[tokio::test]
async fn http_import_uses_the_same_atomic_validation_and_restore_path() {
    let (_, source) = application(&[]);
    let (target, _) = application(&[]);
    assert_eq!(
        call(
            &target,
            Method::POST,
            "/_palomar/bundles/import",
            Some(export(&source))
        )
        .await,
        (StatusCode::OK, json!({"success":true}))
    );
    assert_eq!(
        call(
            &target,
            Method::POST,
            "/_palomar/bundles/import",
            Some(json!({}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}
