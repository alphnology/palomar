//! Shared bare-origin syntax; authority admission and browser policy remain in `request_policy`.

/// A bare HTTP(S) origin: no credentials, path, query, or fragment.
pub(crate) fn parse(value: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(value).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn bare_origins_reject_non_origin_components() {
        for valid in [
            "http://localhost",
            "https://example.test:4590",
            "http://[::1]:4590",
            "https://EXAMPLE.test:443/",
        ] {
            assert!(parse(valid).is_some(), "{valid}");
        }
        for invalid in [
            "",
            "not a url",
            "ftp://example.test",
            "https://user@example.test",
            "https://user:pass@example.test",
            "https://example.test/path",
            "https://example.test/?query",
            "https://example.test/#fragment",
            "https://[bad]",
        ] {
            assert!(parse(invalid).is_none(), "{invalid}");
        }
        assert_eq!(
            parse("https://EXAMPLE.test:443").unwrap().origin(),
            parse("https://example.test/").unwrap().origin()
        );
    }
}
