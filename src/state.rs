//! Shared state has short synchronous lock scopes and bounded diagnostic retention.

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use parking_lot::{Mutex, RwLock};
use serde::Serialize;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

use crate::{
    clock::{Clock, WallClock},
    config::Config,
    events::{Event, EventBus, EventKind, Settings, Snapshot},
    model::Db,
};

const REQUEST_LOG_CAPACITY: usize = 256;

/// Cheap application handle; each constructed instance owns isolated state.
#[derive(Clone, Debug)]
pub struct AppState {
    pub(crate) inner: Arc<Inner>,
}

#[derive(Debug)]
pub(crate) struct Inner {
    pub config: Config,
    pub http_faults: crate::http_faults::Runtime,
    pub credentials: Mutex<crate::credentials::Store>,
    pub settings: RwLock<Settings>,
    pub db: RwLock<Db>,
    pub media: crate::media::Store,
    pub uploads: crate::uploads::Sessions,
    pub flow_endpoint: crate::flows::endpoint::Runtime,
    requests: Mutex<VecDeque<RequestLog>>,
    sequence: AtomicU64,
    // Mutation order: event bus, then database/logs. Never reverse this lock order.
    events: Mutex<EventBus>,
    pub shutdown: CancellationToken,
    pub connections: crate::live::Connections,
    pub engine: crate::engine::Runtime,
    pub clock: Arc<dyn Clock>,
    pub transport: Arc<dyn crate::transport::WebhookTransport>,
    pub delivery: crate::delivery::Runtime,
    pub(crate) resource_sequence: AtomicU64,
    /// Per-process segment in message IDs; unset under an injected clock (tests).
    pub(crate) message_run: std::sync::OnceLock<String>,
    /// The last manifest written; serializes checkpoint writers.
    pub(crate) checkpoint: Mutex<Option<crate::persistence::Written>>,
    /// Signals the checkpoint worker that persisted state may have changed.
    pub(crate) changed: tokio::sync::Notify,
}

#[derive(Clone, Debug)]
pub(crate) struct RequestWaba(pub String);

/// A correlation ID shared by HTTP responses, errors, and request logs.
#[derive(Clone, Debug)]
pub(crate) struct RequestId(pub String);

#[derive(Clone, Debug, Serialize)]
pub(crate) struct RequestLog {
    pub id: String,
    pub method: String,
    pub timestamp: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge: Option<String>,
    /// Route template only: raw URLs, query strings, and bodies may contain secrets.
    pub route: String,
    pub status: u16,
    pub waba_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<LoggedError>,
    /// The fault rule that produced `error`, for the portal's API log only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fault: Option<crate::faults::FiredFault>,
}

/// The Graph error a request returned; details are fixed strings, never request data.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct LoggedError {
    pub code: u32,
    pub message: String,
    pub details: &'static str,
}

impl AppState {
    #[must_use]
    pub fn new(config: Config) -> Self {
        let state = Self::with_clock(config, Arc::new(WallClock));
        // Without persistence every process restarts its counter at 1. A per-process run
        // segment keeps message IDs unique across restarts, as clients deduplicate on them.
        let mut run = [0u8; 4];
        if getrandom::fill(&mut run).is_ok() {
            let run = run.iter().fold(String::with_capacity(8), |mut hex, byte| {
                use std::fmt::Write as _;
                let _ = write!(hex, "{byte:02x}");
                hex
            });
            let _ = state.inner.message_run.set(run);
        }
        state
    }

    /// Construct isolated state with a replaceable clock for deterministic contract tests.
    #[must_use]
    pub fn with_clock(config: Config, clock: Arc<dyn Clock>) -> Self {
        Self::with_services(
            config,
            clock,
            Arc::new(crate::transport::HttpTransport::default()),
        )
    }

    /// Construct an emulator with isolated time and outbound HTTP services.
    #[must_use]
    pub fn with_services(
        config: Config,
        clock: Arc<dyn Clock>,
        transport: Arc<dyn crate::transport::WebhookTransport>,
    ) -> Self {
        let shutdown = CancellationToken::new();
        let engine = crate::engine::Runtime::new(&shutdown);
        Self {
            inner: Arc::new(Inner {
                settings: RwLock::new(Settings::from_config(&config)),
                config,
                http_faults: crate::http_faults::Runtime::default(),
                credentials: Mutex::new(crate::credentials::Store::default()),
                db: RwLock::new(Db::seeded()),
                media: crate::media::Store::new(),
                uploads: crate::uploads::Sessions::default(),
                flow_endpoint: crate::flows::endpoint::Runtime::new(),
                requests: Mutex::new(VecDeque::with_capacity(REQUEST_LOG_CAPACITY)),
                sequence: AtomicU64::new(1),
                events: Mutex::new(EventBus::new()),
                shutdown,
                connections: crate::live::Connections::new(),
                engine,
                clock,
                transport,
                delivery: crate::delivery::Runtime::new(),
                resource_sequence: AtomicU64::new(1),
                message_run: std::sync::OnceLock::new(),
                checkpoint: Mutex::new(None),
                changed: tokio::sync::Notify::new(),
            }),
        }
    }

    pub(crate) fn request_waba(&self, path: &str) -> Option<String> {
        let parts = path.split('/').collect::<Vec<_>>();
        let db = self.inner.db.read();
        let id = if parts.get(1) == Some(&"_palomar") {
            parts.get(3)?
        } else {
            parts.get(2)?
        };
        if db.wabas.contains_key(*id) {
            Some((*id).into())
        } else if let Some(phone) = db.phone_numbers.get(*id) {
            Some(phone.waba_id.clone())
        } else if let Some(template) = db.templates.get(*id) {
            Some(template.waba_id.clone())
        } else if let Some(flow) = db.flows.get(*id) {
            Some(flow.metadata.waba_id.clone())
        } else if let Some(media) = db.media.get(*id) {
            db.phone_waba(&media.phone_number_id)
                .ok()
                .map(str::to_owned)
        } else if path.starts_with("/_palomar/flow-messages/")
            && let Some(message) = db.messages.iter().find(|message| message.id == *id)
        {
            Some(message.waba_id.clone())
        } else if let Some(hook) = db.webhooks.iter().find(|hook| hook.id == *id) {
            Some(hook.waba_id.clone())
        } else if let Some(fault) = db.faults.iter().find(|fault| fault.id == *id) {
            fault.waba_id.clone()
        } else {
            None
        }
    }
    pub(crate) fn request_id(&self) -> RequestId {
        RequestId(format!(
            "palomar-{:016x}",
            self.inner.sequence.fetch_add(1, Ordering::Relaxed)
        ))
    }

    pub(crate) fn log(&self, entry: RequestLog) {
        let mut events = self.inner.events.lock();
        let mut requests = self.inner.requests.lock();
        if requests.len() == REQUEST_LOG_CAPACITY {
            requests.pop_front();
        }
        requests.push_back(entry.clone());
        events.publish(EventKind::RequestRecorded(entry));
    }

    pub(crate) fn requests(&self) -> Vec<RequestLog> {
        self.inner.requests.lock().iter().cloned().collect()
    }

    /// Close live streams before the HTTP listener drains its active connections.
    pub fn shutdown(&self) {
        self.inner.shutdown.cancel();
        self.inner.engine.tasks.close();
    }

    /// Wait for tracked lifecycle tasks after cancelling the application.
    pub async fn wait_for_shutdown(&self) {
        self.inner.engine.tasks.wait().await;
    }

    pub(crate) fn now(&self) -> u64 {
        self.inner.clock.now_seconds()
    }

    pub(crate) fn numeric_id(&self) -> Result<String, crate::engine::EngineError> {
        let sequence = self.inner.resource_sequence.fetch_add(1, Ordering::Relaxed);
        self.inner.changed.notify_one();
        sequence
            .checked_add(2_000_000_000_000_000)
            .filter(|id| *id <= 9_999_999_999_999_999)
            .map(|id| id.to_string())
            .ok_or(crate::engine::EngineError::Capacity(
                "Numeric resource ID range exhausted.",
            ))
    }

    /// Message IDs carry the process run segment when one is set (production); contract
    /// tests built with an injected clock keep fully deterministic IDs.
    pub(crate) fn message_id(&self) -> String {
        match self.inner.message_run.get() {
            Some(run) => self.resource_id(&format!("wamid.palomar.{run}")),
            None => self.resource_id("wamid.palomar"),
        }
    }

    pub(crate) fn resource_id(&self, prefix: &str) -> String {
        let sequence = self.inner.resource_sequence.fetch_add(1, Ordering::Relaxed);
        self.inner.changed.notify_one();
        format!("{prefix}.{sequence:016x}")
    }

    pub(crate) fn mutate<T>(&self, operation: impl FnOnce(&mut Db, &mut EventBus) -> T) -> T {
        let result = self.locked(operation);
        self.inner.changed.notify_one();
        result
    }

    /// Takes the mutation locks without signalling a change: for consistent reads, and
    /// for transient changes that are never checkpointed. Persisted changes made here
    /// must signal for themselves, as new resource IDs do.
    pub(crate) fn locked<T>(&self, operation: impl FnOnce(&mut Db, &mut EventBus) -> T) -> T {
        let mut events = self.inner.events.lock();
        let mut db = self.inner.db.write();
        operation(&mut db, &mut events)
    }

    pub(crate) fn settings(&self) -> Settings {
        self.inner.settings.read().clone()
    }

    pub(crate) fn accepts_token(&self, token: &str) -> bool {
        if token.starts_with(crate::credentials::PREFIX) {
            self.inner
                .credentials
                .lock()
                .lookup(token, self.now())
                .is_some()
        } else {
            self.inner
                .config
                .accepts_token_in_mode(token, self.inner.settings.read().auth_mode)
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            data: self.inner.db.read().clone(),
            settings: self.settings(),
            requests: self.requests(),
        }
    }

    pub(crate) fn reset(&self) {
        let mut events = self.inner.events.lock();
        self.inner.engine.reset(&self.inner.shutdown);
        {
            let mut db = self.inner.db.write();
            self.inner.media.clear();
            self.inner.uploads.clear();
            *db = Db::seeded();
            self.inner.credentials.lock().clear();
            self.inner.http_faults.clear();
        }
        events.publish(EventKind::StateReset(self.snapshot()));
        self.inner.changed.notify_one();
    }

    pub(crate) fn subscribe(
        &self,
        missed_events: u64,
    ) -> (Arc<Event>, broadcast::Receiver<Arc<Event>>) {
        // Register before taking the snapshot, under the publisher lock: no change is lost.
        let events = self.inner.events.lock();
        let receiver = events.sender.subscribe();
        let event = Arc::new(Event {
            id: events.sequence,
            kind: EventKind::Snapshot {
                state: self.snapshot(),
                missed_events,
            },
        });
        (event, receiver)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, FromArgMatches};

    fn config() -> Config {
        let matches = Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from(["palomar"]);
        Config::from_arg_matches(&matches).unwrap()
    }

    #[test]
    fn message_ids_differ_across_processes_but_stay_deterministic_under_a_test_clock() {
        let first = AppState::new(config()).message_id();
        let second = AppState::new(config()).message_id();
        assert_ne!(first, second);
        // The counter stays the last segment, which checkpoint validation reads.
        assert!(first.starts_with("wamid.palomar."));
        assert_eq!(first.rsplit('.').next(), Some("0000000000000001"));
        let clock: Arc<dyn Clock> = Arc::new(WallClock);
        assert_eq!(
            AppState::with_clock(config(), clock).message_id(),
            "wamid.palomar.0000000000000001"
        );
    }
}
