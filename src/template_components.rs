//! Adapt domain template validation failures to the unchanged Graph-facing error type.
use crate::engine::EngineError;
pub(crate) use palomar_domain::templates::components::Component;
pub(crate) fn validate(components: &[Component]) -> Result<(), EngineError> {
    palomar_domain::templates::components::validate(components).map_err(Into::into)
}
pub(crate) fn parameters(text: &str, max: usize) -> Result<usize, EngineError> {
    palomar_domain::templates::components::parameters(text, max).map_err(Into::into)
}
