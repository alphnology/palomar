//! Reaction payloads reference retained conversation messages; invalid outbound targets fail asynchronously.

use crate::{
    engine::EngineError,
    model::{Db, MessageContent, MessageStatus},
    params::Params,
    rich_messages::RichContent,
};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

const MAX_AGE: u64 = 30 * 24 * 60 * 60;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reaction {
    pub message_id: String,
    pub emoji: String,
}
impl Reaction {
    pub fn parse(params: &Params) -> Result<Self, EngineError> {
        let object = params
            .object("reaction")?
            .ok_or(EngineError::Missing("reaction is required."))?;
        let value: Self =
            serde_json::from_value(serde_json::Value::Object(object)).map_err(|_| {
                EngineError::Invalid("Reaction requires message_id and emoji strings only.")
            })?;
        if value.message_id.is_empty()
            || value.message_id.len() > 256
            || value.message_id.chars().any(char::is_control)
            || !valid_emoji(&value.emoji)
        {
            return Err(EngineError::Invalid(
                "Use a bounded message ID and one non-ASCII grapheme (up to 128 bytes), or an empty emoji to remove a reaction.",
            ));
        }
        Ok(value)
    }
    pub fn valid_target(&self, db: &Db, phone: &str, user: &str, now: u64) -> bool {
        db.messages.iter().any(|message| {
            message.id == self.message_id
                && message.phone_number_id == phone
                && message.wa_id == user
                && matches!(
                    message.status,
                    MessageStatus::Delivered | MessageStatus::Read
                )
                && !matches!(
                    message.content,
                    MessageContent::Rich {
                        rich: RichContent::Reaction(_),
                        ..
                    }
                )
                && message
                    .timestamp
                    .parse::<u64>()
                    .is_ok_and(|time| time <= now && now - time <= MAX_AGE)
        })
    }
}
fn valid_emoji(value: &str) -> bool {
    value.is_empty()
        || (value.len() <= 128
            && !value.is_ascii()
            && !value
                .chars()
                .any(|ch| ch.is_control() || ch.is_whitespace())
            && value.graphemes(true).count() == 1)
}

#[cfg(test)]
mod tests {
    use super::valid_emoji;
    #[test]
    fn grapheme_validation_preserves_joiners_modifiers_flags_and_keycaps() {
        for value in ["", "👍", "👍🏽", "❤️", "👩‍👩‍👧‍👦", "🇲🇽", "1️⃣"]
        {
            assert!(valid_emoji(value), "{value:?}");
        }
        for value in [" ", "a", "thumbs up", "👍👍", "👍\n", "\0", "x👩‍💻"] {
            assert!(!valid_emoji(value), "{value:?}");
        }
    }
}
