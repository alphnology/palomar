//! Runtime controls update atomically and expose only nonsecret configuration.

use crate::{
    config::Config,
    engine::EngineError,
    events::{EventKind, Settings},
    params::Params,
    state::AppState,
};

impl Settings {
    pub(crate) fn from_config(config: &Config) -> Self {
        Self {
            auth_mode: config.auth_mode,
            sent_delay_ms: config.sent_delay_ms,
            delivered_delay_ms: config.delivered_delay_ms,
            auto_read: config.auto_read,
            auto_read_delay_ms: config.auto_read_delay_ms,
            enforce_window: config.enforce_window,
            auto_create_sessions: !config.no_auto_create_sessions,
            auto_review_templates: !config.no_auto_review_templates,
            template_review_delay_ms: config.template_review_delay_ms,
            webhook_timeout_ms: config.webhook_timeout_ms,
            webhook_max_attempts: config.webhook_max_attempts,
            webhook_retry_delay_ms: config.webhook_retry_delay_ms,
        }
    }
    /// The delay is kept while automatic reads are off, so re-enabling restores it.
    pub(crate) fn auto_read_delay(&self) -> Option<std::time::Duration> {
        self.auto_read
            .then(|| std::time::Duration::from_millis(self.auto_read_delay_ms))
    }
    pub(crate) fn validate(&self) -> Result<(), EngineError> {
        if self.sent_delay_ms > 60_000
            || self.delivered_delay_ms > 60_000
            || self.auto_read_delay_ms > 60_000
            || self.template_review_delay_ms > 60_000
            || !(1..=10_000).contains(&self.webhook_timeout_ms)
            || !(1..=10_000).contains(&self.webhook_retry_delay_ms)
            || !(1..=5).contains(&self.webhook_max_attempts)
        {
            return Err(EngineError::Invalid(
                "Delays must be 0–60000 ms; webhook timeout/retry 1–10000 ms; attempts 1–5.",
            ));
        }
        Ok(())
    }
}
impl AppState {
    pub(crate) fn update_settings(&self, params: &Params) -> Result<Settings, EngineError> {
        self.mutate(|_db, events| {
            self.ensure_running()?;
            let mut value = serde_json::to_value(self.settings())
                .map_err(|_| EngineError::Invalid("Cannot read settings."))?;
            for (key, field) in params.entries() {
                let Some(object) = value.as_object_mut() else {
                    return Err(EngineError::Invalid("Cannot read settings."));
                };
                if !object.contains_key(key) {
                    return Err(EngineError::Invalid(
                        "Unknown runtime setting; credentials and storage limits require restart.",
                    ));
                }
                object.insert(key.clone(), field.clone());
            }
            let settings: Settings = serde_json::from_value(value).map_err(|_| {
                EngineError::Invalid(
                    "Settings require booleans, integer delays, and lenient/strict authentication.",
                )
            })?;
            settings.validate()?;
            *self.inner.settings.write() = settings.clone();
            events.publish(EventKind::SettingsChanged(settings.clone()));
            Ok(settings)
        })
    }
}
