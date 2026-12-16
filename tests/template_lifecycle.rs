//! Template archive, unarchive, unpause, groups and migration follow Meta's guides.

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

const WABA: &str = "/v26.0/1000000000000101/message_templates";
#[derive(Debug)]
struct FixedClock;
impl Clock for FixedClock {
    fn now_seconds(&self) -> u64 {
        1_700_000_000
    }
}
fn application(args: &[&str]) -> (Router, AppState) {
    let args = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(std::iter::once("palomar").chain(args.iter().copied()));
    let state = AppState::with_clock(
        Config::from_arg_matches(&args).unwrap(),
        Arc::new(FixedClock),
    );
    (router(state.clone()), state)
}
fn manual() -> Router {
    application(&["--no-auto-review-templates"]).0
}
fn draft(name: &str, language: &str) -> Value {
    json!({"name":name,"language":language,"category":"UTILITY","components":[{"type":"BODY","text":"Hello world"}]})
}
async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    call_as(app, "EMULATOR_TOKEN", method, uri, body).await
}
async fn call_as(
    app: &Router,
    token: &str,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    (
        status,
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
}
async fn create(app: &Router, name: &str, language: &str) -> String {
    let (status, body) = call(app, Method::POST, WABA, Some(draft(name, language))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "PENDING");
    body["id"].as_str().unwrap().into()
}
async fn get(app: &Router, id: &str) -> Value {
    call(app, Method::GET, &format!("/v26.0/{id}"), None)
        .await
        .1
}
async fn review(app: &Router, id: &str, status: &str) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        &format!("/_palomar/templates/{id}/review"),
        Some(json!({"status":status})),
    )
    .await
}
async fn webhooks(app: &Router) -> Value {
    call(app, Method::GET, "/_palomar/webhooks", None).await.1["data"].clone()
}
fn status_events(hooks: &Value) -> Vec<Value> {
    hooks
        .as_array()
        .unwrap()
        .iter()
        .map(|hook| {
            let body: Value = serde_json::from_str(hook["body"].as_str().unwrap()).unwrap();
            body["entry"][0]["changes"][0]["value"].clone()
        })
        .filter(|value| value.get("message_template_id").is_some())
        .collect()
}
const ARCHIVE: &str = "/v26.0/1000000000000101/message_templates/archive";
const UNARCHIVE: &str = "/v26.0/1000000000000101/message_templates/unarchive";

#[tokio::test]
async fn archive_and_unarchive_report_each_template_and_restore_its_status() {
    let app = manual();
    let approved = create(&app, "order_ready", "en_US").await;
    let rejected = create(&app, "order_late", "en_US").await;
    let pending = create(&app, "order_new", "en_US").await;
    review(&app, &approved, "APPROVED").await;
    review(&app, &rejected, "REJECTED").await;
    let before = status_events(&webhooks(&app).await).len();
    let (status, body) = call(
        &app,
        Method::POST,
        ARCHIVE,
        Some(json!({"hsm_ids":[approved, rejected, pending, "999"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["archived_templates"], json!([approved, rejected]));
    assert_eq!(
        body["failed_templates"][&pending],
        "Only approved or rejected templates can be archived"
    );
    assert!(body["failed_templates"]["999"].is_string(), "{body}");
    assert_eq!(get(&app, &approved).await["status"], "ARCHIVED");
    assert!(get(&app, &approved).await.get("previous_status").is_none());
    let listed = call(&app, Method::GET, &format!("{WABA}?status=ARCHIVED"), None)
        .await
        .1;
    assert_eq!(listed["data"].as_array().unwrap().len(), 2, "{listed}");
    let send = json!({"messaging_product":"whatsapp","to":"15551230001","type":"template","template":{"name":"order_ready","language":{"code":"en_US"}}});
    let (status, refused) = call(
        &app,
        Method::POST,
        "/v26.0/1000000000000201/messages",
        Some(send.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(refused["error"]["code"], 132_001, "{refused}");
    let events = status_events(&webhooks(&app).await);
    let archived = &events[before..];
    assert_eq!(archived.len(), 2);
    assert!(
        archived
            .iter()
            .all(|value| value["event"] == "ARCHIVED" && value["reason"].is_null())
    );

    let (status, body) = call(
        &app,
        Method::POST,
        UNARCHIVE,
        Some(json!({"hsm_ids":[rejected, approved, pending]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["unarchived_templates"], json!([rejected, approved]));
    assert_eq!(
        body["failed_templates"][&pending],
        "Template is not archived"
    );
    assert_eq!(get(&app, &rejected).await["status"], "REJECTED");
    assert_eq!(
        get(&app, &rejected).await["rejected_reason"],
        "INVALID_FORMAT"
    );
    assert_eq!(get(&app, &approved).await["status"], "APPROVED");
    let events = status_events(&webhooks(&app).await);
    assert_eq!(events[before + 2]["event"], "UNARCHIVED");
    assert_eq!(events[before + 2]["reason"], "INVALID_FORMAT");
    assert_eq!(events[before + 3]["reason"], "NONE");
    let (status, _) = call(
        &app,
        Method::POST,
        "/v26.0/1000000000000201/messages",
        Some(send),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        review(&app, &approved, "ARCHIVED").await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn archive_requests_need_1_to_100_template_ids() {
    let app = manual();
    let ids: Vec<String> = (0..101).map(|index| format!("{index}")).collect();
    for body in [
        json!({}),
        json!({"hsm_ids":[]}),
        json!({"hsm_ids":ids}),
        json!({"hsm_ids":"x"}),
    ] {
        let (status, error) = call(&app, Method::POST, ARCHIVE, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(error["error"]["code"], 100, "{error}");
    }
    let (status, _) = call(
        &app,
        Method::POST,
        "/v26.0/1000000000000101/message_templates/restore",
        Some(json!({"hsm_ids":["1"]})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn unpause_approves_a_paused_template_with_metas_unpause_notice() {
    let app = manual();
    let id = create(&app, "promo", "en_US").await;
    let unpause = format!("/v26.0/{id}/unpause");
    let (status, error) = call(&app, Method::POST, &unpause, None).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "pending cannot be unpaused"
    );
    assert_eq!(error["error"]["code"], 100);
    review(&app, &id, "PAUSED").await;
    let before = status_events(&webhooks(&app).await).len();
    assert_eq!(
        call(&app, Method::GET, &unpause, None).await.0,
        StatusCode::BAD_REQUEST
    );
    let (status, body) = call(&app, Method::POST, &unpause, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({"success":true}));
    assert_eq!(get(&app, &id).await["status"], "APPROVED");
    let events = status_events(&webhooks(&app).await);
    assert_eq!(events.len(), before + 1);
    assert_eq!(events[before]["event"], "APPROVED");
    assert_eq!(
        events[before]["other_info"],
        json!({"title":"UNPAUSE","description":"Your WhatsApp message template has been unpaused."})
    );
    let (status, _) = call(&app, Method::POST, &unpause, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "already approved");
    assert_eq!(status_events(&webhooks(&app).await).len(), before + 1);
    let (status, _) = call(&app, Method::POST, "/v26.0/2999999999999999/unpause", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

const GROUPS: &str = "/v26.0/1000000000000101/template_groups";

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "One group's lifecycle reads best as one sequence of Meta's documented calls."
)]
async fn template_groups_follow_metas_create_read_update_and_delete_shapes() {
    let app = manual();
    let first = create(&app, "black_friday_a", "en_US").await;
    let second = create(&app, "black_friday_b", "en_US").await;
    let third = create(&app, "black_friday_c", "en_US").await;
    review(&app, &first, "APPROVED").await;
    let first_number: u64 = first.parse().unwrap();
    let (status, body) = call(
        &app,
        Method::POST,
        GROUPS,
        Some(json!({"name":"Black Friday 2024","description":"US-based Black Friday sale 2024 templates.","whatsapp_business_templates":[first_number, second]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let group = body["id"].as_str().unwrap().to_owned();
    assert_eq!(group.len(), 16);
    assert_eq!(body, json!({"id":group}));

    let read = call(&app, Method::GET, &format!("/v26.0/{group}"), None)
        .await
        .1;
    assert_eq!(read["name"], "Black Friday 2024");
    assert_eq!(
        read["description"],
        "US-based Black Friday sale 2024 templates."
    );
    assert_eq!(read["creation_time"], "2023-11-14T22:13:20+0000");
    assert_eq!(read["update_time"], "2023-11-14T22:13:20+0000");
    assert_eq!(read["id"], group);
    let account = &read["whatsapp_business_account"];
    assert_eq!(account["id"], "1000000000000101");
    assert!(
        account["message_template_namespace"].is_string(),
        "{account}"
    );
    assert!(account.get("health_status").is_none(), "{account}");
    let members = &read["whatsapp_business_templates"];
    assert_eq!(members["data"][0]["id"], first);
    assert_eq!(members["data"][0]["status"], "APPROVED");
    assert_eq!(members["data"][1]["name"], "black_friday_b");
    assert!(
        members["paging"]["cursors"]["after"].is_string(),
        "{members}"
    );
    let named = call(
        &app,
        Method::GET,
        &format!("/v26.0/{group}?fields=name"),
        None,
    )
    .await
    .1;
    assert_eq!(named, json!({"name":"Black Friday 2024","id":group}));

    // A template belongs to one group at a time; names are unique.
    for body in [
        json!({"name":"Other","whatsapp_business_templates":[first]}),
        json!({"name":"Black Friday 2024","whatsapp_business_templates":[third]}),
        json!({"name":"Empty","whatsapp_business_templates":[]}),
        json!({"name":"Unknown","whatsapp_business_templates":["2999999999999999"]}),
        json!({"name":"x".repeat(257),"whatsapp_business_templates":[third]}),
        json!({"name":"Long","description":"x".repeat(513),"whatsapp_business_templates":[third]}),
    ] {
        let (status, error) = call(&app, Method::POST, GROUPS, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
        assert_eq!(error["error"]["code"], 100, "{error}");
    }
    let (_, error) = call(
        &app,
        Method::POST,
        GROUPS,
        Some(json!({"whatsapp_business_templates":[third]})),
    )
    .await;
    assert_eq!(
        error["error"]["code"], 131_008,
        "a missing name, as elsewhere"
    );

    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/v26.0/{group}"),
        Some(json!({"name":"Cyber Monday","add_templates":[third],"remove_templates":[first]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({"success":true}));
    let read = call(&app, Method::GET, &format!("/v26.0/{group}"), None)
        .await
        .1;
    assert_eq!(read["name"], "Cyber Monday");
    let ids: Vec<&str> = read["whatsapp_business_templates"]["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [second.as_str(), third.as_str()]);
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/v26.0/{group}"),
        Some(json!({"remove_templates":[first]})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "first is no longer a member"
    );

    // Deleting a template takes it out of its group.
    call(
        &app,
        Method::DELETE,
        &format!("{WABA}?name=black_friday_c"),
        None,
    )
    .await;
    let read = call(&app, Method::GET, &format!("/v26.0/{group}"), None)
        .await
        .1;
    assert_eq!(
        read["whatsapp_business_templates"]["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let (status, body) = call(&app, Method::DELETE, &format!("/v26.0/{group}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"success":true}));
    assert_eq!(
        get(&app, &second).await["name"],
        "black_friday_b",
        "templates stay"
    );
    let (status, _) = call(&app, Method::GET, &format!("/v26.0/{group}"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn template_groups_survive_a_checkpoint_and_reset_clears_them() {
    let (app, state) = application(&["--no-auto-review-templates"]);
    let template = create(&app, "kept", "en_US").await;
    let group = call(
        &app,
        Method::POST,
        GROUPS,
        Some(json!({"name":"Kept","whatsapp_business_templates":[template]})),
    )
    .await
    .1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let file = std::env::temp_dir().join(format!(
        "palomar-template-groups-{}.json",
        std::process::id()
    ));
    state.save_checkpoint(&file).unwrap();
    let (restored_app, restored) = application(&["--no-auto-review-templates"]);
    restored.restore_checkpoint(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    let _ = std::fs::remove_dir(file.with_extension("json.media"));
    let read = call(&restored_app, Method::GET, &format!("/v26.0/{group}"), None)
        .await
        .1;
    assert_eq!(read["name"], "Kept", "{read}");
    call(&restored_app, Method::POST, "/_palomar/reset", None).await;
    let (status, _) = call(&restored_app, Method::GET, &format!("/v26.0/{group}"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// A second WABA under the seeded business, and one under a new business.
async fn accounts(app: &Router) -> (String, String) {
    let sibling = call(
        app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Sibling","business_id":"1000000000000000"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let business = call(
        app,
        Method::POST,
        "/_palomar/businesses",
        Some(json!({"name":"Elsewhere"})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let stranger = call(
        app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Stranger","business_id":business})),
    )
    .await
    .1["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    (sibling, stranger)
}

#[tokio::test]
async fn migrating_templates_recreates_approved_ones_and_reports_the_rest() {
    let app = manual();
    let (destination, stranger) = accounts(&app).await;
    let approved = create(&app, "migrate_ok", "en_US").await;
    let pending = create(&app, "migrate_pending", "en_US").await;
    let clash = create(&app, "migrate_clash", "en_US").await;
    let later = create(&app, "migrate_later", "en_US").await;
    for id in [&approved, &clash, &later] {
        review(&app, id, "APPROVED").await;
    }
    let existing = call(
        &app,
        Method::POST,
        &format!("/v26.0/{destination}/message_templates"),
        Some(draft("migrate_clash", "en_US")),
    )
    .await;
    assert_eq!(existing.0, StatusCode::OK);
    let uri = format!("/v26.0/{destination}/migrate_message_templates");
    let (status, body) = call(
        &app,
        Method::POST,
        &format!("{uri}?source_waba_id=1000000000000101&page_number=0&count=3"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let migrated = body["migrated_templates"].as_array().unwrap();
    assert_eq!(migrated.len(), 1, "{body}");
    let copy = get(&app, migrated[0].as_str().unwrap()).await;
    assert_eq!(copy["name"], "migrate_ok");
    assert_eq!(copy["status"], "APPROVED");
    assert_ne!(copy["id"], approved);
    assert_eq!(
        body["failed_templates"][&pending],
        "Only approved templates can be migrated"
    );
    assert!(body["failed_templates"][&clash].is_string(), "{body}");
    assert!(
        body["failed_templates"].get(&later).is_none(),
        "outside the first page"
    );
    assert_eq!(
        get(&app, &approved).await["status"],
        "APPROVED",
        "source unchanged"
    );

    let (status, body) = call(
        &app,
        Method::POST,
        &uri,
        Some(json!({"source_waba_id":"1000000000000101","page_number":1,"count":3})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["migrated_templates"].as_array().unwrap().len(), 1);
    assert_eq!(
        get(&app, body["migrated_templates"][0].as_str().unwrap()).await["name"],
        "migrate_later"
    );

    let (_, body) = call(
        &app,
        Method::POST,
        &uri,
        Some(json!({"source_waba_id":"1000000000000101","template_ids":[approved, "2999999999999999"]})),
    )
    .await;
    assert_eq!(body["migrated_templates"], json!([]));
    assert!(
        body["failed_templates"][&approved].is_string(),
        "already copied"
    );
    assert!(body["failed_templates"]["2999999999999999"].is_string());

    for body in [
        json!({}),
        json!({"source_waba_id": stranger}),
        json!({"source_waba_id":"2999999999999999"}),
        json!({"source_waba_id":"1000000000000101","count":501}),
        json!({"source_waba_id":"1000000000000101","count":0}),
        json!({"source_waba_id":"1000000000000101","page_number":-1}),
        json!({"source_waba_id":"1000000000000101","template_ids":[]}),
    ] {
        let (status, error) = call(&app, Method::POST, &uri, Some(body.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}: {error}");
    }
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "The source and destination Flows are set up once for every documented outcome."
)]
async fn migrating_flows_copies_names_and_publish_state_with_metas_failures() {
    let app = manual();
    let (destination, _) = accounts(&app).await;
    let definition = json!({"version":"7.3","screens":[{"id":"WELCOME","terminal":true,"layout":{"type":"SingleColumnLayout","children":[{"type":"TextBody","text":"Welcome"},{"type":"Footer","label":"Done","on-click-action":{"name":"complete","payload":{}}}]}}]});
    let (status, published) = call(
        &app,
        Method::POST,
        "/v26.0/1000000000000101/flows",
        Some(json!({"name":"lead-gen","categories":["LEAD_GENERATION"],"flow_json":definition.to_string(),"publish":true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{published}");
    let (_, draft_flow) = call(
        &app,
        Method::POST,
        "/v26.0/1000000000000101/flows",
        Some(json!({"name":"appointment-booking","categories":["APPOINTMENT_BOOKING"]})),
    )
    .await;
    call(
        &app,
        Method::POST,
        &format!("/v26.0/{destination}/flows"),
        Some(json!({"name":"taken","categories":["OTHER"]})),
    )
    .await;
    call(
        &app,
        Method::POST,
        "/v26.0/1000000000000101/flows",
        Some(json!({"name":"taken","categories":["OTHER"]})),
    )
    .await;
    let uri = format!("/v26.0/{destination}/migrate_flows");
    let names = r#"["lead-gen","appointment-booking","taken","missing"]"#;
    let (status, body) = call(
        &app,
        Method::POST,
        &format!(
            "{uri}?source_waba_id=1000000000000101&source_flow_names={}",
            names
                .replace('"', "%22")
                .replace(',', "%2C")
                .replace('[', "%5B")
                .replace(']', "%5D")
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let migrated = body["migrated_flows"].as_array().unwrap();
    assert_eq!(migrated.len(), 2, "{body}");
    assert_eq!(migrated[0]["source_name"], "lead-gen");
    assert_eq!(migrated[0]["source_id"], published["id"]);
    assert_eq!(migrated[1]["source_id"], draft_flow["id"]);
    let copy = call(
        &app,
        Method::GET,
        &format!(
            "/v26.0/{}?fields=name,status",
            migrated[0]["migrated_id"].as_str().unwrap()
        ),
        None,
    )
    .await
    .1;
    assert_eq!(copy["status"], "PUBLISHED", "{copy}");
    let copy = call(
        &app,
        Method::GET,
        &format!(
            "/v26.0/{}?fields=status",
            migrated[1]["migrated_id"].as_str().unwrap()
        ),
        None,
    )
    .await
    .1;
    assert_eq!(copy["status"], "DRAFT");
    assert_eq!(
        body["failed_flows"],
        json!([
            {"source_name":"taken","error_code":"4233041","error_message":"Flows Migration Error: Flow with the same name exists in destination WABA."},
            {"source_name":"missing","error_code":"4233041","error_message":"Flows Migration Error: Flow name not found in source WABA."}
        ])
    );

    // Without names every source Flow is tried; all now exist in the destination.
    let (_, body) = call(
        &app,
        Method::POST,
        &uri,
        Some(json!({"source_waba_id":"1000000000000101"})),
    )
    .await;
    assert_eq!(body["migrated_flows"], json!([]));
    assert_eq!(body["failed_flows"].as_array().unwrap().len(), 3);
    let names: Vec<String> = (0..101).map(|index| format!("flow-{index}")).collect();
    let (status, _) = call(
        &app,
        Method::POST,
        &uri,
        Some(json!({"source_waba_id":"1000000000000101","source_flow_names":names})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_waba_scoped_credential_cannot_migrate_from_another_account() {
    let app = manual();
    let (destination, _) = accounts(&app).await;
    let issued = call(
        &app,
        Method::POST,
        "/_palomar/credentials",
        Some(json!({"name":"Scoped","waba_id":destination,"access":"read_write"})),
    )
    .await
    .1;
    let token = issued["access_token"].as_str().unwrap();
    let (status, error) = call_as(
        &app,
        token,
        Method::POST,
        &format!("/v26.0/{destination}/migrate_flows"),
        Some(json!({"source_waba_id":"1000000000000101"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{error}");
}
