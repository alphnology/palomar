//! Bounded Flow records are account-owned; JSON assets and lifecycle changes commit atomically.

mod crypto;
pub(crate) mod endpoint;
pub(crate) mod forms;
pub(crate) mod json;
pub(crate) mod messaging;
pub(crate) mod r#static;
pub(crate) mod upload;

use std::sync::Arc;

use palomar_domain::flows::{self, Metadata};
pub(crate) use palomar_domain::flows::{Category, LifecycleError, Status};
use serde::{Deserialize, Serialize, Serializer};

use crate::{engine::EngineError, events::EventKind, model::Db, state::AppState};

pub(crate) const CAPACITY: usize = 64;
pub(crate) const ASSET_LIMIT: usize = 256 * 1024;
const MAX_TIMESTAMP: u64 = 253_402_300_799;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Flow {
    #[serde(flatten)]
    pub metadata: Metadata,
    /// Snapshots and live events carry only the size; the text is served by the
    /// download route and persisted through the checkpoint's `flow_assets`.
    #[serde(
        rename = "asset_bytes",
        serialize_with = "asset_bytes",
        skip_deserializing
    )]
    pub asset: Option<Arc<str>>,
    pub validation_errors: Vec<json::ValidationError>,
    pub updated_at: u64,
    /// Counts asset uploads, since `updated_at` has whole-second resolution and
    /// clients refetch the asset when it changes. Restore starts it again at 0.
    #[serde(skip_deserializing)]
    pub asset_revision: u64,
}

pub(crate) struct Draft {
    pub name: String,
    pub categories: Vec<Category>,
    pub endpoint_uri: Option<String>,
    pub clone_flow_id: Option<String>,
    pub asset: Option<String>,
    pub publish: bool,
}

pub(crate) struct Patch {
    pub name: Option<String>,
    pub categories: Option<Vec<Category>>,
    pub endpoint_uri: EndpointChange,
}

pub(crate) enum EndpointChange {
    Keep,
    Clear,
    Set(String),
}

#[allow(
    clippy::ref_option,
    reason = "serde's serialize_with passes a reference to the field."
)]
fn asset_bytes<S: Serializer>(asset: &Option<Arc<str>>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_some(&asset.as_ref().map(|asset| asset.len()))
}

pub(crate) fn endpoint_url(value: &str) -> Result<reqwest::Url, EngineError> {
    let invalid = || {
        EngineError::Invalid(
            "Flow endpoints require HTTPS, or HTTP on loopback, without credentials or fragments.",
        )
    };
    let url = reqwest::Url::parse(value).map_err(|_| invalid())?;
    let loopback = url.host_str().is_some_and(|host| {
        host.eq_ignore_ascii_case("localhost")
            || host
                .trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    });
    if value.len() > 2048
        || value.chars().any(char::is_control)
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || !(url.scheme() == "https" || url.scheme() == "http" && loopback)
    {
        return Err(invalid());
    }
    Ok(url)
}
impl AppState {
    /// Meta requires HTTPS endpoints. Loopback HTTP, which `endpoint_url` admits for
    /// stored records, is used only when the operator opted in.
    pub(crate) fn endpoint_allowed(&self, endpoint: Option<&str>) -> Result<(), EngineError> {
        let url = endpoint.map(endpoint_url).transpose()?;
        if url.is_some_and(|url| url.scheme() == "http")
            && !self.inner.config.allow_http_flow_endpoints
        {
            return Err(EngineError::Invalid(
                "Flow endpoints require HTTPS, as on Meta; start Palomar with --allow-http-flow-endpoints to use a loopback HTTP endpoint.",
            ));
        }
        Ok(())
    }
}

pub(crate) fn validate_endpoint(endpoint: Option<&str>) -> Result<(), EngineError> {
    endpoint.map(endpoint_url).transpose().map(|_| ())
}

impl Flow {
    pub(crate) fn validate(&self) -> Result<(), EngineError> {
        if self.updated_at > MAX_TIMESTAMP {
            return Err(EngineError::Invalid(
                "Flow timestamp exceeds the supported calendar range.",
            ));
        }
        flows::validate(&self.metadata.name, &self.metadata.categories)?;
        validate_endpoint(self.metadata.endpoint_uri.as_deref())?;
        let errors = self
            .asset
            .as_deref()
            .map(json::validate)
            .transpose()?
            .unwrap_or_default();
        if errors != self.validation_errors {
            return Err(EngineError::Invalid(
                "Flow validation results do not match its asset.",
            ));
        }
        if self.metadata.status != Status::Draft && !self.publishable() {
            return Err(LifecycleError::Publish.into());
        }
        Ok(())
    }

    fn publishable(&self) -> bool {
        if self.metadata.endpoint_uri.is_some() {
            return self.validation_errors.is_empty()
                && self
                    .asset
                    .as_deref()
                    .and_then(|raw| r#static::Definition::parse(raw).ok())
                    .is_some_and(|d| d.data_api_version.as_deref() == Some("3.0"));
        }
        self.asset.is_some()
            && self.validation_errors.is_empty()
            && self.metadata.endpoint_uri.is_none()
            && self
                .asset
                .as_deref()
                .and_then(|asset| serde_json::from_str::<serde_json::Value>(asset).ok())
                .is_some_and(|asset| {
                    asset.get("data_api_version").is_none() && !json::uses_exchange(&asset)
                })
    }
}

/// Meta: "You need to upload and sign a public key to a phone number before you can
/// send or publish a Flow." Checked when publishing, not on restore, so a published
/// record stays valid.
fn publish(db: &Db, flow: &Flow) -> Result<Status, EngineError> {
    // Report why an endpoint draft's JSON is rejected (routing, size, ...)
    // instead of only the generic 139002 detail.
    if flow.metadata.status == Status::Draft
        && flow.metadata.endpoint_uri.is_some()
        && flow.validation_errors.is_empty()
        && let Some(raw) = flow.asset.as_deref()
        && let Err(EngineError::Invalid(reason)) = r#static::Definition::parse(raw)
    {
        return Err(EngineError::FlowPublish(reason));
    }
    let status = flow.metadata.status.publish(flow.publishable())?;
    if flow.metadata.endpoint_uri.is_some()
        && !db.flow_keys.keys().any(|phone| {
            db.phone_waba(phone)
                .is_ok_and(|waba| waba == flow.metadata.waba_id)
        })
    {
        return Err(LifecycleError::PublishKey.into());
    }
    Ok(status)
}

fn existing<'a>(db: &'a Db, id: &str) -> Result<&'a Flow, EngineError> {
    db.flows
        .get(id)
        .ok_or(EngineError::Invalid("Unknown Flow."))
}

impl AppState {
    pub(crate) fn create_flow(&self, waba: &str, draft: Draft) -> Result<Flow, EngineError> {
        flows::validate(&draft.name, &draft.categories)?;
        self.endpoint_allowed(draft.endpoint_uri.as_deref())?;
        let supplied_errors = draft.asset.as_deref().map(json::validate).transpose()?;
        self.mutate(|db, events| {
            self.ensure_running()?;
            if !db.wabas.contains_key(waba) {
                return Err(EngineError::Invalid("Unknown WABA."));
            }
            if db.flows.len() >= CAPACITY {
                return Err(EngineError::Capacity(
                    "Flow limit reached; delete unused drafts or reset state.",
                ));
            }
            let source = draft
                .clone_flow_id
                .as_deref()
                .map(|id| {
                    existing(db, id).and_then(|source| {
                        if source.metadata.waba_id == waba {
                            Ok(source)
                        } else {
                            Err(EngineError::Invalid("Clone a Flow owned by this WABA."))
                        }
                    })
                })
                .transpose()?;
            if source.is_some() && draft.asset.is_some() {
                return Err(EngineError::Invalid(
                    "Supply clone_flow_id or flow_json, not both.",
                ));
            }
            let mut flow = Flow {
                updated_at: self.now().min(MAX_TIMESTAMP),
                metadata: Metadata {
                    id: self.numeric_id()?,
                    waba_id: waba.into(),
                    name: draft.name,
                    categories: draft.categories,
                    status: Status::Draft,
                    endpoint_uri: draft
                        .endpoint_uri
                        .or_else(|| source.and_then(|s| s.metadata.endpoint_uri.clone())),
                },
                asset: draft
                    .asset
                    .map(Arc::from)
                    .or_else(|| source.and_then(|s| s.asset.clone())),
                validation_errors: supplied_errors.clone().unwrap_or_else(|| {
                    source.map_or_else(Vec::new, |s| s.validation_errors.clone())
                }),
                asset_revision: 0,
            };
            // A clone inherits its source's endpoint, which must still be allowed now.
            self.endpoint_allowed(flow.metadata.endpoint_uri.as_deref())?;
            // Meta publishes only inline JSON without validation errors; an invalid
            // definition is still saved as a draft with its errors.
            if draft.publish && supplied_errors.as_ref().is_some_and(Vec::is_empty) {
                flow.metadata.status = publish(db, &flow)?;
            }
            db.flows.insert(flow.metadata.id.clone(), flow.clone());
            events.publish(EventKind::FlowChanged(flow.clone()));
            Ok(flow)
        })
    }

    pub(crate) fn edit_flow(&self, id: &str, patch: Patch) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            let flow = existing(db, id)?;
            flow.metadata.status.editable()?;
            let mut flow = flow.clone();
            flow.updated_at = self.now().min(MAX_TIMESTAMP);
            if let Some(name) = patch.name {
                flow.metadata.name = name;
            }
            if let Some(categories) = patch.categories {
                flow.metadata.categories = categories;
            }
            match patch.endpoint_uri {
                EndpointChange::Keep => {}
                EndpointChange::Clear => flow.metadata.endpoint_uri = None,
                EndpointChange::Set(endpoint) => {
                    self.endpoint_allowed(Some(&endpoint))?;
                    flow.metadata.endpoint_uri = Some(endpoint);
                }
            }
            flow.validate()?;
            db.flows.insert(id.into(), flow.clone());
            events.publish(EventKind::FlowChanged(flow));
            Ok(())
        })
    }

    pub(crate) fn set_flow_asset(
        &self,
        id: &str,
        asset: String,
        epoch: &tokio_util::sync::CancellationToken,
    ) -> Result<Vec<json::ValidationError>, EngineError> {
        let errors = json::validate(&asset)?;
        self.mutate(|db, events| {
            self.ensure_running()?;
            if epoch.is_cancelled() {
                return Err(EngineError::Invalid(
                    "State changed during the Flow upload; retry.",
                ));
            }
            let flow = db
                .flows
                .get_mut(id)
                .ok_or(EngineError::Invalid("Unknown Flow."))?;
            flow.metadata.status.editable()?;
            flow.asset = Some(asset.into());
            flow.asset_revision += 1;
            flow.updated_at = self.now().min(MAX_TIMESTAMP);
            flow.validation_errors.clone_from(&errors);
            events.publish(EventKind::FlowChanged(flow.clone()));
            Ok(errors)
        })
    }

    pub(crate) fn flow_lifecycle(&self, id: &str, action: &str) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            let flow = existing(db, id)?;
            let status = match action {
                "publish" => publish(db, flow)?,
                "deprecate" => flow.metadata.status.deprecate()?,
                "delete" => {
                    flow.metadata.status.deletable()?;
                    db.flows.remove(id);
                    events.publish(EventKind::FlowDeleted(id.into()));
                    return Ok(());
                }
                _ => return Err(EngineError::Invalid("Unknown Flow lifecycle operation.")),
            };
            let flow = db
                .flows
                .get_mut(id)
                .ok_or(EngineError::Invalid("Unknown Flow."))?;
            flow.metadata.status = status;
            flow.updated_at = self.now().min(MAX_TIMESTAMP);
            events.publish(EventKind::FlowChanged(flow.clone()));
            Ok(())
        })
    }
}
