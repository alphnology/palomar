//! Application assembly is independent of the listener so contracts test the real router.

mod accounts;
mod activity;
mod business_numbers;
mod call_permissions;
mod call_webhooks;
mod calls;
pub mod clock;
mod coexistence_fixture;
pub mod config;
mod contact_book;
mod contacts;
mod control;
mod credentials;
mod delivery;
mod diagnostics;
mod engine;
mod errors;
mod events;
mod faults;
mod flows;
mod graph;
mod http_faults;
mod identity;
mod identity_migration;
mod interactive;
mod live;
mod media;
mod media_links;
mod media_send;
mod model;
mod multipart;
mod onboarding;
mod origin;
mod params;
pub mod persistence;
mod phone;
mod portfolio_preview;
mod portfolio_usage;
mod preference_fixtures;
mod qr;
mod reactions;
mod request_policy;
mod rich_messages;
mod scenarios;
mod scheduler;
mod service_usage;
mod sessions;
mod settings;
pub mod state;
mod storage;
mod subscriptions;
mod template_components;
mod template_groups;
mod template_send;
mod template_usage;
mod templates;
mod traffic;
pub mod transport;
mod ui;
mod uploads;
mod usernames;
mod users;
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
#[allow(
    clippy::too_many_lines,
    reason = "Keep the HTTP route table together so every entry point can be audited."
)]
pub fn router(state: AppState) -> Router {
    Router::new()
        .merge(ui::routes())
        .route("/health", get(control::health))
        .route("/_palomar/health", get(control::health))
        .route("/_palomar/diagnostics", get(diagnostics::probe))
        .route("/_palomar/traffic", get(traffic::summary))
        .route(
            "/_palomar/identity-migration/preview",
            post(identity_migration::inspect),
        )
        .route("/_palomar/portfolio-usage", get(portfolio_usage::summary))
        .route(
            "/_palomar/portfolio-usage/preview",
            post(portfolio_preview::inspect),
        )
        .route("/_palomar/service-usage", get(service_usage::summary))
        .route("/_palomar/time", get(scheduler::get))
        .route("/_palomar/time/advance", post(scheduler::advance))
        .route("/_palomar/time/drain", post(scheduler::drain))
        .route("/_palomar/state", get(control::state))
        .route(
            "/_palomar/credentials",
            get(credentials::list).post(credentials::create),
        )
        .route(
            "/_palomar/credentials/{id}",
            axum::routing::delete(credentials::revoke),
        )
        .route(
            "/_palomar/businesses",
            get(control::businesses::list).post(control::businesses::create),
        )
        .route(
            "/_palomar/businesses/{id}",
            axum::routing::patch(control::businesses::rename).delete(control::businesses::delete),
        )
        .route(
            "/_palomar/wabas",
            get(control::accounts::list).post(control::accounts::create),
        )
        .route(
            "/_palomar/wabas/{id}",
            axum::routing::patch(control::accounts::rename).delete(control::accounts::delete),
        )
        .route(
            "/_palomar/settings",
            get(control::settings).put(control::update_settings),
        )
        .route(
            "/_palomar/http-faults",
            get(http_faults::list)
                .post(http_faults::create)
                .delete(http_faults::clear),
        )
        .route(
            "/_palomar/http-faults/{id}",
            axum::routing::delete(http_faults::delete),
        )
        .route(
            "/_palomar/scenarios",
            get(scenarios::get)
                .put(scenarios::put)
                .delete(scenarios::clear),
        )
        .route("/_palomar/reset", post(control::reset))
        .route(
            "/_palomar/preference-fixtures",
            post(preference_fixtures::create),
        )
        .route(
            "/_palomar/preference-fixtures/{id}",
            get(preference_fixtures::get)
                .patch(preference_fixtures::change)
                .delete(preference_fixtures::remove),
        )
        .route(
            "/_palomar/preference-fixtures/{id}/preview",
            post(preference_fixtures::preview),
        )
        .route("/_palomar/bundles/export", post(persistence::export_http))
        .route("/_palomar/bundles/import", post(persistence::import_http))
        .route("/_palomar/requests", get(control::requests))
        .route("/_palomar/template-usage", get(template_usage::summary))
        .route("/_palomar/events", get(live::events))
        .route("/_palomar/conversations", get(control::conversations))
        .route(
            "/_palomar/coexistence-fixtures",
            post(coexistence_fixture::create),
        )
        .route(
            "/_palomar/coexistence-fixtures/{phone}",
            get(coexistence_fixture::get).delete(coexistence_fixture::remove),
        )
        .route(
            "/_palomar/coexistence-fixtures/{phone}/actions",
            post(coexistence_fixture::action),
        )
        .route(
            "/_palomar/webhook-fields",
            get(webhook_console::catalog).put(webhook_console::settings),
        )
        .route(
            "/_palomar/webhook-tests/preview",
            post(webhook_console::preview),
        )
        .route("/_palomar/webhook-tests", post(webhook_console::send))
        .route("/_palomar/signup-events/preview", post(onboarding::preview))
        .route("/_palomar/signup-codes", post(credentials::signup::issue))
        .route(
            "/_palomar/signup-codes/redeem",
            post(credentials::signup::redeem),
        )
        .route("/_palomar/webhooks", get(control::webhooks))
        .route(
            "/_palomar/media",
            get(control::media).post(control::upload_media),
        )
        .route("/_palomar/flows/{id}/asset", get(flows::upload::download))
        .route("/_palomar/flows/{id}/preview", get(flows::upload::preview))
        .route("/_palomar/flow-messages/{id}", post(flows::forms::action))
        .route(
            "/_palomar/flows/{id}/exchange",
            post(flows::endpoint::exchange),
        )
        .route("/_palomar/phone_numbers", post(control::create_phone))
        .route(
            "/_palomar/phone_numbers/{id}/name_review",
            post(control::review_display_name),
        )
        .route("/_palomar/templates", get(control::templates))
        .route(
            "/_palomar/templates/{id}/review",
            post(control::review_template),
        )
        .route("/_media/{id}", get(media::download))
        .route("/_qr/{phone}/{code}/{format}", get(qr::images::download))
        .route(
            "/_palomar/faults",
            get(control::faults)
                .post(control::add_fault)
                .delete(control::clear_faults),
        )
        .route(
            "/_palomar/faults/{id}",
            axum::routing::delete(control::delete_fault),
        )
        .route(
            "/_palomar/webhook",
            get(control::webhook_settings).put(control::configure_webhook),
        )
        .route("/_palomar/webhook/verify", post(control::verify_webhook))
        .route(
            "/_palomar/webhooks/{id}/redeliver",
            post(control::redeliver),
        )
        .route(
            "/_palomar/sessions",
            get(control::sessions).post(control::create_session),
        )
        .route(
            "/_palomar/sessions/{wa_id}",
            axum::routing::patch(control::session).delete(control::delete_session),
        )
        .route(
            "/_palomar/sessions/{wa_id}/messages",
            post(control::inbound),
        )
        .route(
            "/_palomar/sessions/{wa_id}/identity",
            get(control::identity).post(control::identity),
        )
        .route("/_palomar/sessions/{wa_id}/read", post(control::read))
        .route("/_palomar/sessions/{wa_id}/play", post(control::play))
        .route(
            "/_palomar/sessions/{wa_id}/calls",
            post(control::start_call),
        )
        .route("/_palomar/calls/{id}/hangup", post(control::hang_up_call))
        .route("/_palomar/calls/{id}/answer", post(control::answer_call))
        .route(
            "/{version}/{id}/message_qrdls/{code}",
            any(graph::qr::individual),
        )
        .route(
            "/{version}/{id}/message_templates/{action}",
            any(graph::template_action),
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
                    | "contact_book"
                    | "username"
                    | "username_suggestions"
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
    let fault = response.extensions().get::<faults::FiredFault>().cloned();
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
        fault,
    });
    response
}
