//! Download media that a business sent by `link`, as Meta does before delivering it.
//!
//! Meta fetches the hosted file and fails the message with `131053` when it cannot use
//! it. Downloads are bounded (time, redirects, bytes, concurrency) and checked with the
//! same type and size rules as uploads. Bytes are hashed and dropped, never stored;
//! the simulator previews a linked file from its link.

use std::{sync::OnceLock, time::Duration};

use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use crate::{media::MediaError, media_send::MediaKind, model::DeliveryError};

/// Whole-download deadline, including redirects and the body.
const TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_REDIRECTS: usize = 5;
/// Meta's largest media type (documents) is 100 MB.
const MAX_BYTES: usize = 100 * 1024 * 1024;
/// Links accept `http` and `https` URLs up to this length (an emulator bound).
pub(crate) const MAX_LINK_CHARS: usize = 2048;

/// What a successful download tells the message about its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fetched {
    pub mime_type: String,
    pub sha256: String,
    pub file_size: u64,
}

/// Validate a link's form at acceptance; the download happens later.
pub(crate) fn valid_link(link: &str) -> bool {
    link.chars().count() <= MAX_LINK_CHARS
        && reqwest::Url::parse(link).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
        })
}

/// The last path segment of a link, used as a document's name when none is given.
pub(crate) fn link_filename(link: &str) -> String {
    reqwest::Url::parse(link)
        .ok()
        .and_then(|url| {
            url.path_segments()
                .and_then(|mut segments| segments.next_back().map(str::to_owned))
        })
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "file".into())
}

fn client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .timeout(TIMEOUT)
                .connect_timeout(CONNECT_TIMEOUT)
                .redirect(reqwest::redirect::Policy::limited(MAX_REDIRECTS))
                .user_agent("palomar-media-fetch")
                .build()
                .ok()
        })
        .as_ref()
        .ok_or_else(|| "The media downloader could not start.".to_owned())
}

/// At most four downloads run at once; the rest wait their turn.
fn permits() -> &'static Semaphore {
    static PERMITS: Semaphore = Semaphore::const_new(4);
    &PERMITS
}

/// Download `link` and check it suits `kind`. The error is the `error_data.details`
/// the failed status reports.
pub(crate) async fn fetch(link: &str, kind: MediaKind) -> Result<Fetched, String> {
    let _permit = permits()
        .acquire()
        .await
        .map_err(|_| "The media downloader is shutting down.".to_owned())?;
    let mut response = client()?.get(link).send().await.map_err(|error| {
        if error.is_timeout() {
            "Timed out downloading the media link.".to_owned()
        } else if error.is_redirect() {
            "The media link redirected too many times.".to_owned()
        } else {
            "Could not connect to the media link.".to_owned()
        }
    })?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("The media link returned HTTP {}.", status.as_u16()));
    }
    let declared = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BYTES as u64)
    {
        return Err(too_large());
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        if error.is_timeout() {
            "Timed out downloading the media link.".to_owned()
        } else {
            "The media link closed before the file finished downloading.".to_owned()
        }
    })? {
        if data.len() + chunk.len() > MAX_BYTES {
            return Err(too_large());
        }
        data.extend_from_slice(&chunk);
    }
    check(declared.as_deref(), link, kind, &data)
}

fn too_large() -> String {
    "The media file exceeds its supported size limit.".to_owned()
}

/// Apply the upload rules to downloaded bytes. A missing or generic Content-Type falls
/// back to the link's file extension.
fn check(
    declared: Option<&str>,
    link: &str,
    kind: MediaKind,
    data: &[u8],
) -> Result<Fetched, String> {
    let declared = declared
        .and_then(|value| value.parse::<mime::Mime>().ok())
        .filter(|mime| mime.essence_str() != "application/octet-stream");
    let mime = match declared {
        Some(mime) => mime,
        None => extension_mime(link)
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| "The media link did not say what type of file it is.".to_owned())?,
    };
    if !kind.matches(mime.essence_str()) {
        return Err(format!(
            "The media link is {}, which a {} message does not support.",
            mime.essence_str(),
            kind.as_str()
        ));
    }
    crate::media::validate_file(&mime, data).map_err(|error| match error {
        MediaError::TooLarge => too_large(),
        MediaError::Invalid(details) => details.to_owned(),
        _ => "The media file could not be used.".to_owned(),
    })?;
    Ok(Fetched {
        mime_type: mime.essence_str().to_owned(),
        sha256: format!("{:x}", Sha256::digest(data)),
        file_size: data.len() as u64,
    })
}

fn extension_mime(link: &str) -> Option<&'static str> {
    let name = link_filename(link).to_ascii_lowercase();
    let extension = name.rsplit_once('.')?.1;
    Some(match extension {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "aac" => "audio/aac",
        "amr" => "audio/amr",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" | "opus" => "audio/ogg",
        "mp4" => "video/mp4",
        "3gp" => "video/3gpp",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "doc" => "application/msword",
        "xls" => "application/vnd.ms-excel",
        "ppt" => "application/vnd.ms-powerpoint",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => return None,
    })
}

/// The failed status Meta sends when it cannot use a message's media.
pub(crate) fn upload_error(details: String) -> DeliveryError {
    let title = palomar_domain::error_codes::injected_title(131_053);
    DeliveryError {
        code: 131_053,
        title: title.into(),
        message: title.into(),
        error_data: crate::model::DeliveryErrorData {
            details: details.into(),
        },
    }
}

/// Every link a message's media must be downloaded from before it is sent: a media
/// message, a template media header, or an interactive media header.
pub(crate) fn pending(content: &crate::model::MessageContent) -> Vec<(MediaKind, String)> {
    use crate::model::MessageContent;
    match content {
        MessageContent::Media { media, .. } => media
            .link
            .clone()
            .filter(|_| media.mime_type.is_empty())
            .map(|link| (media.kind, link))
            .into_iter()
            .collect(),
        MessageContent::Template { template, .. } => match &template.header_attachment {
            Some(crate::template_send::HeaderAttachment::Link { kind, link, .. }) => {
                vec![(*kind, link.clone())]
            }
            _ => Vec::new(),
        },
        MessageContent::Rich {
            rich: crate::rich_messages::RichContent::Interactive(interactive),
            ..
        } => interactive.header_links(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

    #[test]
    fn links_must_be_web_urls_without_credentials() {
        assert!(valid_link("https://example.com/a.png"));
        assert!(valid_link("http://127.0.0.1:8080/files/a.pdf"));
        for bad in [
            "ftp://example.com/a.png",
            "https://user:pass@example.com/a.png",
            "not a url",
            "file:///etc/passwd",
        ] {
            assert!(!valid_link(bad), "{bad}");
        }
        assert!(!valid_link(&format!(
            "https://example.com/{}",
            "a".repeat(2048)
        )));
        assert_eq!(
            link_filename("https://example.com/docs/report.pdf?x=1"),
            "report.pdf"
        );
        assert_eq!(link_filename("https://example.com/"), "file");
    }

    #[test]
    fn downloads_follow_the_upload_rules() {
        let fetched = check(Some("image/png"), "https://e.test/x", MediaKind::Image, PNG).unwrap();
        assert_eq!(fetched.mime_type, "image/png");
        assert_eq!(fetched.file_size, PNG.len() as u64);
        // A generic type falls back to the extension.
        assert!(
            check(
                Some("application/octet-stream"),
                "https://e.test/x.png",
                MediaKind::Image,
                PNG
            )
            .is_ok()
        );
        assert!(check(None, "https://e.test/x", MediaKind::Image, PNG).is_err());
        // Wrong kind, wrong bytes.
        assert!(check(Some("image/png"), "https://e.test/x", MediaKind::Video, PNG).is_err());
        assert!(
            check(
                Some("image/jpeg"),
                "https://e.test/x",
                MediaKind::Image,
                PNG
            )
            .is_err()
        );
        let error = upload_error("why".into());
        assert_eq!(
            (error.code, error.title.as_ref()),
            (131_053, "Media upload error")
        );
    }
}
