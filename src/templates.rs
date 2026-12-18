//! Template mutations and cancellable review jobs publish state and signed decisions atomically.

use crate::{
    engine::EngineError,
    events::EventKind,
    state::AppState,
    template_components::{self, Component, ParameterFormat},
    webhook::{Webhook, WebhookField},
};
use serde_json::json;
use tokio_util::sync::CancellationToken;

pub(crate) const CAPACITY: usize = 128;
pub(crate) use palomar_domain::templates::{Category, Status, Template};
pub(crate) struct Draft {
    pub name: String,
    pub language: String,
    pub category: Category,
    pub parameter_format: ParameterFormat,
    pub components: Vec<Component>,
    pub authentication: Option<palomar_domain::templates::authentication::Authentication>,
    pub message_send_ttl_seconds: Option<i64>,
}
pub(crate) struct Patch {
    pub category: Option<Category>,
    pub parameter_format: Option<ParameterFormat>,
    pub components: Option<Vec<Component>>,
    pub authentication: Option<palomar_domain::templates::authentication::Authentication>,
    pub message_send_ttl_seconds: Option<i64>,
}
impl Patch {
    /// A TTL-only edit changes no content, so it needs no new review.
    const fn is_ttl_only(&self) -> bool {
        self.category.is_none()
            && self.parameter_format.is_none()
            && self.components.is_none()
            && self.authentication.is_none()
    }
}

const TTL_RANGE: &str = "message_send_ttl_seconds must be within the template category's range: utility 30 to 43200 or -1, marketing 43200 to 2592000.";

fn check_ttl(category: Category, ttl: Option<i64>) -> Result<(), EngineError> {
    match ttl {
        Some(seconds) if !palomar_domain::templates::ttl_allowed(category, seconds) => {
            Err(EngineError::Parameter(TTL_RANGE))
        }
        _ => Ok(()),
    }
}

impl AppState {
    pub(crate) fn create_template(
        &self,
        waba: &str,
        draft: Draft,
    ) -> Result<Template, EngineError> {
        let permit = self.review_permit()?;
        let (template, epoch) = self.mutate(|db, events| {
            self.template_running()?;
            if !db.wabas.contains_key(waba) {
                return Err(EngineError::Invalid("Unknown business account."));
            }
            if db.templates.len() >= CAPACITY {
                return Err(EngineError::Capacity(
                    "Template limit reached; delete templates or reset state.",
                ));
            }
            template_components::check_upload(db, &draft.components)?;
            template_components::validate_category(draft.category, &draft.components)?;
            check_ttl(draft.category, draft.message_send_ttl_seconds)?;
            if db.templates.values().any(|item| {
                item.waba_id == waba && item.name == draft.name && item.language == draft.language
            }) {
                return Err(EngineError::TemplateExists);
            }
            // Last: a flow_json button stores a new Flow.
            let id = self.numeric_id()?;
            let components = crate::flows::template_buttons(
                self,
                db,
                events,
                (waba, &draft.name),
                draft.components,
            )?;
            let template = Template {
                waba_id: waba.into(),
                id,
                name: draft.name,
                language: draft.language,
                category: draft.category,
                parameter_format: draft.parameter_format,
                status: Status::Pending,
                components,
                rejected_reason: None,
                previous_status: None,
                authentication: draft.authentication,
                message_send_ttl_seconds: draft.message_send_ttl_seconds,
                revision: 1,
            };
            db.templates.insert(template.id.clone(), template.clone());
            events.publish(EventKind::TemplateChanged(template.clone()));
            Ok((template, self.inner.engine.epoch.lock().clone()))
        })?;
        self.spawn_review(&template, permit, epoch);
        Ok(template)
    }

    pub(crate) fn edit_template(&self, id: &str, patch: Patch) -> Result<(), EngineError> {
        if patch.is_ttl_only() {
            return self.mutate(|db, events| {
                self.template_running()?;
                let template = db
                    .templates
                    .get_mut(id)
                    .ok_or(EngineError::Invalid("Unknown template."))?;
                check_ttl(template.category, patch.message_send_ttl_seconds)?;
                template.message_send_ttl_seconds = patch.message_send_ttl_seconds;
                events.publish(EventKind::TemplateChanged(template.clone()));
                Ok(())
            });
        }
        let permit = self.review_permit()?;
        let (template, epoch) = self.mutate(|db, events| {
            self.template_running()?;
            let current = db
                .templates
                .get(id)
                .ok_or(EngineError::Invalid("Unknown template."))?;
            let revision = current
                .revision
                .checked_add(1)
                .ok_or(EngineError::Capacity("Template revision limit reached."))?;
            // A format change revalidates the retained components against it.
            let format = patch.parameter_format.unwrap_or(current.parameter_format);
            let components = patch.components.as_deref().unwrap_or(&current.components);
            if current.authentication.is_none() {
                template_components::validate(format, components)?;
                template_components::check_upload(db, components)?;
            }
            let category = patch.category.unwrap_or(current.category);
            template_components::validate_category(category, components)?;
            check_ttl(category, patch.message_send_ttl_seconds)?;
            // Meta clears the TTL when an automatic category update moves a template to a
            // category whose range it no longer fits; a manual change is treated the same.
            let ttl = patch.message_send_ttl_seconds.or_else(|| {
                current
                    .message_send_ttl_seconds
                    .filter(|seconds| palomar_domain::templates::ttl_allowed(category, *seconds))
            });
            let (waba, name) = (current.waba_id.clone(), current.name.clone());
            // Last: a flow_json button stores a new Flow.
            let components = patch
                .components
                .map(|components| {
                    crate::flows::template_buttons(self, db, events, (&waba, &name), components)
                })
                .transpose()?;
            let template = db
                .templates
                .get_mut(id)
                .ok_or(EngineError::Invalid("Unknown template."))?;
            template.category = category;
            template.message_send_ttl_seconds = ttl;
            template.parameter_format = format;
            if let Some(components) = components {
                template.components = components;
            }
            if let Some(authentication) = patch.authentication {
                template.authentication = Some(authentication);
            }
            template.revision = revision;
            template.status = Status::Pending;
            template.rejected_reason = None;
            events.publish(EventKind::TemplateChanged(template.clone()));
            Ok::<_, EngineError>((template.clone(), self.inner.engine.epoch.lock().clone()))
        })?;
        self.spawn_review(&template, permit, epoch);
        Ok(())
    }

    pub(crate) fn delete_templates(
        &self,
        waba: &str,
        name: &str,
        id: Option<&str>,
    ) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            self.template_running()?;
            if !db.wabas.contains_key(waba) {
                return Err(EngineError::Invalid("Unknown business account."));
            }
            let ids = db
                .templates
                .values()
                .filter(|item| {
                    item.waba_id == waba && item.name == name && id.is_none_or(|id| id == item.id)
                })
                .map(|item| item.id.clone())
                .collect::<Vec<_>>();
            if ids.is_empty() {
                return Err(EngineError::Invalid("No matching template exists."));
            }
            for id in ids {
                db.templates.remove(&id);
                crate::template_groups::forget_template(db, &id);
                events.publish(EventKind::TemplateDeleted(id));
            }
            Ok(())
        })
    }

    fn template_running(&self) -> Result<(), EngineError> {
        if self.inner.shutdown.is_cancelled() {
            Err(EngineError::ShuttingDown)
        } else {
            Ok(())
        }
    }

    fn review_permit(&self) -> Result<Option<tokio::sync::OwnedSemaphorePermit>, EngineError> {
        self.template_running()?;
        if !self.settings().auto_review_templates {
            return Ok(None);
        }
        self.inner
            .engine
            .permits
            .clone()
            .try_acquire_owned()
            .map(Some)
            .map_err(|_| {
                EngineError::Capacity(
                    "Too much pending work; retry after reviews or deliveries finish.",
                )
            })
    }

    fn spawn_review(
        &self,
        template: &Template,
        permit: Option<tokio::sync::OwnedSemaphorePermit>,
        epoch: CancellationToken,
    ) {
        let Some(permit) = permit else {
            return;
        };
        let state = self.clone();
        let id = template.id.clone();
        let revision = template.revision;
        let deadline = self.inner.scheduler.now()
            + std::time::Duration::from_millis(self.settings().template_review_delay_ms);
        let job = self.inner.scheduler.job();
        let sleeping = self.inner.scheduler.cancellable(deadline, &epoch);
        self.inner.engine.tasks.spawn(async move {
            let _job = job;
            let _permit = permit;
            let _tick = tokio::select! {
                biased;
                () = epoch.cancelled() => return,
                tick = sleeping => match tick { Ok(tick) => tick, Err(_) => return },
            };
            if let Err(error) = state.auto_review(&id, revision, &epoch) {
                tracing::error!(%error, "template review failed");
            }
        });
    }

    fn auto_review(
        &self,
        id: &str,
        revision: u64,
        epoch: &CancellationToken,
    ) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            if epoch.is_cancelled() {
                return Ok(());
            }
            let Some(template) = db.templates.get(id) else {
                return Ok(());
            };
            if template.revision != revision || template.status != Status::Pending {
                return Ok(());
            }
            let status = if template.name.ends_with("_reject") {
                Status::Rejected
            } else if template.name.ends_with("_pause") {
                Status::Paused
            } else {
                Status::Approved
            };
            self.commit_review(db, events, id, status)
        })
    }

    pub(crate) fn review_template(&self, id: &str, status: Status) -> Result<(), EngineError> {
        // Archiving goes through Graph, which keeps the status to restore.
        if matches!(status, Status::Pending | Status::Archived) {
            return Err(EngineError::Invalid(
                "Choose APPROVED, REJECTED, PAUSED, or DISABLED.",
            ));
        }
        self.mutate(|db, events| {
            self.template_running()?;
            self.commit_review(db, events, id, status)
        })
    }

    fn commit_review(
        &self,
        db: &mut crate::model::Db,
        events: &mut crate::events::EventBus,
        id: &str,
        status: Status,
    ) -> Result<(), EngineError> {
        let mut template = db
            .templates
            .get(id)
            .cloned()
            .ok_or(EngineError::Invalid("Unknown template."))?;
        if template.status == status {
            return Ok(());
        }
        template.status = status;
        template.previous_status = None;
        template.rejected_reason = if status == Status::Rejected {
            Some(std::borrow::Cow::Borrowed("INVALID_FORMAT"))
        } else {
            None
        };
        let reason = json!(template.rejected_reason.as_deref().unwrap_or("NONE"));
        self.template_webhook(db, events, template, &json!(status), &reason, None)
    }

    /// Stores the template and records its signed `message_template_status_update`.
    fn template_webhook(
        &self,
        db: &mut crate::model::Db,
        events: &mut crate::events::EventBus,
        template: Template,
        event: &serde_json::Value,
        reason: &serde_json::Value,
        other_info: Option<serde_json::Value>,
    ) -> Result<(), EngineError> {
        let mut value = json!({"event":event,"message_template_id":template.id.parse::<u64>().map_err(|_|EngineError::Invalid("Invalid template ID."))?,"message_template_name":template.name,"message_template_language":template.language,"message_template_category":template.category,"reason":reason});
        if let Some(other_info) = other_info {
            value["other_info"] = other_info;
        }
        let webhook = Webhook::capture_field(
            self.resource_id("webhook"),
            self.now().to_string(),
            &template.waba_id,
            WebhookField::TemplateStatus,
            &value,
            self.inner.config.app_secret(),
        )?;
        db.templates.insert(template.id.clone(), template.clone());
        events.publish(EventKind::TemplateChanged(template));
        self.record_webhook(db, events, webhook);
        Ok(())
    }

    /// `POST /{template-id}/unpause`: a paused template becomes approved again, with the
    /// `UNPAUSE` notice Meta's webhook reference describes.
    pub(crate) fn unpause_template(&self, id: &str) -> Result<(), EngineError> {
        self.mutate(|db, events| {
            self.template_running()?;
            let mut template = db
                .templates
                .get(id)
                .cloned()
                .ok_or(EngineError::Invalid("Unknown template."))?;
            if template.status != Status::Paused {
                return Err(EngineError::Parameter("Only a paused template can be unpaused."));
            }
            template.status = Status::Approved;
            template.rejected_reason = None;
            let notice = json!({"title":"UNPAUSE","description":"Your WhatsApp message template has been unpaused."});
            self.template_webhook(
                db,
                events,
                template,
                &json!(Status::Approved),
                &json!("NONE"),
                Some(notice),
            )
        })
    }

    /// `POST /{waba}/message_templates/archive` or `/unarchive`: Meta answers 200 with
    /// the templates it changed and a reason for each one it did not.
    pub(crate) fn archive_templates(
        &self,
        waba: &str,
        ids: &[String],
        archive: bool,
    ) -> Result<serde_json::Value, EngineError> {
        self.mutate(|db, events| {
            self.template_running()?;
            let mut done = Vec::new();
            let mut failed = serde_json::Map::new();
            for id in ids {
                if done.contains(id) || failed.contains_key(id) {
                    continue;
                }
                let Some(mut template) = db
                    .templates
                    .get(id)
                    .filter(|template| template.waba_id == waba)
                    .cloned()
                else {
                    // Meta documents no reason for an unknown ID; this one is Palomar's.
                    failed.insert(
                        id.clone(),
                        json!("Template does not exist in this WhatsApp Business Account"),
                    );
                    continue;
                };
                let (event, reason) = if archive {
                    if !matches!(template.status, Status::Approved | Status::Rejected) {
                        failed.insert(
                            id.clone(),
                            json!("Only approved or rejected templates can be archived"),
                        );
                        continue;
                    }
                    template.previous_status = Some(template.status);
                    template.status = Status::Archived;
                    // Meta's reason is null for a template scheduled for deletion.
                    ("ARCHIVED", serde_json::Value::Null)
                } else {
                    if template.status != Status::Archived {
                        failed.insert(id.clone(), json!("Template is not archived"));
                        continue;
                    }
                    template.status = template.previous_status.take().unwrap_or(Status::Approved);
                    (
                        "UNARCHIVED",
                        json!(template.rejected_reason.as_deref().unwrap_or("NONE")),
                    )
                };
                done.push(id.clone());
                self.template_webhook(db, events, template, &json!(event), &reason, None)?;
            }
            let key = if archive {
                "archived_templates"
            } else {
                "unarchived_templates"
            };
            Ok(json!({key: done, "failed_templates": failed}))
        })
    }
}

/// Which source templates `POST /{waba}/migrate_message_templates` copies.
pub(crate) struct Migration {
    pub source: String,
    pub page: usize,
    pub count: usize,
    pub ids: Option<Vec<String>>,
}

/// Both accounts must exist and belong to one business, as Meta requires for template
/// and Flow migration. Meta documents no error for it; code 100 is Palomar's.
pub(crate) fn same_business(
    db: &crate::model::Db,
    destination: &str,
    source: &str,
) -> Result<(), EngineError> {
    let business = |id: &str| db.wabas.get(id).map(|waba| waba.business_id.as_str());
    let destination =
        business(destination).ok_or(EngineError::Invalid("Unknown business account."))?;
    if business(source) != Some(destination) {
        return Err(EngineError::Parameter(
            "source_waba_id must be a WhatsApp Business Account owned by the same business.",
        ));
    }
    Ok(())
}

impl AppState {
    /// Recreates the source's approved templates in `destination` as approved templates
    /// with new IDs. Meta lists the new IDs and maps each source ID it skipped to a reason;
    /// these reasons are Palomar's, since Meta lists none.
    pub(crate) fn migrate_templates(
        &self,
        destination: &str,
        migration: &Migration,
    ) -> Result<serde_json::Value, EngineError> {
        self.mutate(|db, events| {
            self.template_running()?;
            same_business(db, destination, &migration.source)?;
            let mut failed = serde_json::Map::new();
            let mut selected = Vec::new();
            for template in db
                .templates
                .values()
                .filter(|template| template.waba_id == migration.source)
            {
                if migration
                    .ids
                    .as_ref()
                    .is_none_or(|ids| ids.contains(&template.id))
                {
                    selected.push(template.clone());
                }
            }
            for id in migration.ids.iter().flatten() {
                if !selected.iter().any(|template| &template.id == id) && !failed.contains_key(id) {
                    failed.insert(
                        id.clone(),
                        json!("Template does not exist in the source WhatsApp Business Account"),
                    );
                }
            }
            let page = selected
                .into_iter()
                .skip(migration.page.saturating_mul(migration.count))
                .take(migration.count);
            let mut copies = Vec::new();
            for template in page {
                let reason = if template.status != Status::Approved {
                    Some("Only approved templates can be migrated")
                } else if db
                    .templates
                    .values()
                    .chain(copies.iter())
                    .any(|item| {
                        item.waba_id == destination
                            && item.name == template.name
                            && item.language == template.language
                    })
                {
                    Some("A template with this name and language already exists in the destination WhatsApp Business Account")
                } else {
                    None
                };
                if let Some(reason) = reason {
                    failed.insert(template.id, json!(reason));
                    continue;
                }
                copies.push(Template {
                    waba_id: destination.into(),
                    id: String::new(),
                    revision: 1,
                    previous_status: None,
                    rejected_reason: None,
                    ..template
                });
            }
            if db.templates.len() + copies.len() > CAPACITY {
                return Err(EngineError::Capacity(
                    "Template limit reached; delete templates or reset state.",
                ));
            }
            let mut migrated = Vec::with_capacity(copies.len());
            for mut template in copies {
                template.id = self.numeric_id()?;
                migrated.push(template.id.clone());
                db.templates.insert(template.id.clone(), template.clone());
                events.publish(EventKind::TemplateChanged(template));
            }
            Ok(json!({"migrated_templates": migrated, "failed_templates": failed}))
        })
    }
}

impl AppState {
    /// `POST /{waba}/upsert_message_templates`: per language, replaces the matching
    /// authentication template's options or creates one. Meta's only example answers
    /// `APPROVED`, so both are approved at once with a status webhook. All or nothing.
    pub(crate) fn upsert_authentication(
        &self,
        waba: &str,
        name: &str,
        languages: &[String],
        spec: &palomar_domain::templates::authentication::Authentication,
        ttl: Option<i64>,
    ) -> Result<Vec<(String, String)>, EngineError> {
        check_ttl(Category::Authentication, ttl)?;
        self.mutate(|db, events| {
            self.template_running()?;
            if !db.wabas.contains_key(waba) {
                return Err(EngineError::Invalid("Unknown business account."));
            }
            let mut plan = Vec::new();
            for language in languages {
                if plan.iter().any(|(_, seen): &(Option<String>, &String)| *seen == language) {
                    continue;
                }
                let existing = db.templates.values().find(|item| {
                    item.waba_id == waba && item.name == name && item.language == *language
                });
                if existing.is_some_and(|item| item.category != Category::Authentication) {
                    return Err(EngineError::Parameter(
                        "A template with this name and language exists and is not an AUTHENTICATION template.",
                    ));
                }
                plan.push((existing.map(|item| item.id.clone()), language));
            }
            let new = plan.iter().filter(|(id, _)| id.is_none()).count();
            if db.templates.len() + new > CAPACITY {
                return Err(EngineError::Capacity(
                    "Template limit reached; delete templates or reset state.",
                ));
            }
            let mut answer = Vec::with_capacity(plan.len());
            for (id, language) in plan {
                let mut template = match id.and_then(|id| db.templates.get(&id).cloned()) {
                    Some(mut template) => {
                        // A newer revision makes any pending review stale.
                        template.revision = template.revision.saturating_add(1);
                        template
                    }
                    None => Template {
                        waba_id: waba.into(),
                        id: self.numeric_id()?,
                        name: name.into(),
                        language: language.clone(),
                        category: Category::Authentication,
                        parameter_format: ParameterFormat::Positional,
                        status: Status::Pending,
                        components: Vec::new(),
                        rejected_reason: None,
                        previous_status: None,
                        authentication: None,
                        message_send_ttl_seconds: None,
                        revision: 1,
                    },
                };
                template.authentication = Some(spec.clone());
                if ttl.is_some() {
                    template.message_send_ttl_seconds = ttl;
                }
                template.status = Status::Approved;
                template.rejected_reason = None;
                template.previous_status = None;
                answer.push((template.id.clone(), language.clone()));
                self.template_webhook(
                    db,
                    events,
                    template,
                    &json!(Status::Approved),
                    &json!("NONE"),
                    None,
                )?;
            }
            Ok(answer)
        })
    }
}
