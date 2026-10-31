//! Meta's Resumable Upload API issues file handles for template header examples.
//! Sessions are transient and bounded; bytes are buffered only until the file is
//! complete, checked like media uploads, hashed, and then dropped.

use std::collections::BTreeMap;

use axum::{
    body::to_bytes,
    extract::Request,
    http::{HeaderMap, Method, header},
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    engine::EngineError,
    errors::GraphError,
    params::Params,
    state::{AppState, RequestId},
};

pub(crate) const SESSION_CAPACITY: usize = 64;
pub(crate) const HANDLE_CAPACITY: usize = 128;
/// The largest file any accepted type allows (PDF documents).
const MAX_FILE: u64 = 100 * 1024 * 1024;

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
impl Sessions {
    pub fn clear(&self) {
        self.0.lock().clear();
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
    let bytes = to_bytes(request.into_body(), limit).await.map_err(|_| {
        engine(EngineError::Invalid(
            "The body exceeds the remaining file length.",
        ))
    })?;
    let completed = {
        let mut sessions = state.inner.uploads.0.lock();
        let session = sessions
            .get_mut(id)
            .ok_or(EngineError::Invalid("Unknown upload session."))
            .map_err(engine)?;
        if offset != session.data.len() as u64 {
            return Err(engine(EngineError::Invalid(
                "file_offset must equal the bytes already uploaded; read it with GET first.",
            )));
        }
        if session.data.len() as u64 + bytes.len() as u64 > session.file_length {
            return Err(engine(EngineError::Invalid(
                "The body exceeds the remaining file length.",
            )));
        }
        session.data.extend_from_slice(&bytes);
        if (session.data.len() as u64) < session.file_length {
            // Meta documents only the completed response; a partial body keeps the
            // session open, reporting the offset to resume from as GET does.
            return Ok(json!({"id": id, "file_offset": session.data.len()}));
        }
        sessions
            .remove(id)
            .ok_or(EngineError::Invalid("Unknown upload session."))
            .map_err(engine)?
    };
    let file = complete(state, completed).map_err(engine)?;
    Ok(json!({ "h": file.handle }))
}

fn complete(state: &AppState, session: Session) -> Result<UploadedFile, EngineError> {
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
    let file = UploadedFile {
        handle: format!("4::{}", state.resource_id("handle")),
        file_name: session.file_name,
        mime_type: session.file_type,
        file_size: session.file_length,
        sha256: format!("{:x}", Sha256::digest(&session.data)),
    };
    state.mutate(|db, _| {
        state.ensure_running()?;
        if db.uploads.len() >= HANDLE_CAPACITY {
            return Err(EngineError::Capacity(
                "Upload handle limit reached; reset the emulator.",
            ));
        }
        db.uploads.insert(file.handle.clone(), file.clone());
        Ok(file)
    })
}
