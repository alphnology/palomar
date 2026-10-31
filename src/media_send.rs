//! Resolve uploaded IDs under the message mutation lock; never retain bytes or fetch external URLs.

use serde::{Deserialize, Serialize};

use crate::{
    engine::EngineError,
    model::{Db, MessageContent, MessageType},
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MediaKind {
    Image,
    Document,
    Audio,
    Video,
    Sticker,
}
impl MediaKind {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "image" => Some(Self::Image),
            "document" => Some(Self::Document),
            "audio" => Some(Self::Audio),
            "video" => Some(Self::Video),
            "sticker" => Some(Self::Sticker),
            _ => None,
        }
    }
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Document => "document",
            Self::Audio => "audio",
            Self::Video => "video",
            Self::Sticker => "sticker",
        }
    }
    pub const fn message_type(self) -> MessageType {
        match self {
            Self::Image => MessageType::Image,
            Self::Document => MessageType::Document,
            Self::Audio => MessageType::Audio,
            Self::Video => MessageType::Video,
            Self::Sticker => MessageType::Sticker,
        }
    }
    fn matches(self, value: &str) -> bool {
        let essence = value.split(';').next().unwrap_or_default().trim();
        match self {
            Self::Image => matches!(essence, "image/jpeg" | "image/png"),
            Self::Sticker => essence == "image/webp",
            Self::Audio => matches!(
                essence,
                "audio/aac" | "audio/amr" | "audio/mpeg" | "audio/mp4" | "audio/ogg"
            ),
            Self::Video => matches!(essence, "video/mp4" | "video/3gpp" | "video/3gp"),
            Self::Document => matches!(
                essence,
                "text/plain"
                    | "application/pdf"
                    | "application/msword"
                    | "application/vnd.ms-excel"
                    | "application/vnd.ms-powerpoint"
                    | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                    | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
                    | "application/vnd.openxmlformats-officedocument.presentationml.presentation"
            ),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MediaInput {
    id: String,
    #[serde(default)]
    caption: Option<String>,
    #[serde(default)]
    filename: Option<String>,
}
#[derive(Debug)]
pub(crate) struct MediaSend {
    pub kind: MediaKind,
    pub input: MediaInput,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SentMedia {
    pub id: String,
    pub kind: MediaKind,
    pub filename: String,
    pub mime_type: String,
    pub sha256: String,
    pub file_size: u64,
}

/// Resolve an uploaded media ID owned by `phone` whose type suits `kind`.
pub(crate) fn uploaded(
    db: &Db,
    phone: &str,
    kind: MediaKind,
    id: &str,
    filename: Option<&str>,
) -> Result<SentMedia, EngineError> {
    let stored = db
        .media
        .get(id)
        .filter(|media| media.phone_number_id == phone)
        .ok_or(EngineError::Invalid(
            "Use an uploaded media ID owned by this business number.",
        ))?;
    if !kind.matches(&stored.mime_type) {
        return Err(EngineError::Invalid(
            "The uploaded MIME type does not match the message type.",
        ));
    }
    let filename = filename.map_or_else(
        || Ok(stored.filename.clone()),
        |name| validate_filename(name).map(str::to_owned),
    )?;
    Ok(SentMedia {
        id: stored.id.clone(),
        kind,
        filename,
        mime_type: stored.mime_type.clone(),
        sha256: stored.sha256.clone(),
        file_size: stored.file_size,
    })
}

impl MediaSend {
    pub fn resolve(self, db: &Db, phone: &str) -> Result<MessageContent, EngineError> {
        if self.input.caption.is_some()
            && matches!(self.kind, MediaKind::Audio | MediaKind::Sticker)
        {
            return Err(EngineError::Invalid(
                "Audio and sticker messages do not support captions.",
            ));
        }
        if self.input.filename.is_some() && self.kind != MediaKind::Document {
            return Err(EngineError::Invalid(
                "Only document messages support filename overrides.",
            ));
        }
        let body = self.input.caption.unwrap_or_default();
        if body.chars().count() > 1024
            || body
                .chars()
                .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t'))
        {
            return Err(EngineError::Invalid(
                "Captions must fit 1024 characters without control characters other than newline/tab.",
            ));
        }
        Ok(MessageContent::Media {
            body,
            media: uploaded(
                db,
                phone,
                self.kind,
                &self.input.id,
                self.input.filename.as_deref(),
            )?,
        })
    }
}

fn validate_filename(value: &str) -> Result<&str, EngineError> {
    if value.trim().is_empty()
        || value.len() > 255
        || matches!(value, "." | "..")
        || value.contains(['/', '\\'])
        || value.chars().any(char::is_control)
    {
        return Err(EngineError::Invalid(
            "Document filename must contain 1 to 255 bytes without path separators or control characters.",
        ));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{media::Media, model::PHONE_ID};

    fn input() -> MediaSend {
        MediaSend {
            kind: MediaKind::Document,
            input: MediaInput {
                id: "file".into(),
                caption: None,
                filename: None,
            },
        }
    }

    #[test]
    fn media_ids_are_scoped_to_the_owning_business_number() {
        let mut db = Db::seeded();
        db.media.insert(
            "file".into(),
            Media {
                id: "file".into(),
                phone_number_id: "other-phone".into(),
                filename: "sample.txt".into(),
                mime_type: "text/plain".into(),
                sha256: "a".repeat(64),
                file_size: 1,
                created_at: "1700000000".into(),
            },
        );
        assert!(input().resolve(&db, PHONE_ID).is_err());
        db.media.get_mut("file").unwrap().phone_number_id = PHONE_ID.into();
        assert!(input().resolve(&db, PHONE_ID).is_ok());
        assert!(input().resolve(&db, "other-phone").is_err());
    }
}
