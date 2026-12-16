//! Account and number edges from Meta's reference and guides: `POST /{waba}` updates the
//! name and timezone, `POST /{waba}/phone_numbers` adds an unverified number, phone reads
//! carry the Official Business Account status, and `business_compliance_info` stores a
//! number's legal entity details.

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

const WABA: &str = "/v26.0/1000000000000101";
const PHONE: &str = "/v26.0/1000000000000201";
const ADMIN: &str = "EMULATOR_TOKEN";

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
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn get(app: &Router, path: &str) -> Value {
    let (status, body) = call(app, Method::GET, path, ADMIN, None).await;
    assert_eq!(status, StatusCode::OK, "{path}: {body}");
    body
}

async fn post(app: &Router, path: &str, body: Value) -> (StatusCode, Value) {
    call(app, Method::POST, path, ADMIN, Some(body)).await
}

fn assert_parameter(result: &(StatusCode, Value), details: &str) {
    let (status, body) = result;
    assert_eq!(*status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], 100, "{body}");
    let text = body["error"]["error_data"]["details"]
        .as_str()
        .unwrap_or_default();
    assert!(text.contains(details), "expected {details:?} in {body}");
}

#[tokio::test]
async fn the_waba_name_and_timezone_update_and_read_back() {
    let state = state();
    let app = router(state.clone());
    assert_eq!(
        get(&app, &format!("{WABA}?fields=timezone_id")).await["timezone_id"],
        "1"
    );
    let result = post(
        &app,
        WABA,
        json!({"name": "Acme Support", "timezone_id": "7"}),
    )
    .await;
    assert_eq!(result, (StatusCode::OK, json!({"success": true})));
    let read = get(&app, &format!("{WABA}?fields=name,timezone_id")).await;
    assert_eq!(
        (&read["name"], &read["timezone_id"]),
        (&json!("Acme Support"), &json!("7"))
    );
    // Each field alone, and the timezone as a JSON integer or a query parameter.
    assert_eq!(
        post(&app, WABA, json!({"timezone_id": 591})).await.0,
        StatusCode::OK
    );
    assert_eq!(
        post(&app, WABA, json!({"name": "Renamed"})).await.0,
        StatusCode::OK
    );
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("{WABA}?timezone_id=12"),
        ADMIN,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let read = get(&app, &format!("{WABA}?fields=name,timezone_id")).await;
    assert_eq!(
        (&read["name"], &read["timezone_id"]),
        (&json!("Renamed"), &json!("12"))
    );

    // The change survives a checkpoint restore.
    let file =
        std::env::temp_dir().join(format!("palomar-waba-update-{}.json", std::process::id()));
    state.save_checkpoint(&file).unwrap();
    let restored = self::state();
    restored.restore_checkpoint(&file).unwrap();
    let read = get(
        &router(restored),
        &format!("{WABA}?fields=name,timezone_id"),
    )
    .await;
    assert_eq!(
        (&read["name"], &read["timezone_id"]),
        (&json!("Renamed"), &json!("12"))
    );
    std::fs::remove_file(&file).unwrap();
    let _ = std::fs::remove_dir_all(file.with_extension("json.media"));
}

#[tokio::test]
async fn invalid_waba_updates_are_refused_and_change_nothing() {
    let app = router(state());
    for (body, details) in [
        (json!({"name": ""}), "name must be a non-empty string"),
        (json!({"name": 5}), "name must be a non-empty string"),
        (
            json!({"name": "x".repeat(101)}),
            "Account names require 1 to 100 characters",
        ),
        (
            json!({"timezone_id": "0"}),
            "timezone_id must be an ID from Meta's timezone table",
        ),
        (
            json!({"timezone_id": "592"}),
            "timezone_id must be an ID from Meta's timezone table",
        ),
        (
            json!({"timezone_id": "UTC"}),
            "timezone_id must be an ID from Meta's timezone table",
        ),
        (
            json!({"timezone_id": "+7"}),
            "timezone_id must be an ID from Meta's timezone table",
        ),
        (
            json!({"name": "Ok", "timezone_id": "-1"}),
            "timezone_id must be an ID",
        ),
        (json!({}), "Supply name or timezone_id."),
        (
            json!({"is_enabled_for_insights": true}),
            "Template insights are not emulated.",
        ),
        (
            json!({"disable_marketing_messages_on_cloud_api": true}),
            "disable_marketing_messages_on_cloud_api is not emulated.",
        ),
    ] {
        assert_parameter(&post(&app, WABA, body).await, details);
    }
    let read = get(&app, &format!("{WABA}?fields=name,timezone_id")).await;
    assert_eq!(
        (&read["name"], &read["timezone_id"]),
        (&json!("Emulator Business"), &json!("1"))
    );
}

#[tokio::test]
async fn a_read_only_credential_cannot_update_the_account_or_add_numbers() {
    let app = router(state());
    let (_, issued) = call(
        &app,
        Method::POST,
        "/_palomar/credentials",
        ADMIN,
        Some(json!({"name": "Reader", "waba_id": "1000000000000101", "access": "read_only"})),
    )
    .await;
    let token = issued["access_token"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        WABA,
        token,
        Some(json!({"name": "Nope"})),
    )
    .await;
    assert_ne!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("{WABA}/phone_numbers"),
        token,
        Some(json!({"cc": "1", "phone_number": "5550009999", "verified_name": "Third Line"})),
    )
    .await;
    assert_ne!(status, StatusCode::OK);
    assert_eq!(get(&app, WABA).await["name"], "Emulator Business");
}

#[tokio::test]
async fn an_added_number_is_unverified_until_it_verifies_and_registers() {
    let app = router(state());
    let (status, body) = post(
        &app,
        &format!("{WABA}/phone_numbers"),
        json!({"cc": "1", "phone_number": "5550009999", "verified_name": "Third Line"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let id = body["id"].as_str().unwrap().to_owned();
    assert_eq!(body, json!({"id": id}));

    let list = get(
        &app,
        &format!("{WABA}/phone_numbers?fields=id,display_phone_number,verified_name,code_verification_status,status"),
    )
    .await;
    let added = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap()
        .clone();
    assert_eq!(
        added,
        json!({"id": id, "display_phone_number": "+15550009999", "verified_name": "Third Line",
            "code_verification_status": "NOT_VERIFIED", "status": "DISCONNECTED"})
    );

    let path = format!("/v26.0/{id}");
    let register = json!({"messaging_product": "whatsapp", "pin": "123456"});
    assert_eq!(
        post(&app, &format!("{path}/register"), register.clone())
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    for (edge, body) in [
        (
            "request_code",
            json!({"code_method": "SMS", "language": "en_US"}),
        ),
        ("verify_code", json!({"code": "123456"})),
        ("register", register),
    ] {
        let result = post(&app, &format!("{path}/{edge}"), body).await;
        assert_eq!(result.0, StatusCode::OK, "{edge}: {}", result.1);
    }
    let read = get(
        &app,
        &format!("{path}?fields=code_verification_status,status"),
    )
    .await;
    assert_eq!(
        (&read["code_verification_status"], &read["status"]),
        (&json!("VERIFIED"), &json!("CONNECTED"))
    );
}

#[tokio::test]
async fn the_number_is_built_from_cc_and_refused_when_invalid() {
    let app = router(state());
    let edge = format!("{WABA}/phone_numbers");
    // A number that already starts with the calling code is used as is.
    let (status, body) = post(
        &app,
        &edge,
        json!({"cc": "52", "phone_number": "525512345678", "verified_name": "Mexico"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let read = get(
        &app,
        &format!(
            "/v26.0/{}?fields=display_phone_number",
            body["id"].as_str().unwrap()
        ),
    )
    .await;
    assert_eq!(read["display_phone_number"], "+525512345678");
    // The same number again, without its calling code, is a duplicate.
    assert_parameter(
        &post(
            &app,
            &edge,
            json!({"cc": "52", "phone_number": "5512345678", "verified_name": "Again"}),
        )
        .await,
        "This business number already exists.",
    );
    for (body, details) in [
        (
            json!({"phone_number": "5550001111", "verified_name": "A"}),
            "cc must be",
        ),
        (
            json!({"cc": "1234", "phone_number": "5550001111", "verified_name": "A"}),
            "cc must be",
        ),
        (
            json!({"cc": "1", "verified_name": "A"}),
            "phone_number must contain only digits.",
        ),
        (
            json!({"cc": "1", "phone_number": "555-000", "verified_name": "A"}),
            "phone_number must contain only digits.",
        ),
        (
            json!({"cc": "1", "phone_number": "5550001111"}),
            "verified_name is required.",
        ),
        (
            json!({"cc": "1", "phone_number": "5550001111", "verified_name": "x".repeat(101)}),
            "Business names require",
        ),
        (
            json!({"cc": "1", "phone_number": "5550001111", "verified_name": "A", "migrate_phone_number": true}),
            "Migrating an On-Premises number is not emulated.",
        ),
        (
            json!({"cc": "1", "phone_number": "5550001111", "verified_name": "A", "preverified_id": "1"}),
            "Pre-verified phone numbers are not emulated.",
        ),
    ] {
        assert_parameter(&post(&app, &edge, body).await, details);
    }
    let count = get(&app, &format!("{WABA}/phone_numbers")).await["data"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(count, 2);
}

#[tokio::test]
async fn phone_reads_carry_the_official_business_account_status() {
    let app = router(state());
    let read = get(
        &app,
        &format!("{PHONE}?fields=official_business_account,is_official_business_account"),
    )
    .await;
    assert_eq!(
        read,
        json!({"id": "1000000000000201", "official_business_account": {"oba_status": "NOT_STARTED"},
            "is_official_business_account": false})
    );
    let list = get(
        &app,
        &format!("{WABA}/phone_numbers?fields=id,is_official_business_account"),
    )
    .await;
    assert_eq!(
        list["data"][0],
        json!({"id": "1000000000000201", "is_official_business_account": false})
    );
    let (status, body) = call(
        &app,
        Method::GET,
        &format!("{PHONE}?fields=is_pin_enabled"),
        ADMIN,
        None,
    )
    .await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::BAD_REQUEST, &json!(100))
    );
}

fn compliance() -> Value {
    json!({
        "messaging_product": "whatsapp",
        "entity_name": "Acme",
        "entity_type": "PARTNERSHIP",
        "is_registered": true,
        "customer_care_details": {"email": "care@example.com", "landline_number": "+913857808562",
            "mobile_number": "+913854559033"},
        "grievance_officer_details": {"name": "Chandravati P.", "email": "g@example.com",
            "landline_number": "+913857808562", "mobile_number": "+913854559033"}
    })
}

#[tokio::test]
async fn compliance_info_starts_unset_and_round_trips() {
    let state = state();
    let app = router(state.clone());
    let edge = format!("{PHONE}/business_compliance_info");
    assert_eq!(
        get(&app, &edge).await,
        json!({"data": [{"whatsapp_business_account_id": "1000000000000101", "messaging_product": "whatsapp",
            "entity_name": null, "entity_type": null, "entity_type_custom": null, "is_registered": false,
            "grievance_officer_details": null, "customer_care_details": null}]})
    );
    assert_eq!(
        post(&app, &edge, compliance()).await,
        (StatusCode::OK, json!({"success": true}))
    );
    let mut expected = compliance();
    expected["whatsapp_business_account_id"] = json!("1000000000000101");
    expected["entity_type_custom"] = Value::Null;
    assert_eq!(get(&app, &edge).await, json!({"data": [expected]}));
    assert_eq!(
        get(&app, &format!("{edge}?fields=entity_name,entity_type")).await,
        json!({"data": [{"whatsapp_business_account_id": "1000000000000101",
            "entity_name": "Acme", "entity_type": "PARTNERSHIP"}]})
    );
    let (status, body) = call(
        &app,
        Method::GET,
        &format!("{edge}?fields=pan_number"),
        ADMIN,
        None,
    )
    .await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::BAD_REQUEST, &json!(100))
    );

    // A write replaces the stored details.
    let mut other = compliance();
    other["entity_type"] = json!("OTHER");
    other["entity_type_custom"] = json!("Trust");
    other.as_object_mut().unwrap().remove("is_registered");
    assert_eq!(post(&app, &edge, other).await.0, StatusCode::OK);
    let item = get(&app, &edge).await["data"][0].clone();
    assert_eq!(
        (&item["entity_type_custom"], &item["is_registered"]),
        (&json!("Trust"), &json!(false))
    );

    let file = std::env::temp_dir().join(format!("palomar-compliance-{}.json", std::process::id()));
    state.save_checkpoint(&file).unwrap();
    let restored = self::state();
    restored.restore_checkpoint(&file).unwrap();
    assert_eq!(get(&router(restored), &edge).await["data"][0], item);
    std::fs::remove_file(&file).unwrap();
    let _ = std::fs::remove_dir_all(file.with_extension("json.media"));
}

#[tokio::test]
async fn invalid_compliance_info_is_refused_and_changes_nothing() {
    let app = router(state());
    let edge = format!("{PHONE}/business_compliance_info");
    let with = |key: &str, value: Value| {
        let mut body = compliance();
        if value.is_null() {
            body.as_object_mut().unwrap().remove(key);
        } else {
            body[key] = value;
        }
        body
    };
    for (body, details) in [
        (
            with("messaging_product", Value::Null),
            "messaging_product must be whatsapp.",
        ),
        (
            with("entity_name", json!("A")),
            "entity_name must be between 2 and 128 characters.",
        ),
        (with("entity_type", json!("BANK")), "entity_type must be"),
        (
            with("entity_type", json!("OTHER")),
            "entity_type_custom is mandatory",
        ),
        (
            with("entity_type", json!("PUBLIC_COMPANY")),
            "is_registered can only be used",
        ),
        (
            with(
                "customer_care_details",
                json!({"mobile_number": "+15550001111"}),
            ),
            "with the documented types",
        ),
        (
            with("customer_care_details", Value::Null),
            "customer_care_details with an email is required.",
        ),
        (
            with(
                "grievance_officer_details",
                json!({"name": "A", "email": "nobody"}),
            ),
            "Email addresses must be valid",
        ),
        (
            with(
                "grievance_officer_details",
                json!({"name": "A", "email": "g@example.com", "mobile_number": "3854559033"}),
            ),
            "Phone numbers must be in international format",
        ),
        (with("pan_number", json!("X")), "with the documented types"),
    ] {
        assert_parameter(&post(&app, &edge, body).await, details);
    }
    assert_eq!(
        get(&app, &edge).await["data"][0]["entity_name"],
        Value::Null
    );
}
