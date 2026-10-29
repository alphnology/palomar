//! SSE streams have a fixed connection budget and resync slow consumers from current state.

use std::{convert::Infallible, sync::Arc, time::Duration};

use axum::{
    Extension,
    extract::State,
    http::StatusCode,
    response::{
        IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
};
use futures_util::stream;
use tokio::sync::{Semaphore, broadcast};

use crate::{
    errors::GraphError,
    state::{AppState, RequestId},
};

const MAX_CONNECTIONS: usize = 32;

/// Per-application budget; unrelated emulator instances do not share connection limits.
#[derive(Clone, Debug)]
pub(crate) struct Connections(Arc<Semaphore>);

impl Connections {
    pub fn new() -> Self {
        Self(Arc::new(Semaphore::new(MAX_CONNECTIONS)))
    }
}

pub(crate) async fn events(
    State(state): State<AppState>,
    Extension(id): Extension<RequestId>,
) -> Response {
    if state.inner.shutdown.is_cancelled() {
        let mut response =
            GraphError::invalid(&id, "The emulator is shutting down.").into_response();
        *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
        return response;
    }
    let Ok(permit) = state.inner.connections.0.clone().try_acquire_owned() else {
        let mut response = GraphError::invalid(
            &id,
            "Too many live connections; close another tab and retry.",
        )
        .into_response();
        *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
        return response;
    };
    let (snapshot, receiver) = state.subscribe(0);
    let output = stream::unfold(
        (Some(snapshot), receiver, state, permit),
        |(initial, mut receiver, state, permit)| async move {
            let event = if let Some(event) = initial {
                event
            } else {
                tokio::select! {
                    biased;
                    () = state.inner.shutdown.cancelled() => return None,
                    next = receiver.recv() => match next {
                        Ok(event) => event,
                        Err(broadcast::error::RecvError::Lagged(missed)) => {
                            let (snapshot, new_receiver) = state.subscribe(missed);
                            receiver = new_receiver;
                            snapshot
                        }
                        Err(broadcast::error::RecvError::Closed) => return None,
                    }
                }
            };
            let payload = Event::default()
                .id(event.id.to_string())
                .retry(Duration::from_millis(1500))
                .json_data(event.as_ref())
                .ok()?;
            Some((
                Ok::<_, Infallible>(payload),
                (None, receiver, state, permit),
            ))
        },
    );
    let mut response = Sse::new(output)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response();
    response.headers_mut().insert(
        "x-accel-buffering",
        axum::http::HeaderValue::from_static("no"),
    );
    response
}
