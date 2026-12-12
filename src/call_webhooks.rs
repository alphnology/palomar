//! `calls` webhook values, shaped as Meta's Calling API reference documents them.
//!
//! Palomar emulates call signaling only: it is not a WebRTC peer, so the SDP it sends
//! is a fixed, syntactically valid audio offer that a browser accepts as a remote
//! description, but no media ever flows.

use serde_json::{Value, json};

use palomar_domain::calls::Ending;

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

/// The caller of a user-initiated call.
pub(crate) struct Caller<'a> {
    pub wa_id: &'a str,
    pub name: &'a str,
}

/// `connect` for a call a `WhatsApp` user places to the business, carrying the SDP offer.
pub(crate) fn user_connect(
    db: &Db,
    waba_id: &str,
    phone_id: &str,
    caller: &Caller<'_>,
    call_id: &str,
    timestamp: &str,
) -> Value {
    let mut value = base(db, waba_id, phone_id, caller);
    let mut call = user_call(db, waba_id, phone_id, caller, call_id, timestamp, "connect");
    call["session"] = json!({"sdp_type": "offer", "sdp": SDP_OFFER});
    value["calls"] = json!([call]);
    value
}

/// `terminate` for a user-initiated call. Meta reports every ending as `COMPLETED`;
/// only an answered call carries `start_time`, `end_time` and `duration`.
pub(crate) fn user_terminate(
    db: &Db,
    waba_id: &str,
    phone_id: &str,
    caller: &Caller<'_>,
    call_id: &str,
    ending: &Ending,
) -> Value {
    let mut value = base(db, waba_id, phone_id, caller);
    let timestamp = ending.timestamp.to_string();
    let mut call = user_call(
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
    value["calls"] = json!([call]);
    value
}

/// The automatic `call_permission_reply` message a user's call grants when callback
/// permission is enabled; its context is the call, as Meta's reference shows.
#[allow(
    clippy::too_many_arguments,
    reason = "Each value is a distinct field of the documented webhook."
)]
pub(crate) fn callback_permission(
    db: &Db,
    waba_id: &str,
    phone_id: &str,
    caller: &Caller<'_>,
    message_id: &str,
    call_id: &str,
    timestamp: u64,
    expires_at: u64,
) -> Value {
    let mut value = base(db, waba_id, phone_id, caller);
    let mut message = json!({
        "from": caller.wa_id,
        "id": message_id,
        "timestamp": timestamp.to_string(),
        "type": "interactive",
        "context": {"from": caller.wa_id, "id": call_id},
        "interactive": {
            "type": "call_permission_reply",
            "call_permission_reply": {
                "response": "accept",
                "is_permanent": false,
                "expiration_timestamp": expires_at.to_string(),
                "response_source": "automatic",
            },
        },
    });
    if let Some(user_id) = db.user_id(waba_id, caller.wa_id) {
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

fn user_call(
    db: &Db,
    waba_id: &str,
    phone_id: &str,
    caller: &Caller<'_>,
    call_id: &str,
    timestamp: &str,
    event: &str,
) -> Value {
    let mut call = json!({
        "id": call_id,
        "to": metadata(db, phone_id)["display_phone_number"],
        "from": caller.wa_id,
        "event": event,
        "timestamp": timestamp,
        "direction": "USER_INITIATED",
    });
    if let Some(user_id) = db.user_id(waba_id, caller.wa_id) {
        call["from_user_id"] = json!(user_id);
    }
    call
}
