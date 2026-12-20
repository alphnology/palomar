//! Bounded account-local delivery observations, independent of eligibility and native pricing.
use crate::{
    model::{Db, Message, MessageType},
    state::AppState,
};
use axum::{Json, extract::State};
use palomar_domain::pricing::{Month, calendar};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_PHONES: usize = 1024;
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Store {
    phones: BTreeMap<String, Entry>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    timezone_id: String,
    month: Month,
    count: u64,
    coverage_started_at: u64,
    last_at: u64,
    gap: bool,
}
impl Store {
    pub fn valid(&self, db: &Db, now: u64) -> bool {
        self.phones.len() <= MAX_PHONES
            && self.phones.iter().all(|(id, entry)| {
                db.phone_numbers.contains_key(id)
                    && entry.coverage_started_at <= now
                    && entry.last_at <= now
                    && calendar::month(Some(&entry.timezone_id), entry.last_at) == Ok(entry.month)
                    && entry.count > 0
            })
    }
    pub fn restored(&mut self, now: u64) {
        // A saved snapshot does not prove what was delivered after its capture.
        for entry in self.phones.values_mut() {
            entry.coverage_started_at = now;
            entry.gap = true;
        }
    }
    fn record(&mut self, phone: &str, timezone_id: Option<&str>, now: u64) {
        let Ok(month) = calendar::month(timezone_id, now) else {
            // Unknown intervals cannot become a complete month after a timezone is later supplied.
            self.phones.remove(phone);
            return;
        };
        let Some(timezone_id) = timezone_id else {
            return;
        };
        if !self.phones.contains_key(phone) && self.phones.len() >= MAX_PHONES {
            return;
        }
        let entry = self.phones.entry(phone.into()).or_insert_with(|| Entry {
            timezone_id: timezone_id.into(),
            month,
            count: 0,
            coverage_started_at: now,
            last_at: now,
            gap: false,
        });
        if entry.timezone_id != timezone_id {
            *entry = Entry {
                timezone_id: timezone_id.into(),
                month,
                count: 0,
                coverage_started_at: now,
                last_at: now,
                gap: false,
            };
        }
        if now < entry.last_at || month < entry.month {
            entry.gap = true;
            return;
        }
        if month > entry.month {
            entry.month = month;
            entry.count = 0;
            entry.gap = false;
        }
        if let Some(count) = entry.count.checked_add(1) {
            entry.count = count;
        } else {
            entry.gap = true;
        }
        entry.last_at = now;
    }
}
pub(crate) fn observe(db: &mut Db, message: &Message, now: u64) {
    if message.direction != crate::model::Direction::Outbound
        || message.status != crate::model::MessageStatus::Delivered
        || message.content.kind() == MessageType::Template
    {
        return;
    }
    let timezone_id = db
        .wabas
        .get(&message.waba_id)
        .and_then(|waba| waba.timezone_id.as_deref());
    db.service_usage
        .record(&message.phone_number_id, timezone_id, now);
}
#[derive(Serialize)]
struct Usage {
    phone_number_id: String,
    timezone_id: Option<String>,
    month: Option<Month>,
    observed_non_template_deliveries: Option<u64>,
    complete_local_month: bool,
}
#[derive(Serialize)]
pub(crate) struct Report {
    scope: &'static str,
    observed_at: u64,
    phones: Vec<Usage>,
}
pub(crate) async fn summary(State(state): State<AppState>) -> Json<Report> {
    Json(report(&state))
}
fn report(state: &AppState) -> Report {
    state.locked(|db, _| {
        let now = state.now();
        let phones = db
            .phone_numbers
            .values()
            .map(|phone| {
                let timezone_id = db
                    .wabas
                    .get(&phone.waba_id)
                    .and_then(|waba| waba.timezone_id.clone());
                let month = calendar::month(timezone_id.as_deref(), now).ok();
                let entry = db.service_usage.phones.get(&phone.id).filter(|entry| {
                    Some(entry.timezone_id.as_str()) == timezone_id.as_deref()
                        && now >= entry.last_at
                        && month.is_some_and(|month| month >= entry.month)
                });
                let count = entry.map(|entry| {
                    if Some(entry.month) == month {
                        entry.count
                    } else {
                        0
                    }
                });
                let complete = entry.is_some_and(|entry| {
                    !entry.gap
                        && month.is_some_and(|month| {
                            calendar::month(Some(&entry.timezone_id), entry.coverage_started_at)
                                .is_ok_and(|start| start < month)
                        })
                });
                Usage {
                    phone_number_id: phone.id.clone(),
                    timezone_id,
                    month,
                    observed_non_template_deliveries: count,
                    complete_local_month: complete,
                }
            })
            .collect();
        Report {
            scope: "local_non_template_delivery_observations",
            observed_at: now,
            phones,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::Timestamp;
    #[test]
    fn counts_survive_json_and_reset_at_account_local_midnight_without_claiming_eligibility() {
        let mut store = Store::default();
        // Oct 1 2026 at 06:59:59Z and 07:00:00Z are Sep/Oct in Los Angeles.
        let at = |iso: &str| u64::try_from(iso.parse::<Timestamp>().unwrap().as_second()).unwrap();
        let before = at("2026-10-01T06:59:59Z");
        store.record("phone", Some("1"), before);
        store.record("phone", Some("1"), before);
        assert_eq!(store.phones["phone"].count, 2);
        let bytes = serde_json::to_vec(&store).unwrap();
        let mut restored: Store = serde_json::from_slice(&bytes).unwrap();
        restored.record("phone", Some("1"), before + 1);
        assert_eq!(restored.phones["phone"].count, 1);
        assert_eq!(
            restored.phones["phone"].month,
            Month::new(2026, 10).unwrap()
        );
        restored.record("phone", Some("1"), before);
        assert!(restored.phones["phone"].gap);
        assert_eq!(restored.phones["phone"].count, 1);
        restored.record("phone", None, before + 2);
        assert!(restored.phones.is_empty());
        assert!(serde_json::from_str::<Month>(r#"{"year":2026,"month":13}"#).is_err());
    }
    #[test]
    fn phone_and_timezone_changes_do_not_share_counters_or_guess_unknown_periods() {
        let mut store = Store::default();
        store.record("a", Some("474"), 100);
        store.record("b", Some("474"), 100);
        store.record("b", Some("474"), 101);
        assert_eq!(store.phones["a"].count, 1);
        assert_eq!(store.phones["b"].count, 2);
        store.record("b", Some("1"), 102);
        assert_eq!(store.phones["b"].count, 1);
        assert_eq!(store.phones["b"].coverage_started_at, 102);
        store.record("a", Some("0"), 103);
        assert!(!store.phones.contains_key("a"));
        store.record("b", None, 104);
        assert!(store.phones.is_empty());
    }
    #[tokio::test]
    async fn stale_restore_retains_counts_but_restarts_coverage_until_the_next_month() {
        use crate::{
            clock::Clock,
            config::Config,
            model::{PHONE_ID, WABA_ID},
        };
        use clap::{CommandFactory, FromArgMatches};
        use std::sync::{
            Arc,
            atomic::{AtomicU64, Ordering},
        };
        #[derive(Debug)]
        struct TestClock(AtomicU64);
        impl Clock for TestClock {
            fn now_seconds(&self) -> u64 {
                self.0.load(Ordering::Relaxed)
            }
        }
        let at = |iso: &str| u64::try_from(iso.parse::<Timestamp>().unwrap().as_second()).unwrap();
        let september = at("2026-09-30T23:00:00Z");
        let october = at("2026-10-15T00:00:00Z");
        let clock = Arc::new(TestClock(AtomicU64::new(september)));
        let args = Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from(["palomar"]);
        let state = AppState::with_clock(Config::from_arg_matches(&args).unwrap(), clock.clone());
        state.mutate(|db, _| {
            db.wabas.get_mut(WABA_ID).unwrap().timezone_id = Some("474".into());
            db.service_usage.record(PHONE_ID, Some("474"), september);
        });
        clock.0.store(october, Ordering::Relaxed);
        let before = serde_json::to_value(report(&state)).unwrap();
        assert_eq!(before["phones"][0]["complete_local_month"], true);
        state.mutate(|db, _| db.service_usage.restored(october));
        let restored = serde_json::to_value(report(&state)).unwrap();
        assert_eq!(restored["phones"][0]["complete_local_month"], false);
        assert_eq!(restored["phones"][0]["observed_non_template_deliveries"], 0);
        state.mutate(|db, _| {
            assert!(db.service_usage.valid(db, october));
            db.service_usage.record(PHONE_ID, Some("474"), october);
        });
        assert_eq!(
            serde_json::to_value(report(&state)).unwrap()["phones"][0]["complete_local_month"],
            false
        );
        clock.0.store(at("2026-11-01T00:00:00Z"), Ordering::Relaxed);
        assert_eq!(
            serde_json::to_value(report(&state)).unwrap()["phones"][0]["complete_local_month"],
            true
        );
    }
}
