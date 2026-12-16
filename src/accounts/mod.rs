//! Account ownership is explicit and immutable; empty-account deletion never cascades into another account.

mod businesses;
pub(crate) use businesses::MAX_BUSINESSES;

use crate::{
    engine::EngineError,
    events::EventKind,
    model::{Db, WABA_ID},
    state::AppState,
};

pub(crate) const BUSINESS_ID: &str = "1000000000000000";
pub(crate) const MAX_WABAS: usize = 1024;
pub(crate) use palomar_domain::accounts::{Business, Catalog, Waba};
pub(crate) fn name(value: &str) -> Result<String, EngineError> {
    palomar_domain::validation::account_name(value).map_err(Into::into)
}
/// Owned orchestration inputs; HTTP field parsing stays in the control adapter.
pub(crate) struct AccountName {
    pub name: String,
}
/// A validated `POST /{waba}` body.
pub(crate) struct WabaUpdate {
    pub name: Option<String>,
    pub timezone_id: Option<String>,
}
pub(crate) struct CreateWaba {
    pub name: String,
    pub business_id: String,
}
impl Db {
    pub(crate) fn phone_waba(&self, phone: &str) -> Result<&str, EngineError> {
        self.phone_numbers
            .get(phone)
            .map(|phone| phone.waba_id.as_str())
            .filter(|id| self.wabas.contains_key(*id))
            .ok_or(EngineError::Invalid("Unknown phone number or owning WABA."))
    }
}
impl AppState {
    pub(crate) fn create_waba(&self, command: &CreateWaba) -> Result<Waba, EngineError> {
        let name = name(&command.name)?;
        let business = &command.business_id;
        self.mutate(|db, events| {
            self.ensure_running()?;
            if !db.businesses.contains_key(business) {
                return Err(EngineError::Invalid("Unknown owning business."));
            }
            if db.wabas.len() >= MAX_WABAS {
                return Err(EngineError::Capacity("WABA limit reached (1024)."));
            }
            let waba = Waba {
                id: self.numeric_id()?,
                business_id: business.clone(),
                name,
                catalog_id: None,
                timezone_id: None,
            };
            db.wabas.insert(waba.id.clone(), waba.clone());
            events.publish(EventKind::WabaChanged(waba.clone()));
            Ok(waba)
        })
    }
    pub(crate) fn rename_waba(&self, id: &str, command: &AccountName) -> Result<Waba, EngineError> {
        let name = name(&command.name)?;
        self.mutate(|db, events| {
            self.ensure_running()?;
            let waba = db
                .wabas
                .get_mut(id)
                .ok_or(EngineError::Invalid("Unknown WABA."))?;
            waba.name = name;
            let waba = waba.clone();
            events.publish(EventKind::WabaChanged(waba.clone()));
            Ok(waba)
        })
    }
    /// `POST /{waba}`: change the name, the timezone, or both, at once.
    pub(crate) fn update_waba(&self, id: &str, update: WabaUpdate) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            let waba = db
                .wabas
                .get_mut(id)
                .ok_or(EngineError::Invalid("Unknown WABA."))?;
            if let Some(name) = update.name {
                waba.name = name;
            }
            if let Some(timezone_id) = update.timezone_id {
                waba.timezone_id = Some(timezone_id);
            }
            events.publish(EventKind::WabaChanged(waba.clone()));
            Ok(())
        })
    }
    pub(crate) fn delete_waba(&self, id: &str) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            if !db.wabas.contains_key(id) {
                return Err(EngineError::Invalid("Unknown WABA."));
            }
            if id == WABA_ID {
                return Err(EngineError::Invalid("The original default WABA cannot be deleted."));
            }
            let has_resources = db.phone_numbers.values().any(|phone| phone.waba_id == id)
                || db.templates.values().any(|template| template.waba_id == id)
                || db.template_groups.values().any(|group| group.waba_id == id)
                || db.flows.values().any(|flow| flow.metadata.waba_id == id);
            let has_activity = db.messages.iter().any(|message| message.waba_id == id)
                || db.webhooks.iter().any(|hook| hook.waba_id == id);
            let has_configuration = db.faults.iter().any(|fault| fault.waba_id.as_deref() == Some(id))
                || db.subscriptions.has_binding(id);
            if has_resources || has_activity || has_configuration {
                return Err(EngineError::Invalid(
                    "Only an empty WABA without resources, history, fault rules, or subscriptions can be deleted.",
                ));
            }
            db.subscriptions.bindings.retain(|_, binding| binding.waba_id != id);
            events.publish(EventKind::SubscriptionsChanged(db.subscriptions.view()));
            self.inner.credentials.lock().revoke_waba(id);
            self.inner.http_faults.remove_waba(id);
            db.wabas.remove(id);
            events.publish(EventKind::WabaDeleted(id.into()));
            Ok(())
        })
    }
}
