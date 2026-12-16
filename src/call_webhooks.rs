//! `calls` webhook values, shaped as Meta's Calling API reference documents them.
//!
//! Palomar emulates call signaling only: it is not a WebRTC peer, so the SDP it sends
//! is a fixed, syntactically valid audio offer or answer that a browser accepts as a
//! remote description, but no media ever flows.

use serde_json::{Value, json};

use palomar_domain::calls::{Direction, Ending};

use crate::model::Db;
use crate::webhook::metadata;

/// An RFC 8866 audio offer (Opus over DTLS-SRTP with ICE) that browsers parse.
pub(crate) const SDP_OFFER: &str = "v=0\r\n\
o=- 4611731400430051336 2 IN IP4 127.0.0.1\r\n\
s=-\r\n\
t=0 0\r\n\
a=group:BUNDLE 0\r\n\
a=msid-semantic: WMS\r\n\
m=audio 9 UDP/TLS/RTP/SAVPF 111\r\n\
c=IN IP4 0.0.0.0\r\n\
a=rtcp:9 IN IP4 0.0.0.0\r\n\
a=ice-ufrag:pAlm\r\n\
a=ice-pwd:palomarcallingsignalonly\r\n\
a=ice-options:trickle\r\n\
a=fingerprint:sha-256 5A:1C:3E:9B:27:F0:44:8D:61:B2:7E:0F:93:C5:28:4A:D6:13:8F:E7:02:B9:5C:71:4E:A3:36:D8:0B:9F:E1:62\r\n\
a=setup:actpass\r\n\
a=mid:0\r\n\
a=sendrecv\r\n\
a=rtcp-mux\r\n\
a=rtpmap:111 opus/48000/2\r\n\
a=fmtp:111 minptime=10;useinbandfec=1\r\n";

/// The answer the user's phone gives to a business's offer: the offer's audio stream,
/// with the answerer taking the active DTLS role.
const SDP_ANSWER: &str = "v=0\r\n\
o=- 4611731400430051337 2 IN IP4 127.0.0.1\r\n\
s=-\r\n\
t=0 0\r\n\
a=group:BUNDLE 0\r\n\
a=msid-semantic: WMS\r\n\
m=audio 9 UDP/TLS/RTP/SAVPF 111\r\n\
c=IN IP4 0.0.0.0\r\n\
a=rtcp:9 IN IP4 0.0.0.0\r\n\
a=ice-ufrag:pAlm\r\n\
a=ice-pwd:palomarcallingsignalonly\r\n\
a=ice-options:trickle\r\n\
a=fingerprint:sha-256 5A:1C:3E:9B:27:F0:44:8D:61:B2:7E:0F:93:C5:28:4A:D6:13:8F:E7:02:B9:5C:71:4E:A3:36:D8:0B:9F:E1:62\r\n\
a=setup:active\r\n\
a=mid:0\r\n\
a=sendrecv\r\n\
a=rtcp-mux\r\n\
a=rtpmap:111 opus/48000/2\r\n\
a=fmtp:111 minptime=10;useinbandfec=1\r\n";

/// The `WhatsApp` user on a call: the caller of a user-initiated call, the callee of a
/// business-initiated one.
pub(crate) struct Caller<'a> {
    pub wa_id: &'a str,
    pub name: &'a str,
}

/// `connect` for a call a `WhatsApp` user places to the business, carrying the SDP offer
/// and, for a call placed from a call button, the button's payload as `cta_payload`.
pub(crate) fn user_connect(
    db: &Db,
    waba_id: &str,
    phone_id: &str,
    caller: &Caller<'_>,
    (call_id, cta_payload): (&str, Option<&str>),
    timestamp: &str,
) -> Value {
    let mut value = base(db, waba_id, phone_id, caller);
    let mut call = call(
        db,
        waba_id,
        phone_id,
        caller,
        (call_id, Direction::UserInitiated),
        timestamp,
        "connect",
    );
    if let Some(payload) = cta_payload {
        call["cta_payload"] = json!(payload);
    }
    call["session"] = json!({"sdp_type": "offer", "sdp": SDP_OFFER});
    value["calls"] = json!([call]);
    value
}

/// `connect` for a call the business placed, carrying the user's SDP answer.
pub(crate) fn business_connect(
    db: &Db,
    waba_id: &str,
    phone_id: &str,
    callee: &Caller<'_>,
    call_id: &str,
    timestamp: u64,
    callback_data: Option<&str>,
) -> Value {
    let mut value = base(db, waba_id, phone_id, callee);
    let mut call = call(
        db,
        waba_id,
        phone_id,
        callee,
        (call_id, Direction::BusinessInitiated),
        &timestamp.to_string(),
        "connect",
    );
    call["session"] = json!({"sdp_type": "answer", "sdp": SDP_ANSWER});
    if let Some(data) = callback_data {
        call["biz_opaque_callback_data"] = json!(data);
    }
    value["calls"] = json!([call]);
    value
}

/// A business-initiated call's progress: `RINGING`, `ACCEPTED` or `REJECTED`.
pub(crate) fn call_status(
    db: &Db,
    waba_id: &str,
    phone_id: &str,
    (call_id, wa_id): (&str, &str),
    status: &str,
    timestamp: u64,
    callback_data: Option<&str>,
) -> Value {
    let mut entry = json!({
        "id": call_id,
        "type": "call",
        "status": status,
        "timestamp": timestamp.to_string(),
        "recipient_id": wa_id,
    });
    if let Some(user_id) = db.user_id(waba_id, wa_id) {
        entry["recipient_user_id"] = json!(user_id);
    }
    if let Some(data) = callback_data {
        entry["biz_opaque_callback_data"] = json!(data);
    }
    json!({"messaging_product": "whatsapp", "metadata": metadata(db, phone_id), "statuses": [entry]})
}

/// `terminate`. Meta reports every ending as `COMPLETED`; only an answered call carries
/// `start_time`, `end_time` and `duration`.
pub(crate) fn terminate(
    db: &Db,
    waba_id: &str,
    phone_id: &str,
    caller: &Caller<'_>,
    call_id: (&str, Direction),
    ending: &Ending,
) -> Value {
    let mut value = base(db, waba_id, phone_id, caller);
    let timestamp = ending.timestamp.to_string();
    let mut call = call(
        db,
        waba_id,
        phone_id,
        caller,
        call_id,
        &timestamp,
        "terminate",
    );
    call["status"] = json!("COMPLETED");
    if let Some((start, end, duration)) = ending.answered {
        call["start_time"] = json!(start.to_string());
        call["end_time"] = json!(end.to_string());
        call["duration"] = json!(duration);
    }
    if let Some(data) = &ending.biz_opaque_callback_data {
        call["biz_opaque_callback_data"] = json!(data);
    }
    if let Some(payload) = &ending.cta_payload {
        call["cta_payload"] = json!(payload);
    }
    value["calls"] = json!([call]);
    value
}

/// An automatic `call_permission_reply` message: the temporary permission a user's call
/// grants with callback permission enabled (its context is the call, as Meta's
/// reference shows), or the revocation after 4 unanswered business-initiated calls.
pub(crate) fn automatic_permission_reply(
    db: &Db,
    waba_id: &str,
    phone_id: &str,
    user: &Caller<'_>,
    (message_id, timestamp): (&str, u64),
    granted: Option<(&str, u64)>,
) -> Value {
    let mut value = base(db, waba_id, phone_id, user);
    let reply = match granted {
        Some((_, expires_at)) => json!({
            "response": "accept",
            "is_permanent": false,
            "expiration_timestamp": expires_at.to_string(),
            "response_source": "automatic",
        }),
        None => json!({"response": "reject", "response_source": "automatic"}),
    };
    let mut message = json!({
        "from": user.wa_id,
        "id": message_id,
        "timestamp": timestamp.to_string(),
        "type": "interactive",
        "interactive": {"type": "call_permission_reply", "call_permission_reply": reply},
    });
    if let Some((call_id, _)) = granted {
        message["context"] = json!({"from": user.wa_id, "id": call_id});
    }
    if let Some(user_id) = db.user_id(waba_id, user.wa_id) {
        message["from_user_id"] = json!(user_id);
    }
    value["messages"] = json!([message]);
    value
}

fn base(db: &Db, waba_id: &str, phone_id: &str, caller: &Caller<'_>) -> Value {
    let mut contact = json!({"profile": {"name": caller.name}, "wa_id": caller.wa_id});
    if let Some(user_id) = db.user_id(waba_id, caller.wa_id) {
        contact["user_id"] = json!(user_id);
    }
    json!({"messaging_product": "whatsapp", "metadata": metadata(db, phone_id), "contacts": [contact]})
}

fn call(
    db: &Db,
    waba_id: &str,
    phone_id: &str,
    user: &Caller<'_>,
    (call_id, direction): (&str, Direction),
    timestamp: &str,
    event: &str,
) -> Value {
    let business = metadata(db, phone_id)["display_phone_number"].clone();
    let user_id = db.user_id(waba_id, user.wa_id);
    let mut call = json!({"id": call_id, "event": event, "timestamp": timestamp});
    match direction {
        Direction::UserInitiated => {
            call["direction"] = json!("USER_INITIATED");
            call["from"] = json!(user.wa_id);
            call["to"] = business;
            if let Some(user_id) = user_id {
                call["from_user_id"] = json!(user_id);
            }
        }
        Direction::BusinessInitiated => {
            call["direction"] = json!("BUSINESS_INITIATED");
            call["from"] = business;
            call["to"] = json!(user.wa_id);
            if let Some(user_id) = user_id {
                call["to_user_id"] = json!(user_id);
            }
        }
    }
    call
}
