//! Bounded retained observations, never Meta analytics or reconstructed history.
use std::{collections::BTreeMap, sync::atomic::Ordering};

use crate::state::AppState;
use axum::{
    Json,
    extract::{RawQuery, State},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Epoch {
    process_started_at: u64,
    state_started_at: u64,
    state_boundary: &'static str,
}
impl Epoch {
    pub fn new(now: u64) -> Self {
        Self {
            process_started_at: now,
            state_started_at: now,
            state_boundary: "startup",
        }
    }
    pub fn replace(&mut self, now: u64, reason: &'static str) {
        self.state_started_at = now;
        self.state_boundary = reason;
    }
}
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Filter {
    since: Option<u64>,
    until: Option<u64>,
    waba_id: Option<String>,
}
impl Filter {
    fn owner(&self, owner: Option<&str>) -> bool {
        self.waba_id
            .as_deref()
            .is_none_or(|wanted| Some(wanted) == owner)
    }
    fn time(&self, timestamp: u64) -> bool {
        self.since.is_none_or(|since| timestamp >= since)
            && self.until.is_none_or(|until| timestamp <= until)
    }
}
#[derive(Debug, Default, Serialize)]
struct Counts {
    requests_by_http_status: BTreeMap<u16, u64>,
    status_observations: BTreeMap<&'static str, u64>,
    recovery_observations: u64,
    callback_attempts_by_http_status: BTreeMap<u16, u64>,
    callback_transport_errors: u64,
    callback_attempts_without_outcome: u64,
}
#[derive(Debug, Serialize)]
struct Owner {
    waba_id: Option<String>,
    #[serde(flatten)]
    counts: Counts,
}
#[derive(Debug, Default, Serialize)]
struct Coverage {
    complete_history: bool,
    message_evictions: &'static str,
    webhook_evictions: &'static str,
    request_capacity: usize,
    message_capacity: usize,
    webhook_capacity: usize,
    retained_requests: usize,
    instance_request_evictions_since_startup: u64,
    retained_messages: usize,
    retained_webhooks: usize,
    messages_without_journal: usize,
    messages_with_partial_journal: usize,
    callback_attempts_evicted_from_retained_captures: u64,
    observations_with_invalid_timestamp: u64,
}
#[derive(Debug, Serialize)]
pub(crate) struct Report {
    scope: &'static str,
    observed_at: u64,
    observation: Epoch,
    coverage: Coverage,
    owners: Vec<Owner>,
}

pub(crate) async fn summary(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
) -> Result<Json<Report>, axum::http::StatusCode> {
    let filter: Filter = serde_urlencoded::from_str(query.as_deref().unwrap_or_default())
        .map_err(|_| axum::http::StatusCode::BAD_REQUEST)?;
    if filter
        .since
        .zip(filter.until)
        .is_some_and(|(since, until)| since > until)
    {
        return Err(axum::http::StatusCode::BAD_REQUEST);
    }
    Ok(Json(summarize(&state, &filter)))
}

fn summarize(state: &AppState, filter: &Filter) -> Report {
    state.locked(|db, _events| {
        // Same publisher lock as request recording, reset and restore: one consistent view.
        let requests = state.requests();
        let mut coverage = Coverage {
            message_evictions: "unknown",
            webhook_evictions: "unknown",
            request_capacity: crate::state::REQUEST_LOG_CAPACITY,
            message_capacity: crate::engine::MESSAGE_CAPACITY,
            webhook_capacity: crate::webhook::WEBHOOK_CAPACITY,
            retained_requests: requests
                .iter()
                .filter(|r| filter.owner(r.waba_id.as_deref()))
                .count(),
            instance_request_evictions_since_startup: state
                .inner
                .request_evictions
                .load(Ordering::Relaxed),
            retained_messages: db
                .messages
                .iter()
                .filter(|m| filter.owner(Some(&m.waba_id)))
                .count(),
            retained_webhooks: db
                .webhooks
                .iter()
                .filter(|w| filter.owner(Some(&w.waba_id)))
                .count(),
            ..Coverage::default()
        };
        let mut owners: BTreeMap<Option<String>, Counts> = BTreeMap::new();
        for request in requests {
            if !filter.owner(request.waba_id.as_deref()) {
                continue;
            }
            let Ok(timestamp) = request.timestamp.parse() else {
                coverage.observations_with_invalid_timestamp += 1;
                continue;
            };
            if filter.time(timestamp) {
                *owners
                    .entry(request.waba_id)
                    .or_default()
                    .requests_by_http_status
                    .entry(request.status)
                    .or_default() += 1;
            }
        }
        record_journals(db, filter, &mut coverage, &mut owners);
        record_attempts(db, filter, &mut coverage, &mut owners);
        Report {
            scope: "local_retained_observations",
            observed_at: state.now(),
            observation: state.inner.traffic_epoch.lock().clone(),
            coverage,
            owners: owners
                .into_iter()
                .map(|(waba_id, counts)| Owner { waba_id, counts })
                .collect(),
        }
    })
}

fn record_journals(
    db: &crate::model::Db,
    filter: &Filter,
    coverage: &mut Coverage,
    owners: &mut BTreeMap<Option<String>, Counts>,
) {
    for message in &db.messages {
        if !filter.owner(Some(&message.waba_id)) {
            continue;
        }
        let Some(journal) = &message.status_journal else {
            coverage.messages_without_journal += 1;
            continue;
        };
        if !journal.is_complete() {
            coverage.messages_with_partial_journal += 1;
        }
        for entry in journal
            .entries()
            .iter()
            .filter(|entry| filter.time(entry.timestamp))
        {
            use crate::model::MessageStatus;
            let status = match entry.status {
                MessageStatus::Accepted => "accepted",
                MessageStatus::Sent => "sent",
                MessageStatus::Delivered => "delivered",
                MessageStatus::Read => "read",
                MessageStatus::Played => "played",
                MessageStatus::Failed => "failed",
            };
            let counts = owners.entry(Some(message.waba_id.clone())).or_default();
            *counts.status_observations.entry(status).or_default() += 1;
            if entry.origin == palomar_domain::messages::history::Origin::Recovery {
                counts.recovery_observations += 1;
            }
        }
    }
}
fn record_attempts(
    db: &crate::model::Db,
    filter: &Filter,
    coverage: &mut Coverage,
    owners: &mut BTreeMap<Option<String>, Counts>,
) {
    for hook in &db.webhooks {
        if !filter.owner(Some(&hook.waba_id)) {
            continue;
        }
        coverage.callback_attempts_evicted_from_retained_captures += hook
            .total_attempts
            .saturating_sub(hook.attempts.len() as u64);
        for attempt in &hook.attempts {
            let Ok(timestamp) = attempt.timestamp.parse() else {
                coverage.observations_with_invalid_timestamp += 1;
                continue;
            };
            if !filter.time(timestamp) {
                continue;
            }
            let counts = owners.entry(Some(hook.waba_id.clone())).or_default();
            if let Some(status) = attempt.status_code {
                *counts
                    .callback_attempts_by_http_status
                    .entry(status)
                    .or_default() += 1;
            } else if attempt.error.is_some() {
                counts.callback_transport_errors += 1;
            } else {
                counts.callback_attempts_without_outcome += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clock::Clock, config::Config, state::RequestLog};
    use clap::{CommandFactory, FromArgMatches};
    use serde_json::{Value, json};
    use std::sync::Arc;
    #[derive(Debug)]
    struct Fixed;
    impl Clock for Fixed {
        fn now_seconds(&self) -> u64 {
            100
        }
    }
    fn state() -> AppState {
        let args = Config::command()
            .mut_args(|a| a.env(None::<&str>))
            .get_matches_from(["palomar"]);
        AppState::with_clock(Config::from_arg_matches(&args).unwrap(), Arc::new(Fixed))
    }
    fn request(state: &AppState, owner: Option<&str>, time: u64, status: u16) {
        state.log(RequestLog {
            id: state.request_id().0,
            method: "GET".into(),
            timestamp: time.to_string(),
            edge: None,
            route: "/redacted".into(),
            status,
            waba_id: owner.map(str::to_owned),
            error: None,
            fault: None,
        });
    }
    fn report(state: &AppState, filter: &Filter) -> Value {
        serde_json::to_value(summarize(state, filter)).unwrap()
    }
    #[tokio::test]
    async fn request_windows_are_bounded_and_owner_scoped() {
        let state = state();
        for _ in 0..260 {
            request(&state, Some("a"), 90, 200);
        }
        request(&state, Some("b"), 100, 403);
        request(&state, None, 101, 404);
        let all = report(&state, &Filter::default());
        assert_eq!(
            all["coverage"]["instance_request_evictions_since_startup"],
            6
        );
        let filtered = report(
            &state,
            &Filter {
                since: Some(100),
                until: Some(100),
                waba_id: Some("b".into()),
            },
        );
        assert_eq!(filtered["owners"].as_array().unwrap().len(), 1);
        assert_eq!(
            filtered["owners"][0]["requests_by_http_status"],
            json!({"403":1})
        );
        assert_eq!(filtered["coverage"]["retained_requests"], 1);
        assert_eq!(all["coverage"]["complete_history"], false);
    }
    #[tokio::test]
    async fn callback_replays_count_attempts_once_and_report_evicted_attempts() {
        let state = state();
        state.mutate(|db, _| {
            let mut hook = crate::webhook::Webhook::capture(
                "hook".into(),
                "90".into(),
                "a",
                &json!({}),
                "secret",
            )
            .unwrap();
            hook.total_attempts = 20;
            hook.attempts = (5..=20)
                .map(|number| crate::webhook::Attempt {
                    endpoint: "https://private.invalid/?token=secret".into(),
                    number,
                    timestamp: "100".into(),
                    duration_ms: 0,
                    scenario_copy: Some(0),
                    status_code: Some(200),
                    error: None,
                })
                .collect();
            db.webhooks.push_back(hook);
        });
        for _ in 0..2 {
            let value = report(&state, &Filter::default());
            assert_eq!(
                value["owners"][0]["callback_attempts_by_http_status"]["200"],
                16
            );
            assert_eq!(
                value["coverage"]["callback_attempts_evicted_from_retained_captures"],
                4
            );
            assert!(!value.to_string().contains("secret"));
            assert!(!value.to_string().contains("private.invalid"));
        }
        state.reset();
        let value = report(&state, &Filter::default());
        assert!(value["owners"].as_array().unwrap().is_empty());
        assert_eq!(value["observation"]["state_boundary"], "reset");
    }
    #[tokio::test]
    async fn journals_are_observations_not_current_status_or_capture_counts() {
        use axum::{body::Body, http::Request};
        use tower::ServiceExt;
        let state = state();
        let app = crate::router(state.clone());
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/_palomar/sessions/15551230001/messages")
                    .header("host", "localhost:4590")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"type":"text","text":{"body":"hello"}}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let value = report(&state, &Filter::default());
        assert_eq!(
            value["owners"]
                .as_array()
                .unwrap()
                .iter()
                .map(|o| o["status_observations"]["delivered"].as_u64().unwrap_or(0))
                .sum::<u64>(),
            1
        );
        state.mutate(|db, _| {
            let message = db.messages.front_mut().unwrap();
            message.status_journal = Some(
                palomar_domain::messages::history::Journal::observed(
                    palomar_domain::messages::history::Entry {
                        status: message.status,
                        timestamp: 100,
                        origin: palomar_domain::messages::history::Origin::Transition,
                        error_code: None,
                    },
                )
                .unwrap(),
            );
        });
        assert_eq!(
            report(&state, &Filter::default())["coverage"]["messages_with_partial_journal"],
            1
        );
        state.mutate(|db, _| db.messages.front_mut().unwrap().status_journal = None);
        let value = report(&state, &Filter::default());
        assert_eq!(value["coverage"]["messages_without_journal"], 1);
        assert!(
            value["owners"]
                .as_array()
                .unwrap()
                .iter()
                .all(|o| o["status_observations"] == json!({}))
        );
        state.shutdown();
        state.wait_for_shutdown().await;
    }
    #[tokio::test]
    async fn restore_declares_boundary_and_keeps_process_request_observations() {
        let state = state();
        request(&state, Some("a"), 90, 200);
        let path =
            std::env::temp_dir().join(format!("palomar-traffic-{}.json", std::process::id()));
        state.save_checkpoint(&path).unwrap();
        state.restore_checkpoint(&path).unwrap();
        let value = report(&state, &Filter::default());
        assert_eq!(value["observation"]["state_boundary"], "restore");
        assert_eq!(value["owners"][0]["requests_by_http_status"]["200"], 1);
        assert_eq!(value["coverage"]["complete_history"], false);
        std::fs::remove_file(path).unwrap();
    }
    #[tokio::test]
    async fn traffic_route_validates_filters_and_does_not_include_its_own_request() {
        use axum::{body::Body, http::Request};
        use http_body_util::BodyExt;
        use tower::ServiceExt;
        let app = crate::router(state());
        for query in ["since=no", "since=101&until=100", "unknown=1"] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/_palomar/traffic?{query}"))
                        .header("host", "localhost:4590")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), 400);
        }
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/_palomar/traffic?since=100&until=100")
                    .header("host", "localhost:4590")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let value: Value =
            serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(value["coverage"]["retained_requests"], 3);
        assert_eq!(value["owners"][0]["requests_by_http_status"]["400"], 3);
    }
}
