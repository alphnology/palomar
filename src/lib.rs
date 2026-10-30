//! Application assembly is independent of the listener so contracts test the real router.

mod accounts;
mod business_numbers;
pub mod clock;
pub mod config;
mod contacts;
mod control;
mod credentials;
mod delivery;
mod engine;
mod errors;
mod events;
mod faults;
mod graph;
mod interactive;
mod live;
mod media;
mod media_send;
mod model;
mod multipart;
mod params;
pub mod persistence;
mod phone;
mod qr;
mod reactions;
mod request_policy;
mod rich_messages;
mod sessions;
mod settings;
pub mod state;
mod subscriptions;
mod template_components;
mod template_send;
mod templates;
pub mod transport;
mod ui;
mod webhook;
mod webhook_console;

use axum::{
    Extension, Router,
    extract::{MatchedPath, Request, State},
    http::{HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{any, get, post},
};

use crate::{
    errors::GraphError,
    state::{AppState, RequestId, RequestLog},
};

/// Assemble an isolated emulator application without binding a network port.
pub fn router(state: AppState) -> Router {
    Router::new()
        .merge(ui::routes())
        .route("/", get(control::health))
        .route("/_emulator/health", get(control::health))
        .route("/_emulator/state", get(control::state))
        .route(
            "/_emulator/credentials",
            get(credentials::list).post(credentials::create),
        )
        .route(
            "/_emulator/credentials/{id}",
            axum::routing::delete(credentials::revoke),
        )
        .route(
            "/_emulator/businesses",
            get(control::businesses::list).post(control::businesses::create),
        )
        .route(
            "/_emulator/businesses/{id}",
            axum::routing::patch(control::businesses::rename).delete(control::businesses::delete),
        )
        .route(
            "/_emulator/wabas",
            get(control::accounts::list).post(control::accounts::create),
        )
        .route(
            "/_emulator/wabas/{id}",
            axum::routing::patch(control::accounts::rename).delete(control::accounts::delete),
        )
        .route(
            "/_emulator/settings",
            get(control::settings).put(control::update_settings),
        )
        .route("/_emulator/reset", post(control::reset))
        .route("/_emulator/requests", get(control::requests))
        .route("/_emulator/events", get(live::events))
        .route("/_emulator/conversations", get(control::conversations))
        .route(
            "/_emulator/webhook-fields",
            get(webhook_console::catalog).put(webhook_console::settings),
        )
        .route(
            "/_emulator/webhook-tests/preview",
            post(webhook_console::preview),
        )
        .route("/_emulator/webhook-tests", post(webhook_console::send))
        .route("/_emulator/webhooks", get(control::webhooks))
        .route("/_emulator/media", get(control::media))
        .route("/_emulator/phone_numbers", post(control::create_phone))
        .route("/_emulator/templates", get(control::templates))
        .route(
            "/_emulator/templates/{id}/review",
            post(control::review_template),
        )
        .route("/_media/{id}", get(media::download))
        .route(
            "/_emulator/faults",
            get(control::faults)
                .post(control::add_fault)
                .delete(control::clear_faults),
        )
        .route(
            "/_emulator/faults/{id}",
            axum::routing::delete(control::delete_fault),
        )
        .route(
            "/_emulator/webhook",
            get(control::webhook_settings).put(control::configure_webhook),
        )
        .route("/_emulator/webhook/verify", post(control::verify_webhook))
        .route(
            "/_emulator/webhooks/{id}/redeliver",
            post(control::redeliver),
        )
        .route(
            "/_emulator/sessions",
            get(control::sessions).post(control::create_session),
        )
        .route(
            "/_emulator/sessions/{wa_id}",
            axum::routing::patch(control::session).delete(control::delete_session),
        )
        .route(
            "/_emulator/sessions/{wa_id}/messages",
            post(control::inbound),
        )
        .route("/_emulator/sessions/{wa_id}/read", post(control::read))
        .route(
            "/{version}/{id}/message_qrdls/{code}",
            any(graph::qr::individual),
        )
        .route("/{version}/{id}", any(graph::node))
        .route("/{version}/{id}/{edge}", any(graph::edge))
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            record_request,
        ))
        .with_state(state)
}

async fn not_found(Extension(id): Extension<RequestId>) -> GraphError {
    GraphError::missing(&id)
}

async fn method_not_allowed(Extension(id): Extension<RequestId>) -> Response {
    let mut response =
        GraphError::invalid(&id, "Method not allowed for this route.").into_response();
    *response.status_mut() = StatusCode::METHOD_NOT_ALLOWED;
    response
}

async fn record_request(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let id = state.request_id();
    let waba_id = state.request_waba(request.uri().path());
    let edge = request
        .uri()
        .path()
        .split('/')
        .nth(3)
        .filter(|edge| {
            matches!(
                *edge,
                "messages"
                    | "media"
                    | "message_templates"
                    | "phone_numbers"
                    | "subscribed_apps"
                    | "subscriptions"
                    | "register"
                    | "deregister"
                    | "request_code"
                    | "verify_code"
                    | "whatsapp_business_profile"
                    | "block_users"
                    | "message_qrdls"
            )
        })
        .map(str::to_owned);
    let method = request.method().to_string();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or("<unmatched>", MatchedPath::as_str)
        .to_owned();
    request.extensions_mut().insert(id.clone());
    let mut response = if let Err(error) = request_policy::check(&state.inner.config, &request, &id)
    {
        error.into_response()
    } else if let Ok(response) =
        tokio::time::timeout(std::time::Duration::from_secs(30), next.run(request)).await
    {
        response
    } else {
        let mut response =
            GraphError::invalid(&id, "Request exceeded the 30-second deadline.").into_response();
        *response.status_mut() = StatusCode::REQUEST_TIMEOUT;
        response
    };
    if let Ok(value) = HeaderValue::from_str(&id.0) {
        response.headers_mut().insert("x-request-id", value);
    }
    if route == "/{version}/{id}" && method == "GET" {
        response.headers_mut().insert(
            "cache-control",
            HeaderValue::from_static("private, no-store"),
        );
    }
    let waba_id = response
        .extensions()
        .get::<state::RequestWaba>()
        .map(|scope| scope.0.clone())
        .or(waba_id);
    let status = response.status().as_u16();
    let error = response.extensions().get::<state::LoggedError>().cloned();
    tracing::debug!(request_id = %id.0, %method, %route, status, "request completed");
    state.log(RequestLog {
        id: id.0,
        method,
        timestamp: state.now().to_string(),
        edge,
        route,
        status,
        waba_id,
        error,
    });
    response
}
