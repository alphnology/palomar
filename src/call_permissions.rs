//! Call permissions per business number and user (`palomar_domain::call_permissions`):
//! the `call_permission_request` send checks, the user's `call_permission_reply`, the
//! automatic callback permission when a user calls, and `GET /{phone}/call_permissions`.
//! Permissions are checkpointed with the rest of the state.

use palomar_domain::call_permissions::{
    Permissions, REQUEST_LIMITS, RequestRefusal, START_CALL_LIMIT,
};
use serde_json::{Value, json};

use crate::{
    engine::{CallingCode, EngineError},
    interactive::{PermissionReply, PermissionResponse},
    model::{Db, MessageContent},
    rich_messages::RichContent,
};

pub(crate) fn permissions<'a>(db: &'a Db, phone: &str, wa_id: &str) -> Option<&'a Permissions> {
    db.call_permissions.get(phone)?.get(wa_id)
}

pub(crate) fn permissions_mut<'a>(db: &'a mut Db, phone: &str, wa_id: &str) -> &'a mut Permissions {
    db.call_permissions
        .entry(phone.into())
        .or_default()
        .entry(wa_id.into())
        .or_default()
}

pub(crate) fn calling_enabled(db: &Db, phone: &str) -> bool {
    db.phone_settings
        .get(phone)
        .is_some_and(|settings| settings.calling().enabled())
}

/// A free-form `call_permission_request` or a template with that component; Meta
/// counts both toward the same request limits.
pub(crate) fn is_request(content: &MessageContent) -> bool {
    match content {
        MessageContent::Rich {
            rich: RichContent::Interactive(interactive),
            ..
        } => matches!(
            interactive.action,
            crate::interactive::Action::CallPermission { .. }
        ),
        MessageContent::Template { template, .. } => template.call_permission_request,
        _ => false,
    }
}

/// A free-form `voice_call` message or a template with a call button.
pub(crate) fn is_call_button(content: &MessageContent) -> bool {
    call_button(content).is_some()
}

/// A call button's lifetime in minutes and its tracking payload. Meta: the free-form
/// button lasts 10080 minutes unless `ttl_minutes` says otherwise.
pub(crate) fn call_button(content: &MessageContent) -> Option<(u32, Option<&str>)> {
    use crate::template_send::{RenderedButton, VOICE_CALL_DEFAULT_TTL_MINUTES};
    match content {
        MessageContent::Rich {
            rich: RichContent::Interactive(interactive),
            ..
        } => match &interactive.action {
            crate::interactive::Action::VoiceCall { parameters, .. } => {
                let parameters = parameters.as_ref();
                Some((
                    parameters
                        .and_then(|parameters| parameters.ttl_minutes)
                        .and_then(|ttl| u32::try_from(ttl).ok())
                        .unwrap_or(VOICE_CALL_DEFAULT_TTL_MINUTES),
                    parameters.and_then(|parameters| parameters.payload.as_deref()),
                ))
            }
            _ => None,
        },
        MessageContent::Template { template, .. } => {
            template.buttons.iter().find_map(|button| match button {
                RenderedButton::VoiceCall {
                    ttl_minutes,
                    payload,
                    ..
                } => Some((*ttl_minutes, payload.as_deref())),
                _ => None,
            })
        }
        _ => None,
    }
}

/// The payload of the call button a user taps: a delivered call button message in
/// this conversation whose button has not expired, counting `ttl_minutes` from the
/// message's acceptance.
pub(crate) fn tapped_call_button(
    db: &Db,
    phone: &str,
    wa_id: &str,
    message_id: &str,
    now: u64,
) -> Result<Option<String>, EngineError> {
    let message = db
        .messages
        .iter()
        .find(|message| {
            message.id == message_id
                && message.phone_number_id == phone
                && message.wa_id == wa_id
                && message.direction == crate::model::Direction::Outbound
                && message.status.is_delivered()
        })
        .ok_or(EngineError::Invalid(
            "A call button tap must reference a retained, delivered message in this conversation.",
        ))?;
    let (ttl_minutes, payload) = call_button(&message.content).ok_or(EngineError::Invalid(
        "The referenced message has no call button.",
    ))?;
    let sent: u64 = message.timestamp.parse().unwrap_or_default();
    if now > sent.saturating_add(u64::from(ttl_minutes) * 60) {
        return Err(EngineError::Invalid("The call button has expired."));
    }
    Ok(payload.map(str::to_owned))
}

/// A business may send a request only with calling enabled, without a permanent
/// permission in force, and within the request limits.
pub(crate) fn check_request(
    db: &Db,
    phone: &str,
    wa_id: &str,
    now: u64,
) -> Result<(), EngineError> {
    if !calling_enabled(db, phone) {
        return Err(EngineError::Calling(CallingCode::Disabled));
    }
    permissions(db, phone, wa_id)
        .map_or(Ok(()), |permissions| permissions.can_request(now))
        .map_err(|refusal| {
            EngineError::Calling(match refusal {
                RequestRefusal::PermanentPermission => CallingCode::PermanentPermission,
                RequestRefusal::Limit => CallingCode::RequestLimit,
            })
        })
}

/// Applies the user's answer to a copy of their permissions and completes the reply
/// as Meta sends it. The caller stores the returned permissions once the message is
/// accepted.
pub(crate) fn answer(
    db: &Db,
    phone: &str,
    wa_id: &str,
    reply: &mut PermissionReply,
    context: Option<&str>,
    now: u64,
) -> Result<Permissions, EngineError> {
    let mut permissions = permissions(db, phone, wa_id).cloned().unwrap_or_default();
    let expires_at = permissions
        .answer(context, reply.answer(), now)
        .map_err(EngineError::Invalid)?;
    if reply.response == PermissionResponse::Accept {
        reply.is_permanent = Some(reply.is_permanent.unwrap_or(false));
    }
    reply.expiration_timestamp = expires_at.map(|at| at.to_string());
    reply.response_source = Some("user_action".into());
    Ok(permissions)
}

/// `GET /{phone}/call_permissions?user_wa_id=` or `?recipient=`.
pub(crate) fn state(db: &Db, phone: &str, wa_id: &str, now: u64) -> Result<Value, EngineError> {
    if !calling_enabled(db, phone) {
        return Err(EngineError::Calling(CallingCode::Disabled));
    }
    let current = permissions(db, phone, wa_id).cloned().unwrap_or_default();
    let permission = match current.active(now) {
        Some(grant) if grant.permanent => json!({"status": "permanent"}),
        Some(grant) => json!({"status": "temporary", "expiration_time": grant.expires_at}),
        None => json!({"status": "no_permission"}),
    };
    let usage = current.usage(now);
    let calls = current.start_call_usage(now);
    let request_limits: Vec<Value> = REQUEST_LIMITS
        .iter()
        .zip(usage)
        .map(|((period, _, maximum), used)| {
            json!({"time_period": period, "max_allowed": maximum, "current_usage": used})
        })
        .collect();
    Ok(json!({
        "messaging_product": "whatsapp",
        "permission": permission,
        "actions": [
            {
                "action_name": "send_call_permission_request",
                "can_perform_action": current.can_request(now).is_ok(),
                "limits": request_limits,
            },
            {
                "action_name": "start_call",
                "can_perform_action": current.active(now).is_some() && calls < START_CALL_LIMIT,
                "limits": [{"time_period": "PT24H", "max_allowed": START_CALL_LIMIT, "current_usage": calls}],
            },
        ],
    }))
}
