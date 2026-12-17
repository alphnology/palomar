//! Resolve CLI/environment configuration once, without exposing credentials in Debug.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use clap::{Parser, ValueEnum};
use secrecy::{ExposeSecret, SecretString};
use serde::Serialize;

/// Authentication applies to Graph routes; emulator controls are local tooling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum AuthMode {
    #[default]
    Lenient,
    Strict,
}

/// CLI flags override their corresponding environment variables.
#[derive(Clone, Debug, Parser)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent CLI feature toggles do not represent mutually exclusive states."
)]
#[command(version, about = "WhatsApp Cloud API, locally")]
pub struct Config {
    /// Address to listen on (loopback by default).
    #[arg(long, env = "PALOMAR_HOST", default_value_t = IpAddr::V4(Ipv4Addr::LOCALHOST))]
    pub host: IpAddr,
    /// HTTP port; use 0 to let the operating system choose an available port.
    #[arg(long, env = "PALOMAR_PORT", default_value_t = 4590)]
    pub port: u16,
    /// Restore local state, checkpoint shortly after changes, and save during graceful shutdown.
    #[arg(long, env = "PALOMAR_PERSIST")]
    pub persist: Option<std::path::PathBuf>,
    /// Freeze business time for explicit local advance/drain controls; excludes persistence.
    #[arg(long, env = "PALOMAR_MANUAL_TIME")]
    pub manual_time: bool,
    /// Initial Unix seconds for manual business time; defaults to the startup wall clock.
    #[arg(long, env = "PALOMAR_MANUAL_TIME_START", requires = "manual_time", value_parser = clap::value_parser!(u64).range(..=253_402_300_799))]
    pub manual_time_start: Option<u64>,
    /// Accept any nonreserved token, or require the admin token / active scoped credentials.
    #[arg(long, env = "PALOMAR_AUTH_MODE", value_enum, default_value_t = AuthMode::Lenient)]
    pub auth_mode: AuthMode,
    /// Delay before evaluating an accepted outbound message (milliseconds).
    #[arg(long, env = "PALOMAR_SENT_DELAY_MS", default_value_t = 100, value_parser = clap::value_parser!(u64).range(0..=60000))]
    pub sent_delay_ms: u64,
    /// Delay between sent and delivered for an online user (milliseconds).
    #[arg(long, env = "PALOMAR_DELIVERED_DELAY_MS", default_value_t = 100, value_parser = clap::value_parser!(u64).range(0..=60000))]
    pub delivered_delay_ms: u64,
    /// Automatically mark delivered messages read while the simulated user is online.
    #[arg(long, env = "PALOMAR_AUTO_READ")]
    pub auto_read: bool,
    /// Delay from delivery to an automatic read (milliseconds); requires --auto-read.
    #[arg(long, env = "PALOMAR_AUTO_READ_DELAY_MS", default_value_t = 1000, value_parser = clap::value_parser!(u64).range(0..=60000))]
    pub auto_read_delay_ms: u64,
    /// Fail unknown recipients asynchronously instead of creating a session.
    #[arg(long, env = "PALOMAR_NO_AUTO_CREATE_SESSIONS")]
    pub no_auto_create_sessions: bool,
    /// Require an inbound message within the past 24 hours before sending free-form text.
    #[arg(long, env = "PALOMAR_ENFORCE_WINDOW")]
    pub enforce_window: bool,
    /// Timeout for each callback verification/delivery attempt (milliseconds).
    #[arg(long, env = "PALOMAR_WEBHOOK_TIMEOUT_MS", default_value_t = 3000, value_parser = clap::value_parser!(u64).range(1..=10000))]
    pub webhook_timeout_ms: u64,
    /// Total attempts per webhook delivery run, including the first attempt.
    #[arg(long, env = "PALOMAR_WEBHOOK_MAX_ATTEMPTS", default_value_t = 3, value_parser = clap::value_parser!(u32).range(1..=5))]
    pub webhook_max_attempts: u32,
    /// Initial retry backoff (milliseconds); doubles up to 30 seconds.
    #[arg(long, env = "PALOMAR_WEBHOOK_RETRY_DELAY_MS", default_value_t = 500, value_parser = clap::value_parser!(u64).range(1..=10000))]
    pub webhook_retry_delay_ms: u64,
    /// Delay before simulated template review (milliseconds).
    #[arg(long, env = "PALOMAR_TEMPLATE_REVIEW_DELAY_MS", default_value_t = 1000, value_parser = clap::value_parser!(u64).range(0..=60000))]
    pub template_review_delay_ms: u64,
    /// Leave templates pending until a manual review action.
    #[arg(long, env = "PALOMAR_NO_AUTO_REVIEW_TEMPLATES")]
    pub no_auto_review_templates: bool,
    /// Accept plain-HTTP loopback Flow endpoints for local development; Meta requires HTTPS.
    #[arg(long, env = "PALOMAR_ALLOW_HTTP_FLOW_ENDPOINTS")]
    pub allow_http_flow_endpoints: bool,
    /// Maximum retained media bytes (1 byte to 512 MiB).
    #[arg(long, env = "PALOMAR_MEDIA_STORE_BYTES", default_value_t = 134_217_728, value_parser = clap::value_parser!(u64).range(1..=536_870_912))]
    pub media_store_bytes: u64,
    #[arg(skip)]
    public_url: Option<reqwest::Url>,
    #[arg(skip)]
    allowed_origins: Vec<reqwest::Url>,
    /// Token accepted in strict mode. Set through the environment, not argv.
    #[arg(skip = SecretString::from("EMULATOR_TOKEN"))]
    token: SecretString,
    #[arg(skip = SecretString::from("emulator-app-secret"))]
    app_secret: SecretString,
}

/// Invalid startup configuration is reported before opening a listener.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error(
        "PALOMAR_TOKEN must be nonempty, contain no whitespace, and not start with palomar_scoped_"
    )]
    InvalidToken,
    #[error("PALOMAR_TOKEN must contain valid Unicode")]
    NonUnicodeToken,
    #[error("PALOMAR_APP_SECRET must be nonempty, valid Unicode, and at most 4096 bytes")]
    InvalidAppSecret,
    #[error("PALOMAR_PUBLIC_URL must be an HTTP(S) origin without credentials, query, or fragment")]
    InvalidPublicUrl,
    #[error(
        "PALOMAR_ALLOWED_ORIGINS must be comma-separated HTTP(S) origins without credentials, query, or fragment"
    )]
    InvalidAllowedOrigins,
}

impl Config {
    /// Resolve arguments and read the secret separately so clap never prints its value.
    ///
    /// # Errors
    /// Returns an error if the environment token is invalid.
    pub fn from_env() -> Result<Self, ConfigError> {
        let config = Self::parse();
        let config = match std::env::var("PALOMAR_TOKEN") {
            Ok(token) => config.with_token(token),
            Err(std::env::VarError::NotPresent) => Ok(config),
            Err(std::env::VarError::NotUnicode(_)) => Err(ConfigError::NonUnicodeToken),
        }?;
        let config = match std::env::var("PALOMAR_APP_SECRET") {
            Ok(secret) => config.with_app_secret(secret),
            Err(std::env::VarError::NotPresent) => Ok(config),
            Err(std::env::VarError::NotUnicode(_)) => Err(ConfigError::InvalidAppSecret),
        }?;
        let config = match std::env::var("PALOMAR_PUBLIC_URL") {
            Ok(url) => config.with_public_url(&url),
            Err(std::env::VarError::NotPresent) => Ok(config),
            Err(std::env::VarError::NotUnicode(_)) => Err(ConfigError::InvalidPublicUrl),
        }?;
        match std::env::var("PALOMAR_ALLOWED_ORIGINS") {
            Ok(origins) => config.with_allowed_origins(&origins),
            Err(std::env::VarError::NotPresent) => Ok(config),
            Err(std::env::VarError::NotUnicode(_)) => Err(ConfigError::InvalidAllowedOrigins),
        }
    }

    /// Override the webhook signing secret without exposing it through clap.
    ///
    /// # Errors
    /// Returns an error for empty secrets or values larger than 4096 bytes.
    pub fn with_app_secret(mut self, secret: String) -> Result<Self, ConfigError> {
        if secret.is_empty() || secret.len() > 4096 {
            return Err(ConfigError::InvalidAppSecret);
        }
        self.app_secret = secret.into();
        Ok(self)
    }

    /// Override the origin used for media URLs behind a reverse proxy. An empty value,
    /// as compose's `${VAR:-}` produces, means unset.
    ///
    /// # Errors
    /// Rejects URLs with paths, credentials, queries, or fragments.
    pub fn with_public_url(mut self, value: &str) -> Result<Self, ConfigError> {
        self.public_url = if value.trim().is_empty() {
            None
        } else {
            Some(crate::origin::parse(value).ok_or(ConfigError::InvalidPublicUrl)?)
        };
        Ok(self)
    }

    /// Accept further origins this instance is reached at (a LAN hostname next to the
    /// public URL, say). Media URLs and the advertised base URL still use the public URL.
    ///
    /// An empty value means unset, like an empty `PALOMAR_PUBLIC_URL`.
    ///
    /// # Errors
    /// Rejects any entry that is not a bare HTTP(S) origin, including an empty entry in a
    /// nonempty list.
    pub fn with_allowed_origins(mut self, value: &str) -> Result<Self, ConfigError> {
        if value.trim().is_empty() {
            self.allowed_origins = Vec::new();
            return Ok(self);
        }
        let origins = value
            .split(',')
            .map(|entry| crate::origin::parse(entry.trim()))
            .collect::<Option<Vec<_>>>()
            .ok_or(ConfigError::InvalidAllowedOrigins)?;
        self.allowed_origins = origins;
        Ok(self)
    }

    /// Origins accepted in addition to the public URL and loopback.
    pub(crate) fn allowed_origins(&self) -> &[reqwest::Url] {
        &self.allowed_origins
    }

    /// The origin clients should use: the public URL, or the listener with an
    /// unspecified bind address shown as loopback.
    #[must_use]
    pub fn base_url(&self) -> String {
        if let Some(url) = &self.public_url {
            return url.as_str().trim_end_matches('/').into();
        }
        let host = match self.host {
            IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(std::net::Ipv6Addr::LOCALHOST),
            host => host,
        };
        format!("http://{}", SocketAddr::new(host, self.port))
    }

    pub(crate) fn app_secret(&self) -> &str {
        self.app_secret.expose_secret()
    }

    /// Supply an isolated credential, including in tests without mutating the environment.
    ///
    /// # Errors
    /// Returns an error if the token is empty, contains whitespace, or uses the reserved scoped-token prefix.
    pub fn with_token(mut self, token: String) -> Result<Self, ConfigError> {
        if token.is_empty()
            || token.chars().any(char::is_whitespace)
            || token.starts_with(crate::credentials::PREFIX)
        {
            return Err(ConfigError::InvalidToken);
        }
        self.token = SecretString::from(token);
        Ok(self)
    }

    #[must_use]
    pub const fn address(&self) -> SocketAddr {
        SocketAddr::new(self.host, self.port)
    }

    // HMAC verification compares fixed-size tags in constant time; never compare secret bytes directly.
    fn matches_admin_token(&self, token: &str) -> bool {
        use hmac::{Hmac, Mac};
        type HmacSha256 = Hmac<sha2::Sha256>;
        let Ok(mut expected) = HmacSha256::new_from_slice(self.token.expose_secret().as_bytes())
        else {
            return false;
        };
        let Ok(mut candidate) = HmacSha256::new_from_slice(token.as_bytes()) else {
            return false;
        };
        expected.update(b"palomar-admin-token-comparison-v1");
        candidate.update(b"palomar-admin-token-comparison-v1");
        expected
            .verify_slice(&candidate.finalize().into_bytes())
            .is_ok()
    }

    pub(crate) fn accepts_token_in_mode(&self, token: &str, mode: AuthMode) -> bool {
        !token.is_empty()
            && !token.chars().any(char::is_whitespace)
            && (mode == AuthMode::Lenient || self.matches_admin_token(token))
    }
}

#[cfg(test)]
mod tests {
    use super::Config;
    use clap::{CommandFactory, FromArgMatches};

    fn config() -> Config {
        let matches = Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from(["palomar"]);
        Config::from_arg_matches(&matches).unwrap()
    }

    #[test]
    fn empty_public_url_and_allowed_origins_mean_unset() {
        let default = config().base_url();
        let config = config()
            .with_public_url("")
            .unwrap()
            .with_allowed_origins(" ")
            .unwrap();
        assert_eq!(config.base_url(), default);
        assert!(config.allowed_origins().is_empty());
        let config = config
            .with_public_url("https://palomar.example")
            .unwrap()
            .with_public_url("  ")
            .unwrap();
        assert_eq!(config.base_url(), default);
    }

    #[test]
    fn nonempty_values_are_still_validated() {
        assert!(config().with_public_url("ftp://palomar.example").is_err());
        assert!(config().with_allowed_origins("https://a.example,").is_err());
        let config = config()
            .with_allowed_origins("https://a.example, https://b.example")
            .unwrap();
        assert_eq!(config.allowed_origins().len(), 2);
    }
}
