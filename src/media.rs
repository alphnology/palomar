//! Media bytes have an independent budget; snapshots and live events contain metadata only.

use std::{collections::BTreeMap, fmt, sync::Arc};

use axum::{
    Extension,
    body::{Body, Bytes, to_bytes},
    extract::{Path, Request, State, rejection::PathRejection},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use hmac::{Hmac, Mac};
use http_body_util::BodyExt;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::{
    engine::EngineError,
    errors::GraphError,
    events::EventKind,
    multipart,
    params::Params,
    state::{AppState, RequestId},
};

const MIB: usize = 1024 * 1024;
pub(crate) const MAX_UPLOAD_BYTES: usize = 100 * MIB + 64 * 1024;
const URL_LIFETIME: u64 = 300;
const MAX_FILES: usize = 128;
const API_LIFETIME: u64 = 30 * 86_400;
const WEBHOOK_LIFETIME: u64 = 7 * 86_400;

#[derive(Clone, Copy, Debug, thiserror::Error)]
pub(crate) enum MediaError {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("Media is not available.")]
    Missing,
    #[error("Media exceeds its supported size limit.")]
    TooLarge,
    #[error("Media storage is full; delete files or reset the emulator.")]
    Capacity,
    #[error("State was reset during upload; retry the request.")]
    StaleUpload,
    #[error("Download URL is invalid or expired; retrieve fresh media metadata.")]
    InvalidDownload,
    #[error("The emulator is shutting down.")]
    Shutdown,
    #[error("Media URL signing failed.")]
    Signing,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Media {
    pub id: String,
    pub phone_number_id: String,
    pub filename: String,
    pub mime_type: String,
    pub sha256: String,
    pub file_size: u64,
    pub created_at: String,
    /// Unix deadline. Legacy records derive 30 days from `created_at`; voicemail
    /// announcements are exempt from expiry and leave this unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
    /// Set for media uploaded for a single purpose, such as a voicemail announcement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_case: Option<UseCase>,
}

/// The Media Upload API's `use_case`. Meta documents one value: a voicemail
/// announcement, which "can only be used as a voicemail announcement and cannot be sent
/// as a regular message".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum UseCase {
    CallVoicemailAnnouncement,
}

impl Media {
    pub(crate) fn available(&self, now: u64) -> bool {
        self.use_case.is_some()
            || self
                .expires_at
                .or_else(|| {
                    self.created_at
                        .parse::<u64>()
                        .ok()
                        .map(|created| created.saturating_add(API_LIFETIME))
                })
                .is_some_and(|expires| now < expires)
    }

    pub(crate) fn valid_expiry(&self) -> bool {
        self.created_at.parse::<u64>().is_ok_and(|created| {
            self.expires_at.is_none_or(|expires| {
                self.use_case.is_none()
                    && expires >= created
                    && expires <= created.saturating_add(API_LIFETIME)
            })
        })
    }
}

#[derive(Clone)]
struct Blob(Bytes);
impl fmt::Debug for Blob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Blob").field(&self.0.len()).finish()
    }
}

#[derive(Debug)]
pub(crate) struct Store {
    files: Mutex<BTreeMap<String, Blob>>,
    pub uploads: Arc<Semaphore>,
}
impl Store {
    pub fn new() -> Self {
        Self {
            files: Mutex::new(BTreeMap::new()),
            uploads: Arc::new(Semaphore::new(2)),
        }
    }
    pub(crate) fn snapshot(&self) -> BTreeMap<String, Bytes> {
        self.files
            .lock()
            .iter()
            .map(|(id, blob)| (id.clone(), blob.0.clone()))
            .collect()
    }
    pub(crate) fn restore(&self, files: BTreeMap<String, Bytes>) {
        *self.files.lock() = files
            .into_iter()
            .map(|(id, bytes)| (id, Blob(bytes)))
            .collect();
    }
    pub fn clear(&self) {
        self.files.lock().clear();
    }
}

struct Prepared {
    upload: multipart::Upload,
    mime_type: String,
    sha256: String,
    use_case: Option<UseCase>,
}

/// Who is uploading: a Graph client authorized for the phone, or the local simulator
/// standing in for a messaging user, whose control routes carry no Graph token.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Uploader {
    Graph,
    Simulator,
}

pub(crate) async fn upload(
    state: &AppState,
    phone: &str,
    trace: &RequestId,
    request: Request,
    uploader: Uploader,
) -> Result<Value, GraphError> {
    let epoch = state.inner.engine.epoch.lock().clone();
    if epoch.is_cancelled() {
        return Err(GraphError::media(trace, MediaError::Shutdown));
    }
    let (parts, mut body) = request.into_parts();
    let mut params = Params::from_headers_query(&parts.headers, parts.uri.query(), trace)?;
    if uploader == Uploader::Graph && params.token().is_some() {
        state.authorize_graph(params.token(), phone, &axum::http::Method::POST, trace)?;
    }
    validate_upload_length(&parts.headers, trace)?;
    let content_type = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let mut initial = if uploader == Uploader::Graph {
        authentication_preamble(
            state,
            phone,
            trace,
            &mut params,
            &mut body,
            &content_type,
            &epoch,
        )
        .await?
    } else {
        Vec::new()
    };
    if !state.inner.db.read().phone_numbers.contains_key(phone) {
        return Err(GraphError::invalid(
            trace,
            "The requested phone number does not exist.",
        ));
    }
    let permit = state
        .inner
        .media
        .uploads
        .clone()
        .try_acquire_owned()
        .map_err(|_| {
            GraphError::engine(
                trace,
                EngineError::Capacity("Two media uploads are already in progress; retry shortly."),
            )
        })?;
    let tail = tokio::select! {
        biased;
        () = epoch.cancelled() => return Err(GraphError::media(trace, if state.inner.shutdown.is_cancelled() { MediaError::Shutdown } else { MediaError::StaleUpload })),
        result = to_bytes(body,MAX_UPLOAD_BYTES.saturating_sub(initial.len())) => result.map_err(|error| {
            use std::error::Error as _;
            GraphError::media(trace,if error.source().is_some_and(<dyn std::error::Error>::is::<http_body_util::LengthLimitError>) { MediaError::TooLarge } else { MediaError::Invalid("Could not read the media upload.") })
        })?,
    };
    if initial.len() > MAX_UPLOAD_BYTES {
        return Err(GraphError::media(trace, MediaError::TooLarge));
    }
    let bytes = if initial.is_empty() {
        tail
    } else {
        initial.extend_from_slice(&tail);
        Bytes::from(initial)
    };
    let (prepared, _permit) = state
        .inner
        .engine
        .tasks
        .spawn_blocking(move || {
            let result = prepare(multipart::decode(&bytes, &content_type)?);
            result.map(|prepared| (prepared, permit))
        })
        .await
        .map_err(|_| {
            GraphError::media(
                trace,
                MediaError::Invalid("Media processing did not complete."),
            )
        })?
        .map_err(|error| GraphError::media(trace, error))?;
    params.extend(prepared.upload.fields.clone());
    if uploader == Uploader::Graph {
        state.authorize_graph(params.token(), phone, &axum::http::Method::POST, trace)?;
        require_whatsapp(&params, trace)?;
    }
    let record = state
        .store_media(phone, prepared, &epoch, uploader)
        .map_err(|error| GraphError::media(trace, error))?;
    Ok(json!({"id":record.id}))
}

fn require_whatsapp(params: &Params, trace: &RequestId) -> Result<(), GraphError> {
    if params
        .string("messaging_product")
        .map_err(|error| GraphError::engine(trace, error))?
        != Some("whatsapp")
    {
        return Err(GraphError::media(
            trace,
            MediaError::Invalid("messaging_product must be whatsapp."),
        ));
    }
    Ok(())
}

fn validate_upload_length(
    headers: &axum::http::HeaderMap,
    trace: &RequestId,
) -> Result<(), GraphError> {
    if headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok())
        .is_some_and(|size| size > MAX_UPLOAD_BYTES)
    {
        return Err(GraphError::media(trace, MediaError::TooLarge));
    }
    Ok(())
}

/// Reads just enough of a multipart body to find an `access_token` field when
/// the header and query carry none, authorizing `resource` before the rest of
/// the body is accepted. Returns the bytes already consumed.
pub(crate) async fn authentication_preamble(
    state: &AppState,
    phone: &str,
    trace: &RequestId,
    params: &mut Params,
    body: &mut Body,
    content_type: &str,
    epoch: &CancellationToken,
) -> Result<Vec<u8>, GraphError> {
    let mut initial = Vec::new();
    if params.token().is_none() {
        let mut prefix = Vec::new();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let frame = tokio::select! {
                biased;
                () = epoch.cancelled() => return Err(GraphError::auth(trace)),
                result=tokio::time::timeout_at(deadline,body.frame()) => result.ok().flatten().and_then(Result::ok).ok_or_else(||GraphError::auth(trace))?,
            };
            let Ok(chunk) = frame.into_data() else {
                continue;
            };
            prefix.extend_from_slice(&chunk[..chunk.len().min(16384 - prefix.len())]);
            let token = multipart::authentication(&prefix, content_type)
                .map_err(|_| GraphError::auth(trace))?;
            if let Some(token) = token {
                params.extend(serde_json::Map::from_iter([(
                    "access_token".into(),
                    Value::String(token),
                )]));
                state.authorize_graph(params.token(), phone, &axum::http::Method::POST, trace)?;
                if initial.len() + chunk.len() > MAX_UPLOAD_BYTES {
                    return Err(GraphError::media(trace, MediaError::TooLarge));
                }
                initial.extend_from_slice(&chunk);
                break;
            }
            if prefix.len() == 16384 {
                return Err(GraphError::auth(trace));
            }
            initial.extend_from_slice(&chunk);
        }
    }
    Ok(initial)
}

fn prepare(upload: multipart::Upload) -> Result<Prepared, MediaError> {
    let declared = upload
        .fields
        .get("type")
        .and_then(Value::as_str)
        .map(parse_mime)
        .transpose()?;
    let part = upload.content_type.as_deref().map(parse_mime).transpose()?;
    let mime = declared
        .as_ref()
        .or(part.as_ref())
        .ok_or(MediaError::Invalid(
            "A supported file Content-Type or type field is required.",
        ))?;
    if part.as_ref().is_some_and(|part| {
        part.essence_str() != "application/octet-stream" && part.essence_str() != mime.essence_str()
    }) {
        return Err(MediaError::Invalid(
            "The type field and file Content-Type disagree.",
        ));
    }
    validate_file(mime, &upload.data)?;
    let use_case = upload
        .fields
        .get("use_case")
        .map(|value| match value.as_str() {
            Some("call_voicemail_announcement") => Ok(UseCase::CallVoicemailAnnouncement),
            _ => Err(MediaError::Invalid(
                "use_case must be call_voicemail_announcement.",
            )),
        })
        .transpose()?;
    // Meta also requires the Opus codec and under 60 seconds; Palomar does not decode
    // audio, so only the MIME type is checked.
    if use_case.is_some() && mime.essence_str() != "audio/ogg" {
        return Err(MediaError::Invalid(
            "A voicemail announcement must be audio/ogg.",
        ));
    }
    let sha256 = format!("{:x}", Sha256::digest(&upload.data));
    Ok(Prepared {
        mime_type: mime.to_string(),
        upload,
        sha256,
        use_case,
    })
}

fn parse_mime(value: &str) -> Result<mime::Mime, MediaError> {
    value
        .parse()
        .map_err(|_| MediaError::Invalid("Invalid media MIME type."))
}

pub(crate) fn validate_file(mime: &mime::Mime, data: &[u8]) -> Result<(), MediaError> {
    let (limit, recognized) = match mime.essence_str() {
        "image/png" => (5 * MIB, data.starts_with(b"\x89PNG\r\n\x1a\n")),
        "image/jpeg" => (5 * MIB, data.starts_with(b"\xff\xd8\xff")),
        "image/webp" => {
            let animated = data.get(12..16) == Some(b"VP8X")
                && data.get(20).is_some_and(|flags| flags & 2 != 0);
            (
                if animated { 500 * 1024 } else { 100 * 1024 },
                data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP"),
            )
        }
        "audio/aac" => (
            16 * MIB,
            data.len() >= 2 && data[0] == 0xff && data[1] & 0xf6 == 0xf0,
        ),
        "audio/amr" => (
            16 * MIB,
            data.starts_with(b"#!AMR\n") || data.starts_with(b"#!AMR-WB\n"),
        ),
        "audio/mpeg" => (
            16 * MIB,
            data.starts_with(b"ID3")
                || (data.len() >= 2 && data[0] == 0xff && data[1] & 0xe0 == 0xe0),
        ),
        "audio/mp4" | "video/mp4" | "video/3gpp" | "video/3gp" => {
            (16 * MIB, data.get(4..8) == Some(b"ftyp"))
        }
        "audio/ogg" => (
            16 * MIB,
            data.starts_with(b"OggS")
                && memchr::memmem::find(&data[..data.len().min(4096)], b"OpusHead").is_some()
                && mime
                    .get_param("codecs")
                    .is_none_or(|codec| codec.as_str().eq_ignore_ascii_case("opus")),
        ),
        "application/pdf" => (100 * MIB, data.starts_with(b"%PDF-")),
        "text/plain" => (
            100 * MIB,
            std::str::from_utf8(data).is_ok() && !data.contains(&0),
        ),
        "application/msword" | "application/vnd.ms-excel" | "application/vnd.ms-powerpoint" => (
            100 * MIB,
            data.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"),
        ),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        | "application/vnd.openxmlformats-officedocument.presentationml.presentation" => {
            (100 * MIB, data.starts_with(b"PK\x03\x04"))
        }
        _ => return Err(MediaError::Invalid("Unsupported media MIME type.")),
    };
    if data.len() > limit {
        return Err(MediaError::TooLarge);
    }
    if data.is_empty() || !recognized {
        return Err(MediaError::Invalid(
            "File bytes do not match the declared media format.",
        ));
    }
    Ok(())
}

impl AppState {
    fn store_media(
        &self,
        phone: &str,
        prepared: Prepared,
        epoch: &CancellationToken,
        uploader: Uploader,
    ) -> Result<Media, MediaError> {
        self.mutate(|db, events| {
            if self.inner.shutdown.is_cancelled() {
                return Err(MediaError::Shutdown);
            }
            if epoch.is_cancelled() {
                return Err(MediaError::StaleUpload);
            }
            if !db.phone_numbers.contains_key(phone) {
                return Err(MediaError::Missing);
            }
            let size =
                u64::try_from(prepared.upload.data.len()).map_err(|_| MediaError::TooLarge)?;
            self.expire_media(db, events);
            let used: u64 = db.media.values().map(|media| media.file_size).sum();
            if db.media.len() == MAX_FILES || size + used > self.inner.config.media_store_bytes {
                return Err(MediaError::Capacity);
            }
            let now = self.now();
            let media = Media {
                // Meta media IDs are numeric; SDKs such as Pywa recognize them only so.
                id: self.numeric_id().map_err(|_| MediaError::Capacity)?,
                phone_number_id: phone.into(),
                filename: prepared.upload.filename,
                mime_type: prepared.mime_type,
                sha256: prepared.sha256,
                file_size: size,
                created_at: now.to_string(),
                expires_at: prepared.use_case.is_none().then(|| {
                    now.saturating_add(match uploader {
                        Uploader::Graph => API_LIFETIME,
                        Uploader::Simulator => WEBHOOK_LIFETIME,
                    })
                }),
                use_case: prepared.use_case,
            };
            self.inner
                .media
                .files
                .lock()
                .insert(media.id.clone(), Blob(prepared.upload.data));
            db.media.insert(media.id.clone(), media.clone());
            events.publish(EventKind::MediaStored(media.clone()));
            Ok(media)
        })
    }

    pub(crate) fn media_metadata(
        &self,
        id: &str,
        owner: Option<&str>,
    ) -> Result<Value, MediaError> {
        let db = self.inner.db.read();
        let media = db
            .media
            .get(id)
            .filter(|media| owner.is_none_or(|owner| owner == media.phone_number_id))
            .filter(|media| media.available(self.now()))
            .ok_or(MediaError::Missing)?;
        Ok(
            json!({"id":id,"url":self.media_url(id)?,"mime_type":media.mime_type,"sha256":media.sha256,"file_size":media.file_size,"messaging_product":"whatsapp"}),
        )
    }

    /// A signed, expiring download URL for stored media, as `GET /{media-id}` returns and
    /// inbound media webhooks carry.
    pub(crate) fn media_url(&self, id: &str) -> Result<String, MediaError> {
        let expires = self.now().saturating_add(URL_LIFETIME);
        let signature = self.media_signature(id, expires)?;
        Ok(format!(
            "{}/_media/{id}?expires={expires}&signature={signature}",
            self.inner.config.base_url()
        ))
    }

    pub(crate) fn delete_media(&self, id: &str, owner: Option<&str>) -> Result<Value, MediaError> {
        self.mutate(|db, events| {
            if self.inner.shutdown.is_cancelled() {
                return Err(MediaError::Shutdown);
            }
            if db.media.get(id).is_none_or(|media| {
                !media.available(self.now())
                    || owner.is_some_and(|owner| owner != media.phone_number_id)
            }) {
                return Err(MediaError::Missing);
            }
            db.media.remove(id);
            self.inner.media.files.lock().remove(id);
            events.publish(EventKind::MediaDeleted(id.into()));
            Ok(json!({"success":true}))
        })
    }

    fn media_signature(&self, id: &str, expires: u64) -> Result<String, MediaError> {
        Ok(format!(
            "{:x}",
            self.media_mac(id, expires)?.finalize().into_bytes()
        ))
    }

    /// Reclaim expired files at upload/send boundaries. Historical messages keep
    /// their frozen metadata, as they do for explicitly deleted media.
    pub(crate) fn expire_media(
        &self,
        db: &mut crate::model::Db,
        events: &mut crate::events::EventBus,
    ) {
        let expired: Vec<_> = db
            .media
            .values()
            .filter(|media| !media.available(self.now()))
            .map(|media| media.id.clone())
            .collect();
        if expired.is_empty() {
            return;
        }
        let mut files = self.inner.media.files.lock();
        for id in expired {
            db.media.remove(&id);
            files.remove(&id);
            events.publish(EventKind::MediaDeleted(id));
        }
    }
    fn media_mac(&self, id: &str, expires: u64) -> Result<Hmac<Sha256>, MediaError> {
        let mut signer = Hmac::<Sha256>::new_from_slice(self.inner.config.app_secret().as_bytes())
            .map_err(|_| MediaError::Signing)?;
        signer.update(format!("palomar/media\n{id}\n{expires}").as_bytes());
        Ok(signer)
    }
}

pub(crate) async fn download(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Response, GraphError> {
    let Path(id) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let params = Params::parse(request, &trace).await?;
    state.authorize_graph(params.token(), &id, &axum::http::Method::GET, &trace)?;
    let fail = || GraphError::media(&trace, MediaError::InvalidDownload);
    let expires = params
        .string("expires")
        .ok()
        .flatten()
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(fail)?;
    let signature = params.string("signature").ok().flatten().ok_or_else(fail)?;
    if state.now() >= expires
        || signature.len() != 64
        || !signature.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(fail());
    }
    let mut expected = [0u8; 32];
    for (slot, pair) in expected
        .iter_mut()
        .zip(signature.as_bytes().chunks_exact(2))
    {
        *slot = u8::from_str_radix(std::str::from_utf8(pair).map_err(|_| fail())?, 16)
            .map_err(|_| fail())?;
    }
    state
        .media_mac(&id, expires)
        .map_err(|error| GraphError::media(&trace, error))?
        .verify_slice(&expected)
        .map_err(|_| fail())?;
    let db = state.inner.db.read();
    let metadata = db
        .media
        .get(&id)
        .filter(|media| media.available(state.now()))
        .ok_or_else(|| GraphError::media(&trace, MediaError::Missing))?;
    let blob = state
        .inner
        .media
        .files
        .lock()
        .get(&id)
        .cloned()
        .ok_or_else(|| GraphError::media(&trace, MediaError::Missing))?;
    let mut response = Body::from(blob.0).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&metadata.mime_type).map_err(|_| {
            GraphError::media(&trace, MediaError::Invalid("Invalid stored MIME type."))
        })?,
    );
    headers.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from(metadata.file_size),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}

pub(crate) fn status(error: MediaError) -> (StatusCode, u32, &'static str, &'static str) {
    match error {
        MediaError::Invalid(details) => (
            StatusCode::BAD_REQUEST,
            131_053,
            "Media upload error",
            details,
        ),
        MediaError::Missing => (
            StatusCode::NOT_FOUND,
            100,
            "Unsupported request",
            "Media is not available.",
        ),
        MediaError::TooLarge => (
            StatusCode::PAYLOAD_TOO_LARGE,
            131_053,
            "Media upload error",
            "Media exceeds its supported size limit.",
        ),
        MediaError::Capacity => (
            StatusCode::TOO_MANY_REQUESTS,
            4,
            "Application request limit reached",
            "Delete media or reset state to free storage.",
        ),
        MediaError::StaleUpload => (
            StatusCode::CONFLICT,
            131_009,
            "State changed",
            "State was reset during upload; retry the request.",
        ),
        MediaError::InvalidDownload => (
            StatusCode::FORBIDDEN,
            131_009,
            "Invalid download URL",
            "Retrieve media metadata to get a fresh download URL.",
        ),
        MediaError::Shutdown => (
            StatusCode::SERVICE_UNAVAILABLE,
            135_000,
            "Service unavailable",
            "The emulator is shutting down.",
        ),
        MediaError::Signing => (
            StatusCode::INTERNAL_SERVER_ERROR,
            135_000,
            "Generic user error",
            "Media URL signing failed.",
        ),
    }
}
