//! Flow management contracts exercise ownership, assets, lifecycle errors, and checkpoint integrity.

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

const COLLECTION: &str = "/v26.0/1000000000000101/flows";

fn application_with_state() -> (Router, AppState) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--no-auto-review-templates"]);
    let state = AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap();
    (router(state.clone()), state)
}
async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    (
        status,
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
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
    send(app, request).await
}
fn application() -> Router {
    application_with_state().0
}
fn definition() -> Value {
    json!({"version":"7.3","screens":[{"id":"WELCOME","terminal":true,"layout":{"type":"SingleColumnLayout","children":[{"type":"TextBody","text":"Welcome"},{"type":"Footer","label":"Done","on-click-action":{"name":"complete","payload":{}}}]}}]})
}
async fn create(app: &Router, name: &str) -> String {
    let (status, value) = call(
        app,
        Method::POST,
        COLLECTION,
        Some(json!({"name":name,"categories":["SURVEY"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    value["id"].as_str().unwrap().into()
}
async fn details(app: &Router, id: &str) -> Value {
    call(app, Method::GET, &format!("/v26.0/{id}"), None)
        .await
        .1
}
async fn asset(app: &Router, id: &str, text: &str) -> (StatusCode, Value) {
    let body = format!(
        "--flow\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\nflow.json\r\n--flow\r\nContent-Disposition: form-data; name=\"asset_type\"\r\n\r\nFLOW_JSON\r\n--flow\r\nContent-Disposition: form-data; name=\"file\"; filename=\"flow.json\"\r\nContent-Type: application/json\r\n\r\n{text}\r\n--flow--\r\n"
    );
    send(
        app,
        Request::builder()
            .header("host", "localhost:4590")
            .method(Method::POST)
            .uri(format!("/v26.0/{id}/assets"))
            .header("authorization", "Bearer EMULATOR_TOKEN")
            .header("content-type", "multipart/form-data; boundary=flow")
            .body(Body::from(body))
            .unwrap(),
    )
    .await
}

#[tokio::test]
async fn flows_round_trip_metadata_assets_clone_and_monotonic_lifecycle() {
    let app = application();
    let id = create(&app, "Survey").await;
    assert_eq!(details(&app, &id).await["status"], "DRAFT");
    assert_eq!(
        call(&app, Method::POST, &format!("/v26.0/{id}/publish"), None)
            .await
            .1["error"]["code"],
        139_002
    );
    let raw = definition().to_string();
    assert_eq!(
        asset(&app, &id, &raw).await,
        (
            StatusCode::OK,
            json!({"success":true,"validation_errors":[]})
        )
    );
    assert_eq!(details(&app, &id).await["json_version"], "7.3");
    let listed = call(&app, Method::GET, &format!("/v26.0/{id}/assets"), None)
        .await
        .1;
    let url: reqwest::Url = listed["data"][0]["download_url"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(url.query().is_none());
    assert_eq!(
        call(&app, Method::GET, url.path(), None).await.1,
        definition()
    );
    assert_eq!(
        call(&app, Method::POST, &format!("/v26.0/{id}/publish"), None)
            .await
            .1,
        json!({"success":true})
    );
    for (method, suffix, body, code) in [
        (Method::POST, "", Some(json!({"name":"Changed"})), 139_001),
        (Method::POST, "/publish", None, 139_002),
        (Method::DELETE, "", None, 139_004),
    ] {
        assert_eq!(
            call(&app, method, &format!("/v26.0/{id}{suffix}"), body)
                .await
                .1["error"]["code"],
            code
        );
    }
    assert_eq!(asset(&app, &id, &raw).await.1["error"]["code"], 139_001);
    let (status, clone) = call(
        &app,
        Method::POST,
        COLLECTION,
        Some(json!({"name":"Cloned","categories":["CONTACT_US"],"clone_flow_id":id})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{clone}");
    let clone = clone["id"].as_str().unwrap();
    assert_eq!(details(&app, clone).await["status"], "DRAFT");
    assert_eq!(details(&app, clone).await["json_version"], "7.3");
    assert_eq!(
        call(&app, Method::DELETE, &format!("/v26.0/{clone}"), None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::POST, &format!("/v26.0/{id}/deprecate"), None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(details(&app, &id).await["status"], "DEPRECATED");
    assert_eq!(
        call(&app, Method::POST, &format!("/v26.0/{id}/deprecate"), None)
            .await
            .1["error"]["code"],
        139_003
    );
}

#[tokio::test]
async fn flow_json_errors_are_retained_and_block_publishing_until_fixed() {
    let app = application();
    let id = create(&app, "Validation").await;
    let mut missing_target = definition();
    missing_target["screens"][0]["layout"]["children"][1]["on-click-action"] =
        json!({"name":"navigate","next":{"type":"screen","name":"MISSING"}});
    for invalid in [
        "{".into(),
        json!({"version":"7.3","screens":[]}).to_string(),
        missing_target.to_string(),
    ] {
        let (status, response) = asset(&app, &id, &invalid).await;
        assert_eq!(status, StatusCode::OK, "{response}");
        // As in Meta's examples: the definition is saved, and errors sit beside success.
        assert_eq!(response["success"], true);
        let errors = response["validation_errors"].as_array().unwrap();
        assert!(!errors.is_empty());
        assert!(
            errors
                .iter()
                .all(|error| error["error_type"] == "FLOW_JSON_ERROR"
                    && error["pointers"].is_array())
        );
        assert_eq!(
            details(&app, &id).await["validation_errors"],
            response["validation_errors"]
        );
        assert_eq!(
            call(&app, Method::POST, &format!("/v26.0/{id}/publish"), None)
                .await
                .1["error"]["code"],
            139_002
        );
    }
    // Structural errors point at the failing path; syntax errors carry a position.
    let (_, empty) = asset(
        &app,
        &id,
        &json!({"version":"7.3","screens":[]}).to_string(),
    )
    .await;
    assert_eq!(
        empty["validation_errors"][0]["pointers"][0]["path"],
        "screens"
    );
    let (_, missing) = asset(&app, &id, &missing_target.to_string()).await;
    assert_eq!(
        missing["validation_errors"][0]["pointers"][0]["path"],
        "screens[0].layout.children[1].on-click-action.next"
    );
    let (_, syntax) = asset(&app, &id, "{").await;
    assert_eq!(syntax["validation_errors"][0]["line_start"], 1);
    assert_eq!(syntax["validation_errors"][0]["pointers"], json!([]));
    assert_eq!(
        asset(&app, &id, &"x".repeat(256 * 1024 + 1)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        asset(&app, &id, &definition().to_string()).await.1["validation_errors"],
        json!([])
    );
    assert_eq!(
        call(&app, Method::POST, &format!("/v26.0/{id}/publish"), None)
            .await
            .0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn flow_error_pointers_do_not_expand_large_keys_into_live_metadata() {
    let app = application();
    let id = create(&app, "Bounded errors").await;
    let mut value = definition();
    let actions: Vec<_> = (0..120).map(|_| json!({"on-click-action":{"name":"navigate","next":{"type":"screen","name":"MISSING"}}})).collect();
    value["data"] = json!({"x".repeat(4096): actions});
    let (status, response) = asset(&app, &id, &value.to_string()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(response["validation_errors"].as_array().unwrap().len(), 100);
    // Metadata is broadcast and checkpointed; repeated paths must stay small even
    // when the submitted definition contains unusually long property names.
    assert!(response["validation_errors"].to_string().len() < 64 * 1024);
}

#[tokio::test]
async fn flow_paging_preserves_fields_and_rejects_cross_account_clones() {
    let app = application();
    let first = create(&app, "First").await;
    let second = create(&app, "Second").await;
    let page = call(
        &app,
        Method::GET,
        &format!("{COLLECTION}?limit=1&fields=name,status&access_token=EMULATOR_TOKEN"),
        None,
    )
    .await
    .1;
    assert_eq!(
        page["data"],
        json!([{"id":first,"name":"First","status":"DRAFT"}])
    );
    let next = page["paging"]["next"].as_str().unwrap();
    assert!(!next.contains("access_token"));
    let url: reqwest::Url = next.parse().unwrap();
    assert!(page["paging"].get("previous").is_none());
    let later = call(
        &app,
        Method::GET,
        &format!("{}?{}", url.path(), url.query().unwrap()),
        None,
    )
    .await
    .1;
    assert_eq!(later["data"][0]["id"], second);
    assert!(later["paging"].get("next").is_none());
    // The before cursor and previous link page back to the first Flow.
    let previous: reqwest::Url = later["paging"]["previous"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let earlier = call(
        &app,
        Method::GET,
        &format!("{}?{}", previous.path(), previous.query().unwrap()),
        None,
    )
    .await
    .1;
    assert_eq!(earlier["data"], page["data"]);
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("{COLLECTION}?after=palomar-flow-{first}&before=palomar-flow-{second}"),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let other = call(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Other"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let other_path = format!("/v26.0/{other}/flows");
    assert_eq!(
        call(&app, Method::GET, &other_path, None).await.1["data"],
        json!([])
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            &other_path,
            Some(json!({"name":"Bad clone","categories":["SURVEY"],"clone_flow_id":first}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let owned = call(
        &app,
        Method::POST,
        &other_path,
        Some(json!({"name":"Owned","categories":["SURVEY"]})),
    )
    .await;
    assert_eq!(owned.0, StatusCode::OK, "{}", owned.1);
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("/_palomar/wabas/{other}"),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn same_length_asset_uploads_advance_the_asset_revision() {
    let (app, _) = application_with_state();
    let id = create(&app, "Revisions").await;
    let revision = |app: Router, id: String| async move {
        let snapshot = call(&app, Method::GET, "/_palomar/state", None).await.1;
        snapshot["data"]["flows"][&id].clone()
    };
    assert_eq!(revision(app.clone(), id.clone()).await["asset_revision"], 0);
    let mut renamed = definition();
    // Same byte length, different text: only the revision tells clients to refetch.
    for title in ["Hello", "Hallo"] {
        renamed["screens"][0]["title"] = json!(title);
        assert_eq!(
            asset(&app, &id, &renamed.to_string()).await.0,
            StatusCode::OK
        );
    }
    let flow = revision(app, id).await;
    assert_eq!(flow["asset_revision"], 2, "{flow}");
}

#[tokio::test]
async fn flow_checkpoint_round_trip_retains_assets_and_rejects_tampered_ownership() {
    let (app, state) = application_with_state();
    let id = create(&app, "Persisted").await;
    asset(&app, &id, &definition().to_string()).await;
    call(&app, Method::POST, &format!("/v26.0/{id}/publish"), None).await;
    let path = std::env::temp_dir().join(format!("palomar-flows-{}.json", std::process::id()));
    state.save_checkpoint(&path).unwrap();
    let (_, restored) = application_with_state();
    restored.restore_checkpoint(&path).unwrap();
    let restored_app = router(restored.clone());
    assert_eq!(details(&restored_app, &id).await, details(&app, &id).await);
    let next = create(&restored_app, "New").await;
    assert!(next > id);
    let mut checkpoint: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    // The definition is persisted apart from the snapshot-shaped data.
    assert_eq!(checkpoint["flow_assets"][&id], definition().to_string());
    let snapshot = call(&restored_app, Method::GET, "/_palomar/state", None)
        .await
        .1;
    assert_eq!(
        snapshot["data"]["flows"][&id]["asset_bytes"],
        definition().to_string().len()
    );
    let mut orphan = checkpoint.clone();
    orphan["flow_assets"]["9999999999999999"] = json!("{}");
    std::fs::write(&path, orphan.to_string()).unwrap();
    assert!(restored.restore_checkpoint(&path).is_err());
    checkpoint["data"]["flows"][&id]["waba_id"] = json!("missing");
    std::fs::write(&path, checkpoint.to_string()).unwrap();
    assert!(restored.restore_checkpoint(&path).is_err());
    assert_eq!(details(&restored_app, &id).await["status"], "PUBLISHED");
    call(&restored_app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(
        call(&restored_app, Method::GET, COLLECTION, None).await.1["data"],
        json!([])
    );
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(path.with_extension("json.media")).unwrap();
}

#[tokio::test]
async fn checkpoint_restore_rejects_missing_or_inconsistent_draft_assets() {
    let (app, state) = application_with_state();
    let id = create(&app, "Draft asset").await;
    asset(&app, &id, &definition().to_string()).await;
    let path = std::env::temp_dir().join(format!(
        "palomar-flow-asset-integrity-{}.json",
        std::process::id()
    ));
    state.save_checkpoint(&path).unwrap();
    let checkpoint: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let before = call(&app, Method::GET, "/_palomar/state", None).await.1["data"].clone();
    let mut missing = checkpoint.clone();
    missing["flow_assets"].as_object_mut().unwrap().remove(&id);
    let mut wrong_size = checkpoint.clone();
    wrong_size["data"]["flows"][&id]["asset_bytes"] = json!(1);
    let mut unexpected = checkpoint;
    unexpected["data"]["flows"][&id]["asset_bytes"] = Value::Null;
    for corrupt in [missing, wrong_size, unexpected] {
        std::fs::write(&path, corrupt.to_string()).unwrap();
        assert!(state.restore_checkpoint(&path).is_err());
        assert_eq!(
            call(&app, Method::GET, "/_palomar/state", None).await.1["data"],
            before
        );
    }
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(path.with_extension("json.media")).unwrap();
}

#[tokio::test]
async fn create_flow_with_invalid_inline_json_saves_a_draft_and_endpoint_flows_cannot_publish_yet()
{
    let app = application();
    let body = json!({"name":"Inline","categories":["SURVEY"],"flow_json":definition().to_string(),"publish":true});
    let (status, created) = call(&app, Method::POST, COLLECTION, Some(body.clone())).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(
        details(&app, created["id"].as_str().unwrap()).await["status"],
        "PUBLISHED"
    );
    // Meta publishes only valid JSON; an invalid definition is saved as a draft.
    let mut invalid = body.clone();
    invalid["flow_json"] = json!("{}");
    let (status, draft) = call(&app, Method::POST, COLLECTION, Some(invalid)).await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    assert_eq!(draft["success"], true);
    assert!(!draft["validation_errors"].as_array().unwrap().is_empty());
    assert_eq!(
        details(&app, draft["id"].as_str().unwrap()).await["status"],
        "DRAFT"
    );
    let mut endpoint = body;
    endpoint["endpoint_uri"] = json!("https://example.test/exchange");
    assert_eq!(
        call(&app, Method::POST, COLLECTION, Some(endpoint)).await.1["error"]["code"],
        139_002
    );
    assert_eq!(
        call(&app, Method::GET, COLLECTION, None).await.1["data"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn an_empty_endpoint_uri_clears_a_draft_endpoint() {
    let app = application();
    let (_, created) = call(
        &app,
        Method::POST,
        COLLECTION,
        Some(json!({"name":"Endpoint","categories":["SURVEY"],"endpoint_uri":"https://example.test/exchange"})),
    )
    .await;
    let id = created["id"].as_str().unwrap();
    assert_eq!(
        details(&app, id).await["endpoint_uri"],
        "https://example.test/exchange"
    );
    let path = format!("/v26.0/{id}");
    let (status, body) = call(&app, Method::POST, &path, Some(json!({"endpoint_uri":""}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(details(&app, id).await["endpoint_uri"], Value::Null);
}

#[tokio::test]
async fn scoped_credentials_enforce_flow_ownership_and_asset_download_access() {
    let app = application();
    let id = create(&app, "Private").await;
    asset(&app, &id, &definition().to_string()).await;
    let other = call(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Other"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for (waba, access, read, write) in [
        (
            "1000000000000101",
            "read_only",
            StatusCode::OK,
            StatusCode::FORBIDDEN,
        ),
        (
            "1000000000000101",
            "read_write",
            StatusCode::OK,
            StatusCode::OK,
        ),
        (
            other.as_str(),
            "read_write",
            StatusCode::FORBIDDEN,
            StatusCode::FORBIDDEN,
        ),
    ] {
        let issued = call(
            &app,
            Method::POST,
            "/_palomar/credentials",
            Some(json!({"name":"Flow client","waba_id":waba,"access":access})),
        )
        .await
        .1;
        let token = issued["access_token"].as_str().unwrap();
        for path in [
            format!("/v26.0/{id}"),
            format!("/_palomar/flows/{id}/asset"),
        ] {
            let request = Request::builder()
                .header("host", "localhost:4590")
                .header("authorization", format!("Bearer {token}"))
                .uri(path)
                .body(Body::empty())
                .unwrap();
            assert_eq!(send(&app, request).await.0, read);
        }
        let request = Request::builder()
            .header("host", "localhost:4590")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .method(Method::POST)
            .uri(format!("/v26.0/{id}"))
            .body(Body::from(json!({"name":"Updated"}).to_string()))
            .unwrap();
        assert_eq!(send(&app, request).await.0, write);
    }
    let no_token = Request::builder()
        .header("host", "localhost:4590")
        .uri(format!("/_palomar/flows/{id}/asset"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, no_token).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test(start_paused = true)]
async fn reset_cancels_pending_flow_uploads_without_reviving_deleted_records() {
    let app = application();
    let id = create(&app, "Reset").await;
    let (started, observed) = tokio::sync::oneshot::channel();
    let body = Body::new(Body::empty().with_trailers(async move {
        started.send(()).unwrap();
        std::future::pending().await
    }));
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("/v26.0/{id}/assets"))
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "multipart/form-data; boundary=flow")
        .body(body)
        .unwrap();
    let other = app.clone();
    let pending = tokio::spawn(async move { send(&other, request).await });
    observed.await.unwrap();
    call(&app, Method::POST, "/_palomar/reset", None).await;
    let response = tokio::time::timeout(std::time::Duration::from_secs(1), pending)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(response.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        call(&app, Method::GET, COLLECTION, None).await.1["data"],
        json!([])
    );
    assert!(create(&app, "After reset").await > id);
}

#[tokio::test]
async fn flow_capacity_and_metadata_validation_do_not_replace_existing_records() {
    let app = application();
    for body in [
        json!({"name":"","categories":["SURVEY"]}),
        json!({"name":"Bad","categories":[]}),
        json!({"name":"Bad","categories":["SURVEY","SURVEY"]}),
        json!({"name":"Bad","categories":["UNSUPPORTED"]}),
        json!({"name":"Bad","categories":["SURVEY"],"endpoint_uri":"https://user:secret@example.test"}),
    ] {
        assert_eq!(
            call(&app, Method::POST, COLLECTION, Some(body)).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    for index in 0..64 {
        create(&app, &format!("Flow {index}")).await;
    }
    assert_eq!(
        call(
            &app,
            Method::POST,
            COLLECTION,
            Some(json!({"name":"Overflow","categories":["SURVEY"]}))
        )
        .await
        .0,
        StatusCode::TOO_MANY_REQUESTS
    );
    let listed = call(&app, Method::GET, &format!("{COLLECTION}?limit=100"), None)
        .await
        .1;
    assert_eq!(listed["data"].as_array().unwrap().len(), 64);
    let id = listed["data"][0]["id"].as_str().unwrap();
    let before = details(&app, id).await;
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v26.0/{id}"),
            Some(json!({"name":"Good","categories":[]}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(details(&app, id).await, before);
}

#[tokio::test]
async fn plain_http_endpoints_need_the_local_development_opt_in() {
    let body =
        json!({"name":"Local","categories":["SURVEY"],"endpoint_uri":"http://127.0.0.1:9000/flow"});
    // Meta requires HTTPS endpoints, so Palomar rejects HTTP by default.
    let (status, value) = call(&application(), Method::POST, COLLECTION, Some(body.clone())).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    assert!(
        value.to_string().contains("--allow-http-flow-endpoints"),
        "{value}"
    );
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--allow-http-flow-endpoints"]);
    let local = router(AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap());
    let (status, value) = call(&local, Method::POST, COLLECTION, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    // The opt-in is for loopback only.
    let remote =
        json!({"name":"Remote","categories":["SURVEY"],"endpoint_uri":"http://example.test/flow"});
    assert_eq!(
        call(&local, Method::POST, COLLECTION, Some(remote)).await.0,
        StatusCode::BAD_REQUEST
    );
}
#[tokio::test]
async fn clones_recheck_an_inherited_http_endpoint_against_the_current_flag() {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--allow-http-flow-endpoints"]);
    let state = AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap();
    let app = router(state.clone());
    let (status, value) = call(
        &app,
        Method::POST,
        COLLECTION,
        Some(json!({"name":"Loopback","categories":["SURVEY"],"endpoint_uri":"http://127.0.0.1:9/flow"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let source = value["id"].as_str().unwrap().to_owned();
    let clone = json!({"name":"Copy","categories":["SURVEY"],"clone_flow_id":source});
    assert_eq!(
        call(&app, Method::POST, COLLECTION, Some(clone.clone()))
            .await
            .0,
        StatusCode::OK
    );
    // Restarted without the flag, the stored record restores but cannot be cloned.
    let path = std::env::temp_dir().join(format!("palomar-flow-clone-{}.json", std::process::id()));
    state.save_checkpoint(&path).unwrap();
    let (strict, restored) = application_with_state();
    restored.restore_checkpoint(&path).unwrap();
    std::fs::remove_file(&path).ok();
    let (status, value) = call(&strict, Method::POST, COLLECTION, Some(clone)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    assert!(
        value.to_string().contains("allow-http-flow-endpoints"),
        "{value}"
    );
}

#[tokio::test]
async fn flow_asset_upload_accepts_a_multipart_access_token() {
    let app = application();
    let id = create(&app, "Multipart token").await;
    let upload = |token: &str| {
        let body = format!(
            "--flow\r\nContent-Disposition: form-data; name=\"access_token\"\r\n\r\n{token}\r\n--flow\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\nflow.json\r\n--flow\r\nContent-Disposition: form-data; name=\"asset_type\"\r\n\r\nFLOW_JSON\r\n--flow\r\nContent-Disposition: form-data; name=\"file\"; filename=\"flow.json\"\r\nContent-Type: application/json\r\n\r\n{}\r\n--flow--\r\n",
            definition()
        );
        Request::builder()
            .header("host", "localhost:4590")
            .method(Method::POST)
            .uri(format!("/v26.0/{id}/assets"))
            .header("content-type", "multipart/form-data; boundary=flow")
            .body(Body::from(body))
            .unwrap()
    };
    let (status, value) = send(&app, upload("EMULATOR_TOKEN")).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert_eq!(value["success"], true);
    // A reserved scoped token that was never issued is still rejected.
    let (status, value) = send(&app, upload("palomar_scoped_unknown")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{value}");
}
