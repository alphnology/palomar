//! Browser request isolation supplements Graph authentication; local admin endpoints remain trusted tooling.
use crate::{config::Config, errors::GraphError, state::RequestId};
use axum::{
    extract::Request,
    http::{Method, header, uri::Authority},
};

fn loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}
fn origin(text: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(text).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none())
    .then_some(url)
}
pub(crate) fn check(
    config: &Config,
    request: &Request,
    trace: &RequestId,
) -> Result<(), GraphError> {
    let reject = || GraphError::browser_request(trace);
    let readonly = matches!(*request.method(), Method::GET | Method::HEAD);
    // Health carries only service/version and must answer orchestrator probes by pod/service name.
    if readonly && matches!(request.uri().path(), "/health" | "/_palomar/health") {
        return Ok(());
    }
    let mut hosts = request.headers().get_all(header::HOST).iter();
    let header = hosts
        .next()
        .map(|host| host.to_str().map_err(|_| reject()))
        .transpose()?;
    if hosts.next().is_some() {
        return Err(reject());
    }
    let uri = request.uri().authority().map(Authority::as_str);
    if header
        .zip(uri)
        .is_some_and(|(host, authority)| !host.eq_ignore_ascii_case(authority))
    {
        return Err(reject());
    }
    let authority: Authority = header
        .or(uri)
        .ok_or_else(reject)?
        .parse()
        .map_err(|_| reject())?;
    if authority.as_str().contains('@') {
        return Err(reject());
    }
    let public = origin(&config.base_url()).ok_or_else(reject)?;
    let addressed = |trusted: &&reqwest::Url| {
        origin(&format!("{}://{authority}", trusted.scheme()))
            .is_some_and(|candidate| candidate.origin() == trusted.origin())
    };
    let named = std::iter::once(&public)
        .chain(config.allowed_origins())
        .find(addressed);
    if !loopback(authority.host()) && named.is_none() {
        return Err(reject());
    }
    let scheme = named.map_or("http", |trusted| trusted.scheme());
    let own = origin(&format!("{scheme}://{authority}")).ok_or_else(reject)?;
    let mut origins = request.headers().get_all(header::ORIGIN).iter();
    let browser_origin = origins
        .next()
        .map(|value| value.to_str().ok().and_then(origin));
    if origins.next().is_some() {
        return Err(reject());
    }
    let trusted_origin = match browser_origin {
        None => None,
        Some(None) => return Err(reject()),
        Some(Some(value)) => {
            let development = value.scheme() == "http"
                && value.port_or_known_default() == Some(5173)
                && value.host_str().is_some_and(loopback)
                && loopback(authority.host());
            if value.origin() != own.origin() && value.origin() != public.origin() && !development {
                return Err(reject());
            }
            Some(value)
        }
    };
    // Top-level document navigations carry no Origin; read-only routes are safe to open from links,
    // and the authority check above still blocks DNS rebinding.
    let fetch = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok());
    let navigation = readonly
        && fetch("sec-fetch-mode") == Some("navigate")
        && fetch("sec-fetch-dest") == Some("document");
    if let Some(site) = request.headers().get("sec-fetch-site") {
        let site = site.to_str().map_err(|_| reject())?;
        if !matches!(site, "same-origin" | "same-site" | "cross-site" | "none")
            || (matches!(site, "cross-site" | "same-site")
                && trusted_origin.is_none()
                && !navigation)
        {
            return Err(reject());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use clap::{CommandFactory, FromArgMatches};
    fn config() -> Config {
        let matches = Config::command()
            .mut_args(|arg| arg.env(None::<&str>))
            .get_matches_from(["palomar"]);
        Config::from_arg_matches(&matches).unwrap()
    }
    #[test]
    fn authorities_and_browser_origins_are_exact_not_suffix_matches() {
        let config = config().with_public_url("https://emulator.test").unwrap();
        for (host, origin, site, allowed) in [
            ("localhost:4590", None, None, true),
            ("127.0.0.1:59231", None, None, true),
            (
                "[::1]:4590",
                Some("http://[::1]:4590"),
                Some("same-origin"),
                true,
            ),
            (
                "localhost:4590",
                Some("http://localhost:5173"),
                Some("same-site"),
                true,
            ),
            (
                "emulator.test",
                Some("https://emulator.test"),
                Some("same-origin"),
                true,
            ),
            ("attacker.test", None, None, false),
            ("localhost.attacker.test", None, None, false),
            ("localhost:4590", Some("null"), None, false),
            (
                "localhost:4590",
                Some("https://evil.test"),
                Some("cross-site"),
                false,
            ),
            (
                "localhost:4590",
                Some("http://localhost:9999"),
                Some("same-site"),
                false,
            ),
            ("localhost:4590", None, Some("cross-site"), false),
        ] {
            let mut request = Request::builder()
                .uri("/_palomar/state")
                .header("host", host);
            if let Some(value) = origin {
                request = request.header("origin", value);
            }
            if let Some(value) = site {
                request = request.header("sec-fetch-site", value);
            }
            assert_eq!(
                check(
                    &config,
                    &request.body(Body::empty()).unwrap(),
                    &RequestId("policy".into())
                )
                .is_ok(),
                allowed,
                "{host} {origin:?}"
            );
        }
        assert!(
            check(
                &config,
                &Request::builder()
                    .uri("/_palomar/state")
                    .body(Body::empty())
                    .unwrap(),
                &RequestId("missing".into())
            )
            .is_err()
        );
    }
    #[test]
    fn allowed_origins_are_accepted_next_to_the_public_url() {
        for invalid in [
            "",
            "http://devbox:4590,",
            "http://devbox:4590/path",
            "ftp://devbox",
        ] {
            assert!(
                config().with_allowed_origins(invalid).is_err(),
                "{invalid:?}"
            );
        }
        let config = config()
            .with_public_url("http://10.0.0.5:4590")
            .unwrap()
            .with_allowed_origins("http://devbox:4590, https://emulator.test")
            .unwrap();
        for (host, origin, allowed) in [
            ("10.0.0.5:4590", None, true),
            ("devbox:4590", None, true),
            ("devbox:4590", Some("http://devbox:4590"), true),
            ("emulator.test", Some("https://emulator.test"), true),
            ("devbox:4591", None, false),
            ("devbox.attacker.test:4590", None, false),
            ("devbox:4590", Some("http://evil.test"), false),
        ] {
            let mut request = Request::builder()
                .method("POST")
                .uri("/_palomar/reset")
                .header("host", host);
            if let Some(value) = origin {
                request = request.header("origin", value);
            }
            assert_eq!(
                check(
                    &config,
                    &request.body(Body::empty()).unwrap(),
                    &RequestId("allowed".into())
                )
                .is_ok(),
                allowed,
                "{host} {origin:?}"
            );
        }
    }
    #[test]
    fn read_only_document_navigations_and_health_probes_are_allowed() {
        let config = config();
        let navigate = |method: &str, path: &str, host: &str, site: &str, dest: &str| {
            Request::builder()
                .method(method)
                .uri(path)
                .header("host", host)
                .header("sec-fetch-site", site)
                .header("sec-fetch-mode", "navigate")
                .header("sec-fetch-dest", dest)
                .body(Body::empty())
                .unwrap()
        };
        for (request, allowed) in [
            (
                navigate("GET", "/portal", "127.0.0.1:4590", "cross-site", "document"),
                true,
            ),
            (
                navigate(
                    "GET",
                    "/simulator?qr=1",
                    "localhost:4590",
                    "same-site",
                    "document",
                ),
                true,
            ),
            (
                navigate(
                    "HEAD",
                    "/portal",
                    "localhost:4590",
                    "cross-site",
                    "document",
                ),
                true,
            ),
            (
                navigate(
                    "POST",
                    "/_palomar/reset",
                    "localhost:4590",
                    "cross-site",
                    "document",
                ),
                false,
            ),
            (
                navigate("GET", "/portal", "localhost:4590", "cross-site", "iframe"),
                false,
            ),
            (
                navigate("GET", "/portal", "attacker.test", "cross-site", "document"),
                false,
            ),
        ] {
            let uri = request.uri().to_string();
            assert_eq!(
                check(&config, &request, &RequestId("navigate".into())).is_ok(),
                allowed,
                "{} {uri}",
                request.method()
            );
        }
        for (method, path, allowed) in [
            ("GET", "/_palomar/health", true),
            ("GET", "/health", true),
            ("GET", "/", false),
            ("HEAD", "/_palomar/health", true),
            ("GET", "/_palomar/state", false),
            ("POST", "/_palomar/reset", false),
        ] {
            let request = Request::builder()
                .method(method)
                .uri(path)
                .header("host", "palomar:4590")
                .body(Body::empty())
                .unwrap();
            assert_eq!(
                check(&config, &request, &RequestId("probe".into())).is_ok(),
                allowed,
                "{method} {path}"
            );
        }
    }
    #[test]
    fn rejects_duplicate_headers_and_conflicting_absolute_authorities() {
        let config = config();
        let requests = [
            Request::builder()
                .uri("/_palomar/state")
                .header("host", "localhost:4590")
                .header("host", "localhost:4590"),
            Request::builder()
                .uri("http://evil.test/_palomar/state")
                .header("host", "localhost:4590"),
            Request::builder()
                .uri("/_palomar/state")
                .header("host", "localhost:4590")
                .header("origin", "http://localhost:4590")
                .header("origin", "http://localhost:4590"),
            Request::builder()
                .uri("/_palomar/state")
                .header("host", "emulator.test:443"),
        ];
        for request in requests {
            assert!(
                check(
                    &config,
                    &request.body(Body::empty()).unwrap(),
                    &RequestId("ambiguous".into())
                )
                .is_err()
            );
        }
    }
}
