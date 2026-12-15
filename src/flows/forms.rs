//! Flow form sessions are transient, bounded and revisioned; invitations retain frozen
//! endpoints. Static Flows navigate locally and need no endpoint.
use super::{
    messaging::{Reply, Sent},
    r#static::{self, Action},
};
use crate::{
    engine::{EngineError, MessageContext, Outbound, Submission},
    errors::GraphError,
    events::{EventBus, EventKind},
    model::{Db, Direction, MessageContent},
    params::{Params, wa_id},
    state::{AppState, RequestId},
};
use axum::{
    Extension,
    extract::{Path, Request, State, rejection::PathRejection},
    response::Response,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
type Values = Map<String, Value>;
const CAPACITY: usize = 32;
const TTL: u64 = 1800;
const STEPS: usize = 32;
/// Failed steps are retried without counting as steps, so attempts, which also
/// count endpoint failures and cancellations, bound the requests one form sends.
const ATTEMPTS: usize = 2 * STEPS;
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Frame {
    pub screen: String,
    pub data: Values,
    pub form: Values,
}
#[derive(Clone)]
pub(crate) struct Session {
    generation: String,
    pub revision: u64,
    frame: Option<Frame>,
    history: Vec<Frame>,
    pub ready: Option<Values>,
    busy: bool,
    steps: usize,
    attempts: usize,
    updated: u64,
}
impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FlowSession")
            .field("revision", &self.revision)
            .field("busy", &self.busy)
            .finish_non_exhaustive()
    }
}
#[derive(Serialize)]
struct View {
    session: Option<String>,
    revision: u64,
    step: usize,
    complete: bool,
    frame: Option<Frame>,
    back: bool,
    /// The Flow finished but its completion was not delivered; `submit` sends it.
    completion_pending: bool,
}
impl View {
    fn complete() -> Self {
        Self {
            session: None,
            revision: 0,
            step: 0,
            complete: true,
            frame: None,
            back: false,
            completion_pending: false,
        }
    }
}
impl Session {
    fn view(&self) -> View {
        View {
            session: Some(self.generation.clone()),
            revision: self.revision,
            step: self.history.len() + 1,
            complete: false,
            frame: self.frame.clone(),
            back: !self.history.is_empty(),
            completion_pending: self.ready.is_some(),
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Command {
    Open,
    Submit,
    Back,
}
struct Input {
    phone: String,
    user: String,
    command: Command,
    revision: Option<u64>,
    session: Option<String>,
    form: Values,
}
fn input(params: &Params) -> Result<Input, EngineError> {
    if params.entries().any(|(k, _)| {
        !matches!(
            k.as_str(),
            "phone_number_id"
                | "wa_id"
                | "action"
                | "revision"
                | "form"
                | "access_token"
                | "session"
        )
    }) {
        return Err(r#static::invalid());
    }
    let command = serde_json::from_value(json!(params.required("action")?))
        .map_err(|_| r#static::invalid())?;
    let revision = params
        .value("revision")
        .map(|v| v.as_u64().ok_or_else(r#static::invalid))
        .transpose()?;
    let form = params.object("form")?.unwrap_or_default();
    if !matches!(command, Command::Submit) && !form.is_empty() {
        return Err(r#static::invalid());
    }
    Ok(Input {
        phone: params.required("phone_number_id")?.into(),
        user: wa_id(params.required("wa_id")?)?.into(),
        command,
        revision,
        session: params.string("session")?.map(str::to_owned),
        form,
    })
}
fn offer(db: &Db, id: &str, phone: &str, user: &str) -> Result<Sent, EngineError> {
    crate::engine::validate_phone(db, phone)?;
    if !db.sessions.get(user).is_some_and(|s| s.online) {
        return Err(EngineError::Invalid("The simulated user must be online."));
    }
    // A blocked user can still finish the Flow, as with static Flows; the engine
    // stores that completion without a webhook.
    db.messages
        .iter()
        .find(|m| {
            m.id == id
                && m.phone_number_id == phone
                && m.wa_id == user
                && m.direction == Direction::Outbound
                && m.status.is_delivered()
        })
        .and_then(|m| match &m.content {
            MessageContent::Flow { flow, .. } => Some(flow.as_ref().clone()),
            _ => None,
        })
        .ok_or(EngineError::Invalid(
            "Use a retained, delivered Flow in this conversation.",
        ))
}
fn frame(flow: &Sent, screen: &str, data: Values) -> Result<Frame, EngineError> {
    let definition = flow.definition.screen(screen)?;
    r#static::prepare(definition, &data)?;
    Ok(Frame {
        screen: screen.into(),
        data,
        form: Map::new(),
    })
}
struct Lease {
    generation: String,
    state: AppState,
    id: String,
    revision: u64,
}
impl Drop for Lease {
    /// A step that did not commit (endpoint failure, cancellation) restores the
    /// previous revision, so the client can retry without reloading its form. Its
    /// attempt still counts.
    fn drop(&mut self) {
        self.state.locked(|db, _| {
            if let Some(s) = db.flow_forms.get_mut(&self.id)
                && s.revision == self.revision
                && s.generation == self.generation
                && s.busy
            {
                s.busy = false;
                s.revision -= 1;
                s.steps = s.steps.saturating_sub(1);
            }
        });
    }
}
enum Work {
    View(View),
    Ready,
    Run(Box<Run>),
}
struct Run {
    flow: Sent,
    session: Session,
    request: Option<Value>,
    allow_success: bool,
    back: bool,
}
/// A screen response's envelope: only `version` (3.0), `screen` and a `data` object
/// within the data bound. Endpoint diagnostics apply the same rules.
pub(crate) fn envelope(value: &Value) -> Result<(&str, &Values), EngineError> {
    let invalid = || {
        EngineError::Invalid("Flow endpoint returned invalid screen data or completion parameters.")
    };
    let object = value.as_object().ok_or_else(invalid)?;
    if object
        .keys()
        .any(|k| !matches!(k.as_str(), "version" | "screen" | "data"))
        || object.get("version").is_some_and(|v| v != "3.0")
    {
        return Err(invalid());
    }
    let screen = value["screen"].as_str().ok_or_else(invalid)?;
    let data = value["data"].as_object().ok_or_else(invalid)?;
    r#static::check_data(&value["data"])?;
    Ok((screen, data))
}
fn response(
    flow: &Sent,
    value: &Value,
    allow_success: bool,
) -> Result<Result<Frame, Values>, EngineError> {
    let invalid = || {
        EngineError::Invalid("Flow endpoint returned invalid screen data or completion parameters.")
    };
    let (screen, data) = envelope(value)?;
    let data = data.clone();
    if screen == "SUCCESS" {
        let result = data
            .get("extension_message_response")
            .and_then(|v| v.get("params"))
            .and_then(Value::as_object)
            .cloned()
            .ok_or_else(invalid)?;
        if !allow_success
            || result.get("flow_token").and_then(Value::as_str) != flow.token.as_deref()
        {
            return Err(invalid());
        }
        r#static::check_data(&Value::Object(result.clone()))?;
        return Ok(Err(result));
    }
    Ok(Ok(frame(flow, screen, data)?))
}
fn reserve(db: &mut Db, id: &str, input: &Input, now: u64) -> Result<Work, EngineError> {
    let flow = offer(db, id, &input.phone, &input.user)?;
    if flow.completed {
        return Ok(Work::View(View::complete()));
    }
    db.flow_forms.retain(|key, s| {
        now.saturating_sub(s.updated) < TTL && db.messages.iter().any(|m| m.id == *key)
    });
    if !db.flow_forms.contains_key(id) {
        if !matches!(input.command, Command::Open) {
            return Err(EngineError::Invalid("Open this Flow before submitting it."));
        }
        if db.flow_forms.len() >= CAPACITY {
            return Err(EngineError::Capacity("Too many active Flow forms."));
        }
        let initial = if flow.init {
            None
        } else {
            Some(frame(&flow, &flow.screen, flow.data.clone())?)
        };
        db.flow_forms.insert(
            id.into(),
            Session {
                generation: {
                    let mut nonce = [0u8; 16];
                    getrandom::fill(&mut nonce).map_err(|_| {
                        EngineError::Internal("Secure random number generation failed.")
                    })?;
                    URL_SAFE_NO_PAD.encode(nonce)
                },
                revision: 0,
                frame: initial,
                history: Vec::new(),
                ready: None,
                busy: false,
                steps: 0,
                attempts: 0,
                updated: now,
            },
        );
    }
    let saved = db.flow_forms.get_mut(id).ok_or_else(r#static::invalid)?;
    if saved.busy {
        return Err(EngineError::Capacity(
            "A step of this Flow is already pending.",
        ));
    }
    // Opening never delivers a pending completion; only an explicit submit does.
    if saved.ready.is_some() {
        match input.command {
            Command::Submit => return Ok(Work::Ready),
            Command::Back => {
                return Err(EngineError::Invalid(
                    "This Flow is finished; submit to deliver its completion.",
                ));
            }
            Command::Open => {}
        }
    }
    if matches!(input.command, Command::Open) && (saved.frame.is_some() || saved.ready.is_some()) {
        saved.updated = now;
        return Ok(Work::View(saved.view()));
    }
    if !matches!(input.command, Command::Open)
        && (input.revision != Some(saved.revision)
            || input.session.as_ref() != Some(&saved.generation))
    {
        return Err(EngineError::Invalid(
            "Flow form changed; reload before submitting.",
        ));
    }
    if saved.steps >= STEPS {
        return Err(EngineError::Invalid("Flow forms are limited to 32 steps."));
    }
    if saved.attempts >= ATTEMPTS {
        return Err(EngineError::Invalid(
            "Flow forms are limited to 64 step attempts.",
        ));
    }
    let mut session = saved.clone();
    let (request, allow_success, back) = plan(&flow, &mut session, input)?;
    saved.busy = true;
    saved.updated = now;
    saved.revision += 1;
    saved.steps += 1;
    saved.attempts += 1;
    session.revision = saved.revision;
    session.steps += 1;
    session.attempts += 1;
    session.updated = now;
    Ok(Work::Run(Box::new(Run {
        flow,
        session,
        request,
        allow_success,
        back,
    })))
}
fn plan(
    flow: &Sent,
    session: &mut Session,
    input: &Input,
) -> Result<(Option<Value>, bool, bool), EngineError> {
    let mut allow_success = false;
    let mut back = false;
    let request = if let Some(current) = session.frame.as_mut() {
        if matches!(input.command, Command::Back) {
            back = true;
            let previous = session
                .history
                .pop()
                .ok_or(EngineError::Invalid("This Flow has no previous screen."))?;
            let departing = current.screen.clone();
            let refresh = flow.definition.screen(&departing)?.refresh_on_back;
            session.frame = Some(previous.clone());
            if refresh {
                Some(
                    json!({"version":"3.0","action":"BACK","flow_token":flow.token,"screen":departing}),
                )
            } else {
                None
            }
        } else {
            let screen = flow.definition.screen(&current.screen)?;
            let action = r#static::step_action(screen, &current.data, &input.form)?;
            current.form.clone_from(&input.form);
            match action {
                Action::Navigate { next, payload } => {
                    let next = frame(flow, &next.name, payload)?;
                    session.history.push(current.clone());
                    session.frame = Some(next);
                    None
                }
                Action::Complete { mut payload } => {
                    // As with flow_completion, a static send without a token reports
                    // Meta's default "unused".
                    let token = if flow.endpoint {
                        json!(flow.token)
                    } else {
                        json!(flow.token.as_deref().unwrap_or("unused"))
                    };
                    payload.insert("flow_token".into(), token);
                    r#static::check_data(&Value::Object(payload.clone()))?;
                    session.ready = Some(payload);
                    None
                }
                Action::DataExchange { payload } => {
                    // Meta's endpoint guide lets any data_exchange answer SUCCESS.
                    allow_success = true;
                    Some(
                        json!({"version":"3.0","action":"data_exchange","flow_token":flow.token,"screen":current.screen,"data":payload}),
                    )
                }
            }
        }
    } else {
        Some(json!({"version":"3.0","action":"INIT","flow_token":flow.token}))
    };
    if request.is_some() && !flow.endpoint {
        return Err(EngineError::Invalid(
            "This Flow has no endpoint, so this step cannot exchange data.",
        ));
    }
    Ok((request, allow_success, back))
}
fn apply_response(
    flow: &Sent,
    session: &mut Session,
    result: &Value,
    allow_success: bool,
    back: bool,
) -> Result<(), EngineError> {
    match response(flow, result, allow_success)? {
        Ok(mut next) => {
            // INIT must open an entry screen; data_exchange follows routing_model
            // (or refreshes the current screen).
            let routed = match session.frame.as_ref() {
                None => flow.definition.is_entry(&next.screen),
                Some(current) => back || flow.definition.routes_to(&current.screen, &next.screen),
            };
            if !routed {
                return Err(EngineError::Invalid(
                    "Flow endpoint returned a screen its routing_model does not allow here.",
                ));
            }
            if back
                && session
                    .frame
                    .as_ref()
                    .is_none_or(|previous| previous.screen != next.screen)
            {
                return Err(EngineError::Invalid(
                    "BACK must return the previous screen.",
                ));
            }
            if let Some(previous) = session.frame.take() {
                if !back && previous.screen != next.screen {
                    session.history.push(previous);
                } else {
                    next.form = previous.form;
                }
            }
            session.frame = Some(next);
        }
        Err(result) => session.ready = Some(result),
    }
    Ok(())
}
impl AppState {
    async fn drive_form(&self, id: &str, input: &Input) -> Result<View, EngineError> {
        let epoch = self.inner.engine.epoch.lock().clone();
        let work = self.locked(|db, _| {
            if epoch.is_cancelled() {
                return Err(EngineError::ShuttingDown);
            }
            reserve(db, id, input, self.now())
        })?;
        match work {
            Work::View(view) => return Ok(view),
            Work::Ready => {}
            Work::Run(run) => {
                let lease = Lease {
                    generation: run.session.generation.clone(),
                    state: self.clone(),
                    id: id.into(),
                    revision: run.session.revision,
                };
                let Run {
                    flow,
                    mut session,
                    request,
                    allow_success,
                    back,
                } = *run;
                if let Some(request) = request {
                    let bytes = serde_json::to_vec(&request).map_err(|_| {
                        EngineError::Internal("Flow payload could not be serialized.")
                    })?;
                    let result = self
                        .encrypted_request(
                            &input.phone,
                            flow.endpoint_uri.as_deref().ok_or_else(r#static::invalid)?,
                            bytes,
                            &epoch,
                        )
                        .await?;
                    apply_response(&flow, &mut session, &result, allow_success, back)?;
                }
                session.busy = false;
                let view = self.locked(|db, _| {
                    if epoch.is_cancelled() {
                        return Err(EngineError::ShuttingDown);
                    }
                    offer(db, id, &input.phone, &input.user)?;
                    if !db.flow_forms.get(id).is_some_and(|s| {
                        s.revision == session.revision
                            && s.generation == session.generation
                            && s.busy
                    }) {
                        return Err(EngineError::Invalid(
                            "Flow session expired during this step.",
                        ));
                    }
                    let view = if session.ready.is_some() {
                        None
                    } else {
                        Some(session.view())
                    };
                    db.flow_forms.insert(id.into(), session);
                    Ok(view)
                })?;
                drop(lease);
                if let Some(view) = view {
                    return Ok(view);
                }
            }
        }
        self.inbound(
            &input.phone,
            &input.user,
            Outbound {
                content: Submission::EndpointCompletion,
                context: MessageContext {
                    reply_to: Some(id.into()),
                    callback_data: None,
                    to_user_id: false,
                    marketing_lite: false,
                },
            },
        )?;
        Ok(View::complete())
    }
}
pub(crate) fn completion(
    db: &Db,
    id: &str,
    phone: &str,
    user: &str,
) -> Result<MessageContent, EngineError> {
    let flow = offer(db, id, phone, user)?;
    if flow.completed {
        return Err(EngineError::Invalid("Flow was already completed."));
    }
    let result = db
        .flow_forms
        .get(id)
        .and_then(|s| s.ready.as_ref())
        .ok_or(EngineError::Invalid("Complete the active Flow form first."))?;
    Ok(crate::rich_messages::RichContent::NfmReply(Reply {
        name: "flow".into(),
        body: "Sent".into(),
        response_json: serde_json::to_string(result)
            .map_err(|_| EngineError::Internal("Flow payload could not be serialized."))?,
    })
    .into_message())
}
pub(crate) fn consume(db: &mut Db, events: &mut EventBus, id: &str) {
    if let Some(message) = db.messages.iter_mut().find(|m| m.id == id)
        && let MessageContent::Flow { flow, .. } = &mut message.content
    {
        flow.completed = true;
        events.publish(EventKind::MessageChanged(message.clone()));
    }
    db.flow_forms.remove(id);
}
pub(crate) async fn action(
    State(state): State<AppState>,
    Extension(trace): Extension<RequestId>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Response, GraphError> {
    let Path(id) = path.map_err(|_| GraphError::invalid(&trace, "Invalid route encoding."))?;
    let params = Params::parse(request, &trace).await?;
    let input = input(&params).map_err(|e| GraphError::engine(&trace, e))?;
    let view = state
        .drive_form(&id, &input)
        .await
        .map_err(|e| GraphError::engine(&trace, e))?;
    let owner = state
        .inner
        .db
        .read()
        .phone_waba(&input.phone)
        .map_err(|e| GraphError::engine(&trace, e))?
        .to_owned();
    Ok(crate::control::account_json(owner, json!({"data":view})))
}
