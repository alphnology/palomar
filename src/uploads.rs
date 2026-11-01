//! Meta's Resumable Upload API issues file handles for template header examples.
//! Sessions are transient and bounded; bytes are buffered only until the file is
//! complete, checked like media uploads, hashed, and then dropped.

use std::collections::BTreeMap;

use axum::{
    body::Body,
    extract::Request,
    http::{HeaderMap, Method, header},
};
use http_body_util::BodyExt;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use crate::{
    engine::EngineError,
    errors::GraphError,
    media::MediaError,
    params::Params,
    state::{AppState, RequestId},
};

pub(crate) const SESSION_CAPACITY: usize = 64;
pub(crate) const HANDLE_CAPACITY: usize = 128;
/// The largest file any accepted type allows (PDF documents).
const MAX_FILE: u64 = 100 * 1024 * 1024;
/// A body that sends nothing for this long is interrupted, releasing its upload slot.
const BODY_IDLE: std::time::Duration = std::time::Duration::from_secs(5);

/// The file types Meta's upload guide accepts.
const FILE_TYPES: [&str; 5] = [
    "application/pdf",
    "image/jpeg",
    "image/jpg",
    "image/png",
    "video/mp4",
];

/// A completed upload; the handle stands in for the file in template examples.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct UploadedFile {
    pub handle: String,
    pub file_name: String,
    pub mime_type: String,
    pub file_size: u64,
    pub sha256: String,
}

#[derive(Debug)]
struct Session {
    file_name: String,
    file_type: String,
    file_length: u64,
    data: Vec<u8>,
}

#[derive(Debug, Default)]
pub(crate) struct Sessions(Mutex<BTreeMap<String, Session>>);
enum Progress {
    Partial(usize),
    Complete(Session),
}

impl Sessions {
    pub fn clear(&self) {
        self.0.lock().clear();
    }

    fn append(&self, id: &str, offset: u64, bytes: &[u8]) -> Result<Progress, EngineError> {
        let mut sessions = self.0.lock();
        let session = sessions
            .get_mut(id)
            .ok_or(EngineError::Invalid("Unknown upload session."))?;
        if offset != session.data.len() as u64 {
            return Err(EngineError::Invalid(
                "file_offset must equal the bytes already uploaded; read it with GET first.",
            ));
        }
        if session.data.len() as u64 + bytes.len() as u64 > session.file_length {
            return Err(EngineError::Invalid(
                "The body exceeds the remaining file length.",
            ));
        }
        session.data.extend_from_slice(bytes);
        if (session.data.len() as u64) < session.file_length {
            return Ok(Progress::Partial(session.data.len()));
        }
        sessions
            .remove(id)
            .map(Progress::Complete)
            .ok_or(EngineError::Invalid("Unknown upload session."))
    }
}

/// `POST /{app-id}/uploads?file_name=&file_length=&file_type=`.
pub(crate) fn start(state: &AppState, params: &Params) -> Result<Value, EngineError> {
    let file_name = params.required("file_name")?;
    if file_name.trim().is_empty()
        || file_name.chars().count() > 255
        || file_name.chars().any(char::is_control)
    {
        return Err(EngineError::Invalid(
            "file_name must contain 1 to 255 characters.",
        ));
    }
    let file_length = params
        .value("file_length")
        .and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
        })
        .filter(|length| (1..=MAX_FILE).contains(length))
        .ok_or(EngineError::Invalid(
            "file_length must be the file size in bytes, at most 100 MiB.",
        ))?;
    let file_type = params.required("file_type")?;
    if !FILE_TYPES.contains(&file_type) {
        return Err(EngineError::Invalid(
            "file_type must be application/pdf, image/jpeg, image/jpg, image/png, or video/mp4.",
        ));
    }
    // Serialize session creation with reset and restore, like other mutations.
    state.locked(|_, _| {
        state.ensure_running()?;
        let id = format!("upload:{}", state.resource_id("session"));
        let mut sessions = state.inner.uploads.0.lock();
        if sessions.len() >= SESSION_CAPACITY {
            return Err(EngineError::Capacity(
                "Too many open upload sessions; finish or reset them first.",
            ));
        }
        let buffered: u64 = sessions.values().map(|session| session.file_length).sum();
        if buffered + file_length > state.inner.config.media_store_bytes {
            return Err(EngineError::Capacity(
                "Open upload sessions exceed the media storage budget.",
            ));
        }
        sessions.insert(
            id.clone(),
            Session {
                file_name: file_name.into(),
                file_type: file_type.into(),
                file_length,
                data: Vec::new(),
            },
        );
        Ok(json!({ "id": id }))
    })
}

/// The upload steps authenticate with `Authorization: OAuth <token>`; SDKs such as
/// Pywa send their usual `Bearer` header, which is accepted too.
fn token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .split_once(' ')
        .filter(|(scheme, _)| {
            scheme.eq_ignore_ascii_case("OAuth") || scheme.eq_ignore_ascii_case("Bearer")
        })
        .map(|(_, token)| token)
}

/// `GET /upload:<id>` reports the offset to resume from; `POST /upload:<id>` with a
/// `file_offset` header appends bytes and returns the handle once the file is complete.
pub(crate) async fn session(
    state: &AppState,
    trace: &RequestId,
    id: &str,
    request: Request,
) -> Result<Value, GraphError> {
    let engine = |error| GraphError::engine(trace, error);
    let epoch = state.inner.engine.epoch.lock().clone();
    let cancelled = || {
        GraphError::media(
            trace,
            if state.inner.shutdown.is_cancelled() {
                MediaError::Shutdown
            } else {
                MediaError::StaleUpload
            },
        )
    };
    if epoch.is_cancelled() {
        return Err(cancelled());
    }
    let token = token(request.headers()).map(str::to_owned);
    state.authorize_graph(token.as_deref(), id, request.method(), trace)?;
    let method = request.method().clone();
    let offset = request
        .headers()
        .get("file_offset")
        .map(|value| {
            value
                .to_str()
                .ok()
                .and_then(|value| value.trim().parse::<u64>().ok())
                .ok_or(EngineError::Invalid("file_offset must be a byte offset."))
        })
        .transpose()
        .map_err(engine)?;
    let remaining = {
        let sessions = state.inner.uploads.0.lock();
        let session = sessions
            .get(id)
            .ok_or(EngineError::Invalid("Unknown upload session."))
            .map_err(engine)?;
        if method == Method::GET {
            return Ok(json!({"id": id, "file_offset": session.data.len()}));
        }
        session.file_length - session.data.len() as u64
    };
    if method != Method::POST {
        return Err(GraphError::invalid(
            trace,
            "Upload sessions accept GET and POST.",
        ));
    }
    let offset = offset
        .ok_or(EngineError::Missing("The file_offset header is required."))
        .map_err(engine)?;
    let limit = usize::try_from(remaining).unwrap_or(usize::MAX);
    // Share the media-upload budget, including raw request bodies and hashing.
    let permit = state
        .inner
        .media
        .uploads
        .clone()
        .try_acquire_owned()
        .map_err(|_| {
            engine(EngineError::Capacity(
                "Two media uploads are already in progress; retry shortly.",
            ))
        })?;
    let (bytes, interrupted) = tokio::select! {
        biased;
        () = epoch.cancelled() => return Err(cancelled()),
        result = read_body(request.into_body(), limit) => result.map_err(engine)?,
    };
    state.authorize_graph(token.as_deref(), id, &method, trace)?;
    let completed = state.locked(|_, _| {
        if epoch.is_cancelled() {
            return Err(cancelled());
        }
        state
            .inner
            .uploads
            .append(id, offset, &bytes)
            .map_err(engine)
    })?;
    let completed = match completed {
        Progress::Complete(completed) => completed,
        // Meta documents only the completed response; partial bodies report the
        // offset to resume from, as GET does.
        Progress::Partial(_) if interrupted => {
            return Err(engine(EngineError::Invalid(
                "The upload was interrupted; resume from the file_offset GET reports.",
            )));
        }
        Progress::Partial(offset) => return Ok(json!({"id": id, "file_offset": offset})),
    };
    let (prepared, _permit) = state
        .inner
        .engine
        .tasks
        .spawn_blocking(move || prepare(completed).map(|file| (file, permit)))
        .await
        .map_err(|_| engine(EngineError::Invalid("Upload processing did not complete.")))?
        .map_err(engine)?;
    state.authorize_graph(token.as_deref(), id, &method, trace)?;
    let handle = commit(state, trace, &epoch, prepared)?;
    Ok(json!({ "h": handle }))
}

/// Reads at most `limit` bytes. A body that fails or stalls is interrupted, and the
/// bytes that arrived are still kept so the client can resume after them.
async fn read_body(mut body: Body, limit: usize) -> Result<(Vec<u8>, bool), EngineError> {
    let mut bytes = Vec::new();
    loop {
        match tokio::time::timeout(BODY_IDLE, body.frame()).await {
            Ok(None) => return Ok((bytes, false)),
            Ok(Some(Ok(frame))) => {
                let Ok(data) = frame.into_data() else {
                    continue;
                };
                if bytes.len() + data.len() > limit {
                    return Err(EngineError::Invalid(
                        "The body exceeds the remaining file length.",
                    ));
                }
                bytes.extend_from_slice(&data);
            }
            Ok(Some(Err(_))) | Err(_) => return Ok((bytes, true)),
        }
    }
}

fn commit(
    state: &AppState,
    trace: &RequestId,
    epoch: &CancellationToken,
    prepared: Prepared,
) -> Result<String, GraphError> {
    let engine = |error| GraphError::engine(trace, error);
    state.mutate(|db, _| {
        state.ensure_running().map_err(engine)?;
        if epoch.is_cancelled() {
            return Err(GraphError::media(trace, MediaError::StaleUpload));
        }
        if db.uploads.len() >= HANDLE_CAPACITY {
            return Err(engine(EngineError::Capacity(
                "Upload handle limit reached; reset the emulator.",
            )));
        }
        let handle = format!("4::{}", state.resource_id("handle"));
        db.uploads.insert(
            handle.clone(),
            UploadedFile {
                handle: handle.clone(),
                file_name: prepared.file_name,
                mime_type: prepared.mime_type,
                file_size: prepared.file_size,
                sha256: prepared.sha256,
            },
        );
        Ok(handle)
    })
}
struct Prepared {
    file_name: String,
    mime_type: String,
    file_size: u64,
    sha256: String,
}

fn prepare(session: Session) -> Result<Prepared, EngineError> {
    // `image/jpg` is Meta's alias; the format check knows the registered name.
    let mime = if session.file_type == "image/jpg" {
        "image/jpeg"
    } else {
        &session.file_type
    };
    let parsed: mime::Mime = mime
        .parse()
        .map_err(|_| EngineError::Invalid("Invalid file_type."))?;
    crate::media::validate_file(&parsed, &session.data).map_err(|_| {
        EngineError::Invalid("The uploaded bytes do not match file_type or exceed its size limit.")
    })?;
    Ok(Prepared {
        file_name: session.file_name,
        mime_type: session.file_type,
        file_size: session.file_length,
        sha256: format!("{:x}", Sha256::digest(&session.data)),
    })
}
