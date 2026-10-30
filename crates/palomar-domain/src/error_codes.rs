//! Meta's documented descriptions for Cloud API error codes.
//!
//! Source: <https://developers.facebook.com/documentation/business-messaging/whatsapp/support/error-codes>,
//! checked 2026-10-29. Meta publishes a description for each code but titles for only a
//! few, so injected faults reuse these descriptions as `error_data.details` and take their
//! titles from [`title`].

/// The documented description for `code`, if Meta lists it.
#[must_use]
pub const fn description(code: u32) -> Option<&'static str> {
    Some(match code {
        0 => "We were unable to authenticate the app user.",
        1 => "Invalid request or possible server error.",
        2 => "Temporary due to downtime or due to being overloaded.",
        3 => "Capability or permissions issue.",
        4 => "The app has reached its API call rate limit.",
        10 | 131_005 => "Permission is either not granted or has been removed.",
        33 => "The business phone number has been deleted.",
        100 => "The request included one or more unsupported or misspelled parameters.",
        190 => "Your access token has expired.",
        200 => "No access token was provided.",
        368 | 131_031 => {
            "The WhatsApp Business Account associated with the app has been restricted or disabled for violating a platform policy."
        }
        80_007 => "The WhatsApp Business Account has reached its rate limit.",
        130_403 | 131_050 => "Unable to deliver the message.",
        130_429 => "Cloud API message throughput has been reached.",
        130_472 => "Message was not sent as part of an experiment.",
        130_497 => {
            "The WhatsApp Business Account is restricted from messaging to users in certain countries."
        }
        131_000 => "Message failed to send due to an unknown error.",
        131_008 => "The request is missing a required parameter.",
        131_009 => "One or more parameter values are invalid.",
        131_016 => "A service is temporarily unavailable.",
        131_021 => "Sender and recipient phone number is the same.",
        131_026 => "Unable to deliver message.",
        131_037 => {
            "The 555 business phone number used to send the request does not have an approved display name."
        }
        131_042 => "There was an error related to your payment method.",
        131_045 => "Message failed to send due to a phone number registration error.",
        131_047 => {
            "More than 24 hours have passed since the recipient last replied to the sender number."
        }
        131_048 => {
            "Message failed to send because there are restrictions on how many messages can be sent from this phone number."
        }
        131_049 => "This message was not delivered to maintain healthy ecosystem engagement.",
        131_051 => "Unsupported message type.",
        131_052 => "Unable to download the media sent by the user.",
        131_053 => "Unable to upload the media used in the message.",
        131_056 => {
            "Too many messages sent from the sender phone number to the same recipient phone number in a short period of time."
        }
        131_057 => "Business Account is in maintenance mode",
        131_064 => {
            "Message failed to send because this account has reached its messaging limit due to template classification violations."
        }
        132_000 => {
            "Variable parameter value count does not match the template's defined parameters."
        }
        132_001 => {
            "The template does not exist in the specified language or the template has not been approved."
        }
        132_005 => "Translated text is too long.",
        132_007 => "Template content violates a WhatsApp policy.",
        132_012 => "Variable parameter values formatted incorrectly.",
        132_015 => {
            "Template is paused due to low quality so it cannot be sent in a template message."
        }
        132_016 => {
            "Template has been paused too many times due to low quality and is now permanently disabled."
        }
        133_000 => "A previous deregistration attempt failed.",
        133_004 => "Server is temporarily unavailable.",
        133_005 => "Two-step verification PIN incorrect.",
        133_006 => "Phone number needs to be verified before registering.",
        133_008 => "Too many two-step verification PIN guesses for this phone number.",
        133_009 => "Two-step verification PIN was entered too quickly.",
        133_010 => "Phone number not registered on the WhatsApp Business Platform.",
        135_000 => {
            "Message failed to send because of an unknown error with your request parameters."
        }
        _ => return None,
    })
}

/// The title Palomar already returns for `code` from its own validation paths, so an
/// injected fault reads like the real error. Meta documents only some of these titles
/// (for example 130429 "Rate limit hit"); unlisted codes fall back to "Injected error".
#[must_use]
pub const fn title(code: u32) -> Option<&'static str> {
    Some(match code {
        4 => "Application request limit reached",
        100 => "Invalid parameter",
        190 => "Invalid OAuth access token",
        200 => "Permission denied",
        130_429 => "Rate limit hit",
        131_008 => "Required parameter is missing",
        131_009 => "Parameter value is not valid",
        131_026 => "Message undeliverable",
        131_047 => "Re-engagement message",
        131_051 => "Unsupported message type",
        131_053 => "Media upload error",
        132_000 => "Template parameter count mismatch",
        132_001 => "Template unavailable",
        132_005 => "Template text too long",
        132_012 => "Template parameter format mismatch",
        132_015 => "Template paused",
        132_016 => "Template disabled",
        133_010 => "Phone number is not registered",
        135_000 => "Generic user error",
        _ => return None,
    })
}

/// Injected faults read like the real error for codes Palomar already titles.
#[must_use]
pub const fn injected_title(code: u32) -> &'static str {
    match title(code) {
        Some(title) => title,
        None => "Injected error",
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn documented_codes_have_descriptions_and_unknown_codes_do_not() {
        assert_eq!(
            super::description(131_026),
            Some("Unable to deliver message.")
        );
        assert_eq!(super::description(42), None);
    }

    #[test]
    fn titles_reuse_the_emulator_titles_and_unknown_codes_have_none() {
        assert_eq!(super::title(131_026), Some("Message undeliverable"));
        assert_eq!(super::title(130_429), Some("Rate limit hit"));
        assert_eq!(super::title(131_049), None);
    }
}
