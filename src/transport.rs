//! Outbound HTTP is replaceable in tests; URLs, tokens, and payloads never enter Debug output.

use std::{collections::BTreeMap, fmt, future::Future, pin::Pin, sync::OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    /// POST with a bounded 32 KiB response body, for encrypted Flow diagnostics.
    PostWithResponse,
}

pub struct TransportRequest {
    pub method: Method,
    pub url: reqwest::Url,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

impl fmt::Debug for TransportRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransportRequest")
            .field("method", &self.method)
            .finish_non_exhaustive()
    }
}

pub struct TransportResponse {
    pub status: u16,
    pub body: Vec<u8>,
}
impl fmt::Debug for TransportResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransportResponse")
            .field("status", &self.status)
            .field("body_bytes", &self.body.len())
            .finish()
    }
}

#[derive(Clone, Copy, Debug, thiserror::Error, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportError {
    #[error("Callback request failed.")]
    Network,
    #[error("Callback request timed out.")]
    Timeout,
    #[error("Callback verification response is too large.")]
    ResponseTooLarge,
    #[error("HTTP client could not be initialized.")]
    Client,
}

pub type TransportFuture =
    Pin<Box<dyn Future<Output = Result<TransportResponse, TransportError>> + Send>>;

/// Execute one request. Callers apply deadlines and cancellation around this future.
pub trait WebhookTransport: fmt::Debug + Send + Sync {
    fn execute(&self, request: TransportRequest) -> TransportFuture;
}

#[derive(Default)]
pub(crate) struct HttpTransport {
    client: OnceLock<Result<reqwest::Client, TransportError>>,
}
impl fmt::Debug for HttpTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HttpTransport")
    }
}

impl WebhookTransport for HttpTransport {
    fn execute(&self, request: TransportRequest) -> TransportFuture {
        let client = self
            .client
            .get_or_init(|| {
                reqwest::Client::builder()
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
                    .map_err(|_| TransportError::Client)
            })
            .clone();
        Box::pin(async move {
            let client = client?;
            let method = match request.method {
                Method::Get => reqwest::Method::GET,
                Method::Post | Method::PostWithResponse => reqwest::Method::POST,
            };
            let mut outgoing = client.request(method, request.url);
            for (key, value) in request.headers {
                outgoing = outgoing.header(key, value);
            }
            if request.method != Method::Get {
                outgoing = outgoing.body(request.body);
            }
            let mut response = outgoing.send().await.map_err(|error| {
                if error.is_timeout() {
                    TransportError::Timeout
                } else {
                    TransportError::Network
                }
            })?;
            let status = response.status().as_u16();
            let mut body = Vec::new();
            if request.method != Method::Post {
                let limit = if request.method == Method::Get {
                    4096
                } else {
                    32 * 1024
                };
                while let Some(chunk) = response
                    .chunk()
                    .await
                    .map_err(|_| TransportError::Network)?
                {
                    if body.len() + chunk.len() > limit {
                        return Err(TransportError::ResponseTooLarge);
                    }
                    body.extend_from_slice(&chunk);
                }
            }
            Ok(TransportResponse { status, body })
        })
    }
}
