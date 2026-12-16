//! Template groups: named sets of one WABA's templates. Meta's only rules are that names
//! are unique and a template belongs to at most one group; the rest are Palomar's bounds.

use serde::{Deserialize, Serialize};

use crate::{engine::EngineError, model::Db, state::AppState};

/// Palomar's bound on stored groups; Meta documents none.
pub(crate) const CAPACITY: usize = 64;
const NAME_LIMIT: usize = 256;
const DESCRIPTION_LIMIT: usize = 512;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct TemplateGroup {
    pub id: String,
    pub waba_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub templates: Vec<String>,
    pub created_at: u64,
    pub updated_at: u64,
}

pub(crate) struct GroupPatch {
    pub name: Option<String>,
    pub description: Option<String>,
    pub add: Vec<String>,
    pub remove: Vec<String>,
}

fn check_name(db: &Db, waba: &str, name: &str, except: Option<&str>) -> Result<(), EngineError> {
    if name.is_empty() || name.chars().count() > NAME_LIMIT {
        return Err(EngineError::Parameter(
            "name must contain 1 to 256 characters.",
        ));
    }
    // Meta says only that names must be unique; Palomar checks within the WABA.
    if db.template_groups.values().any(|group| {
        group.waba_id == waba && group.name == name && Some(group.id.as_str()) != except
    }) {
        return Err(EngineError::Parameter(
            "A template group with this name already exists.",
        ));
    }
    Ok(())
}

fn check_description(description: Option<&str>) -> Result<(), EngineError> {
    if description.is_some_and(|text| text.chars().count() > DESCRIPTION_LIMIT) {
        return Err(EngineError::Parameter(
            "description must contain at most 512 characters.",
        ));
    }
    Ok(())
}

/// Each template must belong to `waba` and to no group other than `group`.
fn check_members(
    db: &Db,
    waba: &str,
    group: Option<&str>,
    ids: &[String],
) -> Result<(), EngineError> {
    for id in ids {
        if db
            .templates
            .get(id)
            .is_none_or(|template| template.waba_id != waba)
        {
            return Err(EngineError::Parameter(
                "Each template must be a message template of this WhatsApp Business Account.",
            ));
        }
        if db
            .template_groups
            .values()
            .any(|other| Some(other.id.as_str()) != group && other.templates.contains(id))
        {
            return Err(EngineError::Parameter(
                "A template can belong to only one template group.",
            ));
        }
    }
    Ok(())
}

fn dedup(ids: Vec<String>) -> Vec<String> {
    let mut unique = Vec::with_capacity(ids.len());
    for id in ids {
        if !unique.contains(&id) {
            unique.push(id);
        }
    }
    unique
}

impl AppState {
    pub(crate) fn create_template_group(
        &self,
        waba: &str,
        name: String,
        description: Option<String>,
        templates: Vec<String>,
    ) -> Result<TemplateGroup, EngineError> {
        self.mutate(|db, _| {
            self.ensure_running()?;
            if !db.wabas.contains_key(waba) {
                return Err(EngineError::Invalid("Unknown business account."));
            }
            check_name(db, waba, &name, None)?;
            check_description(description.as_deref())?;
            let templates = dedup(templates);
            if templates.is_empty() {
                return Err(EngineError::Parameter(
                    "whatsapp_business_templates must list at least one template ID.",
                ));
            }
            check_members(db, waba, None, &templates)?;
            if db.template_groups.len() >= CAPACITY {
                return Err(EngineError::Capacity(
                    "Template group limit reached; delete groups or reset state.",
                ));
            }
            let now = self.now();
            let group = TemplateGroup {
                id: self.numeric_id()?,
                waba_id: waba.into(),
                name,
                description,
                templates,
                created_at: now,
                updated_at: now,
            };
            db.template_groups.insert(group.id.clone(), group.clone());
            Ok(group)
        })
    }

    pub(crate) fn edit_template_group(
        &self,
        id: &str,
        patch: GroupPatch,
    ) -> Result<(), EngineError> {
        self.mutate(|db, _| {
            self.ensure_running()?;
            let group = db
                .template_groups
                .get(id)
                .ok_or(EngineError::Invalid("Unknown template group."))?;
            let waba = group.waba_id.clone();
            if let Some(name) = &patch.name {
                check_name(db, &waba, name, Some(id))?;
            }
            check_description(patch.description.as_deref())?;
            let (add, remove) = (dedup(patch.add), dedup(patch.remove));
            if add.iter().any(|id| remove.contains(id)) {
                return Err(EngineError::Parameter(
                    "A template cannot be both added and removed.",
                ));
            }
            check_members(db, &waba, Some(id), &add)?;
            if remove
                .iter()
                .any(|template| !group.templates.contains(template))
            {
                return Err(EngineError::Parameter(
                    "remove_templates lists a template that is not in this group.",
                ));
            }
            let now = self.now();
            let group = db
                .template_groups
                .get_mut(id)
                .ok_or(EngineError::Invalid("Unknown template group."))?;
            if let Some(name) = patch.name {
                group.name = name;
            }
            if let Some(description) = patch.description {
                group.description = Some(description);
            }
            group
                .templates
                .retain(|template| !remove.contains(template));
            for template in add {
                if !group.templates.contains(&template) {
                    group.templates.push(template);
                }
            }
            group.updated_at = now;
            Ok(())
        })
    }

    pub(crate) fn delete_template_group(&self, id: &str) -> Result<(), EngineError> {
        self.mutate(|db, _| {
            self.ensure_running()?;
            db.template_groups
                .remove(id)
                .map(|_| ())
                .ok_or(EngineError::Invalid("Unknown template group."))
        })
    }
}

/// A deleted template leaves its group; the group itself stays.
pub(crate) fn forget_template(db: &mut Db, template: &str) {
    for group in db.template_groups.values_mut() {
        group.templates.retain(|id| id != template);
    }
}
