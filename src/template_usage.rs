//! Bounded retained-journal summaries; never reconstructed Meta analytics or billing.
use crate::{
    engine::EngineError,
    errors::GraphError,
    model::{Db, Direction, MessageContent, MessageStatus},
    params::Params,
    state::{AppState, RequestId},
    templates::Category,
};
use axum::{
    Extension, Json,
    extract::{Request, State},
};
use palomar_domain::messages::history::Origin;
use serde::Serialize;
use std::collections::BTreeMap;

const MAX_SPAN: u64 = 31 * 24 * 60 * 60;
const MAX_ROWS: usize = 128;
#[derive(Default, Serialize)]
struct Counts {
    sent: u64,
    delivered: u64,
    read: u64,
    failed: u64,
    recovery_observations: u64,
}
#[derive(Serialize)]
struct Row {
    template_id: String,
    name: String,
    language: String,
    category: &'static str,
    #[serde(flatten)]
    counts: Counts,
}
#[derive(Default, Serialize)]
struct Coverage {
    complete_history: bool,
    selected_retained_messages: u64,
    messages_without_journal: u64,
    messages_with_partial_journal: u64,
}
#[derive(Serialize)]
pub(crate) struct Report {
    scope: &'static str,
    observed_at: u64,
    waba_id: String,
    phone_number_id: Option<String>,
    start: u64,
    end: u64,
    coverage: Coverage,
    data: Vec<Row>,
}
struct Query {
    waba: String,
    phone: Option<String>,
    start: u64,
    end: u64,
}
fn query(params: &Params) -> Result<Query, EngineError> {
    if params.entries().any(|(key, _)| {
        !matches!(
            key.as_str(),
            "waba_id" | "phone_number_id" | "start" | "end"
        )
    }) {
        return Err(EngineError::Invalid(
            "Unknown template usage query parameter.",
        ));
    }
    let timestamp = |key| {
        params
            .value(key)
            .and_then(crate::params::unsigned)
            .ok_or(EngineError::Invalid(
                "Template usage requires unsigned start and end timestamps.",
            ))
    };
    let start = timestamp("start")?;
    let end = timestamp("end")?;
    if end
        .checked_sub(start)
        .is_none_or(|span| span == 0 || span > MAX_SPAN)
    {
        return Err(EngineError::Invalid(
            "Template usage range must be nonempty and at most 31 days.",
        ));
    }
    Ok(Query {
        waba: params.required("waba_id")?.into(),
        phone: params.string("phone_number_id")?.map(str::to_owned),
        start,
        end,
    })
}
fn report(db: &Db, query: Query, now: u64) -> Result<Report, EngineError> {
    if !db.wabas.contains_key(&query.waba) {
        return Err(EngineError::Invalid("Unknown usage WABA."));
    }
    if query.phone.as_ref().is_some_and(|id| {
        db.phone_numbers
            .get(id)
            .is_none_or(|phone| phone.waba_id != query.waba)
    }) {
        return Err(EngineError::Invalid("Unknown or foreign usage phone."));
    }
    let mut rows = BTreeMap::new();
    let mut coverage = Coverage::default();
    for message in &db.messages {
        if message.direction != Direction::Outbound
            || message.waba_id != query.waba
            || query
                .phone
                .as_ref()
                .is_some_and(|id| id != &message.phone_number_id)
        {
            continue;
        }
        let MessageContent::Template { template, .. } = &message.content else {
            continue;
        };
        coverage.selected_retained_messages += 1;
        let Some(journal) = &message.status_journal else {
            coverage.messages_without_journal += 1;
            continue;
        };
        if !journal.is_complete() {
            coverage.messages_with_partial_journal += 1;
        }
        let category = match template.category {
            Category::Marketing => "marketing",
            Category::Utility => "utility",
            Category::Authentication => "authentication",
        };
        // Accepted definitions are frozen. Do not reinterpret their historical
        // category or name using an edited/deleted current template.
        let key = (
            template.id.clone(),
            template.name.clone(),
            template.language.clone(),
            category,
        );
        for entry in journal.entries() {
            if entry.timestamp < query.start
                || entry.timestamp >= query.end
                || matches!(
                    entry.status,
                    MessageStatus::Accepted | MessageStatus::Played
                )
            {
                continue;
            }
            if !rows.contains_key(&key) && rows.len() >= MAX_ROWS {
                return Err(EngineError::Capacity(
                    "Template usage row limit reached (128); select one phone or a shorter range.",
                ));
            }
            let counts: &mut Counts = rows.entry(key.clone()).or_default();
            if entry.origin == Origin::Recovery {
                counts.recovery_observations += 1;
                continue;
            }
            match entry.status {
                MessageStatus::Sent => counts.sent += 1,
                MessageStatus::Delivered => counts.delivered += 1,
                MessageStatus::Read => counts.read += 1,
                MessageStatus::Failed => counts.failed += 1,
                _ => {}
            }
        }
    }
    Ok(Report {
        scope: "retained_local_template_status_observations",
        observed_at: now,
        waba_id: query.waba,
        phone_number_id: query.phone,
        start: query.start,
        end: query.end,
        coverage,
        data: rows
            .into_iter()
            .map(|((template_id, name, language, category), counts)| Row {
                template_id,
                name,
                language,
                category,
                counts,
            })
            .collect(),
    })
}
pub(crate) async fn summary(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    request: Request,
) -> Result<Json<Report>, GraphError> {
    let params = Params::parse(request, &trace).await?;
    let result = || {
        let query = query(&params)?;
        let db = state.inner.db.read();
        report(&db, query, state.now()).map(Json)
    };
    result().map_err(|error| GraphError::engine(&trace, error))
}
