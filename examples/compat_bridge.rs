//! Test-only JSONL adapter to the real router. No listener, persistence, or outbound HTTP.

use std::{
    error::Error,
    io::{self, BufRead, Read, Write},
    sync::Arc,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use clap::{CommandFactory, FromArgMatches};
use palomar::{
    clock::Clock,
    config::Config,
    router,
    state::AppState,
    transport::{TransportError, TransportFuture, TransportRequest, WebhookTransport},
};
use serde::{Deserialize, Serialize};
use tower::ServiceExt;

const FRAME_LIMIT: u64 = 2 * 1024 * 1024;
const BODY_LIMIT: usize = 256 * 1024;
type BridgeResult<T> = Result<T, Box<dyn Error>>;

#[derive(Debug)]
struct FixedClock;
impl Clock for FixedClock {
    fn now_seconds(&self) -> u64 {
        1_800_000_000
    }
}

#[derive(Debug)]
struct NoNetwork;
impl WebhookTransport for NoNetwork {
    fn execute(&self, _: TransportRequest) -> TransportFuture {
        Box::pin(async { Err(TransportError::Network) })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Incoming {
    method: String,
    uri: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

#[derive(Serialize)]
struct Outgoing {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn app() -> BridgeResult<AppState> {
    // Ignore all PALOMAR_* variables: this process always owns fresh synthetic state.
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .try_get_matches_from([
            "palomar",
            "--auth-mode",
            "strict",
            "--sent-delay-ms",
            "0",
            "--delivered-delay-ms",
            "0",
            "--no-auto-review-templates",
        ])?;
    let config =
        Config::from_arg_matches(&matches)?.with_token("palomar-compatibility-only".into())?;
    Ok(AppState::with_services(
        config,
        Arc::new(FixedClock),
        Arc::new(NoNetwork),
    ))
}

async fn dispatch(app: &Router, input: Incoming) -> BridgeResult<Outgoing> {
    if input.body.len() > BODY_LIMIT || !input.uri.starts_with('/') || input.uri.starts_with("//") {
        return Err("Expected a bounded body and origin-form URI".into());
    }
    let mut request = Request::builder()
        .method(input.method.as_str())
        .uri(input.uri);
    for (name, value) in input.headers {
        request = request.header(name, value);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(input.body))?)
        .await?;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| Ok((name.to_string(), value.to_str()?.to_owned())))
        .collect::<Result<_, axum::http::header::ToStrError>>()?;
    let body = to_bytes(response.into_body(), BODY_LIMIT).await?.to_vec();
    Ok(Outgoing {
        status,
        headers,
        body,
    })
}

fn exchange(app: &Router, runtime: &tokio::runtime::Runtime) -> BridgeResult<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    loop {
        let mut frame = Vec::new();
        let count = input
            .by_ref()
            .take(FRAME_LIMIT + 1)
            .read_until(b'\n', &mut frame)?;
        if count == 0 {
            return Ok(());
        }
        if u64::try_from(count)? > FRAME_LIMIT || frame.last() != Some(&b'\n') {
            return Err("Oversized or incomplete JSONL frame".into());
        }
        let request = serde_json::from_slice(&frame)?;
        let response = runtime.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(10), dispatch(app, request)).await?
        })?;
        serde_json::to_writer(&mut output, &response)?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
}

fn main() -> BridgeResult<()> {
    // Blocking stdio stays off Tokio workers; workers continue running delivery jobs.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let state = app()?;
    let result = exchange(&router(state.clone()), &runtime);
    state.shutdown();
    runtime.block_on(state.wait_for_shutdown());
    result
}
