//! Phone state, Graph contracts, and secret redaction run against isolated applications.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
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

const PHONE: &str = "/v26.0/1000000000000201";
const ID: &str = "1000000000000201";
const PIN: &str = "739281";
#[derive(Debug)]
struct Time(AtomicU64);
impl Clock for Time {
    fn now_seconds(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

fn state() -> AppState {
    let args = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--auth-mode", "strict"]);
    AppState::new(Config::from_arg_matches(&args).unwrap())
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
async fn post(app: &Router, edge: &str, body: Value) -> (StatusCode, Value) {
    call(app, Method::POST, &format!("{PHONE}{edge}"), Some(body)).await
}
async fn settings(app: &Router) -> Value {
    call(app, Method::GET, "/_emulator/state", None).await.1["data"]["phone_settings"][ID].clone()
}
fn message() -> Value {
    json!({"messaging_product":"whatsapp","to":"15551230001","text":{"body":"hello"}})
}

#[tokio::test]
async fn deregistration_gates_new_messages_and_registration_requires_the_saved_pin() {
    let app = router(state());
    assert_eq!(settings(&app).await["registration"], "registered");
    assert_eq!(
        post(&app, "", json!({"pin":PIN})).await,
        (StatusCode::OK, json!({"success":true}))
    );
    assert_eq!(post(&app, "/deregister", json!({})).await.0, StatusCode::OK);
    assert_eq!(post(&app, "/deregister", json!({})).await.0, StatusCode::OK);
    assert_eq!(settings(&app).await["registration"], "deregistered");
    let (status, error) = post(&app, "/messages", message()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error["error"]["code"], 133_010);
    assert_eq!(
        post(
            &app,
            "/register",
            json!({"messaging_product":"whatsapp","pin":"000000"})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(settings(&app).await["registration"], "deregistered");
    assert_eq!(
        post(
            &app,
            "/register",
            json!({"messaging_product":"whatsapp","pin":PIN})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        post(
            &app,
            "/register",
            json!({"messaging_product":"whatsapp","pin":PIN})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(post(&app, "/messages", message()).await.0, StatusCode::OK);
}

#[tokio::test]
async fn verification_requests_expire_at_the_exact_deadline_and_are_consumed_once() {
    // Use an isolated clock without mutating process environment.
    let args = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let time = Arc::new(Time(AtomicU64::new(1000)));
    let config = AppState::with_clock(Config::from_arg_matches(&args).unwrap(), time.clone());
    let app = router(config);
    assert_eq!(
        post(&app, "/verify_code", json!({"code":"123456"})).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        post(
            &app,
            "/request_code",
            json!({"code_method":"SMS","language":"en_US"})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        settings(&app).await["verification"],
        json!({"status":"code_requested","expires_at":1600})
    );
    assert_eq!(
        post(
            &app,
            "/register",
            json!({"messaging_product":"whatsapp","pin":PIN})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        post(&app, "/verify_code", json!({"code":"999999"})).await.0,
        StatusCode::BAD_REQUEST
    );
    time.0.store(1600, Ordering::SeqCst);
    assert_eq!(
        post(&app, "/verify_code", json!({"code":"123456"})).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        post(
            &app,
            "/request_code",
            json!({"code_method":"VOICE","language":"en"})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        post(&app, "/verify_code", json!({"code":"123456"})).await.0,
        StatusCode::OK
    );
    assert_eq!(
        post(&app, "/verify_code", json!({"code":"123456"})).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        settings(&app).await["verification"],
        json!({"status":"verified"})
    );
    assert_eq!(
        post(
            &app,
            "/register",
            json!({"messaging_product":"whatsapp","pin":PIN})
        )
        .await
        .0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn profile_patches_preserve_omitted_fields_and_apply_atomically() {
    let app = router(state());
    let body = json!({"messaging_product":"whatsapp","about":"¡Hola! 🕊","address":"123 Local Street","description":"Local business","email":"hello@example.com","websites":["https://example.com","http://localhost:4590/portal"],"vertical":"RETAIL"});
    assert_eq!(
        post(&app, "/whatsapp_business_profile", body.clone()).await,
        (StatusCode::OK, json!({"success":true}))
    );
    let got = call(
        &app,
        Method::GET,
        &format!("{PHONE}/whatsapp_business_profile"),
        None,
    )
    .await
    .1;
    for key in [
        "about",
        "address",
        "description",
        "email",
        "websites",
        "vertical",
        "messaging_product",
    ] {
        assert_eq!(got["data"][0][key], body[key]);
    }
    assert_eq!(
        post(
            &app,
            "/whatsapp_business_profile",
            json!({"messaging_product":"whatsapp","description":"Updated"})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(settings(&app).await["profile"]["about"], body["about"]);
    let before = settings(&app).await;
    for patch in [
        json!({"email":"broken","about":"should not save"}),
        json!({"about":""}),
        json!({"about":null}),
        json!({"about":"x".repeat(140)}),
        json!({"address":"x".repeat(257)}),
        json!({"description":"x".repeat(257)}),
        json!({"websites":["javascript:alert(1)"]}),
        json!({"websites":["https://user:password@example.com"]}),
        json!({"websites":["https://a.com","https://b.com","https://c.com"]}),
        json!({"websites":[1]}),
        json!({"vertical":"arbitrary"}),
        json!({"profile_picture_handle":"secret-handle","about":"not saved"}),
        json!({"profile_picture_url":"https://example.com/picture.png"}),
        json!({}),
    ] {
        let mut patch = patch;
        patch["messaging_product"] = json!("whatsapp");
        let (status, response) = post(&app, "/whatsapp_business_profile", patch).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");
        assert_eq!(settings(&app).await, before);
    }
    assert_eq!(post(&app,"/whatsapp_business_profile",json!({"messaging_product":"whatsapp","email":"","address":"","description":"","websites":[]})).await.0,StatusCode::OK);
    let profile = settings(&app).await["profile"].clone();
    assert_eq!(profile["websites"], json!([]));
    assert_eq!(profile["email"], "");
}

#[tokio::test]
async fn paloma_field_sets_and_form_encoded_profile_updates_are_supported() {
    let app = router(state());
    let fields = "id,display_phone_number,verified_name,quality_rating,code_verification_status,name_status,messaging_limit_tier,throughput,platform_type,status";
    let (status, details) =
        call(&app, Method::GET, &format!("{PHONE}?fields={fields}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(details["code_verification_status"], "VERIFIED");
    assert_eq!(details["status"], "CONNECTED");
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("{PHONE}/whatsapp_business_profile"))
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from(
            "messaging_product=whatsapp&about=Hello&websites=%5B%22https%3A%2F%2Fexample.com%22%5D",
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(request).await.unwrap().status(),
        StatusCode::OK
    );
    let fields =
        "about,address,description,email,profile_picture_url,websites,vertical,messaging_product";
    let (status, profile) = call(
        &app,
        Method::GET,
        &format!("{PHONE}/whatsapp_business_profile?fields={fields}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(profile["data"][0]["about"], "Hello");
    assert_eq!(
        profile["data"][0]["websites"],
        json!(["https://example.com"])
    );
    let selected = call(
        &app,
        Method::GET,
        &format!("{PHONE}/whatsapp_business_profile?fields=about"),
        None,
    )
    .await
    .1;
    assert_eq!(selected, json!({"data":[{"about":"Hello"}]}));
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("{PHONE}/whatsapp_business_profile?fields=pin"),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, Method::GET, &format!("{PHONE}?fields=pin"), None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn invalid_lifecycle_requests_do_not_mutate_state_or_echo_input() {
    let app = router(state());
    let before = settings(&app).await;
    for (edge, body) in [
        ("", json!({"pin":"private-invalid-pin"})),
        ("", json!({"pin":123_456})),
        ("", json!({"pin":"１２３４５６"})),
        ("/register", json!({"pin":PIN})),
        ("/register", json!({"messaging_product":"other","pin":PIN})),
        (
            "/request_code",
            json!({"code_method":"EMAIL","language":"en"}),
        ),
        (
            "/request_code",
            json!({"code_method":"SMS","language":"123"}),
        ),
        ("/verify_code", json!({"code":"badcode"})),
        (
            "",
            json!({"pin":PIN,"webhook_configuration":{"callback_url":"https://example.com"}}),
        ),
    ] {
        let (status, error) = post(&app, edge, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(!error.to_string().contains(PIN));
        assert!(!error.to_string().contains("private-invalid-pin"));
        assert_eq!(settings(&app).await, before);
    }
    for edge in [
        "register",
        "deregister",
        "request_code",
        "verify_code",
        "whatsapp_business_profile",
    ] {
        assert_eq!(
            call(&app, Method::DELETE, &format!("{PHONE}/{edge}"), None)
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
}

#[tokio::test]
async fn reset_restores_profile_registration_and_removes_the_pin() {
    let state = state();
    let app = router(state.clone());
    let seeded = settings(&app).await;
    post(&app, "", json!({"pin":PIN})).await;
    assert!(!format!("{state:?}").contains(PIN));
    assert!(settings(&app).await["two_step_enabled"].as_bool().unwrap());
    post(&app, "/deregister", json!({})).await;
    post(
        &app,
        "/whatsapp_business_profile",
        json!({"messaging_product":"whatsapp","about":"Changed"}),
    )
    .await;
    call(&app, Method::POST, "/_emulator/reset", None).await;
    assert_eq!(settings(&app).await, seeded);
    assert_eq!(
        post(
            &app,
            "/register",
            json!({"messaging_product":"whatsapp","pin":"000001"})
        )
        .await
        .0,
        StatusCode::OK
    );
    let snapshot = call(&app, Method::GET, "/_emulator/state", None).await.1;
    assert!(!snapshot.to_string().contains(PIN));
}

#[tokio::test]
async fn strict_auth_unknown_nodes_and_shutdown_prevent_changes() {
    let state = state();
    let app = router(state.clone());
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(Method::POST)
        .uri(format!("{PHONE}/deregister"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(request).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/v26.0/unknown/register",
            Some(json!({"messaging_product":"whatsapp","pin":PIN}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let before = settings(&app).await;
    state.shutdown();
    for (edge, body) in [
        ("/deregister", json!({})),
        ("", json!({"pin":PIN})),
        (
            "/whatsapp_business_profile",
            json!({"messaging_product":"whatsapp","about":"Changed"}),
        ),
    ] {
        assert_eq!(
            post(&app, edge, body).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }
    assert_eq!(settings(&app).await, before);
}

#[tokio::test(start_paused = true)]
async fn deliveries_accepted_before_deregistration_keep_their_existing_lifecycle() {
    let app = router(state());
    assert_eq!(post(&app, "/messages", message()).await.0, StatusCode::OK);
    post(&app, "/deregister", json!({})).await;
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
    tokio::time::advance(std::time::Duration::from_millis(100)).await;
    tokio::task::yield_now().await;
    let messages = call(&app, Method::GET, "/_emulator/conversations", None)
        .await
        .1;
    assert_eq!(messages["data"][0]["status"], "delivered");
    let inbound = call(
        &app,
        Method::POST,
        "/_emulator/sessions/15551230001/messages",
        Some(json!({"text":{"body":"hello"}})),
    )
    .await;
    assert_eq!(inbound.0, StatusCode::BAD_REQUEST);
    assert_eq!(inbound.1["error"]["code"], 133_010);
}

async fn event(stream: &mut Body) -> Value {
    let frame = tokio::time::timeout(std::time::Duration::from_secs(5), stream.frame())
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
async fn phone_events_precede_request_completion_and_omit_pin_values() {
    let app = router(state());
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .header("host", "localhost:4590")
                .uri("/_emulator/events")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let mut stream = response.into_body();
    assert_eq!(event(&mut stream).await["type"], "snapshot");
    assert_eq!(event(&mut stream).await["type"], "request_recorded");
    post(&app, "", json!({"pin":PIN})).await;
    let changed = event(&mut stream).await;
    assert_eq!(changed["type"], "phone_changed");
    assert_eq!(changed["data"]["phone_number_id"], ID);
    assert_eq!(changed["data"]["two_step_enabled"], true);
    assert!(!changed.to_string().contains(PIN));
    assert!(changed["data"].get("pin").is_none());
    let logged = event(&mut stream).await;
    assert_eq!(logged["type"], "request_recorded");
    assert!(changed["id"].as_u64().unwrap() < logged["id"].as_u64().unwrap());
    post(&app, "", json!({"pin":"bad-private-pin"})).await;
    assert_eq!(event(&mut stream).await["type"], "request_recorded");
    post(&app, "/deregister", json!({})).await;
    assert_eq!(
        event(&mut stream).await["data"]["registration"],
        "deregistered"
    );
}
