//! Message lifecycle rules and failures do not schedule work or render HTTP responses.
pub mod history;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Inbound,
    Outbound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageStatus {
    Accepted,
    Sent,
    Delivered,
    Read,
    /// The first play of a business voice message; follows `read`.
    Played,
    Failed,
}

impl MessageStatus {
    /// Whether a transition is allowed by the monotonic delivery lifecycle.
    #[must_use]
    pub fn can_advance_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Accepted, Self::Sent | Self::Failed)
                | (Self::Sent, Self::Delivered | Self::Failed)
                | (Self::Delivered, Self::Read)
                | (Self::Read, Self::Played)
        )
    }
    /// Delivered to the user's device, whether or not it has been read or played.
    #[must_use]
    pub const fn is_delivered(self) -> bool {
        matches!(self, Self::Delivered | Self::Read | Self::Played)
    }
    /// Advance only along a valid lifecycle edge; rejected transitions leave the status unchanged.
    pub fn transition_to(&mut self, next: Self) -> bool {
        if !self.can_advance_to(next) {
            return false;
        }
        *self = next;
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageType {
    Text,
    Template,
    Image,
    Document,
    Audio,
    Video,
    Sticker,
    Location,
    Contacts,
    Interactive,
    Reaction,
    /// A simulated user's tap on a template quick-reply button; inbound only.
    Button,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeliveryError {
    pub code: u32,
    pub title: Cow<'static, str>,
    pub message: Cow<'static, str>,
    pub error_data: DeliveryErrorData,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeliveryErrorData {
    pub details: Cow<'static, str>,
}

impl DeliveryError {
    #[must_use]
    pub const fn invalid_reaction() -> Self {
        Self {
            code: 131_009,
            title: Cow::Borrowed("Parameter value is not valid"),
            message: Cow::Borrowed("Parameter value is not valid"),
            error_data: DeliveryErrorData {
                details: Cow::Borrowed(
                    "Reaction target must be a retained, delivered message in this conversation within 30 days, and cannot be another reaction.",
                ),
            },
        }
    }

    #[must_use]
    pub const fn blocked() -> Self {
        Self {
            code: 131_026,
            title: Cow::Borrowed("Message undeliverable"),
            message: Cow::Borrowed("Message undeliverable"),
            error_data: DeliveryErrorData {
                details: Cow::Borrowed("The user is blocked by this business number."),
            },
        }
    }

    #[must_use]
    pub const fn injected(code: u32) -> Self {
        Self {
            code,
            title: Cow::Borrowed(crate::error_codes::injected_title(code)),
            message: Cow::Borrowed(crate::error_codes::injected_title(code)),
            error_data: DeliveryErrorData {
                details: Cow::Borrowed(match crate::error_codes::description(code) {
                    Some(details) => details,
                    None => "Fault injected by emulator.",
                }),
            },
        }
    }
    #[must_use]
    pub const fn undeliverable() -> Self {
        Self {
            code: 131_026,
            title: Cow::Borrowed("Message undeliverable"),
            message: Cow::Borrowed("Message undeliverable"),
            error_data: DeliveryErrorData {
                details: Cow::Borrowed("The recipient has no simulated session."),
            },
        }
    }
    #[must_use]
    pub const fn window_closed() -> Self {
        Self {
            code: 131_047,
            title: Cow::Borrowed("Re-engagement message"),
            message: Cow::Borrowed("Re-engagement message"),
            error_data: DeliveryErrorData {
                details: Cow::Borrowed("The 24-hour customer service window is closed."),
            },
        }
    }
}
