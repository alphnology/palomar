//! Versioned checkpoints commit immutable media before an atomic manifest replacement.
//! Restore never resumes network requests or message workers; configuration still comes from startup.

use crate::{
    model::{Db, DeliveryError, DeliveryErrorData, Direction, MessageStatus},
    state::AppState,
    subscriptions::{Endpoint, Subscriptions},
    webhook::{CaptureStatus, WebhookField},
};
use axum::body::Bytes;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

const MAX_MANIFEST: u64 = 64 * 1024 * 1024;
mod bundle;
mod migrate;
#[cfg(test)]
mod profile;
pub use bundle::SharingPolicy;
pub(crate) use bundle::{export_http, import_http};
const VERSION: u32 = 2;

// Deliberately has no Debug implementation: PINs and callback query credentials are private.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    version: u32,
    next_id: u64,
    data: Db,
    pins: BTreeMap<String, String>,
    callbacks: BTreeMap<String, String>,
    windows: Vec<(String, String, u64)>,
    /// Absent in older checkpoints: prior interactions are not backfilled.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    contact_book: crate::contact_book::Books,
    #[serde(default)]
    identity: crate::identity::State,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    storage_configuration: BTreeMap<String, palomar_domain::storage::Region>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    usernames: BTreeMap<String, palomar_domain::usernames::State>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    portfolio_usage: Option<crate::portfolio_usage::Snapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    service_usage: Option<crate::service_usage::Store>,
    /// Flow JSON by Flow ID, kept apart from `data` so snapshots carry only sizes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    flow_assets: BTreeMap<String, String>,
    /// Preview credentials persist privately, outside snapshots and live events.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    flow_previews: BTreeMap<String, crate::flows::Preview>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    flow_keys: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    flow_message_endpoints: BTreeMap<String, String>,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

// Flow.asset is intentionally not deserialized from snapshot metadata. Check its
// advertised presence/size against the private asset map before that information
// is discarded, so a damaged draft cannot silently lose its definition.
fn validate_flow_asset_sizes(value: &serde_json::Value) -> io::Result<()> {
    if let Some(flows) = value["data"]["flows"].as_object() {
        for (id, flow) in flows {
            let size = value["flow_assets"]
                .get(id)
                .and_then(serde_json::Value::as_str)
                .map_or(serde_json::Value::Null, |asset| {
                    serde_json::json!(asset.len())
                });
            if flow.get("asset_bytes") != Some(&size) {
                return Err(invalid(
                    "Checkpoint Flow asset size does not match its metadata.",
                ));
            }
        }
    }
    Ok(())
}
fn media_dir(path: &Path) -> PathBuf {
    let mut value = path.as_os_str().to_owned();
    value.push(".media");
    PathBuf::from(value)
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
fn private_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}
fn directory(path: &Path) -> io::Result<()> {
    // Only Unix sets a mode on the builder.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(path) {
        Ok(()) => Ok(()),
        Err(error)
            if error.kind() == io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(path)?.is_dir() =>
        {
            Ok(())
        }
        Err(error) => Err(error),
    }
}
// Directories can only be synced on Unix; elsewhere this always succeeds.
#[cfg_attr(not(unix), allow(clippy::unnecessary_wraps))]
fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        File::open(path)?.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}
fn read_bounded(path: &Path, maximum: u64) -> io::Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > maximum {
        return Err(invalid(
            "Checkpoint file is not regular or exceeds its size limit.",
        ));
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(maximum + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > maximum {
        return Err(invalid("Checkpoint grew beyond its size limit."));
    }
    Ok(bytes)
}

/// Verify existing media with bounded scratch memory, including size and regular-file checks.
fn verify_media(path: &Path, maximum: u64, expected_hash: &str) -> io::Result<bool> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > maximum {
        return Err(invalid(
            "Checkpoint file is not regular or exceeds its size limit.",
        ));
    }
    let mut file = File::open(path)?.take(maximum.saturating_add(1));
    let mut buffer = vec![0u8; 64 * 1024];
    let mut hasher = Sha256::new();
    let mut length = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        length += read as u64;
        hasher.update(&buffer[..read]);
    }
    if length > maximum {
        return Err(invalid("Checkpoint grew beyond its size limit."));
    }
    Ok(length == maximum && format!("{:x}", hasher.finalize()) == expected_hash)
}

fn write_atomic(path: &Path, bytes: &[u8], state: &AppState) -> io::Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(
        ".{}.{}.tmp",
        std::process::id(),
        state.request_id().0
    ));
    let temporary = PathBuf::from(temporary);
    let result = (|| {
        let mut file = private_file(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)?;
        sync_directory(
            path.parent()
                .filter(|path| !path.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new(".")),
        )
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

impl Checkpoint {
    fn decode(value: serde_json::Value, state: &AppState) -> io::Result<Self> {
        validate_flow_asset_sizes(&value)?;
        let view: crate::subscriptions::SubscriptionView =
            serde_json::from_value(value["data"]["subscriptions"].clone())
                .map_err(|_| invalid("Invalid subscription settings."))?;
        let mut checkpoint: Self =
            serde_json::from_value(value).map_err(|_| invalid("Invalid checkpoint schema."))?;
        checkpoint.restore_private_settings();
        checkpoint.data.portfolio_usage = crate::portfolio_usage::Store::restore(
            checkpoint.portfolio_usage.take(),
            &checkpoint.data.businesses,
            state.now(),
        )
        .map_err(|()| invalid("Invalid portfolio usage observations."))?;
        checkpoint.data.service_usage = checkpoint.service_usage.take().unwrap_or_default();
        if !checkpoint
            .data
            .service_usage
            .valid(&checkpoint.data, state.now())
        {
            return Err(invalid("Invalid service delivery observations."));
        }
        checkpoint.data.service_usage.restored(state.now());
        checkpoint.data.subscriptions = Subscriptions::restore_view(view)
            .map_err(|_| invalid("Invalid scoped subscriptions."))?;
        checkpoint.restore_flow_previews()?;
        for (id, asset) in std::mem::take(&mut checkpoint.flow_assets) {
            checkpoint
                .data
                .flows
                .get_mut(&id)
                .ok_or_else(|| invalid("Checkpoint contains a Flow asset without its Flow."))?
                .asset = Some(asset.into());
        }
        for (phone, key) in std::mem::take(&mut checkpoint.flow_keys) {
            if !checkpoint.data.phone_numbers.contains_key(&phone) {
                return Err(invalid("Flow encryption key has no owning phone."));
            }
            let (canonical, _) = crate::flows::endpoint::validate_key(&key)
                .map_err(|_| invalid("Invalid Flow public key in checkpoint."))?;
            if key != canonical {
                return Err(invalid("Flow public key is not canonical."));
            }
            checkpoint.data.flow_keys.insert(phone, key);
        }
        for (id, uri) in std::mem::take(&mut checkpoint.flow_message_endpoints) {
            let Some(message) = checkpoint.data.messages.iter_mut().find(|m| m.id == id) else {
                return Err(invalid("Orphaned Flow invitation endpoint."));
            };
            let Some(flow) = message.content.flow_mut() else {
                return Err(invalid("Endpoint belongs to a non-Flow message."));
            };
            flow.endpoint_uri = Some(uri);
        }
        checkpoint.validate(state)?;
        checkpoint.prepare(state.now())?;
        Ok(checkpoint)
    }
    fn capture(state: &AppState) -> (Self, BTreeMap<String, Bytes>) {
        // A capture must not signal a change, or the worker would wake itself forever.
        state.locked(|db, _events| {
            let pins = db
                .phone_settings
                .iter()
                .filter_map(|(id, phone)| phone.persisted_pin().map(|pin| (id.clone(), pin)))
                .collect();
            let mut callbacks = BTreeMap::new();
            if let Some(endpoint) = &db.subscriptions.app {
                callbacks.insert("app".into(), endpoint.0.to_string());
            }
            for binding in db.subscriptions.bindings.values() {
                if let Some(endpoint) = &binding.callback {
                    callbacks.insert(format!("waba:{}", binding.waba_id), endpoint.0.to_string());
                }
            }
            callbacks.extend(
                db.subscriptions
                    .phones
                    .iter()
                    .map(|(id, endpoint)| (format!("phone:{id}"), endpoint.0.to_string())),
            );
            let mut data = db.clone();
            data.typing.clear();
            (
                Self {
                    version: VERSION,
                    next_id: state.inner.resource_sequence.load(Ordering::Relaxed),
                    data,
                    contact_book: db.contact_book.clone(),
                    identity: db.identity.clone(),
                    storage_configuration: db.storage_configuration.clone(),
                    usernames: db.usernames.clone(),
                    portfolio_usage: Some(db.portfolio_usage.snapshot()),
                    service_usage: Some(db.service_usage.clone()),
                    pins,
                    callbacks,
                    windows: db
                        .windows
                        .iter()
                        .map(|((phone, user), time)| (phone.clone(), user.clone(), *time))
                        .collect(),
                    flow_message_endpoints: db
                        .messages
                        .iter()
                        .filter_map(|m| {
                            m.content
                                .flow()?
                                .endpoint_uri
                                .as_ref()
                                .map(|uri| (m.id.clone(), uri.clone()))
                        })
                        .collect(),
                    flow_keys: db.flow_keys.clone(),
                    flow_previews: db
                        .flows
                        .iter()
                        .filter_map(|(id, flow)| {
                            flow.preview.clone().map(|preview| (id.clone(), preview))
                        })
                        .collect(),
                    flow_assets: db
                        .flows
                        .iter()
                        .filter_map(|(id, flow)| {
                            flow.asset
                                .as_ref()
                                .map(|asset| (id.clone(), asset.to_string()))
                        })
                        .collect(),
                },
                state.inner.media.snapshot(),
            )
        })
    }
    fn restore_private_settings(&mut self) {
        self.data.contact_book = std::mem::take(&mut self.contact_book);
        self.data.identity = std::mem::take(&mut self.identity);
        self.data.storage_configuration = std::mem::take(&mut self.storage_configuration);
        self.data.usernames = std::mem::take(&mut self.usernames);
    }

    fn validate_phone_configuration(&self, now: u64) -> io::Result<()> {
        if !crate::identity::valid(&self.data) {
            return Err(invalid(
                "Checkpoint identity settings, session ownership or hashes are invalid.",
            ));
        }
        if self
            .data
            .storage_configuration
            .keys()
            .any(|phone| !self.data.phone_settings.contains_key(phone))
        {
            return Err(invalid(
                "Storage configuration has no owning business phone number.",
            ));
        }
        if !crate::usernames::valid(&self.data, now) {
            return Err(invalid(
                "Checkpoint username ownership, uniqueness or change history is invalid.",
            ));
        }
        Ok(())
    }

    fn validate_message_references(&self) -> io::Result<()> {
        use crate::model::MessageContent;
        let db = &self.data;
        for message in &db.messages {
            if message.status_journal.as_ref().is_some_and(|journal| {
                journal
                    .validate(
                        message.direction,
                        message.status,
                        message.error.as_ref().map(|error| error.code),
                    )
                    .is_err()
            }) {
                return Err(invalid("Checkpoint message status journal is invalid."));
            }
            let invalid_reply = message.reply_to.as_ref().is_some_and(|id| {
                db.messages
                    .iter()
                    .find(|parent| &parent.id == id)
                    .is_some_and(|parent| {
                        parent.id == message.id
                            || parent.phone_number_id != message.phone_number_id
                            || parent.wa_id != message.wa_id
                            || parent.waba_id != message.waba_id
                    })
            });
            let invalid_content = match &message.content {
                MessageContent::Flow { flow, .. } => {
                    flow.validate().is_err()
                        || db
                            .flows
                            .get(&flow.id)
                            .is_some_and(|stored| stored.metadata.waba_id != message.waba_id)
                }
                MessageContent::Media { media, .. } => {
                    db.media.get(&media.id).is_some_and(|stored| {
                        stored.phone_number_id != message.phone_number_id
                            || stored.sha256 != media.sha256
                            || stored.mime_type != media.mime_type
                            || stored.file_size != media.file_size
                    })
                }
                MessageContent::Template { template, .. } => {
                    template
                        .flow
                        .as_ref()
                        .is_some_and(|flow| flow.validate().is_err())
                        || db
                            .templates
                            .get(&template.id)
                            .is_some_and(|stored| stored.waba_id != message.waba_id)
                }
                _ => false,
            };
            if invalid_reply || invalid_content {
                return Err(invalid(
                    "Checkpoint contains cross-conversation replies or inconsistent message content references.",
                ));
            }
        }
        // Missing targets remain valid frozen history after deletion or bounded-history eviction.
        Ok(())
    }

    fn validate(&self, state: &AppState) -> io::Result<()> {
        let db = &self.data;
        if self.version != VERSION
            || self.next_id == 0
            || self.next_id >= 7_999_999_999_999_999
            || db.app_id != crate::model::APP_ID
            || db.waba_id != crate::model::WABA_ID
            || db.catalog_id != crate::model::CATALOG_ID
            || !db.businesses.contains_key(crate::accounts::BUSINESS_ID)
            || db.businesses.len() > crate::accounts::MAX_BUSINESSES
            || db.wabas.is_empty()
            || db.wabas.len() > crate::accounts::MAX_WABAS
            || db.catalogs.len() > 64
            || !db.wabas.contains_key(crate::model::WABA_ID)
            || db.phone_numbers.is_empty()
            || db.phone_numbers.len() > crate::business_numbers::MAX_PHONES
            || db.sessions.len() > crate::sessions::CAPACITY
            || db.messages.len() > 1024
            || db.webhooks.len() > 256
            || db.templates.len() > 128
            || db.flows.len() > crate::flows::CAPACITY
            || db.media.len() > 128
            || db.faults.len() > 64
            || db.qr_codes.len() > 64
            || db.blocked_users.values().any(|users| users.len() > 1024)
            || !crate::contact_book::valid(db)
            || self.windows.len() > crate::business_numbers::MAX_PHONES * crate::sessions::CAPACITY
        {
            return Err(invalid(
                "Unsupported checkpoint version, identity, counter, or resource capacity.",
            ));
        }
        if db
            .phone_numbers
            .keys()
            .any(|id| !db.phone_settings.contains_key(id))
            || db
                .phone_settings
                .keys()
                .any(|id| !db.phone_numbers.contains_key(id))
            || self
                .pins
                .keys()
                .any(|id| !db.phone_settings.contains_key(id))
            || db
                .phone_numbers
                .iter()
                .any(|(id, phone)| id != &phone.id || !db.wabas.contains_key(&phone.waba_id))
            || db
                .sessions
                .iter()
                .any(|(id, session)| id != &session.wa_id || crate::params::wa_id(id).is_err())
            || db.messages.iter().any(|message| {
                !db.phone_waba(&message.phone_number_id)
                    .is_ok_and(|waba| waba == message.waba_id)
            })
            || db.media.iter().any(|(id, media)| {
                id != &media.id
                    || !media.valid_expiry()
                    || !hash(&media.sha256)
                    || !db.phone_numbers.contains_key(&media.phone_number_id)
            })
        {
            return Err(invalid(
                "Checkpoint contains inconsistent resource references.",
            ));
        }
        if db.qr_codes.iter().any(|(code, qr)| {
            code != &qr.code || !db.phone_numbers.contains_key(&qr.phone_number_id)
        }) || db.blocked_users.iter().any(|(phone, users)| {
            !db.phone_numbers.contains_key(phone)
                || users.iter().any(|user| crate::params::wa_id(user).is_err())
        }) || self.windows.iter().any(|(phone, user, _)| {
            !db.phone_numbers.contains_key(phone) || !db.sessions.contains_key(user)
        }) || db.templates.iter().any(|(id, template)| {
            id != &template.id
                || !db.wabas.contains_key(&template.waba_id)
                || crate::template_components::validate_stored(template).is_err()
        }) {
            return Err(invalid(
                "Checkpoint contains inconsistent resource ownership or template components.",
            ));
        }
        self.validate_message_references()?;
        self.validate_flows()?;
        self.validate_accounts()?;
        self.validate_phone_configuration(state.now())?;
        self.validate_uploads()?;
        self.validate_ids()?;
        let total = db
            .media
            .values()
            .try_fold(0_u64, |used, media| used.checked_add(media.file_size))
            .ok_or_else(|| invalid("Invalid media byte total."))?;
        if total > state.inner.config.media_store_bytes {
            return Err(invalid(
                "Checkpoint media exceeds configured storage capacity.",
            ));
        }
        Ok(())
    }
    fn restore_flow_previews(&mut self) -> io::Result<()> {
        for (id, preview) in std::mem::take(&mut self.flow_previews) {
            self.data
                .flows
                .get_mut(&id)
                .ok_or_else(|| invalid("Orphaned Flow preview credential."))?
                .preview = Some(preview);
        }
        Ok(())
    }
    fn validate_flows(&self) -> io::Result<()> {
        let db = &self.data;
        if db.flows.iter().any(|(id, flow)| {
            id != &flow.metadata.id
                || !db.wabas.contains_key(&flow.metadata.waba_id)
                || flow.validate().is_err()
        }) {
            return Err(invalid(
                "Checkpoint contains inconsistent Flow ownership, metadata, or assets.",
            ));
        }
        Ok(())
    }
    fn validate_uploads(&self) -> io::Result<()> {
        let uploads = &self.data.uploads;
        if uploads.len() > crate::uploads::HANDLE_CAPACITY
            || uploads
                .iter()
                .any(|(handle, file)| handle != &file.handle || !hash(&file.sha256))
        {
            return Err(invalid("Checkpoint contains inconsistent upload handles."));
        }
        Ok(())
    }
    /// Each group belongs to a WABA and holds that WABA's templates, each in one group.
    fn validate_template_groups(&self) -> io::Result<()> {
        let db = &self.data;
        let mut members = BTreeSet::new();
        let mut names = BTreeSet::new();
        if db.template_groups.len() > crate::template_groups::CAPACITY
            || db.template_groups.iter().any(|(id, group)| {
                id != &group.id
                    || !db.wabas.contains_key(&group.waba_id)
                    || group.name.is_empty()
                    || group.name.chars().count() > 256
                    || !names.insert((&group.waba_id, &group.name))
                    || group
                        .description
                        .as_ref()
                        .is_some_and(|text| text.chars().count() > 512)
                    || group.created_at > group.updated_at
                    || group.templates.iter().any(|template| {
                        !members.insert(template)
                            || db
                                .templates
                                .get(template)
                                .is_none_or(|template| template.waba_id != group.waba_id)
                    })
            })
        {
            return Err(invalid("Checkpoint contains inconsistent template groups."));
        }
        Ok(())
    }
    fn validate_accounts(&self) -> io::Result<()> {
        let db = &self.data;
        if db
            .businesses
            .keys()
            .chain(db.wabas.keys())
            .chain(db.catalogs.keys())
            .chain(db.phone_numbers.keys())
            .chain(db.templates.keys())
            .chain(db.template_groups.keys())
            .chain(db.flows.keys())
            .any(|id| id.len() != 16 || !id.bytes().all(|byte| byte.is_ascii_digit()))
            || db
                .businesses
                .values()
                .any(|business| crate::accounts::name(&business.name).is_err())
            || db
                .wabas
                .values()
                .any(|waba| crate::accounts::name(&waba.name).is_err())
        {
            return Err(invalid("Invalid account identity or name."));
        }
        if db
            .businesses
            .iter()
            .any(|(id, business)| id != &business.id)
            || db.wabas.iter().any(|(id, waba)| {
                id != &waba.id
                    || !db.businesses.contains_key(&waba.business_id)
                    || waba.catalog_id.as_ref().is_some_and(|catalog| {
                        db.catalogs
                            .get(catalog)
                            .is_none_or(|catalog| catalog.business_id != waba.business_id)
                    })
            })
            || db.catalogs.iter().any(|(id, catalog)| {
                id != &catalog.id || !db.businesses.contains_key(&catalog.business_id)
            })
            || db
                .subscriptions
                .bindings
                .values()
                .any(|binding| !db.wabas.contains_key(&binding.waba_id))
            || db
                .webhooks
                .iter()
                .any(|hook| !db.wabas.contains_key(&hook.waba_id))
            || db.faults.iter().any(|fault| {
                fault
                    .waba_id
                    .as_ref()
                    .is_some_and(|id| !db.wabas.contains_key(id))
            })
        {
            return Err(invalid("Inconsistent account ownership."));
        }
        self.validate_template_groups()
    }
    fn validate_ids(&self) -> io::Result<()> {
        let db = &self.data;
        let mut ids = BTreeSet::from([&db.app_id]);
        if db
            .phone_numbers
            .keys()
            .chain(db.businesses.keys())
            .chain(db.wabas.keys())
            .chain(db.catalogs.keys())
            .chain(db.templates.keys())
            .chain(db.template_groups.keys())
            .chain(db.flows.keys())
            .chain(db.media.keys())
            .chain(db.messages.iter().map(|message| &message.id))
            .chain(db.webhooks.iter().map(|hook| &hook.id))
            .any(|id| !ids.insert(id))
        {
            return Err(invalid("Checkpoint contains duplicate resource IDs."));
        }
        let numeric = db
            .phone_numbers
            .keys()
            .chain(db.businesses.keys())
            .chain(db.wabas.keys())
            .chain(db.catalogs.keys())
            .chain(db.templates.keys())
            .chain(db.template_groups.keys())
            .chain(db.flows.keys())
            // Media IDs are numeric now; checkpoints may still hold `media.palomar.<hex>` ones.
            .chain(db.media.keys())
            .filter_map(|id| id.parse::<u64>().ok())
            .filter_map(|id| id.checked_sub(2_000_000_000_000_000));
        let generated = db
            .messages
            .iter()
            .map(|message| &message.id)
            .chain(db.webhooks.iter().map(|hook| &hook.id))
            .chain(db.media.keys().filter(|id| id.contains('.')))
            .chain(db.faults.iter().map(|fault| &fault.id))
            .filter_map(|id| {
                id.rsplit('.')
                    .next()
                    .and_then(|sequence| u64::from_str_radix(sequence, 16).ok())
            })
            // QR codes look like Meta's, so their allocation is stored separately.
            .chain(db.qr_codes.values().map(crate::qr::QrCode::sequence));
        if numeric.chain(generated).any(|id| id >= self.next_id) {
            return Err(invalid(
                "Checkpoint allocation counter would reuse resource IDs.",
            ));
        }
        Ok(())
    }
    fn prepare(&mut self, observed_at: u64) -> io::Result<()> {
        let db = &mut self.data;
        for (id, pin) in std::mem::take(&mut self.pins) {
            db.phone_settings
                .get_mut(&id)
                .ok_or_else(|| invalid("Unknown PIN owner."))?
                .restore_pin(&pin)
                .map_err(|_| invalid("Invalid persisted PIN."))?;
        }
        for (scope, url) in &self.callbacks {
            let endpoint =
                Endpoint::parse(url).map_err(|_| invalid("Invalid persisted callback."))?;
            match scope.as_str() {
                "app" => db.subscriptions.app = Some(endpoint),
                id if id.starts_with("waba:") && db.wabas.contains_key(&id[5..]) => {
                    db.subscriptions.binding_mut(&id[5..]).callback = Some(endpoint);
                }
                id if id.starts_with("phone:") && db.phone_numbers.contains_key(&id[6..]) => {
                    db.subscriptions.phones.insert(id[6..].into(), endpoint);
                }
                _ => return Err(invalid("Unknown callback owner.")),
            }
        }
        for (phone, user, time) in &self.windows {
            if !db.phone_numbers.contains_key(phone) {
                return Err(invalid("Invalid window owner."));
            }
            db.windows.insert((phone.clone(), user.clone()), *time);
        }
        for qr in db.qr_codes.values_mut() {
            qr.deep_link_url = crate::qr::deep_link(&qr.code);
        }
        for message in &mut db.messages {
            if message.direction == Direction::Outbound
                && matches!(
                    message.status,
                    MessageStatus::Accepted | MessageStatus::Sent
                )
            {
                message.status = MessageStatus::Failed;
                message.error = Some(DeliveryError {
                    code: 131_000,
                    title: "Emulator restarted".into(),
                    message: "Emulator restarted".into(),
                    error_data: DeliveryErrorData {
                        details: "Delivery was interrupted; submit a new message explicitly."
                            .into(),
                    },
                });
                message
                    .record_status(
                        observed_at,
                        palomar_domain::messages::history::Origin::Recovery,
                    )
                    .map_err(|_| invalid("Checkpoint recovery status journal is invalid."))?;
            }
        }
        self.prepare_webhooks()
    }

    fn prepare_webhooks(&mut self) -> io::Result<()> {
        let db = &mut self.data;
        for webhook in &mut db.webhooks {
            let body: serde_json::Value = serde_json::from_str(&webhook.body)
                .map_err(|_| invalid("Invalid persisted webhook."))?;
            if body["entry"][0]["id"] != webhook.waba_id {
                return Err(invalid("Webhook ownership does not match signed envelope."));
            }
            let change = &body["entry"][0]["changes"][0];
            webhook.field = change["field"]
                .as_str()
                .and_then(WebhookField::parse)
                .ok_or_else(|| invalid("Unsupported persisted webhook field."))?;
            if webhook
                .test
                .as_ref()
                .is_some_and(|test| !test.valid() || test.field != webhook.field.as_str())
            {
                return Err(invalid("Invalid persisted webhook test provenance."));
            }
            webhook.phone = change["value"]["metadata"]["phone_number_id"]
                .as_str()
                .unwrap_or_default()
                .into();
            if matches!(
                webhook.field,
                WebhookField::Messages
                    | WebhookField::Calls
                    | WebhookField::UserPreferences
                    | WebhookField::SmbEcho
                    | WebhookField::SmbStateSync
                    | WebhookField::History
            ) && db
                .phone_numbers
                .get(&webhook.phone)
                .is_none_or(|phone| phone.waba_id != webhook.waba_id)
            {
                return Err(invalid(
                    "Webhook phone does not belong to its signed owner.",
                ));
            }
            if matches!(
                webhook.field,
                WebhookField::UserPreferences
                    | WebhookField::SmbEcho
                    | WebhookField::SmbStateSync
                    | WebhookField::History
            ) && webhook
                .test
                .as_ref()
                .is_some_and(|test| test.phone_number_id.as_deref() != Some(webhook.phone.as_str()))
            {
                return Err(invalid(
                    "Phone test provenance does not match its phone metadata.",
                ));
            }
            if matches!(webhook.field, WebhookField::PhoneQuality) {
                let phone = webhook
                    .test
                    .as_ref()
                    .and_then(|test| test.phone_number_id.as_ref());
                if phone
                    .and_then(|id| db.phone_numbers.get(id))
                    .is_none_or(|phone| phone.waba_id != webhook.waba_id)
                {
                    return Err(invalid(
                        "Phone-quality test phone does not belong to its owner.",
                    ));
                }
            }
            webhook.destination = webhook.endpoint(&db.subscriptions);
            if matches!(
                webhook.status,
                CaptureStatus::Pending | CaptureStatus::Sending | CaptureStatus::Retrying
            ) {
                webhook.status = CaptureStatus::Failed;
            }
        }
        Ok(())
    }
}

impl AppState {
    fn ensure_checkpoint_clock(&self) -> io::Result<()> {
        if self.inner.scheduler.manual() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Manual business time is incompatible with checkpoints.",
            ));
        }
        Ok(())
    }
    /// Write a private, versioned checkpoint. Media bytes never enter the public state JSON.
    ///
    /// # Errors
    /// Returns an I/O error without replacing the previous manifest if staging fails.
    pub fn save_checkpoint(&self, path: &Path) -> io::Result<()> {
        self.ensure_checkpoint_clock()?;
        let mut saved = self.inner.checkpoint.lock();
        let (checkpoint, blobs) = Checkpoint::capture(self);
        let bytes =
            serde_json::to_vec(&checkpoint).map_err(|_| invalid("Could not encode checkpoint."))?;
        if bytes.len() as u64 > MAX_MANIFEST {
            return Err(invalid("Checkpoint manifest exceeds 64 MiB."));
        }
        // The manifest names every media file by hash, so equal bytes mean nothing changed.
        // Media is verified again on the next changed save and on restore.
        let fingerprint = digest(&bytes);
        if saved
            .as_ref()
            .is_some_and(|written| written.digest == fingerprint && written.matches(path))
        {
            return Ok(());
        }
        let root = media_dir(path);
        directory(&root)?;
        let mut retained = BTreeSet::new();
        for (id, media) in &checkpoint.data.media {
            let bytes = blobs
                .get(id)
                .ok_or_else(|| invalid("Missing captured media bytes."))?;
            if !hash(&media.sha256) || digest(bytes) != media.sha256 {
                return Err(invalid("Captured media hash mismatch."));
            }
            retained.insert(media.sha256.clone());
            let destination = root.join(&media.sha256);
            if !destination.exists() {
                write_atomic(&destination, bytes, self)?;
            } else if !verify_media(&destination, media.file_size, &media.sha256)? {
                return Err(invalid(
                    "Existing checkpoint media is corrupt; preserve the checkpoint and media directory, then restore a known-good backup or use a new checkpoint path.",
                ));
            }
        }
        sync_directory(&root)?;
        write_atomic(path, &bytes, self)?;
        *saved = Written::new(fingerprint, path);
        for entry in fs::read_dir(&root)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if hash(&name) && !retained.contains(name.as_ref()) && entry.file_type()?.is_file() {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    /// Restore a checkpoint atomically; missing files leave the seeded state intact.
    ///
    /// # Errors
    /// Rejects corrupt, oversized, inconsistent, or unsupported checkpoints before mutation.
    pub fn restore_checkpoint(&self, path: &Path) -> io::Result<()> {
        self.ensure_checkpoint_clock()?;
        let _guard = self.inner.checkpoint.lock();
        let bytes = match read_bounded(path, MAX_MANIFEST) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let legacy = serde_json::from_slice::<serde_json::Value>(&bytes)
            .is_ok_and(|value| value["version"] == 1);
        let checkpoint = Checkpoint::decode(migrate::decode(&bytes)?, self)?;
        let mut blobs = BTreeMap::new();
        let root = media_dir(path);
        if !checkpoint.data.media.is_empty() && !fs::symlink_metadata(&root)?.is_dir() {
            return Err(invalid(
                "Media checkpoint directory must be a regular directory.",
            ));
        }
        for (id, media) in &checkpoint.data.media {
            let bytes = read_bounded(&root.join(&media.sha256), media.file_size)?;
            if bytes.len() as u64 != media.file_size || digest(&bytes) != media.sha256 {
                return Err(invalid("Checkpoint media is truncated or corrupt."));
            }
            blobs.insert(id.clone(), Bytes::from(bytes));
        }
        if legacy {
            let mut backup = path.as_os_str().to_owned();
            backup.push(format!(".v1.{}.bak", digest(&bytes)));
            let backup = PathBuf::from(backup);
            if backup.exists() {
                if read_bounded(&backup, MAX_MANIFEST)? != bytes {
                    return Err(invalid("Legacy backup does not match checkpoint."));
                }
            } else {
                let mut file = private_file(&backup)?;
                file.write_all(&bytes)?;
                file.sync_all()?;
            }
        }
        self.install_checkpoint(checkpoint, blobs);
        Ok(())
    }

    fn install_checkpoint(&self, checkpoint: Checkpoint, blobs: BTreeMap<String, Bytes>) {
        self.mutate(|db, events| {
            self.inner.engine.reset(&self.inner.shutdown);
            self.inner.media.restore(blobs);
            self.inner.uploads.clear();
            self.inner.resource_sequence.store(
                checkpoint
                    .next_id
                    .max(self.inner.resource_sequence.load(Ordering::Relaxed)),
                Ordering::Relaxed,
            );
            self.inner.credentials.lock().clear();
            self.inner.coexistence_fixtures.lock().clear();
            self.inner.http_faults.clear();
            self.inner.preference_fixtures.lock().clear();
            *db = checkpoint.data;
            self.inner
                .traffic_epoch
                .lock()
                .replace(self.now(), "restore");
            events.publish(crate::events::EventKind::StateReset(
                crate::events::Snapshot {
                    data: db.clone(),
                    settings: self.settings(),
                    requests: self.requests(),
                },
            ));
        });
    }
}

/// Identifies the manifest this process last wrote, so external edits force a rewrite.
#[derive(Debug)]
pub(crate) struct Written {
    digest: String,
    len: u64,
    modified: std::time::SystemTime,
}
impl Written {
    fn new(digest: String, path: &Path) -> Option<Self> {
        let metadata = fs::metadata(path).ok()?;
        Some(Self {
            digest,
            len: metadata.len(),
            modified: metadata.modified().ok()?,
        })
    }
    fn matches(&self, path: &Path) -> bool {
        fs::metadata(path).is_ok_and(|metadata| {
            metadata.is_file()
                && metadata.len() == self.len
                && metadata.modified().ok() == Some(self.modified)
        })
    }
}

/// Idle time after the last change before a checkpoint is written.
pub const QUIET: std::time::Duration = std::time::Duration::from_millis(500);
/// Longest delay between a first unsaved change and its checkpoint under steady activity.
pub const MAX_DELAY: std::time::Duration = std::time::Duration::from_secs(5);

/// Waits until changes pause for [`QUIET`] or [`MAX_DELAY`] passes; true when stopping.
async fn settle(state: &AppState, stop: &tokio_util::sync::CancellationToken) -> bool {
    let deadline = tokio::time::Instant::now() + MAX_DELAY;
    loop {
        let quiet = (tokio::time::Instant::now() + QUIET).min(deadline);
        tokio::select! {
            biased;
            () = stop.cancelled() => return true,
            () = tokio::time::sleep_until(quiet) => return false,
            () = state.inner.changed.notified() => {}
        }
    }
}

/// An advisory file lease prevents two Palomar processes from checkpointing the same path.
#[derive(Debug)]
pub struct Persistence {
    path: PathBuf,
    _lease: File,
}
impl Persistence {
    /// Acquire an exclusive OS-managed lease; crashes release the lock automatically.
    ///
    /// # Errors
    /// Fails when the directory is unavailable or another process holds this checkpoint.
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let mut lock = path.as_os_str().to_owned();
        lock.push(".lock");
        if fs::symlink_metadata(Path::new(&lock)).is_ok_and(|metadata| !metadata.is_file()) {
            return Err(invalid("Checkpoint lock must be a regular file."));
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lease = options.open(Path::new(&lock))?;
        lease.try_lock().map_err(|_| {
            io::Error::new(
                io::ErrorKind::WouldBlock,
                "Checkpoint is already in use or file locking is unavailable.",
            )
        })?;
        Ok(Self {
            path,
            _lease: lease,
        })
    }
    /// Restore before starting the listener.
    ///
    /// # Errors
    /// Returns checkpoint validation and I/O failures.
    pub fn restore(&self, state: &AppState) -> io::Result<()> {
        state.restore_checkpoint(&self.path)
    }

    /// Checkpoint after changes settle for [`QUIET`], at most [`MAX_DELAY`] after the first
    /// unsaved change. Failed saves retry with exponential backoff capped at [`MAX_DELAY`].
    /// Cancellation triggers a final save immediately, without blocking Tokio workers.
    ///
    /// # Errors
    /// Returns the final checkpoint failure or a worker join error.
    pub async fn run(
        self,
        state: AppState,
        stop: tokio_util::sync::CancellationToken,
    ) -> io::Result<()> {
        let file = std::sync::Arc::new(self);
        let mut retry_delay = None;
        loop {
            // A failed save remains dirty even when no further mutations arrive.
            // Changes during backoff are included in the next snapshot; they must
            // not postpone retries indefinitely. Shutdown bypasses the backoff.
            let final_save = if let Some(delay) = retry_delay {
                tokio::select! {
                    biased;
                    () = stop.cancelled() => true,
                    () = tokio::time::sleep(delay) => false,
                }
            } else {
                tokio::select! {
                    biased;
                    () = stop.cancelled() => true,
                    () = state.inner.changed.notified() => settle(&state, &stop).await,
                }
            };
            let file = file.clone();
            let state = state.clone();
            let result = tokio::task::spawn_blocking(move || state.save_checkpoint(&file.path))
                .await
                .map_err(|_| io::Error::other("Checkpoint worker stopped unexpectedly."))?;
            if final_save {
                return result;
            }
            if let Err(error) = result {
                retry_delay = Some(retry_delay.map_or(QUIET, |delay| (delay * 2).min(MAX_DELAY)));
                tracing::error!(%error, "checkpoint failed; retry scheduled");
            } else {
                retry_delay = None;
            }
        }
    }
}
