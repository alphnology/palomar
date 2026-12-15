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
    pub message_send_ttl_seconds: Option<i64>,
}
pub(crate) struct Patch {
    pub category: Option<Category>,
    pub parameter_format: Option<ParameterFormat>,
    pub components: Option<Vec<Component>>,
    pub message_send_ttl_seconds: Option<i64>,
}
impl Patch {
    /// A TTL-only edit changes no content, so it needs no new review.
    const fn is_ttl_only(&self) -> bool {
        self.category.is_none() && self.parameter_format.is_none() && self.components.is_none()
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
            check_ttl(draft.category, draft.message_send_ttl_seconds)?;
            if db.templates.values().any(|item| {
                item.waba_id == waba && item.name == draft.name && item.language == draft.language
            }) {
                return Err(EngineError::TemplateExists);
            }
            let template = Template {
                waba_id: waba.into(),
                id: self.numeric_id()?,
                name: draft.name,
                language: draft.language,
                category: draft.category,
                parameter_format: draft.parameter_format,
                status: Status::Pending,
                components: draft.components,
                rejected_reason: None,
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
            template_components::validate(format, components)?;
            template_components::check_upload(db, components)?;
            let category = patch.category.unwrap_or(current.category);
            check_ttl(category, patch.message_send_ttl_seconds)?;
            // Meta clears the TTL when an automatic category update moves a template to a
            // category whose range it no longer fits; a manual change is treated the same.
            let ttl = patch.message_send_ttl_seconds.or_else(|| {
                current
                    .message_send_ttl_seconds
                    .filter(|seconds| palomar_domain::templates::ttl_allowed(category, *seconds))
            });
            let template = db
                .templates
                .get_mut(id)
                .ok_or(EngineError::Invalid("Unknown template."))?;
            template.category = category;
            template.message_send_ttl_seconds = ttl;
            template.parameter_format = format;
            if let Some(components) = patch.components {
                template.components = components;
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
        let deadline = tokio::time::Instant::now()
            + std::time::Duration::from_millis(self.settings().template_review_delay_ms);
        self.inner.engine.tasks.spawn(async move {
            let _permit = permit;
            tokio::select! {
                biased;
                () = epoch.cancelled() => return,
                () = tokio::time::sleep_until(deadline) => {}
            }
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
        if status == Status::Pending {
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
        template.rejected_reason = if status == Status::Rejected {
            Some(std::borrow::Cow::Borrowed("INVALID_FORMAT"))
        } else {
            None
        };
        let value = json!({"event":status,"message_template_id":template.id.parse::<u64>().map_err(|_|EngineError::Invalid("Invalid template ID."))?,"message_template_name":template.name,"message_template_language":template.language,"message_template_category":template.category,"reason":template.rejected_reason.as_deref().unwrap_or("NONE")});
        let webhook = Webhook::capture_field(
            self.resource_id("webhook"),
            self.now().to_string(),
            &template.waba_id,
            WebhookField::TemplateStatus,
            &value,
            self.inner.config.app_secret(),
        )?;
        db.templates.insert(id.into(), template.clone());
        events.publish(EventKind::TemplateChanged(template));
        self.record_webhook(db, events, webhook);
        Ok(())
    }
}
