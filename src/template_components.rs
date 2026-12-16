//! Adapt domain template validation failures to the unchanged Graph-facing error type.
use crate::engine::EngineError;
pub(crate) use palomar_domain::templates::components::{
    Button, Component, HeaderFormat, OFFER_CODE_LIMIT, ParameterFormat, VOICE_CALL_LABEL,
};
pub(crate) fn validate(
    format: ParameterFormat,
    components: &[Component],
) -> Result<(), EngineError> {
    palomar_domain::templates::components::validate(format, components).map_err(Into::into)
}
pub(crate) fn validate_category(
    category: crate::templates::Category,
    components: &[Component],
) -> Result<(), EngineError> {
    palomar_domain::templates::components::validate_category(category, components)
        .map_err(Into::into)
}
/// A stored template is either an authentication template, with only its typed options,
/// or a text template whose components validate.
pub(crate) fn validate_stored(template: &crate::templates::Template) -> Result<(), EngineError> {
    use crate::templates::Category;
    match (&template.authentication, template.category) {
        (Some(spec), Category::Authentication)
            if template.components.is_empty() && spec.is_valid() =>
        {
            Ok(())
        }
        (None, Category::Marketing | Category::Utility)
            if palomar_domain::templates::components::flows_resolved(&template.components) =>
        {
            validate(template.parameter_format, &template.components)?;
            validate_category(template.category, &template.components)
        }
        _ => Err(EngineError::Invalid(
            "Inconsistent authentication template.",
        )),
    }
}
pub(crate) fn variables(
    text: &str,
    format: ParameterFormat,
    max: usize,
) -> Result<Vec<String>, EngineError> {
    palomar_domain::templates::components::variables(text, format, max).map_err(Into::into)
}

/// A media header's example must name a stored upload of a matching type.
pub(crate) fn check_upload(
    db: &crate::model::Db,
    components: &[Component],
) -> Result<(), EngineError> {
    for (format, handle) in palomar_domain::templates::components::header_handles(components) {
        let types: &[&str] = match format {
            HeaderFormat::Image => &["image/jpeg", "image/jpg", "image/png"],
            HeaderFormat::Video => &["video/mp4"],
            HeaderFormat::Document => &["application/pdf"],
            HeaderFormat::Text | HeaderFormat::Location | HeaderFormat::Product => &[],
        };
        if !db
            .uploads
            .get(handle)
            .is_some_and(|file| types.contains(&file.mime_type.as_str()))
        {
            return Err(EngineError::Invalid(
                "header_handle must be a Resumable Upload API handle for a file of the header's type.",
            ));
        }
    }
    Ok(())
}
