//! Calling API call lifecycle, signaling only.
//!
//! A user-initiated call rings until the business pre-accepts, accepts or rejects it,
//! the user hangs up, or the ring timeout passes. A business-initiated call rings the
//! user until they answer or decline it, the business terminates it, or the ring timeout
//! passes. An answered call is ongoing until either side ends it. Every ending produces
//! exactly one terminate event; Meta reports all of them as `COMPLETED`, with
//! `start_time`, `end_time` and `duration` only when the call was answered.

use serde::{Deserialize, Serialize};

/// Meta lets the business answer for about 30 to 60 seconds after `connect`; Palomar
/// rings business-initiated calls for as long.
pub const RING_TIMEOUT_SECONDS: u64 = 45;

/// `biz_opaque_callback_data` is at most 512 characters.
pub const MAX_CALLBACK_DATA: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Direction {
    UserInitiated,
    BusinessInitiated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Not answered yet: by the business for a user-initiated call, by the user for a
    /// business-initiated one.
    Ringing,
    /// The business sent its SDP answer with `pre_accept`; media may connect, but the
    /// call is not answered until `accept`.
    PreAccepted,
    /// Answered; `start_time` is set.
    Ongoing,
    Ended,
}

/// Who or what ended the call, for the simulator and the activity log; Meta's terminate
/// webhook does not carry it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    BusinessRejected,
    BusinessTerminated,
    UserHungUp,
    /// The user declined a business-initiated call.
    UserDeclined,
    NotAnswered,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Call {
    pub id: String,
    pub phone_number_id: String,
    pub wa_id: String,
    pub direction: Direction,
    pub state: State,
    /// When `connect` was sent (UNIX seconds).
    pub created_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_time: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_time: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_reason: Option<EndReason>,
    /// The SDP answer given with `pre_accept`; `accept` must repeat it. Unused for a
    /// business-initiated call, whose answer Palomar sends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_sdp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub biz_opaque_callback_data: Option<String>,
    /// The `payload` of the call button a user-initiated call was placed from; Meta
    /// returns it as `cta_payload` in `connect` and `terminate`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cta_payload: Option<String>,
}

/// The terminate event an ending produces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ending {
    pub timestamp: u64,
    /// `start_time`, `end_time` and `duration`, present only for an answered call.
    pub answered: Option<(u64, u64, u64)>,
    pub biz_opaque_callback_data: Option<String>,
    pub cta_payload: Option<String>,
}

/// Why a business action was refused. The messages are the `error_data.details` Palomar
/// returns; Meta documents these cases without fixed wording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallError(pub &'static str);

/// A business action on a call through `POST /{phone}/calls`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    PreAccept {
        sdp: String,
    },
    Accept {
        sdp: String,
        callback_data: Option<String>,
    },
    Reject,
    Terminate,
}

impl Call {
    #[must_use]
    pub fn user_initiated(id: String, phone_number_id: String, wa_id: String, now: u64) -> Self {
        Self {
            id,
            phone_number_id,
            wa_id,
            direction: Direction::UserInitiated,
            state: State::Ringing,
            created_at: now,
            start_time: None,
            end_time: None,
            end_reason: None,
            answer_sdp: None,
            biz_opaque_callback_data: None,
            cta_payload: None,
        }
    }

    /// A call the business places with `connect`; it rings the user at once.
    #[must_use]
    pub fn business_initiated(
        id: String,
        phone_number_id: String,
        wa_id: String,
        now: u64,
        callback_data: Option<String>,
    ) -> Self {
        Self {
            direction: Direction::BusinessInitiated,
            biz_opaque_callback_data: callback_data,
            ..Self::user_initiated(id, phone_number_id, wa_id, now)
        }
    }

    #[must_use]
    pub fn active(&self) -> bool {
        self.state != State::Ended
    }

    /// Applies a business action. `Some(ending)` means the call ended and a terminate
    /// webhook is due.
    ///
    /// # Errors
    /// The action does not fit the call's state, or the accept SDP differs from the one
    /// given with `pre_accept`.
    pub fn act(&mut self, action: Action, now: u64) -> Result<Option<Ending>, CallError> {
        match (action, self.state) {
            (_, State::Ended) => Err(CallError("The call has already ended.")),
            (Action::Terminate, _) => Ok(Some(self.end(EndReason::BusinessTerminated, now))),
            (_, _) if self.direction == Direction::BusinessInitiated => Err(CallError(
                "Only terminate applies to a business-initiated call.",
            )),
            (Action::PreAccept { .. }, State::PreAccepted) => {
                Err(CallError("The call has already been pre-accepted."))
            }
            (Action::PreAccept { .. } | Action::Accept { .. } | Action::Reject, State::Ongoing) => {
                Err(CallError("The call is already in progress."))
            }
            (Action::PreAccept { sdp }, State::Ringing) => {
                self.answer_sdp = Some(sdp);
                self.state = State::PreAccepted;
                Ok(None)
            }
            (Action::Accept { sdp, callback_data }, State::Ringing | State::PreAccepted) => {
                if self.answer_sdp.as_ref().is_some_and(|given| *given != sdp) {
                    return Err(CallError(
                        "The accept SDP answer does not match the pre-accept SDP answer.",
                    ));
                }
                self.answer_sdp = Some(sdp);
                self.biz_opaque_callback_data = callback_data;
                self.state = State::Ongoing;
                self.start_time = Some(now);
                Ok(None)
            }
            (Action::Reject, State::Ringing | State::PreAccepted) => {
                Ok(Some(self.end(EndReason::BusinessRejected, now)))
            }
        }
    }

    /// The `WhatsApp` user answers a ringing business-initiated call.
    ///
    /// # Errors
    /// The call is user-initiated, or not ringing.
    pub fn answer(&mut self, now: u64) -> Result<(), CallError> {
        if self.direction != Direction::BusinessInitiated {
            return Err(CallError("Only a business-initiated call can be answered."));
        }
        if self.state != State::Ringing {
            return Err(CallError("The call is not ringing."));
        }
        self.state = State::Ongoing;
        self.start_time = Some(now);
        Ok(())
    }

    /// The `WhatsApp` user hangs up: an answered call, a call they placed, or a ringing
    /// business-initiated call, which declines it.
    ///
    /// # Errors
    /// The call has already ended.
    pub fn hang_up(&mut self, now: u64) -> Result<Ending, CallError> {
        if !self.active() {
            return Err(CallError("The call has already ended."));
        }
        let reason =
            if self.direction == Direction::BusinessInitiated && self.state == State::Ringing {
                EndReason::UserDeclined
            } else {
                EndReason::UserHungUp
            };
        Ok(self.end(reason, now))
    }

    /// A business-initiated call the user declined or missed; Meta counts these toward
    /// revoking the user's call permission.
    #[must_use]
    pub fn unanswered(&self) -> bool {
        self.direction == Direction::BusinessInitiated
            && matches!(
                self.end_reason,
                Some(EndReason::UserDeclined | EndReason::NotAnswered)
            )
    }

    /// Ends a call nobody answered in time; `None` when it was answered or ended already.
    pub fn ring_timeout(&mut self, now: u64) -> Option<Ending> {
        matches!(self.state, State::Ringing | State::PreAccepted)
            .then(|| self.end(EndReason::NotAnswered, now))
    }

    fn end(&mut self, reason: EndReason, now: u64) -> Ending {
        self.state = State::Ended;
        self.end_reason = Some(reason);
        let answered = self.start_time.map(|start| {
            self.end_time = Some(now);
            (start, now, now.saturating_sub(start))
        });
        Ending {
            timestamp: now,
            answered,
            biz_opaque_callback_data: self.biz_opaque_callback_data.clone(),
            cta_payload: self.cta_payload.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ringing() -> Call {
        Call::user_initiated("wacid.1".into(), "201".into(), "15550001".into(), 100)
    }

    fn accept(sdp: &str) -> Action {
        Action::Accept {
            sdp: sdp.into(),
            callback_data: Some("ticket-7".into()),
        }
    }

    #[test]
    fn answered_call_reports_start_end_and_duration_with_callback_data() {
        let mut call = ringing();
        assert_eq!(
            call.act(Action::PreAccept { sdp: "a".into() }, 101),
            Ok(None)
        );
        assert_eq!(call.act(accept("a"), 102), Ok(None));
        assert_eq!(call.state, State::Ongoing);
        let ending = call.act(Action::Terminate, 132).unwrap().unwrap();
        assert_eq!(ending.answered, Some((102, 132, 30)));
        assert_eq!(ending.biz_opaque_callback_data.as_deref(), Some("ticket-7"));
        assert_eq!(call.end_reason, Some(EndReason::BusinessTerminated));
        assert_eq!(
            call.act(Action::Terminate, 133),
            Err(CallError("The call has already ended."))
        );
    }

    #[test]
    fn accept_without_pre_accept_is_allowed_but_must_match_a_pre_accepted_answer() {
        let mut direct = ringing();
        assert_eq!(direct.act(accept("a"), 105), Ok(None));
        assert_eq!(direct.start_time, Some(105));

        let mut call = ringing();
        call.act(Action::PreAccept { sdp: "a".into() }, 101)
            .unwrap();
        assert!(call.act(accept("b"), 102).is_err());
        assert_eq!(call.state, State::PreAccepted);
    }

    #[test]
    fn unanswered_endings_carry_no_times() {
        let mut rejected = ringing();
        let ending = rejected.act(Action::Reject, 110).unwrap().unwrap();
        assert_eq!(ending.answered, None);
        assert_eq!(rejected.end_reason, Some(EndReason::BusinessRejected));

        let mut missed = ringing();
        missed
            .act(Action::PreAccept { sdp: "a".into() }, 101)
            .unwrap();
        assert_eq!(missed.ring_timeout(145).unwrap().answered, None);
        assert_eq!(missed.end_reason, Some(EndReason::NotAnswered));

        let mut hung_up = ringing();
        assert_eq!(hung_up.hang_up(103).unwrap().answered, None);
        assert!(hung_up.hang_up(104).is_err());
    }

    #[test]
    fn business_calls_are_answered_or_declined_by_the_user_and_only_terminated_by_the_business() {
        let placed = || {
            Call::business_initiated(
                "wacid.2".into(),
                "201".into(),
                "15550001".into(),
                100,
                Some("ticket-9".into()),
            )
        };
        let mut call = placed();
        assert!(call.act(accept("a"), 101).is_err());
        assert!(call.act(Action::Reject, 101).is_err());
        call.answer(105).unwrap();
        assert!(call.answer(106).is_err());
        let ending = call.act(Action::Terminate, 125).unwrap().unwrap();
        assert_eq!(ending.answered, Some((105, 125, 20)));
        assert_eq!(ending.biz_opaque_callback_data.as_deref(), Some("ticket-9"));
        assert!(!call.unanswered());

        let mut declined = placed();
        assert_eq!(declined.hang_up(103).unwrap().answered, None);
        assert_eq!(declined.end_reason, Some(EndReason::UserDeclined));
        assert!(declined.unanswered());

        let mut missed = placed();
        assert!(missed.ring_timeout(145).is_some());
        assert!(missed.unanswered());

        let mut cancelled = placed();
        cancelled.act(Action::Terminate, 104).unwrap();
        assert!(!cancelled.unanswered());
        assert!(ringing().answer(101).is_err());
    }

    #[test]
    fn answered_calls_cannot_be_re_answered_rejected_or_timed_out() {
        let mut call = ringing();
        call.act(accept("a"), 101).unwrap();
        assert!(call.act(Action::Reject, 102).is_err());
        assert!(call.act(accept("a"), 102).is_err());
        assert!(
            call.act(Action::PreAccept { sdp: "a".into() }, 102)
                .is_err()
        );
        assert_eq!(call.ring_timeout(146), None);
        assert_eq!(call.hang_up(161).unwrap().answered, Some((101, 161, 60)));
    }
}
