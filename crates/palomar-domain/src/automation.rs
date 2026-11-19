//! Conversational automation: the welcome-message toggle, ice breakers and commands.
//!
//! Limits follow Meta's conversational components guide: up to 4 ice breakers of at
//! most 80 characters, up to 30 commands with names of at most 32 characters and hints
//! of at most 256 characters, no emojis, and command names unique per phone number.
//! Rules Meta does not document (for example, a character set for command names) are
//! deliberately not enforced.

use serde::{Deserialize, Serialize};

use crate::validation::ValidationError;

/// Most ice breakers (`prompts`) one business phone number can configure.
pub const MAX_PROMPTS: usize = 4;
/// Most characters in one ice breaker.
pub const MAX_PROMPT_CHARS: usize = 80;
/// Most commands one business phone number can configure.
pub const MAX_COMMANDS: usize = 30;
/// Most characters in a command name.
pub const MAX_COMMAND_NAME_CHARS: usize = 32;
/// Most characters in a command hint (`command_description`).
pub const MAX_COMMAND_DESCRIPTION_CHARS: usize = 256;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotCommand {
    pub command_name: String,
    pub command_description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationalAutomation {
    #[serde(default)]
    pub enable_welcome_message: bool,
    #[serde(default)]
    pub prompts: Vec<String>,
    #[serde(default)]
    pub commands: Vec<BotCommand>,
}

/// A validated change; omitted parts keep their configured values.
#[derive(Debug, Default)]
pub struct AutomationPatch {
    enable_welcome_message: Option<bool>,
    prompts: Option<Vec<String>>,
    commands: Option<Vec<BotCommand>>,
}

impl AutomationPatch {
    /// Validate a change against Meta's documented limits.
    ///
    /// # Errors
    /// Rejects an empty change, too many prompts or commands, over-long values,
    /// emojis, and duplicate command names.
    pub fn new(
        enable_welcome_message: Option<bool>,
        prompts: Option<Vec<String>>,
        commands: Option<Vec<BotCommand>>,
    ) -> Result<Self, ValidationError> {
        if enable_welcome_message.is_none() && prompts.is_none() && commands.is_none() {
            return Err(ValidationError(
                "Supply enable_welcome_message, prompts, or commands.",
            ));
        }
        if let Some(prompts) = &prompts {
            if prompts.len() > MAX_PROMPTS {
                return Err(ValidationError("At most 4 prompts are allowed."));
            }
            if prompts
                .iter()
                .any(|prompt| prompt.chars().count() > MAX_PROMPT_CHARS)
            {
                return Err(ValidationError(
                    "Each prompt can have at most 80 characters.",
                ));
            }
            if prompts.iter().any(|prompt| has_emoji(prompt)) {
                return Err(ValidationError("Prompts cannot contain emojis."));
            }
        }
        if let Some(commands) = &commands {
            if commands.len() > MAX_COMMANDS {
                return Err(ValidationError("At most 30 commands are allowed."));
            }
            for (index, command) in commands.iter().enumerate() {
                if command.command_name.chars().count() > MAX_COMMAND_NAME_CHARS {
                    return Err(ValidationError(
                        "Each command name can have at most 32 characters.",
                    ));
                }
                if command.command_description.chars().count() > MAX_COMMAND_DESCRIPTION_CHARS {
                    return Err(ValidationError(
                        "Each command description can have at most 256 characters.",
                    ));
                }
                if has_emoji(&command.command_name) || has_emoji(&command.command_description) {
                    return Err(ValidationError("Commands cannot contain emojis."));
                }
                if commands[..index]
                    .iter()
                    .any(|earlier| earlier.command_name == command.command_name)
                {
                    return Err(ValidationError("Command names must be unique."));
                }
            }
        }
        Ok(Self {
            enable_welcome_message,
            prompts,
            commands,
        })
    }

    pub(crate) fn apply(self, automation: &mut ConversationalAutomation) {
        if let Some(value) = self.enable_welcome_message {
            automation.enable_welcome_message = value;
        }
        if let Some(value) = self.prompts {
            automation.prompts = value;
        }
        if let Some(value) = self.commands {
            automation.commands = value;
        }
    }
}

/// Whether text contains an emoji: a pictograph, a regional-indicator flag, or an
/// emoji presentation/joiner sequence character.
fn has_emoji(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(
            u32::from(ch),
            0x1F000..=0x1FAFF
                | 0x2600..=0x27BF
                | 0x231A..=0x231B
                | 0x23E9..=0x23FA
                | 0x2B05..=0x2B07
                | 0x2B1B..=0x2B1C
                | 0x2B50
                | 0x2B55
                | 0x3030
                | 0x303D
                | 0x3297
                | 0x3299
                | 0x200D
                | 0x20E3
                | 0xFE0F
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(name: &str) -> BotCommand {
        BotCommand {
            command_name: name.into(),
            command_description: "Book a hotel".into(),
        }
    }

    #[test]
    fn limits_accept_the_documented_maximums() {
        let prompts = vec!["p".repeat(80); 4];
        let commands = (0..30)
            .map(|index| BotCommand {
                command_name: format!("{index:0>32}"),
                command_description: "d".repeat(256),
            })
            .collect();
        assert!(AutomationPatch::new(None, Some(prompts), Some(commands)).is_ok());
    }

    #[test]
    fn limits_reject_one_past_each_documented_maximum() {
        let cases = [
            AutomationPatch::new(None, Some(vec!["p".into(); 5]), None),
            AutomationPatch::new(None, Some(vec!["p".repeat(81)]), None),
            AutomationPatch::new(
                None,
                None,
                Some((0..31).map(|index| command(&index.to_string())).collect()),
            ),
            AutomationPatch::new(None, None, Some(vec![command(&"n".repeat(33))])),
            AutomationPatch::new(
                None,
                None,
                Some(vec![BotCommand {
                    command_name: "hotel".into(),
                    command_description: "d".repeat(257),
                }]),
            ),
        ];
        assert!(cases.iter().all(Result::is_err));
    }

    #[test]
    fn emojis_duplicates_and_empty_changes_are_rejected() {
        assert!(AutomationPatch::new(None, Some(vec!["Plan a trip ✈️".into()]), None).is_err());
        assert!(AutomationPatch::new(None, Some(vec!["Hi 😀".into()]), None).is_err());
        assert!(AutomationPatch::new(None, None, Some(vec![command("a"), command("a")])).is_err());
        assert!(AutomationPatch::new(None, None, None).is_err());
        assert!(AutomationPatch::new(None, Some(vec!["Café ñ — 50% off".into()]), None).is_ok());
    }

    #[test]
    fn patches_replace_only_supplied_parts() {
        let mut automation = ConversationalAutomation {
            enable_welcome_message: true,
            prompts: vec!["Plan a trip".into()],
            commands: vec![command("hotel")],
        };
        AutomationPatch::new(None, Some(Vec::new()), None)
            .unwrap()
            .apply(&mut automation);
        assert!(automation.enable_welcome_message);
        assert!(automation.prompts.is_empty());
        assert_eq!(automation.commands, vec![command("hotel")]);
    }
}
