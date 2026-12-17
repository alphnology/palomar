//! Read-only explanations of retained local evidence; never probes callbacks.

use axum::{Json, extract::State};
use serde::Serialize;

use crate::{
    model::{Db, Direction, MessageStatus},
    state::AppState,
    transport::TransportError,
    webhook::{CaptureStatus, WEBHOOK_CAPACITY, Webhook},
};

const MAX_FINDINGS: usize = 256;

#[derive(Debug, Serialize)]
pub(crate) struct Report {
    observed_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    callback_scenario: Option<crate::scenarios::View>,
    callback_reachability: &'static str,
    coverage: Coverage,
    findings: Vec<Finding>,
    omitted_findings: usize,
}

#[derive(Debug, Serialize)]
struct Coverage {
    retained_messages: usize,
    message_capacity: usize,
    retained_webhooks: usize,
    webhook_capacity: usize,
    complete_history: bool,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Serialize)]
struct Finding {
    code: &'static str,
    severity: Severity,
    waba_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    phone_number_id: Option<String>,
    count: usize,
    detail: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    latest_capture_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    latest_http_status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    latest_transport_error: Option<TransportError>,
}

impl Report {
    fn add(
        &mut self,
        code: &'static str,
        severity: Severity,
        waba: &str,
        phone: Option<&str>,
        detail: &'static str,
        capture: Option<&Webhook>,
    ) {
        let slot = self.findings.iter().position(|finding| {
            finding.code == code
                && finding.waba_id == waba
                && finding.phone_number_id.as_deref() == phone
        });
        let index = if let Some(index) = slot {
            self.findings[index].count += 1;
            index
        } else {
            if self.findings.len() == MAX_FINDINGS {
                self.omitted_findings += 1;
                return;
            }
            self.findings.push(Finding {
                code,
                severity,
                waba_id: waba.into(),
                phone_number_id: phone.map(str::to_owned),
                count: 1,
                detail,
                latest_capture_id: None,
                latest_http_status: None,
                latest_transport_error: None,
            });
            self.findings.len() - 1
        };
        if let Some(capture) = capture {
            let finding = &mut self.findings[index];
            finding.latest_capture_id = Some(capture.id.clone());
            finding.latest_http_status = capture
                .attempts
                .last()
                .and_then(|attempt| attempt.status_code);
            finding.latest_transport_error =
                capture.attempts.last().and_then(|attempt| attempt.error);
        }
    }
}

fn inspect(db: &Db, observed_at: u64) -> Report {
    let mut report = Report {
        observed_at,
        callback_scenario: None,
        callback_reachability: "unknown",
        coverage: Coverage {
            retained_messages: db.messages.len(),
            message_capacity: crate::engine::MESSAGE_CAPACITY,
            retained_webhooks: db.webhooks.len(),
            webhook_capacity: WEBHOOK_CAPACITY,
            complete_history: false,
        },
        findings: Vec::new(),
        omitted_findings: 0,
    };
    for waba in db.wabas.keys() {
        if !db.subscriptions.subscribed(waba) {
            report.add(
                "waba_not_subscribed",
                Severity::Warning,
                waba,
                None,
                "Subscribe the app to this WABA before expecting ordinary callbacks.",
                None,
            );
        }
    }
    for phone in db.phone_numbers.values() {
        let configured = db.subscriptions.phones.contains_key(&phone.id)
            || db
                .subscriptions
                .binding(&phone.waba_id)
                .is_some_and(|binding| binding.callback.is_some())
            || db.subscriptions.app.is_some();
        if !configured {
            report.add(
                "callback_not_configured",
                Severity::Info,
                &phone.waba_id,
                Some(&phone.id),
                "No phone, WABA or app callback is configured; captures remain local.",
                None,
            );
        } else if !db.subscriptions.fields.contains("messages") {
            report.add(
                "messages_field_not_subscribed",
                Severity::Warning,
                &phone.waba_id,
                Some(&phone.id),
                "Subscribe the app to the messages field to receive ordinary message callbacks.",
                None,
            );
        }
    }
    for message in &db.messages {
        if message.direction == Direction::Outbound
            && message.status == MessageStatus::Sent
            && db
                .sessions
                .get(&message.wa_id)
                .is_some_and(|session| !session.online)
        {
            report.add(
                "delivery_waiting_for_offline_user",
                Severity::Info,
                &message.waba_id,
                Some(&message.phone_number_id),
                "Retained sent messages await this simulated user's return online.",
                None,
            );
        }
    }
    inspect_captures(&mut report, db);
    report
}

fn inspect_captures(report: &mut Report, db: &Db) {
    // Only immutable IDs and typed outcomes leave this function, never raw bodies,
    // callback paths/queries, credentials, verification responses or PINs.
    for capture in &db.webhooks {
        let (code, severity, detail) = match capture.status {
            CaptureStatus::NoEndpoint => (
                "capture_without_endpoint",
                Severity::Info,
                "This retained capture had no callback at its last delivery preparation.",
            ),
            CaptureStatus::NotSubscribed => (
                "capture_not_subscribed",
                Severity::Warning,
                "This retained capture lacked a WABA or app-field subscription at its last delivery preparation.",
            ),
            CaptureStatus::Dropped => (
                "callback_scenario_dropped",
                Severity::Info,
                "A local scenario suppressed this callback without rejecting its message.",
            ),
            CaptureStatus::Failed => (
                "callback_delivery_failed",
                Severity::Error,
                "The retained delivery run failed; inspect its typed last outcome and retry configuration.",
            ),
            CaptureStatus::QueueFull => (
                "callback_queue_full",
                Severity::Warning,
                "The delivery queue had no capacity for this retained capture; retry after capacity is available.",
            ),
            CaptureStatus::Retrying => (
                "callback_retry_pending",
                Severity::Info,
                "A retained callback delivery is retrying; this is not proof of current endpoint health.",
            ),
            CaptureStatus::Pending | CaptureStatus::Sending | CaptureStatus::Delivered => continue,
        };
        let phone = db
            .phone_numbers
            .get(&capture.phone)
            .filter(|phone| phone.waba_id == capture.waba_id)
            .map(|phone| phone.id.as_str());
        report.add(
            code,
            severity,
            &capture.waba_id,
            phone,
            detail,
            Some(capture),
        );
    }
}

pub(crate) async fn probe(State(state): State<AppState>) -> Json<Report> {
    let mut report = inspect(&state.inner.db.read(), state.now());
    report.callback_scenario = Some(state.inner.scenarios.view());
    Json(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Config,
        transport::{TransportFuture, TransportRequest, WebhookTransport},
    };
    use axum::{body::Body, http::Request};
    use clap::{CommandFactory, FromArgMatches};
    use http_body_util::BodyExt;
    use std::{
        collections::BTreeMap,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    fn capture(status: CaptureStatus, id: usize) -> Webhook {
        Webhook {
            waba_id: crate::model::WABA_ID.into(),
            id: format!("capture-{id}"),
            timestamp: "1".into(),
            status,
            headers: BTreeMap::from([("secret".into(), "private-token".into())]),
            body: "private-body".into(),
            endpoint: Some("https://example.com/private-path?token=private-query".into()),
            attempts: vec![crate::webhook::Attempt {
                endpoint: "private-attempt".into(),
                number: 1,
                timestamp: "1".into(),
                scenario_copy: None,
                duration_ms: 2,
                status_code: Some(503),
                error: Some(TransportError::Timeout),
            }],
            scenario: None,
            total_attempts: 1,
            test: None,
            missing_subscription: None,
            destination: None,
            phone: crate::model::PHONE_ID.into(),
            field: crate::webhook::WebhookField::Messages,
        }
    }

    #[test]
    fn findings_distinguish_evidence_and_redact_callback_and_payload_secrets() {
        let mut db = Db::seeded();
        for (i, status) in [
            CaptureStatus::NoEndpoint,
            CaptureStatus::NotSubscribed,
            CaptureStatus::Failed,
            CaptureStatus::QueueFull,
            CaptureStatus::Retrying,
            CaptureStatus::Delivered,
        ]
        .into_iter()
        .enumerate()
        {
            db.webhooks.push_back(capture(status, i));
        }
        db.webhooks.push_back(capture(CaptureStatus::Failed, 10));
        let report = inspect(&db, 42);
        let failed = report
            .findings
            .iter()
            .find(|f| f.code == "callback_delivery_failed")
            .unwrap();
        assert_eq!(failed.count, 2);
        assert_eq!(failed.latest_capture_id.as_deref(), Some("capture-10"));
        assert_eq!(failed.latest_http_status, Some(503));
        assert_eq!(report.callback_reachability, "unknown");
        let json = serde_json::to_string(&report).unwrap();
        assert!(!json.contains("private-"));
        assert!(!json.contains("example.com"));
        assert!(!json.contains("capture-5"));
        for code in [
            "capture_without_endpoint",
            "capture_not_subscribed",
            "callback_queue_full",
            "callback_retry_pending",
        ] {
            assert!(json.contains(code));
        }
        assert!(!report.coverage.complete_history);
    }

    #[test]
    fn configuration_findings_respect_phone_override_and_owner_scope() {
        let mut db = Db::seeded();
        db.subscriptions.phones.insert(
            crate::model::PHONE_ID.into(),
            crate::subscriptions::Endpoint::parse("http://localhost:9/private").unwrap(),
        );
        let report = inspect(&db, 1);
        assert!(
            !report
                .findings
                .iter()
                .any(|f| f.code == "callback_not_configured")
        );
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.code == "messages_field_not_subscribed")
        );
        db.subscriptions.fields.insert("messages".into());
        db.subscriptions
            .binding_mut(crate::model::WABA_ID)
            .subscribed = true;
        assert!(inspect(&db, 2).findings.is_empty());
        db.webhooks.push_back(capture(CaptureStatus::Failed, 1));
        db.webhooks.back_mut().unwrap().waba_id = "another-owner".into();
        let report = inspect(&db, 2);
        assert_eq!(report.findings[0].waba_id, "another-owner");
        assert!(report.findings[0].phone_number_id.is_none());
    }

    #[test]
    fn response_size_is_bounded_and_reports_omissions() {
        let db = Db::seeded();
        let mut report = inspect(&db, 1);
        for _ in 0..MAX_FINDINGS + 5 {
            let owner = format!("waba-{}", report.findings.len() + report.omitted_findings);
            report.add("observed", Severity::Info, &owner, None, "bounded", None);
        }
        assert_eq!(report.findings.len(), MAX_FINDINGS);
        assert!(report.omitted_findings >= 5);
    }

    #[derive(Debug, Default)]
    struct NeverCalled(AtomicUsize);
    impl WebhookTransport for NeverCalled {
        fn execute(&self, _: TransportRequest) -> TransportFuture {
            self.0.fetch_add(1, Ordering::Relaxed);
            Box::pin(async { Err(TransportError::Network) })
        }
    }

    #[tokio::test]
    async fn http_probe_never_sends_network_requests_or_mutates_domain_state() {
        use tower::ServiceExt;
        let matches = Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from(["palomar"]);
        let transport = Arc::new(NeverCalled::default());
        let state = AppState::with_services(
            Config::from_arg_matches(&matches).unwrap(),
            Arc::new(crate::clock::WallClock),
            transport.clone(),
        );
        let before = serde_json::to_value(&*state.inner.db.read()).unwrap();
        let response = crate::router(state.clone())
            .oneshot(
                Request::builder()
                    .uri("/_palomar/diagnostics")
                    .header("host", "localhost:4590")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let value: serde_json::Value =
            serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(value["callback_reachability"], "unknown");
        assert_eq!(
            before,
            serde_json::to_value(&*state.inner.db.read()).unwrap()
        );
        assert_eq!(transport.0.load(Ordering::Relaxed), 0);
        state.shutdown();
        state.wait_for_shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn offline_wait_is_observed_without_reporting_an_endpoint_failure() {
        use tower::ServiceExt;
        let matches = Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from(["palomar"]);
        let state = AppState::new(Config::from_arg_matches(&matches).unwrap()).unwrap();
        state
            .inner
            .db
            .write()
            .sessions
            .get_mut("15551230001")
            .unwrap()
            .online = false;
        let response = crate::router(state.clone()).oneshot(Request::builder().method("POST")
            .uri("/v26.0/1000000000000201/messages").header("host", "localhost:4590")
            .header("authorization", "Bearer EMULATOR_TOKEN").header("content-type", "application/json")
            .body(Body::from(r#"{"messaging_product":"whatsapp","to":"15551230001","type":"text","text":{"body":"offline"}}"#)).unwrap()).await.unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        tokio::time::advance(std::time::Duration::from_millis(300)).await;
        tokio::task::yield_now().await;
        let report = inspect(&state.inner.db.read(), 1);
        let waiting = report
            .findings
            .iter()
            .find(|finding| finding.code == "delivery_waiting_for_offline_user")
            .unwrap();
        assert_eq!(waiting.count, 1);
        assert_eq!(
            waiting.phone_number_id.as_deref(),
            Some(crate::model::PHONE_ID)
        );
        assert!(
            !report
                .findings
                .iter()
                .any(|finding| finding.code == "callback_delivery_failed")
        );
        state.shutdown();
        state.wait_for_shutdown().await;
    }
}
