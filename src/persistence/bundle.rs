//! Portable synthetic state with no filesystem paths, compression, or callback credentials.

use super::{Checkpoint, VERSION, digest, hash, invalid};
use crate::{
    errors::GraphError,
    state::{AppState, RequestId},
};
use axum::{
    Extension, Json,
    body::{Bytes, to_bytes},
    extract::{Request, State},
    response::IntoResponse,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

const FORMAT: &str = "palomar.synthetic-reproduction";
const MAX_BUNDLE: usize = 64 * 1024 * 1024;
const MAX_BLOBS: usize = 128;

/// Explicit caller declaration: bundles contain synthetic fixtures, never production data.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub enum SharingPolicy {
    #[serde(rename = "synthetic-only")]
    SyntheticOnly,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExportRequest {
    policy: SharingPolicy,
}

// No Debug: fixture contents may be private even with a caller's synthetic declaration.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Blob {
    sha256: String,
    base64: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Bundle {
    format: String,
    version: u32,
    policy: SharingPolicy,
    manifest: serde_json::Value,
    manifest_sha256: String,
    blobs: Vec<Blob>,
}

fn sanitized(checkpoint: &Checkpoint) -> bool {
    checkpoint.pins.is_empty()
        && checkpoint.callbacks.is_empty()
        && checkpoint.flow_previews.is_empty()
        && checkpoint.flow_message_endpoints.is_empty()
        && checkpoint.data.webhooks.is_empty()
        && checkpoint.data.uploads.is_empty()
        && checkpoint
            .data
            .flows
            .values()
            .all(|flow| flow.metadata.endpoint_uri.is_none())
        && checkpoint.data.subscriptions.app.is_none()
        && checkpoint.data.subscriptions.phones.is_empty()
        && checkpoint
            .data
            .subscriptions
            .bindings
            .values()
            .all(|binding| binding.callback.is_none())
}

impl AppState {
    /// Capture one bounded, self-contained synthetic fixture, omitting credentials and callback history.
    ///
    /// Message/contact contents and media are included verbatim. The policy is an explicit caller
    /// declaration, not automatic PII detection. Checkpoint files and startup configuration are unchanged.
    /// # Errors
    /// Rejects manual time, oversized captures, unavailable media, or inconsistent state.
    pub fn export_reproduction_bundle(&self, policy: SharingPolicy) -> io::Result<Vec<u8>> {
        self.ensure_checkpoint_clock()?;
        let (mut checkpoint, media) = Checkpoint::capture(self);
        checkpoint.pins.clear();
        checkpoint.callbacks.clear();
        checkpoint.flow_previews.clear();
        checkpoint.flow_message_endpoints.clear();
        checkpoint.data.webhooks.clear();
        checkpoint.data.uploads.clear();
        checkpoint.data.calls.clear();
        checkpoint.data.subscriptions = crate::subscriptions::Subscriptions::default();
        for flow in checkpoint.data.flows.values_mut() {
            flow.metadata.endpoint_uri = None;
            flow.preview = None;
        }
        let mut manifest = serde_json::to_value(&checkpoint)
            .map_err(|_| invalid("Could not encode bundle manifest."))?;
        if let Some(phones) = manifest["data"]["phone_settings"].as_object_mut() {
            for phone in phones.values_mut() {
                phone["two_step_enabled"] = false.into();
            }
        }
        let manifest_bytes = serde_json::to_vec(&manifest)
            .map_err(|_| invalid("Could not encode bundle manifest."))?;
        let mut used = manifest_bytes.len();
        let mut blobs = Vec::new();
        let mut seen = BTreeSet::new();
        for (id, metadata) in &checkpoint.data.media {
            if !seen.insert(metadata.sha256.clone()) {
                continue;
            }
            let bytes = media
                .get(id)
                .ok_or_else(|| invalid("Missing bundle media bytes."))?;
            if !hash(&metadata.sha256)
                || bytes.len() as u64 != metadata.file_size
                || digest(bytes) != metadata.sha256
            {
                return Err(invalid("Bundle media hash or size mismatch."));
            }
            if bytes.len() > MAX_BUNDLE / 4 * 3 {
                return Err(invalid("Reproduction bundle exceeds 64 MiB."));
            }
            let encoded = STANDARD.encode(bytes);
            used = used.saturating_add(encoded.len()).saturating_add(256);
            if used > MAX_BUNDLE || blobs.len() == MAX_BLOBS {
                return Err(invalid(
                    "Reproduction bundle exceeds its size or media limit.",
                ));
            }
            blobs.push(Blob {
                sha256: metadata.sha256.clone(),
                base64: encoded,
            });
        }
        let bundle = Bundle {
            format: FORMAT.into(),
            version: 1,
            policy,
            manifest,
            manifest_sha256: digest(&manifest_bytes),
            blobs,
        };
        let bytes = serde_json::to_vec(&bundle)
            .map_err(|_| invalid("Could not encode reproduction bundle."))?;
        if bytes.len() > MAX_BUNDLE {
            return Err(invalid("Reproduction bundle exceeds 64 MiB."));
        }
        Ok(bytes)
    }

    /// Validate an entire bundle before atomically replacing resources and media.
    /// No workers or callbacks resume; outstanding credentials and uploads are revoked.
    /// # Errors
    /// Rejects malformed, tampered, oversized, private, unsupported or inconsistent bundles without mutation.
    pub fn import_reproduction_bundle(&self, bytes: &[u8]) -> io::Result<()> {
        self.ensure_checkpoint_clock()?;
        if bytes.len() > MAX_BUNDLE {
            return Err(invalid("Reproduction bundle exceeds 64 MiB."));
        }
        let bundle: Bundle = serde_json::from_slice(bytes)
            .map_err(|_| invalid("Invalid reproduction bundle schema."))?;
        if bundle.format != FORMAT
            || bundle.version != 1
            || bundle.manifest["version"] != VERSION
            || bundle.blobs.len() > MAX_BLOBS
        {
            return Err(invalid(
                "Unsupported bundle format, version or media count.",
            ));
        }
        let manifest = serde_json::to_vec(&bundle.manifest)
            .map_err(|_| invalid("Invalid bundle manifest."))?;
        if digest(&manifest) != bundle.manifest_sha256 {
            return Err(invalid("Bundle manifest checksum mismatch."));
        }
        let raw: Checkpoint = serde_json::from_value(bundle.manifest.clone())
            .map_err(|_| invalid("Invalid bundle checkpoint."))?;
        if !sanitized(&raw) {
            return Err(invalid(
                "Bundle contains private callbacks, credentials or transient captures.",
            ));
        }
        let checkpoint = Checkpoint::decode(bundle.manifest, self)?;
        if !sanitized(&checkpoint) {
            return Err(invalid("Bundle restores private callback configuration."));
        }
        let mut by_hash = BTreeMap::new();
        let mut total = 0u64;
        for blob in bundle.blobs {
            if !hash(&blob.sha256) || by_hash.contains_key(&blob.sha256) {
                return Err(invalid("Invalid or duplicate bundle media hash."));
            }
            let bytes = STANDARD
                .decode(blob.base64)
                .map_err(|_| invalid("Invalid bundle media encoding."))?;
            total = total.saturating_add(bytes.len() as u64);
            if total > self.inner.config.media_store_bytes || digest(&bytes) != blob.sha256 {
                return Err(invalid(
                    "Bundle media exceeds capacity or has an invalid checksum.",
                ));
            }
            by_hash.insert(blob.sha256, Bytes::from(bytes));
        }
        let mut used = BTreeSet::new();
        let mut media = BTreeMap::new();
        for (id, metadata) in &checkpoint.data.media {
            let bytes = by_hash
                .get(&metadata.sha256)
                .ok_or_else(|| invalid("Missing bundle media blob."))?;
            if bytes.len() as u64 != metadata.file_size {
                return Err(invalid("Bundle media size mismatch."));
            }
            used.insert(metadata.sha256.clone());
            media.insert(id.clone(), bytes.clone());
        }
        if used.len() != by_hash.len() {
            return Err(invalid("Bundle contains unreferenced media blobs."));
        }
        let _guard = self.inner.checkpoint.lock();
        self.install_checkpoint(checkpoint, media);
        Ok(())
    }
}

pub(crate) async fn export_http(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    payload: Result<Json<ExportRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<impl IntoResponse, GraphError> {
    let Json(request) = payload.map_err(|_| {
        GraphError::invalid(&trace, "Declare policy synthetic-only in a JSON body.")
    })?;
    let bytes =
        tokio::task::spawn_blocking(move || state.export_reproduction_bundle(request.policy))
            .await
            .map_err(|_| GraphError::invalid(&trace, "Bundle export could not complete."))?
            .map_err(|_| {
                GraphError::invalid(
                    &trace,
                    "Bundle export failed; verify media, size and clock configuration.",
                )
            })?;
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "application/json"),
            (
                axum::http::header::CONTENT_DISPOSITION,
                "attachment; filename=palomar-reproduction.json",
            ),
            (axum::http::header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    ))
}

pub(crate) async fn import_http(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<serde_json::Value>, GraphError> {
    let bytes = to_bytes(request.into_body(), MAX_BUNDLE)
        .await
        .map_err(|_| GraphError::invalid(&trace, "Bundle body exceeds 64 MiB."))?;
    tokio::task::spawn_blocking(move || state.import_reproduction_bundle(&bytes))
        .await
        .map_err(|_| GraphError::invalid(&trace, "Bundle import could not complete."))?
        .map_err(|_| {
            GraphError::invalid(
                &trace,
                "Invalid, tampered, private or incompatible reproduction bundle.",
            )
        })?;
    Ok(Json(serde_json::json!({"success":true})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, FromArgMatches};

    #[tokio::test]
    async fn export_removes_callback_query_credentials_without_changing_the_source() {
        let args = crate::config::Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from(["palomar"]);
        let state = AppState::new(crate::config::Config::from_arg_matches(&args).unwrap()).unwrap();
        state.mutate(|db, _| {
            db.subscriptions.app = Some(
                crate::subscriptions::Endpoint::parse(
                    "http://localhost:9090/callback?secret=synthetic-secret",
                )
                .unwrap(),
            );
        });
        let bytes = state
            .export_reproduction_bundle(SharingPolicy::SyntheticOnly)
            .unwrap();
        assert!(
            !std::str::from_utf8(&bytes)
                .unwrap()
                .contains("synthetic-secret")
        );
        assert_eq!(
            state
                .inner
                .db
                .read()
                .subscriptions
                .app
                .as_ref()
                .unwrap()
                .0
                .query(),
            Some("secret=synthetic-secret")
        );
    }
}
