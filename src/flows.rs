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

use crate::{
    engine::EngineError,
    events::{EventBus, EventKind},
    model::Db,
    state::AppState,
    webhook::{Webhook, WebhookField},
};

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
    /// The web preview link `fields=preview` issued last; unset until first requested.
    #[serde(skip)]
    pub preview: Option<Preview>,
}

/// A preview link's secret and expiry. Links open the local portal and last the
/// 30 days documented by Meta.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Preview {
    pub token: String,
    pub expires_at: u64,
}

impl std::fmt::Debug for Preview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Preview")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// 30 days.
pub(crate) const PREVIEW_SECONDS: u64 = 30 * 86_400;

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
        if self.preview.as_ref().is_some_and(|preview| {
            preview.token.len() != 32
                || !preview
                    .token
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                || preview.expires_at > MAX_TIMESTAMP
        }) {
            return Err(EngineError::Invalid(
                "Invalid Flow preview credential or expiry.",
            ));
        }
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

/// Why a draft could not be published now, in the words of Meta's publishing checks,
/// or `None` when it could. Health reads report this instead of publishing.
pub(crate) fn publish_problem(db: &Db, flow: &Flow) -> Option<&'static str> {
    match publish(db, flow) {
        Ok(_) => None,
        Err(EngineError::FlowPublish(reason)) => Some(reason),
        Err(EngineError::Flow(LifecycleError::PublishKey)) => Some(
            "You need to upload and sign a public key to a phone number before you can send or publish a Flow.",
        ),
        Err(_) => Some("You need to verify that the Flow has a valid Flow JSON before publishing."),
    }
}

/// Resolves a template's FLOW button to the ID of a published Flow of the WABA, as
/// Meta stores it: `flow_id` and `flow_name` name "an already published Flow", and
/// `flow_json` becomes a new published Flow. Palomar names that Flow after the template
/// and files it under `OTHER`; Meta documents neither. Every check runs before the
/// Flow is stored, so a refused template leaves no Flow behind.
pub(crate) fn template_buttons(
    state: &AppState,
    db: &mut Db,
    events: &mut crate::events::EventBus,
    (waba, template): (&str, &str),
    mut components: Vec<crate::template_components::Component>,
) -> Result<Vec<crate::template_components::Component>, EngineError> {
    use crate::template_components::{Button, Component};
    let Some(Button::Flow {
        flow_id,
        flow_name,
        flow_json,
        navigate_screen,
        ..
    }) = components
        .iter_mut()
        .filter_map(|component| match component {
            Component::Buttons { buttons } => Some(buttons.iter_mut()),
            _ => None,
        })
        .flatten()
        .find(|button| matches!(button, Button::Flow { .. }))
    else {
        return Ok(components);
    };
    let published = |flow: &&Flow| {
        flow.metadata.waba_id == waba
            && flow.metadata.status == Status::Published
            && flow.validation_errors.is_empty()
    };
    let resolved = if let Some(json) = flow_json.take() {
        if json.len() > ASSET_LIMIT || !json::validate(&json)?.is_empty() {
            return Err(EngineError::Parameter(
                "flow_json must be a valid Flow JSON without validation errors.",
            ));
        }
        if db.flows.len() >= CAPACITY {
            return Err(EngineError::Capacity(
                "Flow limit reached; delete unused drafts or reset state.",
            ));
        }
        let name = format!("{template}_flow");
        let categories = vec![Category::Other];
        flows::validate(&name, &categories)?;
        let mut flow = Flow {
            updated_at: state.now().min(MAX_TIMESTAMP),
            metadata: Metadata {
                id: String::new(),
                waba_id: waba.into(),
                name,
                categories,
                status: Status::Draft,
                endpoint_uri: None,
            },
            asset: Some(Arc::from(json)),
            validation_errors: Vec::new(),
            asset_revision: 0,
            preview: None,
        };
        flow.metadata.status = publish(db, &flow).map_err(|_| {
            EngineError::Parameter("flow_json must describe a Flow that can be published.")
        })?;
        entry_screen(&flow, navigate_screen.as_deref())?;
        flow.metadata.id = state.numeric_id()?;
        let id = flow.metadata.id.clone();
        db.flows.insert(id.clone(), flow.clone());
        events.publish(EventKind::FlowChanged(flow.clone()));
        state.flow_created(db, events, &flow)?;
        id
    } else if let Some(name) = flow_name.take() {
        let mut matches = db
            .flows
            .values()
            .filter(published)
            .filter(|flow| flow.metadata.name == name);
        let flow = matches.next().ok_or(EngineError::Parameter(
            "flow_name must name a published Flow of this WABA.",
        ))?;
        if matches.next().is_some() {
            return Err(EngineError::Parameter(
                "flow_name is ambiguous; use flow_id.",
            ));
        }
        entry_screen(flow, navigate_screen.as_deref())?;
        flow.metadata.id.clone()
    } else {
        let id = flow_id.take().unwrap_or_default();
        let flow = db
            .flows
            .get(&id)
            .filter(published)
            .ok_or(EngineError::Parameter(
                "flow_id must name a published Flow of this WABA.",
            ))?;
        entry_screen(flow, navigate_screen.as_deref())?;
        id
    };
    *flow_id = Some(resolved);
    Ok(components)
}

/// `navigate_screen` must be an entry screen of the Flow, as a Flow message's screen.
fn entry_screen(flow: &Flow, screen: Option<&str>) -> Result<(), EngineError> {
    let Some(screen) = screen else {
        return Ok(());
    };
    let entry = flow
        .asset
        .as_deref()
        .and_then(|raw| r#static::Definition::parse(raw).ok())
        .is_some_and(|definition| definition.is_entry(screen));
    if entry {
        Ok(())
    } else {
        Err(EngineError::Parameter(
            "navigate_screen must be an entry screen of the Flow.",
        ))
    }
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
                preview: None,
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
            self.flow_created(db, events, &flow)?;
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
            let old = flow.metadata.status;
            flow.metadata.status = status;
            flow.updated_at = self.now().min(MAX_TIMESTAMP);
            let flow = flow.clone();
            events.publish(EventKind::FlowChanged(flow.clone()));
            self.flow_status_webhook(db, events, &flow, Some(old), status)
        })
    }

    /// The Flow's current preview link: kept while it is valid, replaced when it has
    /// expired, was never issued, or `invalidate` asks for a new one (Meta's
    /// `preview.invalidate(true)`), which stops the old link working.
    pub(crate) fn flow_preview(
        &self,
        db: &mut Db,
        events: &mut EventBus,
        id: &str,
        invalidate: bool,
    ) -> Result<Preview, EngineError> {
        self.ensure_running()?;
        let now = self.now();
        let flow = db
            .flows
            .get_mut(id)
            .ok_or(EngineError::Invalid("Unknown Flow."))?;
        if let Some(preview) = &flow.preview
            && !invalidate
            && now < preview.expires_at
        {
            return Ok(preview.clone());
        }
        // The preview token grants access without a Graph credential. Do not
        // derive it from resource counters or the default emulator app secret.
        let mut random = [0u8; 16];
        getrandom::fill(&mut random)
            .map_err(|_| EngineError::Invalid("Preview randomness is unavailable."))?;
        let token = random
            .iter()
            .fold(String::with_capacity(32), |mut hex, byte| {
                use std::fmt::Write;
                let _ = write!(hex, "{byte:02x}");
                hex
            });
        let preview = Preview {
            token,
            expires_at: now.saturating_add(PREVIEW_SECONDS).min(MAX_TIMESTAMP),
        };
        flow.preview = Some(preview.clone());
        events.publish(EventKind::FlowChanged(flow.clone()));
        self.inner.changed.notify_one();
        Ok(preview)
    }

    /// What a preview link opens: the Flow's name and JSON, if `token` is its current,
    /// unexpired preview token.
    pub(crate) fn previewed_flow(
        &self,
        id: &str,
        token: &str,
    ) -> Result<(String, Option<Arc<str>>, u64), EngineError> {
        let db = self.inner.db.read();
        let flow = db
            .flows
            .get(id)
            .filter(|flow| {
                flow.preview.as_ref().is_some_and(|preview| {
                    preview.token == token && self.now() < preview.expires_at
                })
            })
            .ok_or(EngineError::Invalid(
                "This preview link is invalid or has expired; request a new one with fields=preview.",
            ))?;
        let expires_at = flow
            .preview
            .as_ref()
            .map_or(0, |preview| preview.expires_at);
        Ok((flow.metadata.name.clone(), flow.asset.clone(), expires_at))
    }

    /// The `flows` webhooks for a new Flow: Meta's creation event with `DRAFT`, then, for
    /// a Flow created already published, the `DRAFT` to `PUBLISHED` change. Meta documents
    /// the two events separately and not what a Flow created published sends; Palomar
    /// sends both.
    pub(crate) fn flow_created(
        &self,
        db: &mut Db,
        events: &mut EventBus,
        flow: &Flow,
    ) -> Result<(), EngineError> {
        self.flow_status_webhook(db, events, flow, None, Status::Draft)?;
        if flow.metadata.status != Status::Draft {
            self.flow_status_webhook(db, events, flow, Some(Status::Draft), flow.metadata.status)?;
        }
        Ok(())
    }

    /// Records one `FLOW_STATUS_CHANGE` webhook. The messages follow Meta's two examples;
    /// Meta gives none for deprecation, which uses the same "changed status" wording.
    fn flow_status_webhook(
        &self,
        db: &mut Db,
        events: &mut EventBus,
        flow: &Flow,
        old: Option<Status>,
        new: Status,
    ) -> Result<(), EngineError> {
        let name = &flow.metadata.name;
        let label = |status: Status| {
            serde_json::to_value(status)
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default()
        };
        let mut value = serde_json::json!({
            "event": "FLOW_STATUS_CHANGE",
            "message": match old {
                None => format!("Flow {name} has been created with {} status", label(new)),
                Some(old) => format!("Flow {name} changed status from {} to {}", label(old), label(new)),
            },
            "flow_id": flow.metadata.id,
            "new_status": new,
        });
        if let Some(old) = old {
            value["old_status"] = serde_json::json!(old);
        }
        let webhook = Webhook::capture_field(
            self.resource_id("webhook"),
            self.now().to_string(),
            &flow.metadata.waba_id,
            WebhookField::Flows,
            &value,
            self.inner.config.app_secret(),
        )?;
        self.record_webhook(db, events, webhook);
        Ok(())
    }
}

/// Meta's code for every Flow migration failure.
const MIGRATION_ERROR: &str = "4233041";

impl AppState {
    /// Copies the named Flows, or every Flow, from `source` into `destination` with new
    /// IDs: published if the source is published, otherwise draft.
    pub(crate) fn migrate_flows(
        &self,
        destination: &str,
        source: &str,
        names: Option<Vec<String>>,
    ) -> Result<serde_json::Value, EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            crate::templates::same_business(db, destination, source)?;
            let in_source = |name: &str| {
                db.flows.values().find(|flow| {
                    flow.metadata.waba_id == source && flow.metadata.name == name
                })
            };
            let names = names.unwrap_or_else(|| {
                db.flows
                    .values()
                    .filter(|flow| flow.metadata.waba_id == source)
                    .map(|flow| flow.metadata.name.clone())
                    .collect()
            });
            let mut failed = Vec::new();
            let mut copies: Vec<(String, Flow)> = Vec::new();
            for name in names {
                if copies.iter().any(|(_, flow)| flow.metadata.name == name)
                    || failed.iter().any(|item: &serde_json::Value| item["source_name"] == name.as_str())
                {
                    continue;
                }
                let message = if db.flows.values().any(|flow| {
                    flow.metadata.waba_id == destination && flow.metadata.name == name
                }) {
                    "Flows Migration Error: Flow with the same name exists in destination WABA."
                } else if let Some(flow) = in_source(&name) {
                    let mut copy = flow.clone();
                    copy.metadata.waba_id = destination.into();
                    copy.metadata.status = if flow.metadata.status == Status::Published {
                        Status::Published
                    } else {
                        Status::Draft
                    };
                    copy.updated_at = self.now().min(MAX_TIMESTAMP);
                    copy.asset_revision = 0;
                    copy.preview = None;
                    copies.push((flow.metadata.id.clone(), copy));
                    continue;
                } else {
                    // Meta's OpenAPI description gives this message for the same code.
                    "Flows Migration Error: Flow name not found in source WABA."
                };
                failed.push(serde_json::json!({"source_name": name, "error_code": MIGRATION_ERROR, "error_message": message}));
            }
            if db.flows.len() + copies.len() > CAPACITY {
                return Err(EngineError::Capacity(
                    "Flow limit reached; delete unused drafts or reset state.",
                ));
            }
            let mut migrated = Vec::with_capacity(copies.len());
            for (source_id, mut flow) in copies {
                flow.metadata.id = self.numeric_id()?;
                migrated.push(serde_json::json!({"source_name": flow.metadata.name, "source_id": source_id, "migrated_id": flow.metadata.id}));
                db.flows.insert(flow.metadata.id.clone(), flow.clone());
                events.publish(EventKind::FlowChanged(flow.clone()));
                self.flow_created(db, events, &flow)?;
            }
            Ok(serde_json::json!({"migrated_flows": migrated, "failed_flows": failed}))
        })
    }
}
