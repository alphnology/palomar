//! Strict, bounded RFC 7578 subset for one file and scalar Graph fields (or scalar fields only);
//! never decode file bytes as text.

use std::collections::BTreeMap;

use axum::body::Bytes;
use serde_json::{Map, Value};

use crate::media::MediaError;

pub(crate) struct Upload {
    pub fields: Map<String, Value>,
    pub filename: String,
    pub content_type: Option<String>,
    pub data: Bytes,
}

/// Form fields of `POST /{phone}/media`. `description` is accepted and not kept: Meta
/// documents it for voicemail announcements and never returns it.
pub(crate) const MEDIA_FIELDS: &[&str] = &[
    "messaging_product",
    "type",
    "access_token",
    "use_case",
    "description",
];

pub(crate) fn decode(body: &Bytes, content_type: &str) -> Result<Upload, MediaError> {
    decode_fields(body, content_type, MEDIA_FIELDS)
}

pub(crate) fn decode_fields(
    body: &Bytes,
    content_type: &str,
    allowed: &[&str],
) -> Result<Upload, MediaError> {
    let (fields, file) = parts(body, content_type, allowed, true)?;
    let (filename, content_type, data) =
        file.ok_or(MediaError::Invalid("A file part is required."))?;
    Ok(Upload {
        fields,
        filename,
        content_type,
        data,
    })
}

/// Decode a multipart form that carries only scalar text fields, such as the business
/// encryption key, which Meta's reference documents as `multipart/form-data`.
pub(crate) fn decode_text_fields(
    body: &Bytes,
    content_type: &str,
    allowed: &[&str],
) -> Result<Map<String, Value>, MediaError> {
    parts(body, content_type, allowed, false).map(|(fields, _)| fields)
}

type FilePart = (String, Option<String>, Bytes);

fn parts(
    body: &Bytes,
    content_type: &str,
    allowed: &[&str],
    accept_file: bool,
) -> Result<(Map<String, Value>, Option<FilePart>), MediaError> {
    let mime: mime::Mime = content_type.parse().map_err(|_| invalid())?;
    if mime.essence_str() != "multipart/form-data" {
        return Err(invalid());
    }
    let boundary = mime.get_param("boundary").ok_or_else(invalid)?.as_str();
    if boundary.is_empty()
        || boundary.len() > 70
        || boundary.ends_with(' ')
        || !boundary
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"'()+_,-./:=? ".contains(&byte))
    {
        return Err(invalid());
    }
    let opening = format!("--{boundary}\r\n");
    if !body.starts_with(opening.as_bytes()) {
        return Err(invalid());
    }
    let delimiter = format!("\r\n--{boundary}");
    let mut cursor = opening.len();
    let mut fields = Map::new();
    let mut file = None;
    for _ in 0..8 {
        let header_end = memchr::memmem::find(&body[cursor..], b"\r\n\r\n")
            .filter(|offset| *offset <= 8192)
            .ok_or_else(invalid)?
            + cursor;
        let headers = headers(&body[cursor..header_end])?;
        let disposition = headers.get("content-disposition").ok_or_else(invalid)?;
        let attributes = disposition_attributes(disposition)?;
        let name = attributes.get("name").ok_or_else(invalid)?;
        let data_start = header_end + 4;
        let data_end = delimiter_at(body, data_start, delimiter.as_bytes()).ok_or_else(invalid)?;
        let bytes = &body[data_start..data_end];
        if accept_file && name == "file" {
            if file.is_some() {
                return Err(MediaError::Invalid("Upload exactly one file."));
            }
            let filename = attributes
                .get("filename")
                .ok_or(MediaError::Invalid("The file part requires a filename."))?;
            let filename = filename.rsplit(['/', '\\']).next().unwrap_or_default();
            if filename.is_empty()
                || matches!(filename, "." | "..")
                || filename.len() > 255
                || filename.chars().any(char::is_control)
            {
                return Err(MediaError::Invalid(
                    "Filename must contain 1–255 bytes without control characters.",
                ));
            }
            // Copy only the file, so credentials in multipart fields cannot remain in stored backing bytes.
            file = Some((
                filename.to_owned(),
                headers.get("content-type").cloned(),
                Bytes::copy_from_slice(bytes),
            ));
        } else {
            if !allowed.contains(&name.as_str())
                || attributes.contains_key("filename")
                || bytes.len() > 8192
                || fields.contains_key(name)
            {
                return Err(invalid());
            }
            let text = std::str::from_utf8(bytes).map_err(|_| invalid())?;
            fields.insert(name.clone(), Value::String(text.into()));
        }
        cursor = data_end + delimiter.len();
        if body[cursor..].starts_with(b"--") {
            if !matches!(&body[cursor + 2..], b"" | b"\r\n") {
                return Err(invalid());
            }
            return Ok((fields, file));
        }
        if !body[cursor..].starts_with(b"\r\n") {
            return Err(invalid());
        }
        cursor += 2;
    }
    Err(MediaError::Invalid(
        "Multipart uploads are limited to eight parts.",
    ))
}

fn delimiter_at(body: &[u8], start: usize, delimiter: &[u8]) -> Option<usize> {
    let mut search = start;
    while let Some(offset) = memchr::memmem::find(&body[search..], delimiter) {
        let position = search + offset;
        let tail = &body[position + delimiter.len()..];
        if tail.starts_with(b"\r\n") || tail == b"--" || tail.starts_with(b"--\r\n") {
            return Some(position);
        }
        search = position + 1;
    }
    None
}

fn headers(bytes: &[u8]) -> Result<BTreeMap<String, String>, MediaError> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    let mut headers = BTreeMap::new();
    for line in text.split("\r\n") {
        let (name, value) = line.split_once(':').ok_or_else(invalid)?;
        if headers.len() == 16
            || name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            || value.contains(['\r', '\n', '\0'])
        {
            return Err(invalid());
        }
        let name = name.to_ascii_lowercase();
        // RFC 7578 deprecates Content-Transfer-Encoding, but common clients (Ruby's
        // multipart-post, used by Faraday) still send `binary`. The identity encodings
        // leave the bytes as they are; encodings that would need decoding are refused.
        if name == "content-transfer-encoding"
            && !["binary", "8bit", "7bit"]
                .iter()
                .any(|identity| value.trim().eq_ignore_ascii_case(identity))
        {
            return Err(invalid());
        }
        if headers.insert(name, value.trim().into()).is_some() {
            return Err(invalid());
        }
    }
    Ok(headers)
}

fn disposition_attributes(value: &str) -> Result<BTreeMap<String, String>, MediaError> {
    let (kind, mut rest) = value.split_once(';').ok_or_else(invalid)?;
    if !kind.trim().eq_ignore_ascii_case("form-data") {
        return Err(invalid());
    }
    let mut result = BTreeMap::new();
    loop {
        rest = rest.trim_start();
        let (key, after) = rest.split_once('=').ok_or_else(invalid)?;
        let key = key.trim().to_ascii_lowercase();
        if key.is_empty()
            || !key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return Err(invalid());
        }
        rest = after.trim_start();
        let decoded;
        if let Some(quoted) = rest.strip_prefix('"') {
            let mut output = String::new();
            let mut escaped = false;
            let mut end = None;
            for (index, character) in quoted.char_indices() {
                if escaped {
                    output.push(character);
                    escaped = false;
                } else if character == '\\' {
                    escaped = true;
                } else if character == '"' {
                    end = Some(index + 1);
                    break;
                } else {
                    output.push(character);
                }
            }
            let end = end.ok_or_else(invalid)?;
            rest = &quoted[end..];
            decoded = output;
        } else {
            let end = rest.find(';').unwrap_or(rest.len());
            decoded = rest[..end].trim().to_owned();
            rest = &rest[end..];
            if decoded.is_empty()
                || decoded.bytes().any(|byte| {
                    !byte.is_ascii_alphanumeric() && !b"!#$%&'*+-.^_`|~".contains(&byte)
                })
            {
                return Err(invalid());
            }
        }
        if result.insert(key, decoded).is_some() {
            return Err(invalid());
        }
        rest = rest.trim_start();
        if rest.is_empty() {
            return Ok(result);
        }
        rest = rest.strip_prefix(';').ok_or_else(invalid)?;
    }
}

fn invalid() -> MediaError {
    MediaError::Invalid("Malformed or unsupported multipart/form-data upload.")
}

/// Inspect only a bounded authentication preamble; a body-only token must precede the file.
pub(crate) fn authentication(
    prefix: &[u8],
    content_type: &str,
) -> Result<Option<String>, MediaError> {
    let mime: mime::Mime = content_type.parse().map_err(|_| invalid())?;
    if mime.essence_str() != "multipart/form-data" {
        return Err(invalid());
    }
    let boundary = mime.get_param("boundary").ok_or_else(invalid)?.as_str();
    if boundary.is_empty() || boundary.len() > 70 {
        return Err(invalid());
    }
    let opening = format!("--{boundary}\r\n");
    if prefix.len() < opening.len() {
        return if opening.as_bytes().starts_with(prefix) {
            Ok(None)
        } else {
            Err(invalid())
        };
    }
    if !prefix.starts_with(opening.as_bytes()) {
        return Err(invalid());
    }
    let delimiter = format!("\r\n--{boundary}");
    let mut cursor = opening.len();
    for _ in 0..8 {
        let Some(end) = memchr::memmem::find(&prefix[cursor..], b"\r\n\r\n") else {
            return Ok(None);
        };
        if end > 8192 {
            return Err(invalid());
        }
        let attributes = disposition_attributes(
            headers(&prefix[cursor..cursor + end])?
                .get("content-disposition")
                .ok_or_else(invalid)?,
        )?;
        let name = attributes.get("name").ok_or_else(invalid)?;
        if name == "file" {
            return Err(invalid());
        }
        let start = cursor + end + 4;
        let Some(end) = delimiter_at(prefix, start, delimiter.as_bytes()) else {
            return Ok(None);
        };
        if name == "access_token" {
            return Ok(Some(
                std::str::from_utf8(&prefix[start..end])
                    .map_err(|_| invalid())?
                    .to_owned(),
            ));
        }
        cursor = end + delimiter.len();
        if prefix.len() < cursor + 2 {
            return Ok(None);
        }
        if !prefix[cursor..].starts_with(b"\r\n") {
            return Err(invalid());
        }
        cursor += 2;
    }
    Err(invalid())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(contents: &[u8]) -> Bytes {
        let mut body = b"--bound\r\nContent-Disposition: form-data; name=\"file\"; filename=\"caf\xc3\xa9;name.txt\"\r\nContent-Type: text/plain\r\n\r\n".to_vec();
        body.extend_from_slice(contents);
        body.extend_from_slice(b"\r\n--bound--\r\n");
        Bytes::from(body)
    }

    #[test]
    fn preserves_binary_boundary_prefixes_and_quoted_utf8_names() {
        let content = b"\0\xff\r\n--bound-prefix\r\n--bound--not-a-delimiter";
        let upload = decode(&body(content), "multipart/form-data; boundary=bound").unwrap();
        assert_eq!(upload.data.as_ref(), content);
        assert_eq!(upload.filename, "caf\u{e9};name.txt");
    }

    #[test]
    fn accepts_identity_transfer_encodings_like_ruby_multipart_post() {
        let text = String::from_utf8(body(b"sample").to_vec()).unwrap();
        for encoding in ["binary", "8bit", "7bit", "BINARY"] {
            let case = text.replace(
                "Content-Type: text/plain",
                &format!("Content-Length: 6\r\nContent-Type: text/plain\r\nContent-Transfer-Encoding: {encoding}"),
            );
            assert!(
                decode(&Bytes::from(case), "multipart/form-data; boundary=bound").is_ok(),
                "{encoding} should be accepted"
            );
        }
        let quoted = text.replace(
            "Content-Type: text/plain",
            "Content-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable",
        );
        assert!(decode(&Bytes::from(quoted), "multipart/form-data; boundary=bound").is_err());
    }

    #[test]
    fn rejects_malformed_headers_boundaries_and_dispositions_without_panics() {
        let good = body(b"sample");
        let text = String::from_utf8(good.to_vec()).unwrap();
        let cases = [
            text.replace("name=\"file\"", "name=\"file\"; name=\"file\""),
            text.replace("name=\"file\"", "name=\"file\"; filename=\"other\""),
            text.replace(
                "Content-Type: text/plain",
                "Content-Type: text/plain\r\nContent-Type: image/png",
            ),
            text.replace(
                "Content-Type: text/plain",
                "Content-Transfer-Encoding: base64",
            ),
            text.replace("filename=\"caf\u{e9};name.txt\"", "filename=\"\""),
            text.replace("filename=\"caf\u{e9};name.txt\"", "filename=\"bad\0name\""),
            text.replace("--bound--\r\n", "--bound--\r\nepilogue"),
            text.replace("\r\n", "\n"),
        ];
        for case in cases {
            assert!(decode(&Bytes::from(case), "multipart/form-data; boundary=bound").is_err());
        }
        for end in 0..good.len() - 2 {
            assert!(decode(&good.slice(..end), "multipart/form-data; boundary=bound").is_err());
        }
        for kind in [
            "application/json",
            "multipart/form-data",
            "multipart/form-data; boundary=missing",
            "multipart/form-data; boundary=\"bad@boundary\"",
        ] {
            assert!(decode(&good, kind).is_err());
        }
    }

    #[test]
    fn rejects_duplicate_files_fields_and_excessive_headers() {
        let good = body(b"sample");
        let mut duplicate = good[..good.len() - b"--bound--\r\n".len()].to_vec();
        duplicate.extend_from_slice(&good);
        assert!(
            decode(
                &Bytes::from(duplicate),
                "multipart/form-data; boundary=bound"
            )
            .is_err()
        );
        let field =
            "--bound\r\nContent-Disposition: form-data; name=\"access_token\"\r\n\r\nsecret\r\n";
        let mut duplicate = format!("{field}{field}").into_bytes();
        duplicate.extend_from_slice(&good);
        assert!(
            decode(
                &Bytes::from(duplicate),
                "multipart/form-data; boundary=bound"
            )
            .is_err()
        );
        let huge = String::from_utf8(good.to_vec()).unwrap().replace(
            "Content-Type: text/plain",
            &format!("X-Padding: {}", "x".repeat(8193)),
        );
        assert!(decode(&Bytes::from(huge), "multipart/form-data; boundary=bound").is_err());
    }
}
