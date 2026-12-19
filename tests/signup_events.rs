//! Primary-shaped session event fixtures exercise the real local control boundary.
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

const PATH: &str = "/_palomar/signup-events/preview";
const PHONE: &str = "1000000000000201";
fn application() -> (Router, AppState) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--auth-mode", "strict"]);
    let state = AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap();
    (router(state.clone()), state)
}
async fn call(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("host", "localhost:4590")
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    (status, value)
}
fn finish(action: &str, version: &str, phone: &str) -> Value {
    json!({"action":action, "version":version, "phone_number_id":phone, "account_kind":"cloud"})
}
async fn preview(app: &Router, body: Value) -> Value {
    let (status, value) = call(app, Method::POST, PATH, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let decoded: Value = serde_json::from_str(value["body"].as_str().unwrap()).unwrap();
    assert_eq!(decoded, value["payload"]);
    assert!(decoded.get("meta_authorization_code_expected").is_none());
    assert!(value.get("access_token").is_none());
    assert!(value.get("authResponse").is_none());
    value
}
#[tokio::test]
async fn finish_and_final_close_share_exact_v4_info_but_only_the_button_expects_a_code() {
    let (app, _) = application();
    let click = preview(&app, finish("finish", "v4", PHONE)).await;
    let close = preview(&app, finish("close_final", "v4", PHONE)).await;
    assert_eq!(
        click["payload"],
        json!({"data": {
        "phone_number_id": PHONE, "waba_id":"1000000000000101", "business_id":"1000000000000000", "dataset_ids":[]
    }, "type":"WA_EMBEDDED_SIGNUP", "event":"FINISH"})
    );
    assert_eq!(click["payload"], close["payload"]);
    assert_eq!(click["meta_authorization_code_expected"], true);
    assert_eq!(close["meta_authorization_code_expected"], false);
    for version in [
        "v2",
        "v3",
        "v2-public-preview",
        "v3-public-preview",
        "v6",
        "",
    ] {
        assert_eq!(
            preview(&app, finish("finish", version, PHONE)).await["payload"],
            click["payload"]
        );
    }
    let mut missing_version = finish("finish", "v4", PHONE);
    missing_version.as_object_mut().unwrap().remove("version");
    assert_eq!(
        preview(&app, missing_version).await["payload"],
        click["payload"]
    );
}
#[tokio::test]
async fn v5_assets_resolve_from_the_selected_phones_actual_portfolio_and_waba() {
    let (app, _) = application();
    let (status, business) = call(
        &app,
        Method::POST,
        "/_palomar/businesses",
        Some(json!({"name":"Synthetic client"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let business = business["data"]["id"].as_str().unwrap();
    let (status, account) = call(
        &app,
        Method::POST,
        "/_palomar/wabas",
        Some(json!({"name":"Synthetic account", "business_id":business})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let account = account["data"]["id"].as_str().unwrap();
    let (status, phone) = call(&app, Method::POST, "/_palomar/phone_numbers", Some(json!({"waba_id":account, "display_phone_number":"15550100002", "verified_name":"Synthetic client"}))).await;
    assert_eq!(status, StatusCode::OK, "{phone}");
    let phone = phone["data"]["id"].as_str().unwrap();
    let event = preview(&app, json!({"action":"close_final", "version":"v5", "phone_number_id":phone, "account_kind":"business_app"})).await;
    assert_eq!(
        event["payload"],
        json!({"data": {
        "phone_number_id":phone,"is_on_biz_app":true,"messaging_account_ids":[account],"primary_waac_ids":[],
        "page_ids":[],"catalog_ids":[],"dataset_ids":[],"business_id":business,"instagram_account_ids":[]
    }, "type":"WA_EMBEDDED_SIGNUP", "event":"FINISH_WHATSAPP_BUSINESS_APP_ONBOARDING"})
    );
    let logs = call(&app, Method::GET, "/_palomar/requests", None).await.1;
    let recorded = logs["data"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|entry| entry["route"] == PATH)
        .unwrap();
    assert_eq!(recorded["waba_id"], account);
    call(&app, Method::POST, "/_palomar/reset", None).await;
    assert_eq!(
        call(
            &app,
            Method::POST,
            PATH,
            Some(finish("finish", "v5", phone))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}
#[tokio::test]
async fn cancel_and_reported_error_preserve_native_types_without_becoming_webhook_captures() {
    let (app, _) = application();
    let before = call(&app, Method::GET, "/_palomar/state", None).await.1;
    let cancel = preview(
        &app,
        json!({"action":"cancel", "current_step":"ASSET_CREATION"}),
    )
    .await;
    assert_eq!(
        cancel["payload"],
        json!({"data":{"current_step":"ASSET_CREATION"},"type":"WA_EMBEDDED_SIGNUP","event":"CANCEL"})
    );
    let error = preview(&app, json!({"action":"error_report", "error_message":"Synthetic error: café ☕", "error_code":524_126,
        "session_id":"f34b51dab5e0498", "timestamp":"1746041036123"})).await;
    assert_eq!(
        error["payload"],
        json!({"data":{"error_message":"Synthetic error: café ☕", "error_code":524_126,
        "session_id":"f34b51dab5e0498", "timestamp":"1746041036123"},"type":"WA_EMBEDDED_SIGNUP","event":"ERROR"})
    );
    assert_eq!(error["meta_authorization_code_expected"], false);
    assert_eq!(
        call(&app, Method::GET, "/_palomar/state", None).await.1,
        before
    );
    assert_eq!(
        call(&app, Method::GET, "/_palomar/webhooks", None).await.1,
        json!({"data":[]})
    );
}
#[tokio::test]
async fn unsupported_and_malformed_fixtures_are_rejected_without_state_changes() {
    let (app, _) = application();
    let before = call(&app, Method::GET, "/_palomar/state", None).await.1;
    let valid_report = json!({"action":"error_report", "error_message":"Synthetic error", "error_code":1, "session_id":"fixture", "timestamp":"1000"});
    let mut bad_time = valid_report.clone();
    bad_time["timestamp"] = json!(1000);
    let mut bad_code = valid_report;
    bad_code["error_code"] = json!("1");
    let mut forged_owner = finish("finish", "v4", PHONE);
    forged_owner["waba_id"] = json!("foreign");
    for body in [
        json!({}),
        json!({"action":"unknown"}),
        json!({"action":"cancel", "current_step":"PERMISSIONS"}),
        json!({"action":"cancel", "current_step":"FINISH"}),
        finish("finish", "v4", "missing"),
        bad_time,
        bad_code,
        forged_owner,
        json!({"action":"cancel", "current_step":"ASSET_SELECTION", "code":"secret"}),
    ] {
        let result = call(&app, Method::POST, PATH, Some(body)).await;
        assert_eq!(result.0, StatusCode::BAD_REQUEST, "{result:?}");
        assert!(result.1.get("payload").is_none());
    }
    assert_eq!(
        call(&app, Method::GET, "/_palomar/state", None).await.1,
        before
    );
}
#[tokio::test]
async fn preview_inherits_browser_origin_isolation_and_refuses_shutdown() {
    let (app, state) = application();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(PATH)
                .header("host", "localhost:4590")
                .header("origin", "https://untrusted.test")
                .header("content-type", "application/json")
                .body(Body::from(finish("finish", "v4", PHONE).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    state.shutdown();
    assert!(
        call(
            &app,
            Method::POST,
            PATH,
            Some(finish("finish", "v4", PHONE))
        )
        .await
        .0
        .is_server_error()
    );
}
