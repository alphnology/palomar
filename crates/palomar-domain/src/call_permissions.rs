//! Call permissions between one business number and one `WhatsApp` user.
//!
//! The user grants or declines permission by answering the business's latest
//! `call_permission_request`, by calling the business while callback permission is
//! enabled, or from the business profile. Temporary permissions last 7 days; permanent
//! ones last until revoked. Businesses may send at most 1 request per 24 hours and 2
//! per 7 days; a connected call resets those limits. A request can be answered (and the
//! answer changed) until 7 days after it was sent or last answered, and only while it is
//! the newest request. With permission, the business may connect 100 calls to the user
//! per 24 hours; 4 consecutive unanswered business-initiated calls revoke the permission.

use serde::{Deserialize, Serialize};

pub const PERMISSION_SECONDS: u64 = 7 * DAY;
const DAY: u64 = 24 * 60 * 60;
const REQUEST_SECONDS: u64 = 7 * DAY;
/// Request limits: (`time_period`, window in seconds, maximum sends).
pub const REQUEST_LIMITS: [(&str, u64, usize); 2] = [("PT24H", DAY, 1), ("P7D", 7 * DAY, 2)];
/// Connected business-initiated calls allowed per 24 hours (`138012` beyond).
pub const START_CALL_LIMIT: usize = 100;
/// Consecutive unanswered business-initiated calls that revoke the permission.
const UNANSWERED_REVOKE: u32 = 4;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permissions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<Grant>,
    /// When requests were sent, within the longest limit window.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requests_sent: Vec<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_request: Option<Request>,
    /// When business-initiated calls connected, within the last 24 hours.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls_connected: Vec<u64>,
    /// Business-initiated calls declined or missed since the last answered one.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unanswered_calls: u32,
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes the field by reference."
)]
const fn is_zero(count: &u32) -> bool {
    *count == 0
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub permanent: bool,
    /// UNIX seconds; `None` for a permanent permission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub message_id: String,
    pub sent_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_at: Option<u64>,
}

/// Why a business may not send a call permission request now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestRefusal {
    /// `138017`: the user already granted permanent permission.
    PermanentPermission,
    /// `138009`: the 24 hour or 7 day request limit is reached.
    Limit,
}

/// The user's answer to a request, or a decision made from the business profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Accept { permanent: bool },
    Reject,
}

impl Permissions {
    /// The permission in force at `now`, if any.
    #[must_use]
    pub fn active(&self, now: u64) -> Option<&Grant> {
        self.grant
            .as_ref()
            .filter(|grant| grant.permanent || grant.expires_at.is_some_and(|at| at > now))
    }

    /// Requests counted against each limit window at `now`.
    #[must_use]
    pub fn usage(&self, now: u64) -> [usize; 2] {
        REQUEST_LIMITS.map(|(_, window, _)| {
            self.requests_sent
                .iter()
                .filter(|sent| now.saturating_sub(**sent) < window)
                .count()
        })
    }

    /// # Errors
    /// The user granted permanent permission, or a request limit is reached.
    pub fn can_request(&self, now: u64) -> Result<(), RequestRefusal> {
        if self.active(now).is_some_and(|grant| grant.permanent) {
            return Err(RequestRefusal::PermanentPermission);
        }
        let usage = self.usage(now);
        if REQUEST_LIMITS
            .iter()
            .zip(usage)
            .any(|((_, _, maximum), used)| used >= *maximum)
        {
            return Err(RequestRefusal::Limit);
        }
        Ok(())
    }

    /// A request was sent; it replaces any earlier request.
    pub fn record_request(&mut self, message_id: String, now: u64) {
        let longest = REQUEST_LIMITS[1].1;
        self.requests_sent
            .retain(|sent| now.saturating_sub(*sent) < longest);
        self.requests_sent.push(now);
        self.latest_request = Some(Request {
            message_id,
            sent_at: now,
            answered_at: None,
        });
    }

    /// Records the user's answer. With `context`, it must name the newest request, and
    /// that request must not have expired. Returns the new permission's expiry, if any.
    ///
    /// # Errors
    /// The context does not name an answerable request.
    pub fn answer(
        &mut self,
        context: Option<&str>,
        answer: Answer,
        now: u64,
    ) -> Result<Option<u64>, &'static str> {
        if let Some(context) = context {
            let request = self
                .latest_request
                .as_mut()
                .filter(|request| request.message_id == context)
                .ok_or("The reply must answer the business's newest call permission request.")?;
            if now >= request.answered_at.unwrap_or(request.sent_at) + REQUEST_SECONDS {
                return Err("This call permission request has expired.");
            }
            request.answered_at = Some(now);
        }
        self.grant = match answer {
            Answer::Accept { permanent: true } => Some(Grant {
                permanent: true,
                expires_at: None,
            }),
            Answer::Accept { permanent: false } => Some(Grant {
                permanent: false,
                expires_at: Some(now + PERMISSION_SECONDS),
            }),
            Answer::Reject => None,
        };
        Ok(self.grant.as_ref().and_then(|grant| grant.expires_at))
    }

    /// The user called with callback permission enabled: a temporary permission starts
    /// now, unless a permanent one is in force. Returns its expiry when granted.
    pub fn callback(&mut self, now: u64) -> Option<u64> {
        if self.active(now).is_some_and(|grant| grant.permanent) {
            return None;
        }
        let expires_at = now + PERMISSION_SECONDS;
        self.grant = Some(Grant {
            permanent: false,
            expires_at: Some(expires_at),
        });
        Some(expires_at)
    }

    /// A connected call resets the request limits.
    pub fn connected_call(&mut self) {
        self.requests_sent.clear();
    }

    /// Business-initiated calls connected in the 24 hours before `now`.
    #[must_use]
    pub fn start_call_usage(&self, now: u64) -> usize {
        self.calls_connected
            .iter()
            .filter(|at| now.saturating_sub(**at) < DAY)
            .count()
    }

    /// The user answered a business-initiated call.
    pub fn business_call_answered(&mut self, now: u64) {
        self.connected_call();
        self.unanswered_calls = 0;
        self.calls_connected
            .retain(|at| now.saturating_sub(*at) < DAY);
        self.calls_connected.push(now);
    }

    /// The user declined or missed a business-initiated call. Returns `true` when this
    /// revoked the permission.
    pub fn business_call_unanswered(&mut self) -> bool {
        self.unanswered_calls += 1;
        if self.unanswered_calls < UNANSWERED_REVOKE {
            return false;
        }
        self.unanswered_calls = 0;
        self.grant.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_700_000_000;

    #[test]
    fn requests_are_limited_per_day_and_week_until_a_call_connects() {
        let mut permissions = Permissions::default();
        assert_eq!(permissions.can_request(NOW), Ok(()));
        permissions.record_request("wamid.1".into(), NOW);
        assert_eq!(
            permissions.can_request(NOW + DAY - 1),
            Err(RequestRefusal::Limit)
        );
        permissions.record_request("wamid.2".into(), NOW + DAY);
        assert_eq!(permissions.usage(NOW + DAY), [1, 2]);
        assert_eq!(
            permissions.can_request(NOW + 2 * DAY),
            Err(RequestRefusal::Limit)
        );
        assert_eq!(permissions.can_request(NOW + 7 * DAY), Ok(()));
        permissions.connected_call();
        assert_eq!(permissions.can_request(NOW + DAY + 1), Ok(()));
    }

    #[test]
    fn four_consecutive_unanswered_calls_revoke_and_an_answer_resets_the_count() {
        let mut permissions = Permissions::default();
        permissions.callback(NOW);
        for _ in 0..3 {
            assert!(!permissions.business_call_unanswered());
        }
        permissions.business_call_answered(NOW + 10);
        assert_eq!(permissions.start_call_usage(NOW + 10), 1);
        assert_eq!(permissions.start_call_usage(NOW + 10 + DAY), 0);
        for _ in 0..3 {
            assert!(!permissions.business_call_unanswered());
        }
        assert!(permissions.business_call_unanswered());
        assert_eq!(permissions.active(NOW + 20), None);
    }

    #[test]
    fn only_the_newest_unexpired_request_can_be_answered() {
        let mut permissions = Permissions::default();
        permissions.record_request("wamid.1".into(), NOW);
        permissions.record_request("wamid.2".into(), NOW + DAY);
        let accept = Answer::Accept { permanent: false };
        assert!(
            permissions
                .answer(Some("wamid.1"), accept, NOW + DAY)
                .is_err()
        );
        assert_eq!(
            permissions.answer(Some("wamid.2"), accept, NOW + DAY),
            Ok(Some(NOW + DAY + PERMISSION_SECONDS))
        );
        assert!(
            permissions
                .active(NOW + DAY + PERMISSION_SECONDS - 1)
                .is_some()
        );
        assert!(permissions.active(NOW + DAY + PERMISSION_SECONDS).is_none());
        // The answer can change until 7 days after the last answer.
        assert_eq!(
            permissions.answer(Some("wamid.2"), Answer::Reject, NOW + 7 * DAY),
            Ok(None)
        );
        assert_eq!(
            permissions.answer(Some("wamid.2"), accept, NOW + 14 * DAY),
            Err("This call permission request has expired.")
        );
    }

    #[test]
    fn permanent_permission_blocks_requests_and_survives_callbacks() {
        let mut permissions = Permissions::default();
        assert_eq!(
            permissions.answer(None, Answer::Accept { permanent: true }, NOW),
            Ok(None)
        );
        assert_eq!(
            permissions.can_request(NOW),
            Err(RequestRefusal::PermanentPermission)
        );
        assert_eq!(permissions.callback(NOW), None);
        assert!(
            permissions
                .active(NOW + 365 * DAY)
                .is_some_and(|grant| grant.permanent)
        );
        assert_eq!(permissions.answer(None, Answer::Reject, NOW), Ok(None));
        assert_eq!(permissions.callback(NOW), Some(NOW + PERMISSION_SECONDS));
    }
}
