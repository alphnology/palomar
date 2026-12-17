//! All Graph failures use one wire envelope; diagnostics never echo submitted values.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::Value;

use crate::state::RequestId;

#[derive(Debug)]
pub(crate) struct GraphError {
    status: StatusCode,
    retry_after: Option<u32>,
    body: Envelope,
    /// Kept out of `body`: only the request log records which fault rule fired.
    fault: Option<Box<crate::faults::FiredFault>>,
}

#[derive(Debug, Serialize)]
struct Envelope {
    error: ErrorBody,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    message: String,
    r#type: OAuthException,
    code: u32,
    /// Meta returns subcodes only for specific management errors.
    #[serde(skip_serializing_if = "Option::is_none")]
    error_subcode: Option<u32>,
    /// Absent only where Meta documents an error without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    error_data: Option<ErrorData>,
    fbtrace_id: String,
}

/// Every Graph error Palomar returns has `"type":"OAuthException"`. A zero-sized marker
/// keeps `GraphError` small enough to return by value.
#[derive(Debug)]
struct OAuthException;

impl Serialize for OAuthException {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str("OAuthException")
    }
}

#[derive(Debug, Serialize)]
struct ErrorData {
    messaging_product: &'static str,
    details: &'static str,
}

impl GraphError {
    pub(crate) fn browser_request(id: &RequestId) -> Self {
        Self::new(
            id,
            StatusCode::FORBIDDEN,
            200,
            "Request origin rejected",
            "Use the configured local or public address from a trusted browser origin.",
        )
    }
    pub(crate) fn permission(id: &RequestId) -> Self {
        Self::new(
            id,
            StatusCode::FORBIDDEN,
            200,
            "Permission denied",
            "Credential does not allow this resource or operation.",
        )
    }
    pub fn media(id: &RequestId, error: crate::media::MediaError) -> Self {
        let (status, code, title, details) = crate::media::status(error);
        Self::new(id, status, code, title, details)
    }
    #[allow(
        clippy::too_many_lines,
        reason = "One arm per engine error keeps every Graph error contract in one reviewable table."
    )]
    pub fn engine(id: &RequestId, error: crate::engine::EngineError) -> Self {
        use crate::engine::EngineError;
        if let EngineError::CategoryValue(got) = &error {
            return Self::category_value(id, got);
        }
        let subcode = match &error {
            EngineError::TemplateExists => Some(2_388_024),
            EngineError::Username(palomar_domain::usernames::Error::LimitReached) => {
                Some(2_655_131)
            }
            _ => None,
        };
        let fault = match &error {
            EngineError::Injected(_, rule) => Some(rule.clone()),
            _ => None,
        };
        let (status, code, title, details) = match error {
            EngineError::Injected(code, _) => (
                if code == 190 {
                    StatusCode::UNAUTHORIZED
                } else {
                    StatusCode::BAD_REQUEST
                },
                code,
                palomar_domain::error_codes::injected_title(code),
                palomar_domain::error_codes::description(code)
                    .unwrap_or("Fault injected by emulator."),
            ),
            EngineError::Template(error) => {
                let (code, title, details) = error.contract();
                (StatusCode::BAD_REQUEST, code, title, details)
            }
            EngineError::Flow(error) => {
                let (code, title, details) = flow_contract(error);
                (StatusCode::BAD_REQUEST, code, title, details)
            }
            // CategoryValue returned above with its own message.
            error @ (EngineError::TemplateExists
            | EngineError::Parameter(_)
            | EngineError::CategoryValue(_)
            | EngineError::MarketingOnly) => request_contract(&error),
            EngineError::Calling(code) => code.contract(),
            EngineError::Username(error) => username_contract(&error),
            EngineError::FlowPublish(details) => (
                StatusCode::BAD_REQUEST,
                139_002,
                "Flow failed to publish",
                details,
            ),
            EngineError::Missing(details) => (
                StatusCode::BAD_REQUEST,
                131_008,
                "Required parameter is missing",
                details,
            ),
            EngineError::Invalid(details) => (
                StatusCode::BAD_REQUEST,
                131_009,
                "Parameter value is not valid",
                details,
            ),
            EngineError::Blocked => (
                StatusCode::BAD_REQUEST,
                131_026,
                "Message undeliverable",
                "The user is blocked by this business number.",
            ),
            EngineError::NotRegistered => (
                StatusCode::BAD_REQUEST,
                133_010,
                "Phone number is not registered",
                "Register the business phone number before messaging.",
            ),
            EngineError::UnsupportedType => (
                StatusCode::BAD_REQUEST,
                131_051,
                "Unsupported message type",
                "Use an implemented message type: text, template, uploaded-ID media, location, contacts, reaction, or interactive button, list, flow, cta_url, or location_request_message.",
            ),
            EngineError::Capacity(details) => (
                StatusCode::TOO_MANY_REQUESTS,
                4,
                "Application request limit reached",
                details,
            ),
            // Meta documents the code and title, not the HTTP status; keep the existing 429.
            EngineError::Throughput(details) => (
                StatusCode::TOO_MANY_REQUESTS,
                130_429,
                "Rate limit hit",
                details,
            ),
            EngineError::ShuttingDown => (
                StatusCode::SERVICE_UNAVAILABLE,
                135_000,
                "Service unavailable",
                "The emulator is shutting down.",
            ),
            EngineError::Signing => (
                StatusCode::INTERNAL_SERVER_ERROR,
                135_000,
                "Generic user error",
                "Webhook signing failed.",
            ),
            EngineError::Internal(details) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                135_000,
                "Generic user error",
                details,
            ),
        };
        let mut error = Self::new(id, status, code, title, details);
        error.body.error.error_subcode = subcode;
        error.fault = fault;
        error
    }
    pub(crate) fn http_fault(id: &RequestId, status: u16, retry_after: Option<u32>) -> Self {
        let (status, code, title) = if status == 429 {
            (
                StatusCode::TOO_MANY_REQUESTS,
                4,
                "Application request limit reached",
            )
        } else {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                2,
                "Service temporarily unavailable",
            )
        };
        let mut error = Self::new(id, status, code, title, "HTTP fault injected by emulator.");
        error.retry_after = retry_after;
        error
    }

    /// Meta's Direct Send guide documents this error with no `error_data` and the value echoed.
    fn category_value(id: &RequestId, got: &str) -> Self {
        let mut error = Self::invalid(id, "");
        error.body.error.message = format!(
            "(#100) Param category must be one of {{AUTHENTICATION, SERVICE, UTILITY}} - got {}.",
            Value::String(got.to_owned())
        );
        error.body.error.error_data = None;
        error
    }

    pub fn invalid(id: &RequestId, details: &'static str) -> Self {
        Self::new(
            id,
            StatusCode::BAD_REQUEST,
            100,
            "Invalid parameter",
            details,
        )
    }

    pub fn auth(id: &RequestId) -> Self {
        Self::new(
            id,
            StatusCode::UNAUTHORIZED,
            190,
            "Invalid OAuth access token",
            "Supply a valid Bearer token or access_token parameter.",
        )
    }

    pub fn missing(id: &RequestId) -> Self {
        Self::new(
            id,
            StatusCode::NOT_FOUND,
            100,
            "Unsupported request",
            "The requested route does not exist.",
        )
    }

    fn new(
        id: &RequestId,
        status: StatusCode,
        code: u32,
        title: &str,
        details: &'static str,
    ) -> Self {
        Self {
            status,
            retry_after: None,
            body: Envelope {
                error: ErrorBody {
                    message: format!("(#{code}) {title}"),
                    r#type: OAuthException,
                    code,
                    error_subcode: None,
                    error_data: Some(ErrorData {
                        messaging_product: "whatsapp",
                        details,
                    }),
                    fbtrace_id: id.0.clone(),
                },
            },
            fault: None,
        }
    }
}

impl IntoResponse for GraphError {
    fn into_response(self) -> Response {
        let logged = crate::state::LoggedError {
            code: self.body.error.code,
            message: self.body.error.message.clone(),
            details: self
                .body
                .error
                .error_data
                .as_ref()
                .map_or("", |data| data.details),
        };
        let mut response = (self.status, Json(self.body)).into_response();
        if let Some(seconds) = self.retry_after
            && let Ok(value) = axum::http::HeaderValue::from_str(&seconds.to_string())
        {
            response
                .headers_mut()
                .insert(axum::http::header::RETRY_AFTER, value);
        }
        response.extensions_mut().insert(logged);
        if let Some(fault) = self.fault {
            response.extensions_mut().insert(*fault);
        }
        response
    }
}

/// Graph contracts for request validation outside message sends.
fn request_contract(
    error: &crate::engine::EngineError,
) -> (StatusCode, u32, &'static str, &'static str) {
    use crate::engine::EngineError;
    match error {
        EngineError::TemplateExists => (
            StatusCode::BAD_REQUEST,
            100,
            "Content in This Language Already Exists",
            "A template with this name and language already exists.",
        ),
        EngineError::MarketingOnly => (
            StatusCode::BAD_REQUEST,
            134_100,
            "Only marketing messages supported",
            "You're only able to send marketing messages on this API.",
        ),
        EngineError::Parameter(details) => {
            (StatusCode::BAD_REQUEST, 100, "Invalid parameter", details)
        }

        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            135_000,
            "Generic user error",
            "Unexpected request error.",
        ),
    }
}

/// Graph contracts for Flow lifecycle failures.
fn flow_contract(
    error: palomar_domain::flows::LifecycleError,
) -> (u32, &'static str, &'static str) {
    use palomar_domain::flows::LifecycleError;
    match error {
        LifecycleError::Update => (
            139_001,
            "Flow failed to update",
            "Only draft Flows can be edited.",
        ),
        LifecycleError::Publish => (
            139_002,
            "Flow failed to publish",
            "Publish a draft with valid Flow JSON; endpoint Flows require the supported data API 3.0 subset.",
        ),
        // Meta's error table states this check without a code; Palomar
        // reports it as its other publish failures.
        LifecycleError::PublishKey => (
            139_002,
            "Flow failed to publish",
            "You need to upload and sign a public key to a phone number before you can send or publish a flow.",
        ),
        LifecycleError::Deprecate => (
            139_003,
            "Flow failed to deprecate",
            "Only published Flows can be deprecated.",
        ),
        LifecycleError::Delete => (
            139_004,
            "Flow failed to delete",
            "Only draft Flows can be deleted.",
        ),
    }
}

fn username_contract(
    error: &palomar_domain::usernames::Error,
) -> (StatusCode, u32, &'static str, &'static str) {
    use palomar_domain::usernames::Error;
    match error {
        Error::Invalid(details) => (StatusCode::BAD_REQUEST, 100, "Param Invalid", details),
        Error::NotRegistered => (
            StatusCode::BAD_REQUEST,
            133_010,
            "Account not registered",
            "Register the business phone number before requesting a username.",
        ),
        Error::Unavailable => (
            StatusCode::BAD_REQUEST,
            147_001,
            "Username not available",
            "The username is held by a phone number in another business portfolio.",
        ),
        Error::TransferRequired => (
            StatusCode::BAD_REQUEST,
            147_005,
            "Username transfer required",
            "Resend with transfer_action=force_transfer to transfer the username within this business portfolio.",
        ),
        Error::LimitReached => (
            StatusCode::TOO_MANY_REQUESTS,
            130_429,
            "Username changed too many times",
            "Wait until 14 days after the earliest change in the current window before requesting another username.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_message_backpressure_uses_meta_throughput_error() {
        let error = GraphError::engine(
            &RequestId("trace".into()),
            crate::engine::EngineError::Throughput("Too many pending messages."),
        );
        assert_eq!(error.body.error.code, 130_429);
        assert_eq!(error.body.error.message, "(#130429) Rate limit hit");
        assert_eq!(
            serde_json::to_value(&error.body).unwrap()["error"]["type"],
            "OAuthException"
        );
    }
}
