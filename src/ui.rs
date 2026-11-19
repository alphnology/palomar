//! Serve only embedded build artifacts; SPA fallbacks never swallow missing assets or API routes.

use axum::{
    Router,
    http::{HeaderValue, StatusCode, Uri, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};

use crate::state::AppState;

#[cfg(feature = "embed-ui")]
include!(concat!(env!("OUT_DIR"), "/ui_assets.rs"));

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        // The root is for people; probes use `/health` or `/_palomar/health`.
        .route("/", get(|| async { Redirect::temporary("/portal") }))
        .route("/portal", get(shell))
        .route("/portal/", get(shell))
        .route("/portal/{*path}", get(shell))
        .route("/simulator", get(shell))
        .route("/simulator/", get(shell))
        .route("/simulator/{*path}", get(shell))
        .route("/assets/{*path}", get(asset))
        .route("/fonts/{*path}", get(asset))
        .route("/palomar-wordmark.svg", get(asset))
        .route("/palomar-favicon.svg", get(asset))
}

async fn shell() -> Response {
    if let Some(bytes) = lookup("index.html") {
        return with_headers(Html(bytes).into_response(), "no-cache");
    }
    with_headers((StatusCode::SERVICE_UNAVAILABLE, Html(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Palomar UI setup</title><h1>Build the Palomar UI</h1><p>This server was built without embedded frontend assets.</p><pre>npm ci --prefix ui\nnpm run build --prefix ui\ncargo run --features embed-ui --locked</pre><p>For hot reload, run <code>npm run dev --prefix ui</code> alongside this server.</p></html>"
    )).into_response(), "no-store")
}

async fn asset(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let Some(bytes) = lookup(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let content_type = match path.rsplit('.').next().unwrap_or_default() {
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        "json" => "application/json",
        _ => "application/octet-stream",
    };
    let mut response = bytes.into_response();
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    with_headers(
        response,
        if path.starts_with("assets/") {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        },
    )
}

fn with_headers(mut response: Response, cache: &'static str) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn lookup(path: &str) -> Option<&'static [u8]> {
    #[cfg(feature = "embed-ui")]
    {
        ASSETS
            .iter()
            .find_map(|(name, bytes)| (*name == path).then_some(*bytes))
    }
    #[cfg(not(feature = "embed-ui"))]
    {
        let _ = path;
        None
    }
}
