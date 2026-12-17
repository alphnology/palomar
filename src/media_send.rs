//! Resolve uploaded IDs under the message mutation lock. Linked media is accepted as a
//! link and downloaded later by [`crate::media_links`], before the message is sent.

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
    pub(crate) fn matches(self, value: &str) -> bool {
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
    #[serde(default)]
    id: Option<String>,
    /// Hosted media; Meta downloads it before sending.
    #[serde(default)]
    link: Option<String>,
    #[serde(default)]
    caption: Option<String>,
    #[serde(default)]
    filename: Option<String>,
    /// Audio only: `true` marks a voice message (Meta requires Ogg/Opus but documents no
    /// rejection for other files, only failed transcription).
    #[serde(default)]
    voice: Option<bool>,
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
    /// Set for media sent by link. `id` is then empty, and the type, hash and size stay
    /// empty until the download succeeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// A voice message rather than a basic audio message (audio only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub voice: bool,
}

impl SentMedia {
    /// Linked media waiting for its download.
    pub(crate) fn pending_link(
        kind: MediaKind,
        link: String,
        filename: Option<&str>,
    ) -> Result<Self, EngineError> {
        let filename = filename.map_or_else(
            || Ok(crate::media_links::link_filename(&link)),
            |name| validate_filename(name).map(str::to_owned),
        )?;
        Ok(Self {
            id: String::new(),
            kind,
            filename,
            mime_type: String::new(),
            sha256: String::new(),
            file_size: 0,
            link: Some(link),
            voice: false,
        })
    }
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
    if stored.use_case.is_some() {
        return Err(EngineError::Invalid(
            "Media uploaded as a voicemail announcement cannot be sent as a message.",
        ));
    }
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
        link: None,
        voice: false,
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
        if self.input.voice.is_some() && self.kind != MediaKind::Audio {
            return Err(EngineError::Invalid(
                "Only audio messages support the voice flag.",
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
        let filename = self.input.filename.as_deref();
        let voice = self.input.voice.unwrap_or(false);
        let mut media = match (self.input.id, self.input.link) {
            (Some(id), None) => uploaded(db, phone, self.kind, &id, filename)?,
            (None, Some(link)) => {
                if !crate::media_links::valid_link(&link) {
                    return Err(EngineError::Invalid(
                        "A media link must be an http or https URL of at most 2048 characters.",
                    ));
                }
                SentMedia::pending_link(self.kind, link, filename)?
            }
            _ => {
                return Err(EngineError::Invalid(
                    "Supply exactly one of an uploaded media id or a link.",
                ));
            }
        };
        media.voice = voice;
        Ok(MessageContent::Media { body, media })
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
                id: Some("file".into()),
                link: None,
                caption: None,
                filename: None,
                voice: None,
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
                expires_at: None,
                use_case: None,
            },
        );
        assert!(input().resolve(&db, PHONE_ID).is_err());
        db.media.get_mut("file").unwrap().phone_number_id = PHONE_ID.into();
        assert!(input().resolve(&db, PHONE_ID).is_ok());
        assert!(input().resolve(&db, "other-phone").is_err());
    }
}
