//! External-client prerequisites exercised through the production router, with controlled time.
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
    response::Response,
};
use clap::{CommandFactory, FromArgMatches};
use http_body_util::BodyExt;
use palomar::{clock::Clock, config::Config, router, state::AppState};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tower::ServiceExt;
const WABA: &str = "1000000000000101";
const PHONE: &str = "1000000000000201";
const APP: &str = "1000000000000001";
const ADMIN: &str = "EMULATOR_TOKEN";
const APP_TOKEN: &str = "1000000000000001|emulator-app-secret";
const NOW: u64 = 1_800_000_000;
const INBOUND: &str = "/_palomar/sessions/15551230001/messages";
#[derive(Debug)]
struct Time(AtomicU64);
impl Clock for Time {
    fn now_seconds(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}
fn application() -> (Router, AppState, Arc<Time>) {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--auth-mode", "strict", "--enforce-window"]);
    let clock = Arc::new(Time(AtomicU64::new(NOW)));
    let state = AppState::with_clock(Config::from_arg_matches(&matches).unwrap(), clock.clone());
    (router(state.clone()), state, clock)
}
async fn response(
    app: &Router,
    method: Method,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> Response {
    let target = if path.starts_with("http") {
        let url = reqwest::Url::parse(path).unwrap();
        format!(
            "{}{}",
            url.path(),
            url.query()
                .map_or(String::new(), |query| format!("?{query}"))
        )
    } else {
        path.to_owned()
    };
    app.clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(target)
                .header("host", "localhost:4590")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
                .unwrap(),
        )
        .await
        .unwrap()
}
async fn decoded(response: Response) -> (StatusCode, Value) {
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
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    decoded(response(app, method, path, token, body).await).await
}
async fn post(app: &Router, path: &str, body: Value) -> Value {
    let result = call(app, Method::POST, path, ADMIN, Some(body)).await;
    assert_eq!(result.0, StatusCode::OK, "{result:?}");
    result.1
}
async fn inspect(app: &Router, input: &str, token: &str) -> (StatusCode, Value) {
    let mut url = reqwest::Url::parse("http://localhost:4590/v26.0/debug_token").unwrap();
    url.query_pairs_mut().append_pair("input_token", input);
    call(app, Method::GET, url.as_str(), token, None).await
}
#[tokio::test]
async fn introspection_requires_the_app_secret_and_tracks_expiry_revocation_and_reset() {
    let (app, _, clock) = application();
    assert_eq!(
        inspect(&app, ADMIN, APP_TOKEN).await.1["data"]["app_id"],
        APP
    );
    // Meta's onboarding guide authenticates with a System User token instead.
    let admin = inspect(&app, ADMIN, ADMIN).await;
    assert_eq!(admin.0, StatusCode::OK, "{admin:?}");
    assert_eq!(
        admin.1["data"]["granular_scopes"],
        json!([{"scope":"whatsapp_business_management"},{"scope":"whatsapp_business_messaging"}])
    );
    assert!(admin.1["data"].get("issued_at").is_none());
    for token in [
        "not-the-admin-token",
        "other|emulator-app-secret",
        "1000000000000001|wrong-secret",
        "",
    ] {
        assert_eq!(
            inspect(&app, ADMIN, token).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        inspect(&app, "unknown-token", APP_TOKEN).await.1,
        json!({"data":{"is_valid":false}})
    );
    let issued = post(
        &app,
        "/_palomar/credentials",
        json!({"name":"Client", "waba_id":WABA,"access":"read_only","expires_at":NOW+10}),
    )
    .await;
    let token = issued["access_token"].as_str().unwrap();
    let data = inspect(&app, token, APP_TOKEN).await.1["data"].clone();
    assert_eq!(data["is_valid"], true);
    assert_eq!(data["expires_at"], NOW + 10);
    assert_eq!(data["scopes"], json!(["whatsapp_business_management"]));
    assert_eq!(data["issued_at"], NOW);
    assert_eq!(
        data["granular_scopes"],
        json!([{"scope":"whatsapp_business_management","target_ids":[WABA]}])
    );
    // An issued token may introspect itself, as a System User token would.
    assert_eq!(inspect(&app, token, token).await.1["data"], data);
    clock.0.store(NOW + 10, Ordering::Relaxed);
    assert_eq!(
        inspect(&app, token, APP_TOKEN).await.1["data"]["is_valid"],
        false
    );
    assert_eq!(
        call(&app, Method::GET, &format!("/v26.0/{WABA}"), token, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let issued = post(
        &app,
        "/_palomar/credentials",
        json!({"name":"Client", "waba_id":WABA,"access":"read_write"}),
    )
    .await;
    let token = issued["access_token"].as_str().unwrap();
    assert_eq!(
        inspect(&app, token, APP_TOKEN).await.1["data"]["expires_at"],
        0
    );
    call(
        &app,
        Method::DELETE,
        &format!(
            "/_palomar/credentials/{}",
            issued["data"]["id"].as_str().unwrap()
        ),
        ADMIN,
        None,
    )
    .await;
    assert_eq!(
        inspect(&app, token, APP_TOKEN).await.1["data"]["is_valid"],
        false
    );
    post(&app, "/_palomar/reset", json!({})).await;
    let logs = call(&app, Method::GET, "/_palomar/requests", ADMIN, None)
        .await
        .1
        .to_string();
    for secret in [
        token,
        "emulator-app-secret",
        "wrong-secret",
        "unknown-token",
    ] {
        assert!(!logs.contains(secret));
    }
}
#[tokio::test]
async fn introspection_does_not_assign_an_identity_to_lenient_arbitrary_tokens() {
    let (app, _, _) = application();
    call(
        &app,
        Method::PUT,
        "/_palomar/settings",
        ADMIN,
        Some(json!({"auth_mode":"lenient"})),
    )
    .await;
    assert_eq!(
        inspect(&app, "arbitrary", APP_TOKEN).await.1["data"]["is_valid"],
        false
    );
    assert_eq!(
        inspect(&app, ADMIN, "1000000000000001|wrong").await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/v26.0/debug_token",
            APP_TOKEN,
            Some(json!({"input_token":ADMIN}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, Method::GET, "/v26.0/debug_token", APP_TOKEN, None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
}
async fn create_phone(app: &Router, waba: &str, suffix: usize) -> String {
    post(app, "/_palomar/phone_numbers", json!({"waba_id":waba,"display_phone_number":format!("155599{suffix:05}"),"verified_name":"Page target"})).await["data"]["id"].as_str().unwrap().into()
}
#[tokio::test]
async fn phone_pages_preserve_fields_and_ownership_beyond_one_hundred_numbers() {
    let (app, _, _) = application();
    let other = post(&app, "/_palomar/wabas", json!({"name":"Other"})).await["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let foreign = create_phone(&app, &other, 999).await;
    let mut expected = vec![PHONE.to_owned()];
    for i in 0..101 {
        expected.push(create_phone(&app, WABA, i).await);
    }
    for query in ["limit=1", "limit=100&fields=id,verified_name"] {
        let mut path = format!("/v26.0/{WABA}/phone_numbers?{query}");
        let mut seen = Vec::new();
        loop {
            let result = call(&app, Method::GET, &path, ADMIN, None).await;
            assert_eq!(result.0, StatusCode::OK, "{result:?}");
            for item in result.1["data"].as_array().unwrap() {
                seen.push(item["id"].as_str().unwrap().to_owned());
                if query.contains("fields") {
                    assert!(item.get("display_phone_number").is_none());
                }
            }
            let Some(next) = result.1["paging"]["next"].as_str() else {
                break;
            };
            assert!(!next.contains("access_token"));
            assert!(next.contains(query.split('&').next().unwrap()));
            path = next.into();
        }
        assert_eq!(seen, expected);
        assert!(!seen.contains(&foreign));
    }
    for query in [
        "limit=0",
        "limit=101",
        "limit=bad",
        "after=garbage",
        "before=x",
        "after=palomar-phone-other-1000000000000201",
    ] {
        assert_eq!(
            call(
                &app,
                Method::GET,
                &format!("/v26.0/{WABA}/phone_numbers?{query}"),
                ADMIN,
                None
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }
}
fn inbound(timestamp: Option<u64>) -> Value {
    let mut input = json!({"phone_number_id":PHONE,"text":{"body":"Earlier message"}});
    if let Some(timestamp) = timestamp {
        input["timestamp"] = json!(timestamp);
    }
    input
}
async fn send(app: &Router, phone: &str, user: &str) -> (StatusCode, Value) {
    call(
        app,
        Method::POST,
        &format!("/v26.0/{phone}/messages"),
        ADMIN,
        Some(json!({"messaging_product":"whatsapp","to":user,"text":{"body":"Reply"}})),
    )
    .await
}
#[tokio::test(start_paused = true)]
async fn backdated_inbound_sets_the_signed_payload_time_and_exact_service_window() {
    let (app, state, _) = application();
    for (age, open) in [(25 * 3600, false), (86400, false), (86399, true), (0, true)] {
        let timestamp = NOW - age;
        let message = post(&app, INBOUND, inbound(Some(timestamp))).await;
        assert_eq!(message["data"]["timestamp"], timestamp.to_string());
        let captures = call(&app, Method::GET, "/_palomar/webhooks", ADMIN, None)
            .await
            .1;
        let last = captures["data"].as_array().unwrap().last().unwrap();
        let body: Value = serde_json::from_str(last["body"].as_str().unwrap()).unwrap();
        assert_eq!(
            body["entry"][0]["changes"][0]["value"]["messages"][0]["timestamp"],
            timestamp.to_string()
        );
        assert_eq!(window_open(&app, PHONE, "15551230001").await, open);
    }
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test(start_paused = true)]
async fn invalid_inbound_times_have_no_effect_and_windows_remain_conversation_scoped() {
    let (app, state, _) = application();
    for timestamp in [
        json!(NOW + 1),
        json!(NOW - 30 * 86400 - 1),
        json!(-1),
        json!(1.5),
        json!("invalid"),
        Value::Null,
    ] {
        let mut input = inbound(None);
        input["timestamp"] = timestamp;
        assert_eq!(
            call(&app, Method::POST, INBOUND, ADMIN, Some(input))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        call(&app, Method::GET, "/_palomar/webhooks", ADMIN, None)
            .await
            .1["data"],
        json!([])
    );
    post(&app, INBOUND, inbound(None)).await;
    assert!(window_open(&app, PHONE, "15551230001").await);
    assert!(!window_open(&app, PHONE, "15551230002").await);
    let other_phone = create_phone(&app, WABA, 555).await;
    post(
        &app,
        &format!("/v26.0/{other_phone}/register"),
        json!({"messaging_product":"whatsapp","pin":"123456"}),
    )
    .await;
    assert!(!window_open(&app, &other_phone, "15551230001").await);
    post(&app, "/_palomar/reset", json!({})).await;
    assert!(!window_open(&app, PHONE, "15551230001").await);
    state.shutdown();
    state.wait_for_shutdown().await;
}
fn rule(route: &str, resource: &str) -> Value {
    let mut value =
        json!({"method":"GET","route":route,"resource_id":resource,"status":429,"count":1});
    if resource == WABA {
        value["waba_id"] = json!(WABA);
    }
    value
}
#[tokio::test]
async fn http_faults_are_consumed_only_by_authorized_matching_resources_and_methods() {
    let (app, _, _) = application();
    let mut input = rule("phone_numbers", WABA);
    input["retry_after"] = json!(3);
    post(&app, "/_palomar/http-faults", input).await;
    let path = format!("/v26.0/{WABA}/phone_numbers");
    assert_eq!(
        call(&app, Method::GET, &path, "invalid", None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&app, Method::GET, &format!("/v26.0/{WABA}"), ADMIN, None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::POST, &path, ADMIN, Some(json!({})))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let result = response(&app, Method::GET, &path, ADMIN, None).await;
    assert_eq!(result.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(result.headers()["retry-after"], "3");
    assert_eq!(decoded(result).await.1["error"]["code"], 4);
    assert_eq!(
        call(&app, Method::GET, &path, ADMIN, None).await.0,
        StatusCode::OK
    );
    // A used-up rule leaves the list.
    assert_eq!(
        call(&app, Method::GET, "/_palomar/http-faults", ADMIN, None)
            .await
            .1["data"],
        json!([])
    );
    for (route, id, uri, token) in [
        (
            "debug_token",
            APP,
            "/v26.0/debug_token?input_token=EMULATOR_TOKEN".to_owned(),
            APP_TOKEN,
        ),
        (
            "catalog",
            "1000000000000301",
            "/v26.0/1000000000000301".to_owned(),
            ADMIN,
        ),
        (
            "message_templates",
            WABA,
            format!("/v26.0/{WABA}/message_templates"),
            ADMIN,
        ),
        ("flows", WABA, format!("/v26.0/{WABA}/flows"), ADMIN),
        ("app", APP, "/v26.0/app".to_owned(), ADMIN),
        (
            "permissions",
            APP,
            "/v26.0/me/permissions".to_owned(),
            ADMIN,
        ),
    ] {
        let mut input = rule(route, id);
        input["status"] = json!(503);
        post(&app, "/_palomar/http-faults", input).await;
        let result = call(&app, Method::GET, &uri, token, None).await;
        assert_eq!(result.0, StatusCode::SERVICE_UNAVAILABLE, "{result:?}");
        assert_eq!(
            call(&app, Method::GET, &uri, token, None).await.0,
            StatusCode::OK
        );
    }
}
#[tokio::test(start_paused = true)]
async fn http_delays_are_exact_and_reset_cancels_inflight_responses() {
    let (app, state, _) = application();
    let mut input = rule("phone_numbers", WABA);
    input.as_object_mut().unwrap().remove("status");
    input["delay_ms"] = json!(1000);
    post(&app, "/_palomar/http-faults", input.clone()).await;
    let app2 = app.clone();
    let pending = tokio::spawn(async move {
        call(
            &app2,
            Method::GET,
            &format!("/v26.0/{WABA}/phone_numbers"),
            ADMIN,
            None,
        )
        .await
    });
    tokio::task::yield_now().await;
    tokio::time::advance(std::time::Duration::from_millis(999)).await;
    assert!(!pending.is_finished());
    tokio::time::advance(std::time::Duration::from_millis(1)).await;
    assert_eq!(pending.await.unwrap().0, StatusCode::OK);
    post(&app, "/_palomar/http-faults", input).await;
    let app2 = app.clone();
    let pending = tokio::spawn(async move {
        call(
            &app2,
            Method::GET,
            &format!("/v26.0/{WABA}/phone_numbers"),
            ADMIN,
            None,
        )
        .await
    });
    tokio::task::yield_now().await;
    post(&app, "/_palomar/reset", json!({})).await;
    assert_eq!(pending.await.unwrap().0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        call(&app, Method::GET, "/_palomar/http-faults", ADMIN, None)
            .await
            .1["data"],
        json!([])
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test(start_paused = true)]
async fn app_level_reads_recheck_a_credential_revoked_during_an_injected_delay() {
    let (app, state, _) = application();
    for path in ["/v26.0/me/permissions", "/v26.0/app"] {
        let route = if path.ends_with("permissions") {
            "permissions"
        } else {
            "app"
        };
        let (status, issued) = call(
            &app,
            Method::POST,
            "/_palomar/credentials",
            ADMIN,
            Some(json!({"name":"Client","waba_id":WABA,"access":"read_write"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{issued}");
        let token = issued["access_token"].as_str().unwrap().to_owned();
        let credential = issued["data"]["id"].as_str().unwrap().to_owned();
        let mut input = rule(route, APP);
        input.as_object_mut().unwrap().remove("status");
        input["delay_ms"] = json!(1000);
        post(&app, "/_palomar/http-faults", input).await;
        let app2 = app.clone();
        let pending =
            tokio::spawn(async move { call(&app2, Method::GET, path, &token, None).await });
        tokio::task::yield_now().await;
        // The rule fired: it is consumed before the delay ends.
        assert_eq!(
            call(&app, Method::GET, "/_palomar/http-faults", ADMIN, None)
                .await
                .1["data"],
            json!([])
        );
        let revoked = call(
            &app,
            Method::DELETE,
            &format!("/_palomar/credentials/{credential}"),
            ADMIN,
            None,
        )
        .await;
        assert_eq!(revoked.0, StatusCode::OK, "{revoked:?}");
        tokio::time::advance(std::time::Duration::from_millis(1000)).await;
        let (status, body) = pending.await.unwrap();
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}: {body}");
        assert_eq!(body["error"]["code"], 190);
    }
    state.shutdown();
    state.wait_for_shutdown().await;
}
#[tokio::test]
async fn http_fault_input_is_bounded_and_rules_can_be_deleted() {
    let (app, _, _) = application();
    for patch in [
        json!({"count":0}),
        json!({"count":1001}),
        json!({"delay_ms":60001}),
        json!({"status":200}),
        json!({"retry_after":3601}),
        json!({"method":"POST"}),
        json!({"route":"anything"}),
        json!({"resource_id":PHONE}),
        json!({"waba_id":"other"}),
        json!({"headers":{"authorization":"secret"}}),
    ] {
        let mut input = rule("phone_numbers", WABA);
        input
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert_eq!(
            call(
                &app,
                Method::POST,
                "/_palomar/http-faults",
                ADMIN,
                Some(input)
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }
    let created = post(&app, "/_palomar/http-faults", rule("phone_numbers", WABA)).await;
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!(
                "/_palomar/http-faults/{}",
                created["data"]["id"].as_str().unwrap()
            ),
            ADMIN,
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::GET, "/_palomar/http-faults", ADMIN, None)
            .await
            .1["data"],
        json!([])
    );
}

async fn window_open(app: &Router, phone: &str, user: &str) -> bool {
    let sent = send(app, phone, user).await;
    assert_eq!(sent.0, StatusCode::OK, "{sent:?}");
    let id = sent.1["messages"][0]["id"].as_str().unwrap();
    tokio::task::yield_now().await;
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
    let messages = call(app, Method::GET, "/_palomar/conversations", ADMIN, None)
        .await
        .1;
    let message = messages["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["id"] == id)
        .unwrap();
    if message["status"] == "failed" {
        assert_eq!(message["error"]["code"], 131_047);
        false
    } else {
        assert!(
            matches!(
                message["status"].as_str(),
                Some("sent" | "delivered" | "read")
            ),
            "{message}"
        );
        true
    }
}

#[tokio::test(start_paused = true)]
async fn media_faults_preserve_auth_and_delays_recheck_revoked_credentials() {
    let (app, state, _) = application();
    let upload = Request::builder().method(Method::POST)
        .uri(format!("/v26.0/{PHONE}/media"))
        .header("host", "localhost:4590")
        .header("authorization", format!("Bearer {ADMIN}"))
        .header("content-type", "multipart/form-data; boundary=fault-test")
        .body(Body::from("--fault-test\r\nContent-Disposition: form-data; name=\"messaging_product\"\r\n\r\nwhatsapp\r\n--fault-test\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\nContent-Type: text/plain\r\n\r\nhello\r\n--fault-test--\r\n")).unwrap();
    let uploaded = decoded(app.clone().oneshot(upload).await.unwrap()).await;
    assert_eq!(uploaded.0, StatusCode::OK, "{uploaded:?}");
    let media = uploaded.1["id"].as_str().unwrap();
    let mut input = rule("media", media);
    input["waba_id"] = json!(WABA);
    post(&app, "/_palomar/http-faults", input).await;
    let path = format!("/v26.0/{media}");
    assert_eq!(
        call(&app, Method::GET, &path, "invalid", None).await.0,
        StatusCode::UNAUTHORIZED
    );
    let injected = response(&app, Method::GET, &path, ADMIN, None).await;
    assert_eq!(injected.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(injected.headers().get("retry-after").is_none());
    assert_eq!(
        call(&app, Method::GET, &path, ADMIN, None).await.0,
        StatusCode::OK
    );
    let credential = post(
        &app,
        "/_palomar/credentials",
        json!({"name":"Delayed","waba_id":WABA,"access":"read_only"}),
    )
    .await;
    let mut input = rule("phone_numbers", WABA);
    input.as_object_mut().unwrap().remove("status");
    input["delay_ms"] = json!(1000);
    post(&app, "/_palomar/http-faults", input).await;
    let app2 = app.clone();
    let token = credential["access_token"].as_str().unwrap().to_owned();
    let pending = tokio::spawn(async move {
        call(
            &app2,
            Method::GET,
            &format!("/v26.0/{WABA}/phone_numbers"),
            &token,
            None,
        )
        .await
    });
    tokio::task::yield_now().await;
    assert_eq!(
        call(&app, Method::GET, "/_palomar/http-faults", ADMIN, None)
            .await
            .1["data"],
        json!([]),
        "both rules are used up; the delayed request holds its own copy"
    );
    call(
        &app,
        Method::DELETE,
        &format!(
            "/_palomar/credentials/{}",
            credential["data"]["id"].as_str().unwrap()
        ),
        ADMIN,
        None,
    )
    .await;
    tokio::time::advance(std::time::Duration::from_millis(1000)).await;
    assert_eq!(pending.await.unwrap().0, StatusCode::UNAUTHORIZED);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test]
async fn http_rules_and_credentials_are_isolated_by_waba_and_instance() {
    let (app, state, _) = application();
    let (separate, _, _) = application();
    let other = post(&app, "/_palomar/wabas", json!({"name":"Other"})).await["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let credential = post(
        &app,
        "/_palomar/credentials",
        json!({"name":"Other client","waba_id":other,"access":"read_only"}),
    )
    .await;
    // Two uses, so one survives to show WABA deletion removes only the other rule.
    let mut kept = rule("phone_numbers", WABA);
    kept["count"] = json!(2);
    post(&app, "/_palomar/http-faults", kept).await;
    let path = format!("/v26.0/{WABA}/phone_numbers");
    assert_eq!(
        call(
            &app,
            Method::GET,
            &path,
            credential["access_token"].as_str().unwrap(),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&separate, Method::GET, &path, ADMIN, None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("/v26.0/{other}/phone_numbers"),
            ADMIN,
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::GET, &path, ADMIN, None).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    let mut input = rule("phone_numbers", &other);
    input["waba_id"] = json!(other);
    post(&app, "/_palomar/http-faults", input).await;
    assert_eq!(
        inspect(
            &app,
            credential["access_token"].as_str().unwrap(),
            APP_TOKEN
        )
        .await
        .1["data"]["is_valid"],
        true
    );
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("/_palomar/wabas/{other}"),
            ADMIN,
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        inspect(
            &app,
            credential["access_token"].as_str().unwrap(),
            APP_TOKEN
        )
        .await
        .1["data"]["is_valid"],
        false
    );
    let rules = call(&app, Method::GET, "/_palomar/http-faults", ADMIN, None)
        .await
        .1;
    assert_eq!(rules["data"].as_array().unwrap().len(), 1);
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn http_fault_concurrency_and_rule_storage_are_bounded() {
    let (app, state, _) = application();
    let mut input = rule("phone_numbers", WABA);
    input["delay_ms"] = json!(60_000);
    input["count"] = json!(33);
    post(&app, "/_palomar/http-faults", input).await;
    let mut pending = Vec::new();
    for _ in 0..32 {
        let app2 = app.clone();
        pending.push(tokio::spawn(async move {
            call(
                &app2,
                Method::GET,
                &format!("/v26.0/{WABA}/phone_numbers"),
                ADMIN,
                None,
            )
            .await
        }));
        tokio::task::yield_now().await;
    }
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("/v26.0/{WABA}/phone_numbers"),
            ADMIN,
            None
        )
        .await
        .1["error"]["code"],
        4
    );
    assert_eq!(
        call(&app, Method::GET, "/_palomar/http-faults", ADMIN, None)
            .await
            .1["data"][0]["remaining"],
        1
    );
    post(&app, "/_palomar/reset", json!({})).await;
    for request in pending {
        assert_eq!(request.await.unwrap().0, StatusCode::SERVICE_UNAVAILABLE);
    }
    for _ in 0..64 {
        post(&app, "/_palomar/http-faults", rule("phone_numbers", WABA)).await;
    }
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/_palomar/http-faults",
            ADMIN,
            Some(rule("phone_numbers", WABA))
        )
        .await
        .0,
        StatusCode::TOO_MANY_REQUESTS
    );
    call(&app, Method::DELETE, "/_palomar/http-faults", ADMIN, None).await;
    assert_eq!(
        call(&app, Method::GET, "/_palomar/http-faults", ADMIN, None)
            .await
            .1["data"],
        json!([])
    );
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn checkpoint_restore_drops_http_rules_and_cancels_pending_delays() {
    let (app, state, _) = application();
    let mut input = rule("phone_numbers", WABA);
    input["delay_ms"] = json!(60_000);
    let created = post(&app, "/_palomar/http-faults", input).await;
    let workspace =
        std::env::temp_dir().join(format!("palomar-http-faults-{}", std::process::id()));
    std::fs::create_dir_all(&workspace).unwrap();
    let checkpoint = workspace.join("state.json");
    state.save_checkpoint(&checkpoint).unwrap();
    let saved = std::fs::read_to_string(&checkpoint).unwrap();
    assert!(!saved.contains(created["data"]["id"].as_str().unwrap()));
    let app2 = app.clone();
    let pending = tokio::spawn(async move {
        call(
            &app2,
            Method::GET,
            &format!("/v26.0/{WABA}/phone_numbers"),
            ADMIN,
            None,
        )
        .await
    });
    tokio::task::yield_now().await;
    state.restore_checkpoint(&checkpoint).unwrap();
    assert_eq!(pending.await.unwrap().0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        call(&app, Method::GET, "/_palomar/http-faults", ADMIN, None)
            .await
            .1["data"],
        json!([])
    );
    std::fs::remove_dir_all(workspace).unwrap();
    state.shutdown();
    state.wait_for_shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn an_older_backdated_inbound_does_not_close_an_open_window() {
    let (app, state, _) = application();
    post(&app, INBOUND, inbound(None)).await;
    post(&app, INBOUND, inbound(Some(NOW - 2 * 86400))).await;
    assert!(window_open(&app, PHONE, "15551230001").await);
    state.shutdown();
    state.wait_for_shutdown().await;
}

async fn form(app: &Router, path: &str, body: &str) -> (StatusCode, Value) {
    decoded(
        app.clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(path)
                    .header("host", "localhost:4590")
                    .header("authorization", format!("Bearer {ADMIN}"))
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(Body::from(body.to_owned()))
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await
}

#[tokio::test]
async fn numeric_control_fields_accept_form_encoded_values() {
    let (app, _, _) = application();
    let (status, rule) = form(
        &app,
        "/_palomar/http-faults",
        &format!("method=GET&route=phone_numbers&resource_id={WABA}&waba_id={WABA}&status=429&retry_after=2&count=3&delay_ms=0"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rule:?}");
    assert_eq!(rule["data"]["status"], 429);
    assert_eq!(rule["data"]["retry_after"], 2);
    assert_eq!(rule["data"]["remaining"], 3);
    let (status, credential) = form(
        &app,
        "/_palomar/credentials",
        &format!(
            "name=Client&waba_id={WABA}&access=read_only&expires_at={}",
            NOW + 60
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{credential:?}");
    assert_eq!(credential["data"]["expires_at"], NOW + 60);
}

#[tokio::test]
async fn exhausted_http_faults_leave_the_list_and_free_rule_capacity() {
    let (app, _, _) = application();
    for _ in 0..64 {
        post(&app, "/_palomar/http-faults", rule("phone_numbers", WABA)).await;
    }
    for _ in 0..64 {
        let fired = call(
            &app,
            Method::GET,
            &format!("/v26.0/{WABA}/phone_numbers"),
            ADMIN,
            None,
        )
        .await;
        assert_eq!(fired.0, StatusCode::TOO_MANY_REQUESTS);
    }
    assert_eq!(
        call(&app, Method::GET, "/_palomar/http-faults", ADMIN, None)
            .await
            .1["data"],
        json!([])
    );
    post(&app, "/_palomar/http-faults", rule("phone_numbers", WABA)).await;
}
