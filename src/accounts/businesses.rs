//! Business removal is intentionally non-cascading; ownership transfers need a dedicated contract.

use super::{AccountName, BUSINESS_ID, Business, name};
use crate::{engine::EngineError, events::EventKind, state::AppState};

pub(crate) const MAX_BUSINESSES: usize = 1024;

impl AppState {
    pub(crate) fn create_business(&self, command: &AccountName) -> Result<Business, EngineError> {
        let name = name(&command.name)?;
        self.mutate(|db, events| {
            self.ensure_running()?;
            if db.businesses.len() >= MAX_BUSINESSES {
                return Err(EngineError::Capacity("Business limit reached (1024)."));
            }
            let business = Business {
                id: self.numeric_id()?,
                name,
            };
            db.businesses.insert(business.id.clone(), business.clone());
            events.publish(EventKind::BusinessChanged(business.clone()));
            Ok(business)
        })
    }

    pub(crate) fn rename_business(
        &self,
        id: &str,
        command: &AccountName,
    ) -> Result<Business, EngineError> {
        let name = name(&command.name)?;
        self.mutate(|db, events| {
            self.ensure_running()?;
            let business = db
                .businesses
                .get_mut(id)
                .ok_or(EngineError::Invalid("Unknown business."))?;
            business.name = name;
            let business = business.clone();
            events.publish(EventKind::BusinessChanged(business.clone()));
            Ok(business)
        })
    }

    pub(crate) fn delete_business(&self, id: &str) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            self.ensure_running()?;
            if !db.businesses.contains_key(id) {
                return Err(EngineError::Invalid("Unknown business."));
            }
            if id == BUSINESS_ID {
                return Err(EngineError::Invalid(
                    "The original default business cannot be deleted.",
                ));
            }
            if db.wabas.values().any(|waba| waba.business_id == id)
                || db
                    .catalogs
                    .values()
                    .any(|catalog| catalog.business_id == id)
            {
                return Err(EngineError::Invalid(
                    "Only an empty business without WABAs or catalogs can be deleted.",
                ));
            }
            db.businesses.remove(id);
            db.contact_book.remove(id);
            db.portfolio_usage.remove(id);
            events.publish(EventKind::BusinessDeleted(id.into()));
            Ok(())
        })
    }
}
