//! Private, bounded delivery observations. No native allowance or refusal policy is inferred.
use crate::{
    model::{Db, Message},
    state::AppState,
};
use axum::{Json, extract::State};
use palomar_domain::messaging_limits::{Allowance, Ledger, Observation, WINDOW_SECONDS};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub(crate) struct Store {
    ledger: Ledger,
    started_at: Option<u64>,
    gap_at: Option<u64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Snapshot {
    ledger: palomar_domain::messaging_limits::Snapshot,
    started_at: Option<u64>,
    gap_at: Option<u64>,
}
pub(crate) struct Preview {
    pub usage: usize,
    pub admission: palomar_domain::messaging_limits::Admission,
    pub complete: bool,
}
impl Store {
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            ledger: self.ledger.snapshot(),
            started_at: self.started_at,
            gap_at: self.gap_at,
        }
    }
    pub fn restore(
        snapshot: Option<Snapshot>,
        owners: &BTreeMap<String, crate::accounts::Business>,
        now: u64,
    ) -> Result<Self, ()> {
        let Some(snapshot) = snapshot else {
            return Ok(Self::default());
        };
        if snapshot.started_at.is_some_and(|at| at > now)
            || snapshot.gap_at.is_some_and(|at| at > now)
            || snapshot.gap_at.is_some() && snapshot.started_at.is_none()
        {
            return Err(());
        }
        let ledger = Ledger::restore(snapshot.ledger, now).map_err(|_| ())?;
        if ledger.portfolio_ids().any(|id| !owners.contains_key(id))
            || snapshot.started_at.is_none() && ledger.portfolio_ids().next().is_some()
        {
            return Err(());
        }
        Ok(Self {
            ledger,
            started_at: snapshot.started_at,
            // A checkpoint cannot prove no observations were lost after its capture.
            gap_at: snapshot.started_at.map(|_| now),
        })
    }
    pub fn remove(&mut self, owner: &str) {
        self.ledger.remove(owner);
    }
    pub(crate) fn preview(
        &self,
        business: &str,
        recipient: &str,
        allowance: Allowance,
        outside: bool,
        now: u64,
    ) -> Result<Preview, crate::engine::EngineError> {
        let mut ledger = self.ledger.clone();
        ledger.configure(business, allowance).map_err(|_| {
            crate::engine::EngineError::Capacity("Local portfolio preview capacity reached.")
        })?;
        let usage = ledger
            .usage(business, now)
            .map_err(|_| crate::engine::EngineError::Invalid("Preview clock moved backwards."))?;
        let admission = ledger
            .admission(business, recipient, outside, now)
            .map_err(|_| crate::engine::EngineError::Invalid("Invalid local allowance preview."))?;
        let complete = self
            .started_at
            .is_some_and(|at| now.checked_sub(at).is_some_and(|age| age >= WINDOW_SECONDS))
            && self
                .gap_at
                .is_none_or(|at| now.checked_sub(at).is_some_and(|age| age >= WINDOW_SECONDS));
        Ok(Preview {
            usage,
            admission,
            complete,
        })
    }
    fn record(&mut self, event: Observation<'_>, now: u64) {
        self.started_at.get_or_insert(now);
        // Unlimited is an internal recording fixture, not an assertion about a Meta tier.
        let result = self
            .ledger
            .configure(event.portfolio, Allowance::Unlimited)
            .and_then(|()| self.ledger.observe(event, now));
        if result.is_err() {
            self.gap_at = Some(self.gap_at.unwrap_or(now).max(now));
        }
    }
}
pub(crate) fn observe(db: &mut Db, message: &Message, now: u64) {
    if message.direction != crate::model::Direction::Outbound {
        return;
    }
    let Some(waba) = db.wabas.get(&message.waba_id) else {
        return;
    };
    let outside_service_window = db
        .windows
        .get(&(message.phone_number_id.clone(), message.wa_id.clone()))
        .is_none_or(|last| now.saturating_sub(*last) >= WINDOW_SECONDS);
    db.portfolio_usage.record(
        Observation {
            portfolio: &waba.business_id,
            message_id: &message.id,
            recipient: &message.wa_id,
            status: message.status,
            delivered_at: now,
            outside_service_window,
        },
        now,
    );
}
#[derive(Serialize)]
struct Owner {
    business_id: String,
    observed_unique_recipients: Option<usize>,
    complete_local_window: bool,
}
#[derive(Serialize)]
pub(crate) struct Report {
    scope: &'static str,
    observed_at: u64,
    window_seconds: u64,
    observation_started_at: u64,
    last_observation_gap_at: Option<u64>,
    owners: Vec<Owner>,
}
pub(crate) async fn summary(State(state): State<AppState>) -> Json<Report> {
    Json(report(&state))
}
fn report(state: &AppState) -> Report {
    state.mutate(|db, _| {
        let now = state.now();
        let store = &mut db.portfolio_usage;
        let started_at = *store.started_at.get_or_insert(now);
        let complete = now
            .checked_sub(started_at)
            .is_some_and(|age| age >= WINDOW_SECONDS)
            && store
                .gap_at
                .is_none_or(|at| now.checked_sub(at).is_some_and(|age| age >= WINDOW_SECONDS));
        let owners = db
            .businesses
            .keys()
            .map(|id| {
                let count = store
                    .ledger
                    .configure(id, Allowance::Unlimited)
                    .and_then(|()| store.ledger.usage(id, now))
                    .ok();
                Owner {
                    business_id: id.clone(),
                    observed_unique_recipients: count,
                    complete_local_window: complete && count.is_some(),
                }
            })
            .collect();
        Report {
            scope: "local_delivered_observations",
            observed_at: now,
            window_seconds: WINDOW_SECONDS,
            observation_started_at: started_at,
            last_observation_gap_at: store.gap_at,
            owners,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MessageStatus, PHONE_ID, WABA_ID};
    fn delivery(db: &Db, id: &str, recipient: &str) -> Message {
        serde_json::from_value(serde_json::json!({
            "waba_id": WABA_ID, "id":id, "phone_number_id":PHONE_ID, "wa_id":recipient,
            "direction":"outbound", "body":"hello",
            "status":"delivered", "timestamp":"100", "error":null, "callback_data":null,
            "reply_to":null
        }))
        .unwrap_or_else(|error| panic!("fixture with {} owners: {error}", db.businesses.len()))
    }
    #[test]
    fn observations_deduplicate_across_phones_and_survive_eviction_and_restore() {
        let mut db = Db::seeded();
        let owner = db.wabas[WABA_ID].business_id.clone();
        let message = delivery(&db, "one", "15551230001");
        observe(&mut db, &message, 100);
        observe(&mut db, &message, 100);
        let mut second = delivery(&db, "two", "15551230001");
        second.phone_number_id = "another-phone-in-same-account".into();
        observe(&mut db, &second, 200);
        // Retention and session removal never undo observed delivery truth.
        db.messages.clear();
        db.sessions.clear();
        let bytes = serde_json::to_vec(&db.portfolio_usage.snapshot()).unwrap();
        let mut restored = Store::restore(
            Some(serde_json::from_slice(&bytes).unwrap()),
            &db.businesses,
            200,
        )
        .unwrap();
        assert_eq!(restored.gap_at, Some(200));
        assert_eq!(restored.ledger.usage(&owner, 200).unwrap(), 1);
        assert_eq!(
            restored.ledger.usage(&owner, 100 + WINDOW_SECONDS).unwrap(),
            1
        );
        assert_eq!(
            restored.ledger.usage(&owner, 200 + WINDOW_SECONDS).unwrap(),
            0
        );
    }
    #[test]
    fn only_outside_window_deliveries_extend_count_and_foreign_restore_is_rejected() {
        let mut db = Db::seeded();
        let owner = db.wabas[WABA_ID].business_id.clone();
        db.windows
            .insert((PHONE_ID.into(), "15551230001".into()), 100);
        observe(
            &mut db,
            &delivery(&Db::seeded(), "inside", "15551230001"),
            100,
        );
        assert_eq!(db.portfolio_usage.ledger.usage(&owner, 100).unwrap(), 0);
        observe(
            &mut db,
            &delivery(&Db::seeded(), "outside", "15551230001"),
            100 + WINDOW_SECONDS,
        );
        assert_eq!(
            db.portfolio_usage
                .ledger
                .usage(&owner, 100 + WINDOW_SECONDS)
                .unwrap(),
            1
        );
        let snapshot = db.portfolio_usage.snapshot();
        assert!(
            Store::restore(
                Some(snapshot.clone()),
                &BTreeMap::new(),
                100 + WINDOW_SECONDS
            )
            .is_err()
        );
        assert!(Store::restore(Some(snapshot), &db.businesses, 99).is_err());
        assert!(
            Store::restore(None, &db.businesses, 100)
                .unwrap()
                .started_at
                .is_none()
        );
    }
    #[test]
    fn capacity_and_clock_gaps_are_explicit_and_do_not_reject_deliveries() {
        let mut store = Store::default();
        for index in 0..=palomar_domain::messaging_limits::MAX_PORTFOLIOS {
            store.record(
                Observation {
                    portfolio: &format!("owner-{index}"),
                    message_id: "m",
                    recipient: "15551230001",
                    status: MessageStatus::Delivered,
                    delivered_at: 100,
                    outside_service_window: true,
                },
                100,
            );
        }
        assert_eq!(store.gap_at, Some(100));
        store.record(
            Observation {
                portfolio: "owner-0",
                message_id: "rewound",
                recipient: "15551230002",
                status: MessageStatus::Delivered,
                delivered_at: 99,
                outside_service_window: true,
            },
            99,
        );
        assert_eq!(store.gap_at, Some(100));
    }
    #[test]
    fn preview_preserves_receipts_and_differentiates_exhausted_existing_and_exempt() {
        use palomar_domain::messaging_limits::Admission;
        let mut db = Db::seeded();
        let business = db.wabas[WABA_ID].business_id.clone();
        for n in 0..250 {
            let recipient = format!("1555{n:07}");
            let message = delivery(&db, &format!("delivery-{n}"), &recipient);
            observe(&mut db, &message, 100);
        }
        let before = serde_json::to_value(db.portfolio_usage.snapshot()).unwrap();
        let check = |recipient, outside, now| {
            db.portfolio_usage
                .preview(&business, recipient, Allowance::Default250, outside, now)
                .unwrap()
                .admission
        };
        assert_eq!(check("15559999999", true, 100), Admission::Exhausted);
        assert_eq!(
            check("15550000000", true, 100),
            Admission::ExistingRecipient
        );
        assert_eq!(check("15559999999", false, 100), Admission::Exempt);
        assert_eq!(
            check("15559999999", true, 100 + WINDOW_SECONDS),
            Admission::Available
        );
        assert_eq!(
            serde_json::to_value(db.portfolio_usage.snapshot()).unwrap(),
            before
        );
        assert!(
            db.portfolio_usage
                .preview(&business, "15559999999", Allowance::Default250, true, 99)
                .is_err()
        );
    }
}
