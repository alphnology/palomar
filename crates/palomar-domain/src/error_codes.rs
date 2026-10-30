//! Meta's documented descriptions for Cloud API error codes.
//!
//! Source: <https://developers.facebook.com/documentation/business-messaging/whatsapp/support/error-codes>,
//! checked 2026-10-29. Meta publishes a description for each code but titles for only a
//! few. Injected faults reuse each description as `error_data.details`, cut to its first
//! sentence where Meta continues with reasons or lists, and take their titles from
//! [`title`]. Codes above 999999 are omitted because faults cannot inject them.

/// The documented description for `code`, if Meta lists it.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "One arm per documented code keeps the table reviewable against Meta's reference."
)]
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
        368 => {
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
        131_031 => {
            "The WhatsApp Business Account associated with the app has been restricted or disabled for violating a platform policy, or we were unable to verify data included in the request against data set on the WhatsApp Business Account (e.g, the two-step pin included in the request is incorrect)."
        }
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
        131_055 => "Only marketing template messages are supported",
        131_057 => "Business Account is in maintenance mode",
        131_063 => {
            "Your template is categorized as Marketing, but marketing templates are currently disabled for your Cloud API configuration."
        }
        131_064 => {
            "Message failed to send because this account has reached its messaging limit due to template classification violations."
        }
        132_000 => {
            "The number of variable parameter values included in the request did not match the number of variable parameters defined in the template."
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
        132_018 => "There's an issue with the parameters in your template.",
        132_068 => "Flow is in blocked state.",
        132_069 => {
            "Flow is in throttled state and 10 messages using this flow were already sent in the last hour."
        }
        133_000 => "A previous deregistration attempt failed.",
        133_004 => "Server is temporarily unavailable.",
        133_005 => "Two-step verification PIN incorrect.",
        133_006 => "Phone number needs to be verified before registering.",
        133_008 => "Too many two-step verification PIN guesses for this phone number.",
        133_009 => "Two-step verification PIN was entered too quickly.",
        133_010 => "Phone number not registered on the WhatsApp Business Platform.",
        133_015 => {
            "The phone number you are attempting to register was recently deleted, and deletion has not yet completed."
        }
        133_016 => {
            "Registration or Deregistration failed because there were too many attempts for this phone number in a short period of time"
        }
        134_011 => {
            "Message failed to send because WhatsApp Payments terms of service acceptance is pending for this WhatsApp Business Account."
        }
        134_100 => "You're only able to send marketing messages on this API.",
        134_101 => {
            "When you send a message from a template, the template syncing process can take up to 10 minutes to complete."
        }
        134_102 => {
            "Please check your eligibility status to ensure you are onboarded or contact Meta's customer support."
        }
        135_000 => {
            "Message failed to send because of an unknown error with your request parameters."
        }
        200_005 => "Template insights are not available yet for this Messaging account.",
        200_006 => "Invalid operation. Template Insights cannot be disabled once enabled.",
        200_007 => "Template Insights have not been enabled for this WhatsApp Business Account",
        _ => return None,
    })
}

/// The title for `code`: Meta's documented title where the reference gives one (100,
/// 131009, 131055, 132018, 134100–134102, 200005–200007, and 130429 from its example),
/// otherwise the title Palomar already returns from its own validation paths. Unlisted
/// codes fall back to "Injected error".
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
        131_055 => "Method not allowed",
        132_000 => "Template parameter count mismatch",
        132_001 => "Template unavailable",
        132_005 => "Template text too long",
        132_012 => "Template parameter format mismatch",
        132_015 => "Template paused",
        132_016 => "Template disabled",
        132_018 => "Template validation error",
        133_010 => "Phone number is not registered",
        134_100 => "Only marketing messages supported",
        134_101 => "Your template is still syncing",
        134_102 => "Template unavailable for use",
        135_000 => "Generic user error",
        200_005 => "Template insights unavailable",
        200_006 => "Cannot disable template insights",
        200_007 => "Template Insights not enabled",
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
        // Codes that share a sentence elsewhere keep their own full first sentence.
        assert!(super::description(131_031).is_some_and(|text| text.ends_with("incorrect).")));
        assert_eq!(
            super::description(133_016),
            Some(
                "Registration or Deregistration failed because there were too many attempts for this phone number in a short period of time"
            )
        );
    }

    #[test]
    fn titles_reuse_the_emulator_titles_and_unknown_codes_have_none() {
        assert_eq!(super::title(131_026), Some("Message undeliverable"));
        assert_eq!(super::title(130_429), Some("Rate limit hit"));
        assert_eq!(super::title(132_018), Some("Template validation error"));
        assert_eq!(super::title(131_049), None);
    }
}
