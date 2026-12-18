//! Delivery tasks have fixed concurrency, bounded retries, immutable payloads, and reset cancellation.

use std::{sync::Arc, time::Duration};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::sync::CancellationToken;

use crate::{
    engine::EngineError,
    events::{EventBus, EventKind},
    model::Db,
    state::AppState,
    transport::{Method, TransportError, TransportRequest},
    webhook::{Attempt, CaptureStatus, MissingSubscription, WEBHOOK_CAPACITY, Webhook},
};

#[derive(Debug)]
pub(crate) struct Runtime {
    pub deliveries: Arc<Semaphore>,
    pub verifications: Arc<Semaphore>,
}
impl Runtime {
    pub fn new() -> Self {
        Self {
            deliveries: Arc::new(Semaphore::new(32)),
            verifications: Arc::new(Semaphore::new(8)),
        }
    }
}

impl AppState {
    pub(crate) fn record_webhook(&self, db: &mut Db, events: &mut EventBus, mut webhook: Webhook) {
        let permit = self.prepare_delivery(db, &mut webhook);
        if db.webhooks.len() == WEBHOOK_CAPACITY {
            db.webhooks.pop_front();
        }
        db.webhooks.push_back(webhook.clone());
        events.publish(EventKind::WebhookRecorded(webhook.clone()));
        if let Some(permit) = permit {
            self.spawn_delivery(webhook, permit);
        }
    }

    fn prepare_delivery(&self, db: &Db, webhook: &mut Webhook) -> Option<OwnedSemaphorePermit> {
        webhook.scenario = None;
        webhook.destination = None;
        webhook.endpoint = None;
        webhook.missing_subscription = None;
        let Some(endpoint) = webhook.endpoint(&db.subscriptions) else {
            webhook.status = CaptureStatus::NoEndpoint;
            return None;
        };
        webhook.endpoint = Some(endpoint.display());
        if webhook.test.is_none() {
            let missing = MissingSubscription {
                waba: !db.subscriptions.subscribed(&webhook.waba_id),
                field: (!db.subscriptions.fields.contains(webhook.field.as_str()))
                    .then(|| webhook.field.as_str().to_owned()),
            };
            if missing.waba || missing.field.is_some() {
                webhook.status = CaptureStatus::NotSubscribed;
                webhook.missing_subscription = Some(missing);
                return None;
            }
        }
        let Ok(permit) = self.inner.delivery.deliveries.clone().try_acquire_owned() else {
            webhook.status = CaptureStatus::QueueFull;
            return None;
        };
        webhook.scenario = self.inner.scenarios.next();
        if webhook.scenario.as_ref().is_some_and(|plan| plan.dropped) {
            webhook.status = CaptureStatus::Dropped;
            return None;
        }
        webhook.destination = Some(endpoint);
        webhook.status = CaptureStatus::Pending;
        Some(permit)
    }

    pub(crate) fn redeliver(&self, id: &str) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            if self.inner.shutdown.is_cancelled() { return Err(EngineError::ShuttingDown); }
            let mut webhook = db.webhooks.iter().find(|webhook| webhook.id == id).cloned().ok_or(EngineError::Invalid("Webhook is no longer retained."))?;
            if matches!(webhook.status, CaptureStatus::Pending | CaptureStatus::Sending | CaptureStatus::Retrying) {
                return Err(EngineError::Invalid("A delivery run is already active for this webhook."));
            }
            let permit = self.prepare_delivery(db, &mut webhook);
            if permit.is_none() && !matches!(webhook.status, CaptureStatus::Dropped) { return Err(EngineError::Invalid("Configure a subscribed callback with available delivery capacity before redelivery.")); }
            let slot = db.webhooks.iter_mut().find(|item| item.id == id).ok_or(EngineError::Invalid("Webhook is no longer retained."))?;
            *slot = webhook.clone();
            events.publish(EventKind::WebhookUpdated(webhook.clone()));

            if let Some(permit) = permit { self.spawn_delivery(webhook, permit); }
            Ok(())
        })
    }

    fn spawn_delivery(&self, webhook: Webhook, permit: OwnedSemaphorePermit) {
        let state = self.clone();
        let epoch = self.inner.engine.epoch.lock().clone();
        let job = self.inner.scheduler.job();
        let delay = webhook.scenario.as_ref().map_or(0, |p| p.delay_ms);
        // Register before spawning so equal deadlines follow capture acceptance order.
        let sleeping = self.inner.scheduler.manual().then(|| {
            self.inner.scheduler.cancellable(
                self.inner.scheduler.now() + Duration::from_millis(u64::from(delay)),
                &epoch,
            )
        });
        self.inner.engine.tasks.spawn(async move {
            let _job = job;
            let _permit = permit;
            if let Some(sleeping) = sleeping {
                let tick = tokio::select! { biased; () = epoch.cancelled() => return,
                tick = sleeping => match tick { Ok(tick) => tick, Err(_) => return } };
                drop(tick);
            }
            state.deliver(webhook, epoch).await;
        });
    }

    async fn deliver(&self, webhook: Webhook, epoch: CancellationToken) {
        let copies = webhook.scenario.as_ref().map_or(1, |p| p.copies);
        let mut delivered = false;
        for copy in 0..copies {
            delivered |= self.deliver_copy(&webhook, &epoch, copy).await;
        }
        self.update_delivery(&webhook.id, &epoch, |entry| {
            entry.status = if delivered {
                CaptureStatus::Delivered
            } else {
                CaptureStatus::Failed
            };
        });
    }

    async fn deliver_copy(&self, webhook: &Webhook, epoch: &CancellationToken, copy: u8) -> bool {
        let Some(destination) = &webhook.destination else {
            return false;
        };
        let settings = self.settings();
        let mut wake = None;
        for attempt in 0..settings.webhook_max_attempts {
            let active = self.update_delivery(&webhook.id, epoch, |entry| {
                entry.status = CaptureStatus::Sending;
            });
            if !active {
                return false;
            }
            let started = tokio::time::Instant::now();
            let timestamp = self.now().to_string();
            let request = TransportRequest {
                method: Method::Post,
                url: destination.0.clone(),
                headers: webhook.headers.clone(),
                body: webhook.body.clone(),
            };
            let result = tokio::select! {
                biased;
                () = epoch.cancelled() => return false,
                result = tokio::time::timeout(Duration::from_millis(settings.webhook_timeout_ms), self.inner.transport.execute(request)) => result.unwrap_or(Err(TransportError::Timeout)),
            };
            let status_code = result.as_ref().ok().map(|response| response.status);
            let error = result.as_ref().err().copied();
            let delivered = status_code.is_some_and(|code| (200..300).contains(&code));
            let retryable = status_code
                .is_some_and(|code| code == 408 || code == 429 || code >= 500)
                || matches!(
                    error,
                    Some(TransportError::Network | TransportError::Timeout)
                );
            let retry = !delivered && retryable && attempt + 1 < settings.webhook_max_attempts;
            let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let retained = self.update_delivery(&webhook.id, epoch, |entry| {
                entry.total_attempts += 1;
                if entry.attempts.len() == 16 {
                    entry.attempts.remove(0);
                }
                entry.attempts.push(Attempt {
                    number: entry.total_attempts,
                    scenario_copy: webhook.scenario.as_ref().map(|_| copy),
                    endpoint: destination.display(),
                    timestamp,
                    duration_ms,
                    status_code,
                    error,
                });
                entry.status = if retry {
                    CaptureStatus::Retrying
                } else {
                    CaptureStatus::Sending
                };
            });
            if !retained || !retry {
                return delivered;
            }
            let delay = settings
                .webhook_retry_delay_ms
                .saturating_mul(1 << attempt)
                .min(30000);
            let sleeping = self.inner.scheduler.cancellable(
                self.inner.scheduler.now() + Duration::from_millis(delay),
                epoch,
            );
            drop(wake.take());
            wake = Some(
                tokio::select! { biased; () = epoch.cancelled() => return false, tick = sleeping => match tick { Ok(tick) => tick, Err(_) => return false } },
            );
        }
        false
    }

    fn update_delivery(
        &self,
        id: &str,
        epoch: &CancellationToken,
        update: impl FnOnce(&mut Webhook),
    ) -> bool {
        self.mutate(|db, events| {
            if epoch.is_cancelled() {
                return false;
            }
            let Some(webhook) = db.webhooks.iter_mut().find(|webhook| webhook.id == id) else {
                return false;
            };
            update(webhook);
            events.publish(EventKind::WebhookUpdated(webhook.clone()));
            true
        })
    }
}
