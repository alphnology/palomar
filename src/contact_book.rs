//! Portfolio contact-book knowledge is separate from identifier resolution. Record
//! successful phone-number interactions only; deleting an entry does not delete a
//! simulated user, message, or BSUID. Private checkpoint state keeps it off SSE.

use std::collections::BTreeMap;

use crate::{engine::EngineError, model::Db, state::AppState};

/// Bound each portfolio by the combined simulated-user and message budgets.
pub(crate) const CAPACITY: usize = crate::sessions::CAPACITY + crate::engine::MESSAGE_CAPACITY;
pub(crate) type Books = BTreeMap<String, BTreeMap<String, String>>;

/// A validated insertion, prepared before any interaction mutates state.
#[derive(Debug)]
pub(crate) struct Entry {
    portfolio: String,
    bsuid: String,
    phone: String,
}

pub(crate) fn prepare(db: &Db, waba: &str, phone: &str) -> Result<Option<Entry>, EngineError> {
    let Some(bsuid) = db.user_id(waba, phone) else {
        // Preserve sends to legacy/non-geographic numbers that cannot have a BSUID.
        return Ok(None);
    };
    let portfolio = db.bsuid_scope(waba);
    if db
        .contact_book
        .get(portfolio)
        .is_some_and(|book| book.len() >= CAPACITY && !book.contains_key(&bsuid))
    {
        return Err(EngineError::Capacity(
            "Contact book limit reached; delete an entry before adding a new contact.",
        ));
    }
    Ok(Some(Entry {
        portfolio: portfolio.into(),
        bsuid,
        phone: phone.into(),
    }))
}

/// A suppressed inbound message teaches the business nothing about the sender.
pub(crate) fn incoming(db: &Db, phone: &str, user: &str) -> Result<Option<Entry>, EngineError> {
    if crate::contacts::is_blocked(db, phone, user) {
        return Ok(None);
    }
    prepare(db, db.phone_waba(phone)?, user)
}

pub(crate) fn remember(db: &mut Db, entry: Option<Entry>) {
    if let Some(entry) = entry {
        db.contact_book
            .entry(entry.portfolio)
            .or_default()
            .insert(entry.bsuid, entry.phone);
    }
}

/// Validate private checkpoint ownership, budgets and each stored phone/BSUID pair.
pub(crate) fn valid(db: &Db) -> bool {
    db.contact_book.len() <= crate::accounts::MAX_BUSINESSES
        && db.contact_book.iter().all(|(portfolio, book)| {
            db.businesses.contains_key(portfolio)
                && book.len() <= CAPACITY
                && book.iter().all(|(id, phone)| {
                    crate::params::wa_id(phone).is_ok()
                        && palomar_domain::bsuid::derive(portfolio, phone)
                            .is_ok_and(|expected| expected == *id)
                })
        })
}

impl AppState {
    pub(crate) fn contact_present(&self, phone: &str, bsuid: &str) -> Result<bool, EngineError> {
        let db = self.inner.db.read();
        let portfolio = db.bsuid_scope(db.phone_waba(phone)?);
        Ok(db
            .contact_book
            .get(portfolio)
            .is_some_and(|book| book.contains_key(bsuid)))
    }

    pub(crate) fn delete_contact(&self, phone: &str, bsuid: &str) -> Result<bool, EngineError> {
        self.mutate(|db, _| {
            self.ensure_running()?;
            let portfolio = db.bsuid_scope(db.phone_waba(phone)?).to_owned();
            Ok(db
                .contact_book
                .get_mut(&portfolio)
                .is_some_and(|book| book.remove(bsuid).is_some()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_rejects_new_contacts_but_allows_existing_contact_interactions() {
        let mut db = Db::seeded();
        let waba = crate::model::WABA_ID;
        let portfolio = db.bsuid_scope(waba).to_owned();
        let mut book = BTreeMap::new();
        for n in 0..CAPACITY {
            let number = format!("155500{n:05}");
            book.insert(db.user_id(waba, &number).unwrap(), number);
        }
        assert_eq!(book.len(), CAPACITY);
        db.contact_book.insert(portfolio, book);
        assert!(prepare(&db, waba, "15550000000").is_ok());
        assert!(matches!(
            prepare(&db, waba, "15551230001"),
            Err(EngineError::Capacity(_))
        ));
        assert!(valid(&db));
    }
}
