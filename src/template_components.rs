//! Adapt domain template validation failures to the unchanged Graph-facing error type.
use crate::engine::EngineError;
pub(crate) use palomar_domain::templates::components::{Button, Component, ParameterFormat};
pub(crate) fn validate(
    format: ParameterFormat,
    components: &[Component],
) -> Result<(), EngineError> {
    palomar_domain::templates::components::validate(format, components).map_err(Into::into)
}
pub(crate) fn variables(
    text: &str,
    format: ParameterFormat,
    max: usize,
) -> Result<Vec<String>, EngineError> {
    palomar_domain::templates::components::variables(text, format, max).map_err(Into::into)
}
