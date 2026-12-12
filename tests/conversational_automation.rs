//! Conversational automation follows Meta's Conversational Automation API and
//! conversational components guide: POST configures, the phone node's field reads.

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
const ID: &str = "1000000000000201";

fn app() -> Router {
    let args = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar", "--auth-mode", "strict"]);
    router(AppState::new(Config::from_arg_matches(&args).unwrap()).unwrap())
}

async fn send(app: &Router, method: Method, path: &str, body: String) -> (StatusCode, Value) {
    let request = Request::builder()
        .header("host", "localhost:4590")
        .method(method)
        .uri(path)
        .header("authorization", "Bearer EMULATOR_TOKEN")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn configure(app: &Router, body: Value) -> (StatusCode, Value) {
    send(
        app,
        Method::POST,
        &format!("{PHONE}/conversational_automation"),
        body.to_string(),
    )
    .await
}

async fn read(app: &Router) -> Value {
    let (status, value) = send(
        app,
        Method::GET,
        &format!("{PHONE}?fields=conversational_automation"),
        String::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    value
}

fn commands() -> Value {
    json!([
        {"command_name": "tickets", "command_description": "Book flight tickets"},
        {"command_name": "hotel", "command_description": "Book hotel"}
    ])
}

fn command(name: &str, description: &str) -> Value {
    json!({"command_name": name, "command_description": description})
}

#[tokio::test]
async fn meta_sample_request_succeeds_and_reads_back_on_the_phone_node() {
    let app = app();
    assert_eq!(
        read(&app).await,
        json!({
            "conversational_automation": {
                "enable_welcome_message": false,
                "prompts": [],
                "commands": []
            },
            "id": ID
        })
    );
    assert_eq!(
        configure(
            &app,
            json!({"commands": commands(), "prompts": ["Book a flight", "plan a vacation"]})
        )
        .await,
        (StatusCode::OK, json!({"success": true}))
    );
    assert_eq!(
        read(&app).await,
        json!({
            "conversational_automation": {
                "enable_welcome_message": false,
                "prompts": ["Book a flight", "plan a vacation"],
                "commands": commands()
            },
            "id": ID
        })
    );
}

#[tokio::test]
async fn omitted_parts_keep_their_values_and_empty_lists_clear() {
    let app = app();
    configure(
        &app,
        json!({"prompts": ["Plan a trip"], "commands": commands()}),
    )
    .await;
    assert_eq!(
        configure(&app, json!({"enable_welcome_message": true}))
            .await
            .0,
        StatusCode::OK
    );
    let automation = read(&app).await["conversational_automation"].clone();
    assert_eq!(automation["enable_welcome_message"], true);
    assert_eq!(automation["prompts"], json!(["Plan a trip"]));
    assert_eq!(automation["commands"], commands());
    configure(&app, json!({"prompts": []})).await;
    let automation = read(&app).await["conversational_automation"].clone();
    assert_eq!(automation["prompts"], json!([]));
    assert_eq!(automation["commands"], commands());
}

fn urlencode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[tokio::test]
async fn query_string_lists_as_in_metas_request_syntax_are_accepted() {
    let app = app();
    let query = format!(
        "commands={}&prompts={}&enable_welcome_message=true",
        urlencode(&commands().to_string()),
        urlencode(r#"["Book a flight"]"#)
    );
    assert_eq!(
        send(
            &app,
            Method::POST,
            &format!("{PHONE}/conversational_automation?{query}"),
            String::new(),
        )
        .await,
        (StatusCode::OK, json!({"success": true}))
    );
    let automation = read(&app).await["conversational_automation"].clone();
    assert_eq!(automation["prompts"], json!(["Book a flight"]));
    assert_eq!(automation["commands"], commands());
    assert_eq!(automation["enable_welcome_message"], true);
}

#[tokio::test]
async fn documented_maximums_are_accepted() {
    let app = app();
    let accepted = [
        json!({"prompts": vec!["p".repeat(80); 4]}),
        json!({"commands": (0..30)
            .map(|index| command(&format!("{index:0>32}"), &"d".repeat(256)))
            .collect::<Vec<_>>()}),
    ];
    for body in accepted {
        assert_eq!(configure(&app, body).await.0, StatusCode::OK);
    }
}

#[tokio::test]
async fn invalid_values_are_invalid_parameter_errors_and_change_nothing() {
    let app = app();
    configure(&app, json!({"prompts": ["Plan a trip"]})).await;
    let before = read(&app).await;
    let rejected = [
        json!({"prompts": vec!["p"; 5]}),
        json!({"prompts": ["p".repeat(81)]}),
        json!({"prompts": ["Plan a trip \u{2708}\u{fe0f}"]}),
        json!({"prompts": "not a list"}),
        json!({"prompts": [1]}),
        json!({"commands": (0..31)
            .map(|index| command(&index.to_string(), "d"))
            .collect::<Vec<_>>()}),
        json!({"commands": [command(&"n".repeat(33), "d")]}),
        json!({"commands": [command("hotel", &"d".repeat(257))]}),
        json!({"commands": [command("hotel", "Book \u{1f3e8}")]}),
        json!({"commands": [
            command("hotel", "a"),
            command("hotel", "b")
        ]}),
        json!({"commands": [{"command_name": "hotel"}]}),
        json!({"enable_welcome_message": "yes"}),
        json!({}),
    ];
    for body in rejected {
        let (status, error) = configure(&app, body.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(error["error"]["code"], 100, "{body}");
        assert_eq!(error["error"]["type"], "OAuthException", "{body}");
    }
    assert_eq!(read(&app).await, before);
}

#[tokio::test]
async fn the_field_combines_with_other_phone_fields_and_reaches_the_live_snapshot() {
    let app = app();
    configure(&app, json!({"prompts": ["Plan a trip"]})).await;
    let (_, value) = send(
        &app,
        Method::GET,
        &format!("{PHONE}?fields=display_phone_number,conversational_automation"),
        String::new(),
    )
    .await;
    assert_eq!(
        value["conversational_automation"]["prompts"],
        json!(["Plan a trip"])
    );
    assert!(value.get("display_phone_number").is_some());
    let (_, state) = send(&app, Method::GET, "/_palomar/state", String::new()).await;
    assert_eq!(
        state["data"]["phone_settings"][ID]["conversational_automation"],
        json!({"enable_welcome_message": false, "prompts": ["Plan a trip"], "commands": []})
    );
}
