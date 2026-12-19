//! Real-router template contracts cover review races, paging, bounds, and exact webhook bytes.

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
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(method)
        .uri(uri)
        .header("authorization", "Bearer EMULATOR_TOKEN")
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

#[tokio::test]
async fn library_creation_inputs_fail_without_creating_ordinary_templates() {
    let app = manual();
    for (field, value) in [
        ("library_template_name", json!("delivery_update_1")),
        ("library_template_button_inputs", json!([])),
        ("library_template_body_inputs", json!({})),
        ("library_template_body_param_inputs", json!([])),
        ("library_template_name", json!(null)),
    ] {
        let mut body = draft("not_from_library", "en_US");
        body[field] = value;
        let (status, error) = call(&app, Method::POST, WABA, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{field}: {error}");
        assert_eq!(error["error"]["code"], 100);
        assert!(
            error["error"]["error_data"]["details"]
                .as_str()
                .unwrap()
                .contains("Template Library")
        );
        let listed = call(&app, Method::GET, WABA, None).await.1;
        assert!(listed["data"].as_array().unwrap().is_empty());
        assert!(webhooks(&app).await.as_array().unwrap().is_empty());
    }
    // The failed attempts do not reserve the name or alter ordinary creation.
    let _ = create(&app, "not_from_library", "en_US").await;
}

#[tokio::test]
async fn library_inputs_cannot_mutate_templates_through_edits_or_actions() {
    let app = manual();
    let id = create(&app, "ordinary", "en_US").await;
    let before = get(&app, &id).await;
    let captures = webhooks(&app).await;
    for (uri, mut body) in [
        (format!("/v26.0/{id}"), json!({"category":"MARKETING"})),
        (format!("/v26.0/{id}/unpause"), json!({})),
        (format!("{WABA}/archive"), json!({"hsm_ids":[id]})),
        (format!("{WABA}/unarchive"), json!({"hsm_ids":[id]})),
    ] {
        body["library_template_name"] = json!("delivery_update_1");
        let (status, error) = call(&app, Method::POST, &uri, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
        assert_eq!(error["error"]["code"], 100);
        assert_eq!(get(&app, &id).await, before);
        assert_eq!(webhooks(&app).await, captures);
    }
}

#[tokio::test]
async fn form_library_inputs_fail_before_component_validation_or_side_effects() {
    let app = manual();
    let response = app.clone().oneshot(Request::builder().method(Method::POST).uri(WABA)
        .header("host", "localhost:4590").header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from("name=not_from_library&category=UTILITY&language=en_US&library_template_name=delivery_update_1")).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let error: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(error["error"]["code"], 100);
    assert!(
        error["error"]["error_data"]["details"]
            .as_str()
            .unwrap()
            .contains("Template Library")
    );
    assert!(
        call(&app, Method::GET, WABA, None).await.1["data"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(webhooks(&app).await.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn optimization_writes_fail_before_creating_or_changing_templates() {
    let app = manual();
    for optimization in [
        json!({"goal": "MAXIMIZE_CONVERSIONS"}),
        json!(null),
        json!(false),
    ] {
        let mut body = draft("not_scheduled", "en_US");
        body["optimization_spec"] = optimization;
        let (status, error) = call(&app, Method::POST, WABA, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(error["error"]["code"], 100);
        assert!(
            error["error"]["error_data"]["details"]
                .as_str()
                .unwrap()
                .contains("optimization_spec")
        );
    }
    let id = create(&app, "not_scheduled", "en_US").await;
    let before = get(&app, &id).await;
    let captures = webhooks(&app).await;
    for (uri, body) in [
        (
            format!("/v26.0/{id}"),
            json!({"category":"MARKETING","optimization_spec":{}}),
        ),
        (
            format!("/v26.0/{id}/unpause"),
            json!({"optimization_spec":{}}),
        ),
        (
            format!("{WABA}/archive"),
            json!({"hsm_ids":[id],"optimization_spec":{}}),
        ),
    ] {
        let (status, error) = call(&app, Method::POST, &uri, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
        assert_eq!(error["error"]["code"], 100);
        assert!(
            error["error"]["error_data"]["details"]
                .as_str()
                .unwrap()
                .contains("optimization_spec")
        );
        assert_eq!(get(&app, &id).await, before);
        assert_eq!(webhooks(&app).await, captures);
    }
}

#[tokio::test]
async fn form_optimization_writes_are_not_silently_discarded() {
    let app = manual();
    let response = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(WABA)
                .header("host", "localhost:4590")
                .header("authorization", "Bearer EMULATOR_TOKEN")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("optimization_spec=%7B%7D"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let value: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert!(
        value["error"]["error_data"]["details"]
            .as_str()
            .unwrap()
            .contains("optimization_spec")
    );
}

#[tokio::test]
async fn creates_reads_edits_and_deletes_specific_languages_or_all_translations() {
    let app = manual();
    let en = create(&app, "hello_world", "en_US").await;
    let es = create(&app, "hello_world", "es").await;
    assert_eq!(
        get(&app, &en).await,
        json!({"id":en,"name":"hello_world","language":"en_US","category":"UTILITY","parameter_format":"POSITIONAL","status":"PENDING","components":[{"type":"BODY","text":"Hello world"}],"rejected_reason":"NONE"})
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            WABA,
            Some(draft("hello_world", "en_US"))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    review(&app, &en, "APPROVED").await;
    let (status, result) = call(
        &app,
        Method::POST,
        &format!("/v26.0/{en}"),
        Some(json!({"components":[{"type":"BODY","text":"Updated"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(result, json!({"success":true}));
    assert_eq!(get(&app, &en).await["status"], "PENDING");
    assert_eq!(get(&app, &en).await["components"][0]["text"], "Updated");
    assert_eq!(get(&app, &en).await["category"], "UTILITY");
    let selected = call(
        &app,
        Method::GET,
        &format!("/v26.0/{en}?fields=name,status"),
        None,
    )
    .await
    .1;
    assert_eq!(
        selected,
        json!({"id":en,"name":"hello_world","status":"PENDING"})
    );
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("{WABA}?name=wrong&hsm_id={en}"),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("{WABA}?name=hello_world&hsm_id={en}"),
            None
        )
        .await
        .1,
        json!({"success":true})
    );
    assert_eq!(
        call(&app, Method::GET, &format!("/v26.0/{en}"), None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(get(&app, &es).await["language"], "es");
    create(&app, "hello_world", "fr").await;
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("{WABA}?name=hello_world"),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::GET, WABA, None).await.1,
        json!({"data":[]})
    );
}

#[tokio::test]
async fn lists_filter_and_page_forward_without_leaking_tokens_or_host_headers() {
    let app = manual();
    let first = create(&app, "a_offer", "en_US").await;
    let second = create(&app, "b_offer", "en_US").await;
    create(&app, "c_other", "es").await;
    review(&app, &first, "APPROVED").await;
    let (status,page)=call(&app,Method::GET,&format!("{WABA}?name=offer&language=en_US&category=UTILITY&limit=1&fields=name,status&access_token=private-token"),None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        page["data"],
        json!([{"id":first,"name":"a_offer","status":"APPROVED"}])
    );
    let next = reqwest::Url::parse(page["paging"]["next"].as_str().unwrap()).unwrap();
    assert_eq!(next.host_str(), Some("127.0.0.1"));
    assert!(!next.as_str().contains("private-token"));
    let next = format!("{}?{}", next.path(), next.query().unwrap());
    let page = call(&app, Method::GET, &next, None).await.1;
    assert_eq!(
        page["data"],
        json!([{"id":second,"name":"b_offer","status":"PENDING"}])
    );
    assert!(page["paging"].get("next").is_none());
    let filtered = call(
        &app,
        Method::GET,
        &format!("{WABA}?status=APPROVED&name=offer"),
        None,
    )
    .await
    .1;
    assert_eq!(filtered["data"].as_array().unwrap().len(), 1);
    for query in [
        "limit=0",
        "limit=abc",
        "after=bad",
        "before=bad",
        "category=unknown",
        "status=unknown",
        "fields=pin",
    ] {
        assert_eq!(
            call(&app, Method::GET, &format!("{WABA}?{query}"), None)
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
}

#[tokio::test]
async fn validates_names_locales_categories_and_all_components_before_committing() {
    let app = manual();
    let id = create(&app, "kept", "en_US").await;
    let before = get(&app, &id).await;
    for (key, value) in [
        ("name", json!("Bad Name")),
        ("name", json!("")),
        ("language", json!("en-us")),
        ("category", json!("AUTHENTICATION")),
        ("parameter_format", json!("MIXED")),
        ("allow_category_change", json!(true)),
        ("components", json!([])),
        (
            "components",
            json!([{"type":"HEADER","format":"TEXT","text":"Only header"}]),
        ),
        (
            "components",
            json!([{"type":"BODY","text":"Hello","extra":"not silently ignored"}]),
        ),
        (
            "components",
            json!([{"type":"BODY","text":"Hello"},{"type":"BODY","text":"Duplicate"}]),
        ),
        (
            "components",
            json!([{"type":"BODY","text":"x".repeat(1025)}]),
        ),
        ("components", json!([{"type":"BODY","text":""}])),
        (
            "components",
            json!([{"type":"HEADER","format":"IMAGE","example":{"header_handle":["x"]}},{"type":"BODY","text":"Hello"}]),
        ),
    ] {
        let mut bad = draft("new_template", "en_US");
        bad[key] = value;
        assert_eq!(
            call(&app, Method::POST, WABA, Some(bad)).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    for patch in [
        json!({"name":"renamed"}),
        json!({"language":"es"}),
        json!({"status":"APPROVED"}),
        json!({}),
        json!({"category":"MARKETING","components":[{"type":"BODY","text":"broken {{2}}"}]}),
    ] {
        assert_eq!(
            call(&app, Method::POST, &format!("/v26.0/{id}"), Some(patch))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(get(&app, &id).await, before);
    }
    assert_eq!(
        call(&app, Method::GET, WABA, None).await.1["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn validates_numbered_variables_and_example_shapes_in_json_and_form_data() {
    let app = manual();
    let components = json!([{"type":"HEADER","format":"TEXT","text":"Hello {{1}}","example":{"header_text":["Ana"]}},{"type":"BODY","text":"Hi {{1}}, order {{2}}. Again {{1}}.","example":{"body_text":[["Ana","42"],["Ben","43"]]}},{"type":"FOOTER","text":"Thank you"}]);
    let mut input = draft("with_variables", "en_US");
    input["components"] = components.clone();
    assert_eq!(
        call(&app, Method::POST, WABA, Some(input)).await.0,
        StatusCode::OK
    );
    for body in [
        json!({"type":"BODY","text":"Hello {{1}}"}),
        json!({"type":"BODY","text":"Hello {{1}}","example":{"body_text":[[]]}}),
        json!({"type":"BODY","text":"Hello {{2}}","example":{"body_text":[["x"]]}}),
        json!({"type":"BODY","text":"Hello {{01}}"}),
        json!({"type":"BODY","text":"Hello {{name}}"}),
        json!({"type":"BODY","text":"Hello {{{1}}}"}),
        json!({"type":"BODY","text":"literal }"}),
        json!({"type":"BODY","text":"plain","example":{"body_text":[["extra"]]}}),
    ] {
        let mut input = draft("invalid", "en_US");
        input["components"] = json!([body]);
        assert_eq!(
            call(&app, Method::POST, WABA, Some(input)).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    let form = serde_urlencoded::to_string([
        ("name", "form_template"),
        ("language", "en_US"),
        ("category", "UTILITY"),
        ("components", &components.to_string()),
    ])
    .unwrap();
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(WABA)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .body(Body::from(form))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(request).await.unwrap().status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn named_templates_follow_metas_fundamentals_example_and_keep_one_format() {
    let app = manual();
    // Meta's template fundamentals example, verbatim apart from the WABA path.
    let (status, created) = call(
        &app,
        Method::POST,
        WABA,
        Some(json!({"name":"order_confirmation","language":"en_US","category":"utility","parameter_format":"named","components":[{"type":"body","text":"Thank you, {{first_name}}! Your order number is {{order_number}}.","example":{"body_text_named_params":[{"param_name":"first_name","example":"Pablo"},{"param_name":"order_number","example":"860198-230332"}]}}]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let example = get(&app, created["id"].as_str().unwrap()).await;
    assert_eq!(example["category"], "UTILITY");
    assert_eq!(example["components"][0]["type"], "BODY");
    call(
        &app,
        Method::DELETE,
        &format!("{WABA}?name=order_confirmation"),
        None,
    )
    .await;
    let named = json!({"name":"order_confirmation","language":"en_US","category":"UTILITY","parameter_format":"named","components":[{"type":"HEADER","format":"TEXT","text":"Hi {{first_name}}","example":{"header_text_named_params":[{"param_name":"first_name","example":"Pablo"}]}},{"type":"BODY","text":"Thank you, {{first_name}}! Your order number is {{order_number}}.","example":{"body_text_named_params":[{"param_name":"order_number","example":"860198-230332"},{"param_name":"first_name","example":"Pablo"}]}}]});
    let (status, created) = call(&app, Method::POST, WABA, Some(named.clone())).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap();
    let stored = get(&app, id).await;
    assert_eq!(stored["parameter_format"], "NAMED");
    assert_eq!(stored["components"], named["components"]);
    for components in [
        json!([{"type":"BODY","text":"Hi {{1}}","example":{"body_text":[["Ana"]]}}]),
        json!([{"type":"BODY","text":"Hi {{name}}","example":{"body_text":[["Ana"]]}}]),
        json!([{"type":"BODY","text":"Hi {{name}} {{name}}","example":{"body_text_named_params":[{"param_name":"name","example":"Ana"}]}}]),
        json!([{"type":"BODY","text":"Hi {{name}}","example":{"body_text_named_params":[{"param_name":"other","example":"Ana"}]}}]),
        json!([{"type":"BODY","text":"Hi {{Name}}","example":{"body_text_named_params":[{"param_name":"Name","example":"Ana"}]}}]),
    ] {
        let mut bad = named.clone();
        bad["name"] = json!("bad_named");
        bad["components"] = components;
        assert_eq!(
            call(&app, Method::POST, WABA, Some(bad)).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    // Changing the format revalidates the retained components, atomically.
    let before = get(&app, id).await;
    let switch = call(
        &app,
        Method::POST,
        &format!("/v26.0/{id}"),
        Some(json!({"parameter_format":"POSITIONAL"})),
    )
    .await;
    assert_eq!(switch.0, StatusCode::BAD_REQUEST, "{}", switch.1);
    assert_eq!(get(&app, id).await, before);
    let positional = call(
        &app,
        Method::POST,
        &format!("/v26.0/{id}"),
        Some(json!({"parameter_format":"POSITIONAL","components":[{"type":"BODY","text":"Hi {{1}}","example":{"body_text":[["Ana"]]}}]})),
    )
    .await;
    assert_eq!(positional.0, StatusCode::OK, "{}", positional.1);
    assert_eq!(get(&app, id).await["parameter_format"], "POSITIONAL");
    // Templates created without a format stay positional.
    let plain = create(&app, "plain", "en_US").await;
    assert_eq!(get(&app, &plain).await["parameter_format"], "POSITIONAL");
}

#[tokio::test]
async fn template_reads_omit_metas_unmodelled_fields_and_reject_unknown_ones() {
    let app = manual();
    let id = create(&app, "pywa_fields", "en_US").await;
    // The exact field list pinned Pywa requests for template details.
    let fields = "id,name,language,category,status,components,parameter_format,message_send_ttl_seconds,correct_category,previous_category,rejected_reason,library_template_name,quality_score,cta_url_link_tracking_opted_out,sub_category,degrees_of_freedom_spec";
    let (status, read) = call(
        &app,
        Method::GET,
        &format!("/v26.0/{id}?fields={fields}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(read["rejected_reason"], "NONE");
    assert_eq!(read["parameter_format"], "POSITIONAL");
    assert!(read.get("quality_score").is_none());
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("/v26.0/{id}?fields=name,not_a_field"),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(start_paused = true)]
async fn auto_review_and_magic_names_produce_expected_decisions_once() {
    let (app, _) = application(&[]);
    let approved = create(&app, "hello", "en_US").await;
    let rejected = create(&app, "hello_reject", "en_US").await;
    let paused = create(&app, "hello_pause", "en_US").await;
    tokio::time::advance(Duration::from_millis(999)).await;
    tokio::task::yield_now().await;
    assert_eq!(get(&app, &approved).await["status"], "PENDING");
    tokio::time::advance(Duration::from_millis(1)).await;
    tokio::task::yield_now().await;
    assert_eq!(get(&app, &approved).await["status"], "APPROVED");
    assert_eq!(get(&app, &rejected).await["status"], "REJECTED");
    assert_eq!(get(&app, &paused).await["status"], "PAUSED");
    assert_eq!(webhooks(&app).await.as_array().unwrap().len(), 3);
    assert_eq!(review(&app, &approved, "APPROVED").await.0, StatusCode::OK);
    assert_eq!(webhooks(&app).await.as_array().unwrap().len(), 3);
    assert_eq!(review(&app, &approved, "DISABLED").await.0, StatusCode::OK);
    assert_eq!(
        review(&app, &approved, "PENDING").await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(start_paused = true)]
async fn stale_reviews_cannot_override_edits_manual_decisions_deleted_or_reset_records() {
    let (app, state) = application(&[]);
    let id = create(&app, "race", "en_US").await;
    tokio::time::advance(Duration::from_millis(500)).await;
    call(
        &app,
        Method::POST,
        &format!("/v26.0/{id}"),
        Some(json!({"category":"MARKETING"})),
    )
    .await;
    tokio::time::advance(Duration::from_millis(500)).await;
    tokio::task::yield_now().await;
    assert_eq!(get(&app, &id).await["status"], "PENDING");
    review(&app, &id, "REJECTED").await;
    tokio::time::advance(Duration::from_millis(500)).await;
    tokio::task::yield_now().await;
    assert_eq!(get(&app, &id).await["status"], "REJECTED");
    let deleted = create(&app, "deleted", "en_US").await;
    call(&app, Method::DELETE, &format!("{WABA}?name=deleted"), None).await;
    let old = create(&app, "reset", "en_US").await;
    call(&app, Method::POST, "/_palomar/reset", None).await;
    tokio::task::yield_now().await;
    let fresh = create(&app, "reset", "en_US").await;
    assert_ne!(old, fresh);
    tokio::time::advance(Duration::from_millis(1000)).await;
    tokio::task::yield_now().await;
    assert_eq!(get(&app, &fresh).await["status"], "APPROVED");
    for id in [old, deleted] {
        assert_eq!(
            call(&app, Method::GET, &format!("/v26.0/{id}"), None)
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(webhooks(&app).await.as_array().unwrap().len(), 1);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test]
async fn review_webhook_matches_an_independent_signature_fixture() {
    let app = manual();
    let id = create(&app, "hello_world", "en_US").await;
    assert_eq!(id, "2000000000000001");
    review(&app, &id, "APPROVED").await;
    let captures = webhooks(&app).await;
    let capture = &captures[0];
    assert_eq!(
        capture["body"],
        include_str!("fixtures/template-approved-body.json")
    );
    assert_eq!(
        capture["headers"]["X-Hub-Signature-256"],
        include_str!("fixtures/template-approved-signature.txt").trim()
    );
    assert_eq!(capture["status"], "no_endpoint");
}

#[tokio::test]
async fn storage_capacity_and_auth_fail_without_mutating_state() {
    let app = manual();
    for n in 0..128 {
        create(&app, &format!("sample_{n}"), "en_US").await;
    }
    assert_eq!(
        call(&app, Method::POST, WABA, Some(draft("overflow", "en_US")))
            .await
            .0,
        StatusCode::TOO_MANY_REQUESTS
    );
    call(&app, Method::DELETE, &format!("{WABA}?name=sample_0"), None).await;
    create(&app, "recovered", "en_US").await;
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(WABA)
        .header("content-type", "application/json")
        .body(Body::from(draft("no_auth", "en_US").to_string()))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(request).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/v26.0/1000000000000201/message_templates",
            Some(draft("wrong_owner", "en_US"))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test(start_paused = true)]
async fn review_work_is_bounded_and_shutdown_cancels_pending_reviews() {
    let (app, state) = application(&[]);
    let id = create(&app, "bounded", "en_US").await;
    for n in 0..255 {
        assert_eq!(
            call(
                &app,
                Method::POST,
                &format!("/v26.0/{id}"),
                Some(json!({"components":[{"type":"BODY","text":format!("Revision {n}")}]}))
            )
            .await
            .0,
            StatusCode::OK
        );
    }
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v26.0/{id}"),
            Some(json!({"components":[{"type":"BODY","text":"must not save"}]}))
        )
        .await
        .0,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        get(&app, &id).await["components"][0]["text"],
        "Revision 254"
    );
    state.shutdown();
    state.wait_for_shutdown().await;
    tokio::time::advance(Duration::from_secs(10)).await;
    assert_eq!(get(&app, &id).await["status"], "PENDING");
    assert_eq!(webhooks(&app).await, json!([]));
    assert_eq!(
        review(&app, &id, "APPROVED").await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            WABA,
            Some(draft("after_shutdown", "en_US"))
        )
        .await
        .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test(start_paused = true)]
async fn disabled_auto_review_stays_pending_until_a_manual_decision() {
    let app = manual();
    let id = create(&app, "manual_reject", "en_US").await;
    tokio::time::advance(Duration::from_secs(86_400)).await;
    tokio::task::yield_now().await;
    assert_eq!(get(&app, &id).await["status"], "PENDING");
    assert_eq!(webhooks(&app).await, json!([]));
    assert_eq!(review(&app, &id, "APPROVED").await.0, StatusCode::OK);
    assert_eq!(get(&app, &id).await["status"], "APPROVED");
}

#[derive(Debug, Default)]
struct Receiver(std::sync::Mutex<Vec<palomar::transport::TransportRequest>>);
impl palomar::transport::WebhookTransport for Receiver {
    fn execute(
        &self,
        request: palomar::transport::TransportRequest,
    ) -> palomar::transport::TransportFuture {
        let body = if request.method == palomar::transport::Method::Get {
            request
                .url
                .query_pairs()
                .find(|(key, _)| key == "hub.challenge")
                .unwrap()
                .1
                .as_bytes()
                .to_vec()
        } else {
            Vec::new()
        };
        self.0.lock().unwrap().push(request);
        Box::pin(async move { Ok(palomar::transport::TransportResponse { status: 200, body }) })
    }
}

#[tokio::test(start_paused = true)]
async fn template_webhooks_use_their_subscription_and_the_app_callback_despite_overrides() {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--no-auto-review-templates"]);
    let receiver = Arc::new(Receiver::default());
    let state = AppState::with_services(
        Config::from_arg_matches(&matches).unwrap(),
        Arc::new(FixedClock),
        receiver.clone(),
    );
    let app = router(state);
    assert_eq!(call(&app,Method::PUT,"/_palomar/webhook",Some(json!({"scope":"app","callback_url":"http://app.test/cb","verify_token":"secret","fields":["messages"]}))).await.0,StatusCode::OK);
    assert_eq!(call(&app,Method::POST,"/v26.0/1000000000000201",Some(json!({"webhook_configuration":{"override_callback_uri":"http://phone.test/cb","verify_token":"secret"}}))).await.0,StatusCode::OK);
    let id = create(&app, "hello_world", "en_US").await;
    review(&app, &id, "APPROVED").await;
    tokio::task::yield_now().await;
    let capture = webhooks(&app).await[0].clone();
    assert_eq!(capture["status"], "not_subscribed");
    assert_eq!(capture["endpoint"], "http://app.test/cb");
    assert_eq!(
        receiver
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|request| request.method == palomar::transport::Method::Post)
            .count(),
        0
    );
    assert_eq!(call(&app,Method::PUT,"/_palomar/webhook",Some(json!({"scope":"waba","callback_url":"http://waba.test/cb","verify_token":"secret","fields":["message_template_status_update"]}))).await.0,StatusCode::OK);
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!(
                "/_palomar/webhooks/{}/redeliver",
                capture["id"].as_str().unwrap()
            ),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    tokio::task::yield_now().await;
    let captures = webhooks(&app).await;
    assert_eq!(captures[0]["status"], "delivered");
    assert_eq!(captures[0]["body"], capture["body"]);
    {
        let calls = receiver.0.lock().unwrap();
        let delivery = calls
            .iter()
            .find(|request| request.method == palomar::transport::Method::Post)
            .unwrap();
        // Meta never applies phone or WABA overrides to template webhooks.
        assert_eq!(delivery.url.as_str(), "http://app.test/cb");
        assert_eq!(delivery.body, capture["body"]);
        assert_eq!(
            delivery.headers["X-Hub-Signature-256"],
            capture["headers"]["X-Hub-Signature-256"]
        );
    }
    call(
        &app,
        Method::POST,
        "/_palomar/sessions/15551230001/messages",
        Some(json!({"text":{"body":"message field must stay unsubscribed"}})),
    )
    .await;
    assert_eq!(webhooks(&app).await[1]["status"], "not_subscribed");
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
async fn template_live_changes_precede_webhooks_and_request_completion() {
    let app = manual();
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
    let id = create(&app, "hello", "en_US").await;
    let created = event(&mut stream).await;
    assert_eq!(created["type"], "template_changed");
    assert_eq!(created["data"]["status"], "PENDING");
    assert!(created["data"].get("revision").is_none());
    assert_eq!(event(&mut stream).await["type"], "request_recorded");
    review(&app, &id, "APPROVED").await;
    let changed = event(&mut stream).await;
    assert_eq!(changed["type"], "template_changed");
    assert_eq!(changed["data"]["status"], "APPROVED");
    let webhook = event(&mut stream).await;
    assert_eq!(webhook["type"], "webhook_recorded");
    assert!(
        webhook["data"]["body"]
            .as_str()
            .unwrap()
            .contains("message_template_status_update")
    );
    assert_eq!(event(&mut stream).await["type"], "request_recorded");
    call(&app, Method::DELETE, &format!("{WABA}?name=hello"), None).await;
    let deleted = event(&mut stream).await;
    assert_eq!(deleted["type"], "template_deleted");
    assert_eq!(deleted["data"], id);
}

#[tokio::test(start_paused = true)]
async fn disabling_auto_review_only_affects_future_scheduling() {
    let (app, _) = application(&[]);
    let scheduled = create(&app, "already_scheduled", "en_US").await;
    assert_eq!(
        call(
            &app,
            Method::PUT,
            "/_palomar/settings",
            Some(json!({"auto_review_templates":false}))
        )
        .await
        .0,
        StatusCode::OK
    );
    let future = create(&app, "future_manual", "en_US").await;
    tokio::time::advance(Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    assert_eq!(get(&app, &scheduled).await["status"], "APPROVED");
    assert_eq!(get(&app, &future).await["status"], "PENDING");
}

#[tokio::test]
async fn template_management_errors_use_metas_codes() {
    let app = manual();
    create(&app, "order_ready", "en_US").await;
    let (status, duplicate) = call(
        &app,
        Method::POST,
        WABA,
        Some(draft("order_ready", "en_US")),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(duplicate["error"]["code"], 100);
    assert_eq!(duplicate["error"]["error_subcode"], 2_388_024);
    assert_eq!(
        duplicate["error"]["message"],
        "(#100) Content in This Language Already Exists"
    );
    for (key, value) in [
        ("name", json!("Bad Name")),
        ("language", json!("en-us")),
        ("category", json!("PROMOTIONAL")),
    ] {
        let mut bad = draft("new_template", "en_US");
        bad[key] = value;
        let (status, body) = call(&app, Method::POST, WABA, Some(bad)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"]["code"], 100, "{key}: {body}");
        assert!(body["error"].get("error_subcode").is_none());
    }
    // Other languages of the same name are separate templates.
    create(&app, "order_ready", "es").await;
}

#[tokio::test]
async fn templates_page_backward_with_filters_and_allow_limits_above_one_hundred() {
    let app = manual();
    let mut ids = Vec::new();
    for name in [
        "offer_a", "other", "offer_b", "offer_c", "offer_d", "offer_e",
    ] {
        let id = create(&app, name, "en_US").await;
        review(&app, &id, "APPROVED").await;
        if name.starts_with("offer") {
            ids.push(id);
        }
    }
    let first = call(&app, Method::GET, &format!("{WABA}?name=offer&language=en_US&category=UTILITY&status=APPROVED&fields=name&limit=2&access_token=private-token"), None).await.1;
    let uri = |page: &Value, relation: &str| {
        let url = reqwest::Url::parse(page["paging"][relation].as_str().unwrap()).unwrap();
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        assert!(!url.as_str().contains("private-token"));
        for filter in ["name", "language", "category", "status", "fields", "limit"] {
            assert!(url.query_pairs().any(|(key, _)| key == filter));
        }
        format!("{}?{}", url.path(), url.query().unwrap())
    };
    let second = call(&app, Method::GET, &uri(&first, "next"), None).await.1;
    assert_eq!(second["data"][0]["id"], ids[2]);
    assert_eq!(second["data"][1]["id"], ids[3]);
    assert_eq!(
        call(&app, Method::GET, &uri(&second, "previous"), None)
            .await
            .1,
        first
    );
    let third = call(&app, Method::GET, &uri(&second, "next"), None).await.1;
    assert_eq!(third["data"][0]["id"], ids[4]);
    assert!(third["paging"].get("next").is_none());
    assert_eq!(
        call(&app, Method::GET, &uri(&third, "previous"), None)
            .await
            .1,
        second
    );
    call(&app, Method::DELETE, &format!("{WABA}?name=offer_b"), None).await;
    assert_eq!(
        call(&app, Method::GET, &uri(&first, "next"), None).await.1["data"],
        second["data"]
    );
    let before = first["paging"]["cursors"]["before"].as_str().unwrap();
    assert_eq!(
        call(&app, Method::GET, &format!("{WABA}?before={before}"), None)
            .await
            .1,
        json!({"data":[]})
    );
    let (status, all) = call(
        &app,
        Method::GET,
        &format!("{WABA}?limit=18446744073709551615"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(all["data"].as_array().unwrap().len(), 5);
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("{WABA}?after={before}&before={before}"),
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
        Some(json!({"name":"Other account"})),
    )
    .await
    .1;
    let other_id = other["data"]["id"].as_str().unwrap();
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("/v26.0/{other_id}/message_templates?after={before}"),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}
