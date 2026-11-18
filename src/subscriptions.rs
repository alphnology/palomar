//! Verify callback ownership before committing configuration; choose phone, WABA, then app.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    time::Duration,
};

use serde::{Serialize, Serializer};
use serde_json::{Value, json};

use crate::{
    engine::EngineError,
    events::EventKind,
    params::Params,
    state::AppState,
    transport::{Method, TransportError, TransportRequest},
};

#[derive(Clone)]
pub(crate) struct Endpoint(pub reqwest::Url);
impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Endpoint([redacted])")
    }
}
impl Endpoint {
    pub fn parse(value: &str) -> Result<Self, EngineError> {
        let url = reqwest::Url::parse(value)
            .map_err(|_| EngineError::Invalid("Callback URL must be an absolute HTTP(S) URL."))?;
        if value.len() > 2048
            || !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || url.query_pairs().any(|(key, _)| key.starts_with("hub."))
        {
            return Err(EngineError::Invalid(
                "Callback URL must use HTTP(S), with no user info, fragment, or reserved hub.* query parameters.",
            ));
        }
        Ok(Self(url))
    }
    pub fn display(&self) -> String {
        let mut url = self.0.clone();
        url.set_query(None);
        url.to_string()
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Subscriptions {
    pub app: Option<Endpoint>,
    pub fields: BTreeSet<String>,
    pub versions: BTreeMap<String, String>,
    pub bindings: BTreeMap<String, Binding>,
    pub phones: BTreeMap<String, Endpoint>,
}
#[derive(Clone, Debug)]
pub(crate) struct Binding {
    pub app_id: String,
    pub waba_id: String,
    pub callback: Option<Endpoint>,
    pub subscribed: bool,
}
#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub(crate) struct BindingView {
    pub app_id: String,
    pub waba_id: String,
    pub callback: Option<String>,
    pub subscribed: bool,
}
#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub(crate) struct SubscriptionView {
    pub app_callback: Option<String>,
    pub fields: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub versions: BTreeMap<String, String>,
    pub subscribed: bool,
    pub waba_callback: Option<String>,
    pub phone_callbacks: BTreeMap<String, String>,
    #[serde(default)]
    pub bindings: Vec<BindingView>,
}
impl Subscriptions {
    fn key(waba: &str) -> String {
        format!("{}:{waba}", crate::model::APP_ID)
    }
    pub fn binding(&self, waba: &str) -> Option<&Binding> {
        self.bindings.get(&Self::key(waba))
    }
    pub fn binding_mut(&mut self, waba: &str) -> &mut Binding {
        self.bindings
            .entry(Self::key(waba))
            .or_insert_with(|| Binding {
                app_id: crate::model::APP_ID.into(),
                waba_id: waba.into(),
                callback: None,
                subscribed: false,
            })
    }
    pub fn has_binding(&self, waba: &str) -> bool {
        self.binding(waba)
            .is_some_and(|binding| binding.subscribed || binding.callback.is_some())
    }
    pub fn subscribed(&self, waba: &str) -> bool {
        self.binding(waba).is_some_and(|binding| binding.subscribed)
    }
    pub fn view(&self) -> SubscriptionView {
        SubscriptionView {
            app_callback: self.app.as_ref().map(Endpoint::display),
            fields: self.fields.clone(),
            versions: self.versions.clone(),
            subscribed: self.subscribed(crate::model::WABA_ID),
            waba_callback: self
                .binding(crate::model::WABA_ID)
                .and_then(|binding| binding.callback.as_ref())
                .map(Endpoint::display),
            phone_callbacks: self
                .phones
                .iter()
                .map(|(id, endpoint)| (id.clone(), endpoint.display()))
                .collect(),
            bindings: self
                .bindings
                .values()
                .map(|binding| BindingView {
                    app_id: binding.app_id.clone(),
                    waba_id: binding.waba_id.clone(),
                    callback: binding.callback.as_ref().map(Endpoint::display),
                    subscribed: binding.subscribed,
                })
                .collect(),
        }
    }
    pub fn endpoint(&self, phone: &str, waba: &str) -> Option<Endpoint> {
        self.phones
            .get(phone)
            .or_else(|| {
                self.binding(waba)
                    .and_then(|binding| binding.callback.as_ref())
            })
            .or(self.app.as_ref())
            .cloned()
    }
    pub fn restore_view(view: SubscriptionView) -> Result<Self, EngineError> {
        let mut result = Self {
            fields: view.fields,
            versions: view.versions,
            ..Self::default()
        };
        crate::webhook_console::validate_settings(&result.fields, &result.versions)?;
        for binding in view.bindings {
            if binding.app_id != crate::model::APP_ID || result.binding(&binding.waba_id).is_some()
            {
                return Err(EngineError::Invalid(
                    "Invalid or duplicate subscription binding.",
                ));
            }
            result.bindings.insert(
                Self::key(&binding.waba_id),
                Binding {
                    app_id: binding.app_id,
                    waba_id: binding.waba_id,
                    callback: None,
                    subscribed: binding.subscribed,
                },
            );
        }
        Ok(result)
    }
}
impl Serialize for Subscriptions {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.view().serialize(serializer)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Scope<'a> {
    App,
    Waba(&'a str),
    Phone(&'a str),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Activation {
    Preserve,
    WabaOnly,
    ConfigureAll,
}

pub(crate) fn fields(params: &Params) -> Result<BTreeSet<String>, EngineError> {
    let values = match params.value("fields") {
        Some(Value::String(value)) => value
            .split(',')
            .map(|field| field.trim().to_owned())
            .collect(),
        Some(Value::Array(array)) => array
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_owned)
                    .ok_or(EngineError::Invalid("fields must contain strings."))
            })
            .collect::<Result<_, _>>()?,
        None => BTreeSet::from(["messages".into()]),
        _ => {
            return Err(EngineError::Invalid(
                "fields must be a comma-separated string or array.",
            ));
        }
    };
    if values
        .iter()
        .any(|value| crate::webhook_console::definition(value).is_none())
    {
        return Err(EngineError::Invalid(
            "An unsupported webhook field was requested.",
        ));
    }
    Ok(values)
}

/// A positive integer of up to ten digits, like Meta's `hub.challenge` values.
fn challenge_from(seed: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(seed.as_bytes());
    let value = u64::from_be_bytes(digest[..8].try_into().unwrap_or_default());
    (value % 9_000_000_000 + 1_000_000_000).to_string()
}

impl AppState {
    async fn verify_callback(
        &self,
        endpoint: &Endpoint,
        token: &str,
        epoch: &tokio_util::sync::CancellationToken,
    ) -> Result<(), EngineError> {
        if token.is_empty() || token.len() > 4096 {
            return Err(EngineError::Invalid(
                "verify_token must contain 1 to 4096 bytes.",
            ));
        }
        let _permit = self
            .inner
            .delivery
            .verifications
            .clone()
            .try_acquire_owned()
            .map_err(|_| EngineError::Capacity("Too many callback verifications are pending."))?;
        // Meta sends an integer challenge; derive one from a unique ID for determinism.
        let challenge = challenge_from(&self.resource_id("challenge"));
        let mut url = endpoint.0.clone();
        url.query_pairs_mut()
            .append_pair("hub.mode", "subscribe")
            .append_pair("hub.verify_token", token)
            .append_pair("hub.challenge", &challenge);
        let request = TransportRequest {
            method: Method::Get,
            url,
            headers: BTreeMap::new(),
            body: String::new(),
        };
        let result = tokio::select! {
            biased;
            () = epoch.cancelled() => return Err(EngineError::ShuttingDown),
            result = tokio::time::timeout(Duration::from_millis(self.settings().webhook_timeout_ms), self.inner.transport.execute(request)) => result,
        };
        match result {
            Err(_) | Ok(Err(TransportError::Timeout)) => Err(EngineError::Invalid(
                "Callback verification timed out: the callback URL did not respond in time.",
            )),
            Ok(Err(TransportError::Network | TransportError::Client)) => Err(EngineError::Invalid(
                "Callback verification could not connect: check that the callback URL is reachable.",
            )),
            Ok(Ok(response)) if response.status == 200 && response.body == challenge.as_bytes() => {
                Ok(())
            }
            Ok(Ok(_) | Err(TransportError::ResponseTooLarge)) => Err(EngineError::Invalid(
                "Callback verification failed: return HTTP 200 with the exact hub.challenge body before retrying.",
            )),
        }
    }

    pub(crate) fn callback_waba(
        &self,
        scope: Scope<'_>,
        params: &Params,
    ) -> Result<String, EngineError> {
        let waba = {
            let db = self.inner.db.read();
            let waba = match scope {
                Scope::Waba(id) => id,
                Scope::Phone(id) => db.phone_waba(id)?,
                Scope::App => params.string("waba_id")?.unwrap_or(crate::model::WABA_ID),
            };
            if !db.wabas.contains_key(waba)
                || params
                    .string("waba_id")?
                    .is_some_and(|requested| requested != waba)
            {
                return Err(EngineError::Invalid("Unknown or mismatched WABA scope."));
            }
            waba.to_owned()
        };
        Ok(waba)
    }
    /// Verify the callback already saved for `scope` with a fresh token.
    pub(crate) async fn reverify_callback(
        &self,
        scope: Scope<'_>,
        params: &Params,
    ) -> Result<(), EngineError> {
        let waba = self.callback_waba(scope, params)?;
        let token = params.required("verify_token")?;
        let endpoint = {
            let db = self.inner.db.read();
            match scope {
                Scope::App => db.subscriptions.app.clone(),
                Scope::Waba(_) => db
                    .subscriptions
                    .binding(&waba)
                    .and_then(|binding| binding.callback.clone()),
                Scope::Phone(id) => db.subscriptions.phones.get(id).cloned(),
            }
        }
        .ok_or(EngineError::Invalid("No callback is saved for this scope."))?;
        let epoch = self.inner.engine.epoch.lock().clone();
        if epoch.is_cancelled() {
            return Err(EngineError::ShuttingDown);
        }
        self.verify_callback(&endpoint, token, &epoch).await
    }

    pub(crate) async fn configure_callback(
        &self,
        scope: Scope<'_>,
        params: &Params,
        activation: Activation,
    ) -> Result<(), EngineError> {
        let waba = self.callback_waba(scope, params)?;
        let selected = if params.contains("preserve_fields") && params.boolean("preserve_fields")? {
            None
        } else {
            Some(fields(params)?)
        };
        let raw = params
            .string("callback_url")?
            .or(params.string("callback_uri")?)
            .or(params.string("override_callback_uri")?);
        let endpoint = raw
            .filter(|url| !url.is_empty())
            .map(Endpoint::parse)
            .transpose()?;
        let epoch = self.inner.engine.epoch.lock().clone();
        if epoch.is_cancelled() {
            return Err(EngineError::ShuttingDown);
        }
        if let Some(endpoint) = &endpoint {
            self.verify_callback(endpoint, params.required("verify_token")?, &epoch)
                .await?;
        }
        self.mutate(|db, events| {
            if epoch.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            if !db.wabas.contains_key(&waba) {
                return Err(EngineError::Invalid(
                    "WABA was removed during verification.",
                ));
            }
            match scope {
                Scope::App => {
                    db.subscriptions.app = endpoint;
                    if let Some(selected) = &selected {
                        db.subscriptions.fields = selected.clone();
                    }
                }
                Scope::Waba(_) => db.subscriptions.binding_mut(&waba).callback = endpoint,
                Scope::Phone(id) => {
                    if !db.phone_numbers.contains_key(id) {
                        return Err(EngineError::Invalid("Unknown business phone number."));
                    }
                    if let Some(endpoint) = endpoint {
                        db.subscriptions.phones.insert(id.into(), endpoint);
                    } else {
                        db.subscriptions.phones.remove(id);
                    }
                }
            }
            match activation {
                Activation::Preserve => {}
                Activation::WabaOnly => db.subscriptions.binding_mut(&waba).subscribed = true,
                Activation::ConfigureAll => {
                    db.subscriptions.binding_mut(&waba).subscribed = true;
                    if let Some(selected) = selected {
                        db.subscriptions.fields = selected;
                    }
                }
            }
            db.subscriptions
                .versions
                .retain(|field, _| db.subscriptions.fields.contains(field));
            events.publish(EventKind::SubscriptionsChanged(db.subscriptions.view()));
            Ok(())
        })
    }

    pub(crate) fn subscribe_waba(&self, waba: &str, active: bool) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            if self.inner.shutdown.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            if !db.wabas.contains_key(waba) {
                return Err(EngineError::Invalid("Unknown WABA."));
            }
            let binding = db.subscriptions.binding_mut(waba);
            binding.subscribed = active;
            if !active {
                binding.callback = None;
            }
            events.publish(EventKind::SubscriptionsChanged(db.subscriptions.view()));
            Ok(())
        })
    }

    pub(crate) fn subscription_json(&self) -> Value {
        json!(self.inner.db.read().subscriptions)
    }
}
