//! `calling.audio` (extra SDP codecs) and `calling.voicemail` of the Calling settings.
//!
//! Opus is always on; `additional_codecs` may add `PCMA` and `PCMU`, and an empty list
//! removes them. Palomar's SDP is fixed and no audio flows, so the codecs are stored
//! and returned only.
//!
//! Voicemail needs `triggers` (`REJECT`, `TIMEOUT`) and an announcement when enabled;
//! `timeout_seconds` is 0 to 30. A `TIMEOUT` trigger without `timeout_seconds` is kept
//! as sent, because Meta documents the trigger as disabled in that case rather than as
//! an error. Meta does not say whether an update replaces or merges the stored
//! voicemail object; Palomar replaces it, as Meta documents for `call_hours`. Voicemail
//! is stored and returned, not acted on: calls are never answered with a recording.

use serde::{Deserialize, Serialize};

use super::Status;
use crate::validation::ValidationError;

/// Longest documented `timeout_seconds`.
pub const MAX_TIMEOUT_SECONDS: u8 = 30;

/// A G.711 codec that can be enabled next to Opus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Codec {
    #[serde(rename = "PCMA")]
    Pcma,
    #[serde(rename = "PCMU")]
    Pcmu,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Audio {
    #[serde(default)]
    pub additional_codecs: Vec<Codec>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Trigger {
    Reject,
    Timeout,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Announcement {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub announcement_media_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoicemailAudio {
    pub default: Announcement,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voicemail {
    pub status: Status,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<Trigger>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<VoicemailAudio>,
}

impl Voicemail {
    /// The uploaded announcement this configuration plays, if any.
    #[must_use]
    pub fn announcement(&self) -> Option<u64> {
        self.audio.as_ref()?.default.announcement_media_id
    }
}

/// `calling.audio` before validation.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioRequest {
    pub additional_codecs: Option<Vec<String>>,
}

/// `calling.voicemail` before validation.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoicemailRequest {
    pub status: String,
    pub triggers: Option<Vec<String>>,
    pub audio: Option<VoicemailAudioRequest>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoicemailAudioRequest {
    pub default: AnnouncementRequest,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnnouncementRequest {
    pub announcement_media_id: Option<MediaId>,
    pub timeout_seconds: Option<i64>,
}

/// Meta types the announcement ID as an integer; uploads return IDs as strings, so a
/// string of digits is accepted too.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum MediaId {
    Number(u64),
    Text(String),
}

/// A validated `audio` object.
#[derive(Debug)]
pub enum CodecChange {
    /// `audio` without `additional_codecs`: the stored list stays as it is.
    Keep,
    Set(Vec<Codec>),
}

pub(super) fn codecs(request: AudioRequest) -> Result<CodecChange, ValidationError> {
    let Some(values) = request.additional_codecs else {
        return Ok(CodecChange::Keep);
    };
    unique(values, |value| match value {
        "PCMA" => Ok(Codec::Pcma),
        "PCMU" => Ok(Codec::Pcmu),
        _ => Err(ValidationError(
            "audio additional_codecs accepts PCMA and PCMU.",
        )),
    })
    .map(CodecChange::Set)
}

pub(super) fn voicemail(request: VoicemailRequest) -> Result<Voicemail, ValidationError> {
    let status = Status::parse(
        &request.status,
        "voicemail status must be ENABLED or DISABLED.",
    )?;
    let triggers = request
        .triggers
        .map(|values| {
            unique(values, |value| match value {
                "REJECT" => Ok(Trigger::Reject),
                "TIMEOUT" => Ok(Trigger::Timeout),
                _ => Err(ValidationError(
                    "voicemail triggers accepts REJECT and TIMEOUT.",
                )),
            })
        })
        .transpose()?
        .unwrap_or_default();
    let audio = request
        .audio
        .map(|audio| announcement(audio.default))
        .transpose()?;
    if status == Status::Enabled {
        if triggers.is_empty() {
            return Err(ValidationError(
                "voicemail triggers needs at least one trigger when voicemail is ENABLED.",
            ));
        }
        if audio
            .as_ref()
            .is_none_or(|audio| audio.default.announcement_media_id.is_none())
        {
            return Err(ValidationError(
                "voicemail audio.default.announcement_media_id is required when voicemail is ENABLED.",
            ));
        }
    }
    Ok(Voicemail {
        status,
        triggers,
        audio,
    })
}

fn announcement(request: AnnouncementRequest) -> Result<VoicemailAudio, ValidationError> {
    let announcement_media_id = request
        .announcement_media_id
        .map(|id| match id {
            MediaId::Number(id) => Some(id),
            MediaId::Text(text) => text
                .bytes()
                .all(|byte| byte.is_ascii_digit())
                .then(|| text.parse().ok())
                .flatten(),
        })
        .map(|id| {
            id.ok_or(ValidationError(
                "voicemail announcement_media_id must be a media ID.",
            ))
        })
        .transpose()?;
    let timeout_seconds = request
        .timeout_seconds
        .map(|seconds| {
            u8::try_from(seconds)
                .ok()
                .filter(|seconds| *seconds <= MAX_TIMEOUT_SECONDS)
                .ok_or(ValidationError(
                    "voicemail timeout_seconds must be between 0 and 30.",
                ))
        })
        .transpose()?;
    Ok(VoicemailAudio {
        default: Announcement {
            announcement_media_id,
            timeout_seconds,
        },
    })
}

/// Parse each value and drop repeats, keeping the first occurrence's order.
fn unique<T: PartialEq>(
    values: Vec<String>,
    parse: impl Fn(&str) -> Result<T, ValidationError>,
) -> Result<Vec<T>, ValidationError> {
    let mut parsed = Vec::with_capacity(values.len());
    for value in values {
        let item = parse(&value)?;
        if !parsed.contains(&item) {
            parsed.push(item);
        }
    }
    Ok(parsed)
}
