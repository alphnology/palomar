//! Flow sends freeze a bounded static definition; completion replays validated form steps.

use super::{
    Status,
    r#static::{self, Definition, Step},
};
use crate::{
    engine::EngineError,
    model::{Db, Direction, MessageContent},
    params::Params,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Send {
    r#type: String,
    body: crate::interactive::Text,
    #[serde(default)]
    header: Option<Header>,
    #[serde(default)]
    footer: Option<crate::interactive::Text>,
    action: SendAction,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    r#type: String,
    text: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SendAction {
    name: String,
    parameters: Parameters,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Parameters {
    flow_message_version: String,
    #[serde(default)]
    mode: Mode,
    #[serde(default)]
    flow_id: Option<Value>,
    #[serde(default)]
    flow_name: Option<String>,
    #[serde(default)]
    flow_token: Option<String>,
    flow_cta: String,
    #[serde(default)]
    flow_action: Option<String>,
    #[serde(default)]
    flow_action_payload: Option<Start>,
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    #[default]
    Published,
    Draft,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    /// Meta: defaults to `FIRST_ENTRY_SCREEN`.
    #[serde(default)]
    screen: Option<String>,
    /// Meta: optional, but a non-empty object (or one serialized as a string).
    #[serde(default)]
    data: Option<Value>,
}
impl Start {
    fn data(self) -> Result<(Option<String>, Map<String, Value>), EngineError> {
        let data = match self.data {
            None => return Ok((self.screen, Map::new())),
            Some(Value::String(text)) => serde_json::from_str(&text).ok(),
            Some(value) => Some(value),
        };
        match data {
            Some(Value::Object(data)) if !data.is_empty() => Ok((self.screen, data)),
            _ => Err(EngineError::Invalid(
                "flow_action_payload.data must be a non-empty object when supplied.",
            )),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sent {
    pub id: String,
    pub name: String,
    pub mode: Mode,
    pub token: Option<String>,
    pub cta: String,
    pub header: Option<String>,
    pub footer: Option<String>,
    pub screen: String,
    pub data: Map<String, Value>,
    pub definition: Definition,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub endpoint: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub init: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub completed: bool,
    #[serde(skip)]
    pub endpoint_uri: Option<String>,
}
impl Send {
    pub(crate) fn parse(params: &Params) -> Result<Self, EngineError> {
        let mut interactive = params
            .object("interactive")?
            .ok_or(EngineError::Missing("interactive is required."))?;
        crate::interactive::decode_string_action(&mut interactive)?;
        serde_json::from_value(Value::Object(interactive)).map_err(|_| {
            EngineError::Invalid(
                "Use an interactive Flow message with a text body and flow action parameters.",
            )
        })
    }
    pub(crate) fn render(self, db: &Db, phone: &str) -> Result<MessageContent, EngineError> {
        let params = self.action.parameters;
        if self.r#type != "flow"
            || self.action.name != "flow"
            || params.flow_message_version != "3"
            || params
                .flow_action
                .as_deref()
                .is_some_and(|s| !matches!(s, "navigate" | "data_exchange"))
            || !r#static::bounded(&self.body.text, 1024)
            || self
                .header
                .as_ref()
                .is_some_and(|h| h.r#type != "text" || !r#static::bounded(&h.text, 60))
            || self
                .footer
                .as_ref()
                .is_some_and(|h| !r#static::bounded(&h.text, 60))
        {
            return Err(r#static::invalid());
        }
        let waba = db.phone_waba(phone)?;
        let id = match &params.flow_id {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Number(n)) => Some(n.as_u64().ok_or_else(r#static::invalid)?.to_string()),
            None => None,
            _ => return Err(r#static::invalid()),
        };
        if id.is_some() == params.flow_name.is_some() {
            return Err(EngineError::Invalid(
                "Supply exactly one of flow_id or flow_name.",
            ));
        }
        let in_mode = |status| {
            matches!(
                (params.mode, status),
                (Mode::Published, Status::Published) | (Mode::Draft, Status::Draft)
            )
        };
        // A name is resolved among Flows in the requested mode, so a deprecated
        // original or a draft clone with the same name does not shadow the send.
        let mut candidates = db.flows.values().filter(|flow| {
            flow.metadata.waba_id == waba
                && id.as_ref().map_or_else(
                    || {
                        params.flow_name.as_ref() == Some(&flow.metadata.name)
                            && in_mode(flow.metadata.status)
                    },
                    |id| id == &flow.metadata.id,
                )
        });
        let flow = candidates.next().ok_or(EngineError::Invalid(
            "Use a Flow owned by this business number's WABA.",
        ))?;
        if candidates.next().is_some() {
            return Err(EngineError::Invalid("Flow name is ambiguous; use its ID."));
        }
        if !in_mode(flow.metadata.status) || !flow.validation_errors.is_empty() {
            return Err(EngineError::Invalid(
                "Send a valid static Flow in its matching published/draft mode.",
            ));
        }
        let definition = Definition::parse(flow.asset.as_deref().ok_or_else(r#static::invalid)?)?;
        let endpoint = flow.metadata.endpoint_uri.is_some();
        let init = params.flow_action.as_deref() == Some("data_exchange");
        if endpoint != definition.data_api_version.is_some()
            || init && (!endpoint || params.flow_action_payload.is_some())
            || endpoint
                && (!db.flow_keys.contains_key(phone)
                    || params.flow_token.as_ref().is_none_or(String::is_empty))
        {
            return Err(EngineError::Invalid(
                "Endpoint Flows require data API 3.0, a phone public key and a nonempty flow_token; data_exchange starts without an action payload.",
            ));
        }
        let (screen, data) = start(&definition, params.flow_action_payload)?;
        let sent = Sent {
            id: flow.metadata.id.clone(),
            name: flow.metadata.name.clone(),
            mode: params.mode,
            token: params.flow_token,
            cta: params.flow_cta,
            header: self.header.map(|h| h.text),
            footer: self.footer.map(|h| h.text),
            screen,
            data,
            definition,
            endpoint,
            init,
            completed: false,
            endpoint_uri: flow.metadata.endpoint_uri.clone(),
        };
        sent.validate()?;
        Ok(MessageContent::Flow {
            body: self.body.text,
            flow: Box::new(sent),
        })
    }
}
/// A template FLOW button as sent: the stored Flow and the send's `action` parameter.
pub(crate) struct TemplateFlow<'a> {
    pub flow_id: &'a str,
    pub cta: &'a str,
    pub data_exchange: bool,
    pub screen: Option<&'a str>,
    pub token: Option<String>,
    pub data: Option<Value>,
}

/// A template's FLOW button opens its Flow like a Flow message, frozen at acceptance.
/// Meta: the Flow is "an already published Flow" and `flow_token` defaults to "unused".
/// The Flow is found by the ID the template stored, so a migrated template keeps
/// opening the source WABA's Flow.
pub(crate) fn template_flow(
    db: &Db,
    phone: &str,
    button: &TemplateFlow<'_>,
) -> Result<Sent, EngineError> {
    let flow = db
        .flows
        .get(button.flow_id)
        .filter(|flow| {
            flow.metadata.status == Status::Published && flow.validation_errors.is_empty()
        })
        .ok_or(EngineError::Invalid(
            "The template's Flow must still be published and valid.",
        ))?;
    let definition = Definition::parse(flow.asset.as_deref().ok_or_else(r#static::invalid)?)?;
    let endpoint = flow.metadata.endpoint_uri.is_some();
    let init = button.data_exchange;
    let token = button.token.clone().unwrap_or_else(|| "unused".into());
    if endpoint != definition.data_api_version.is_some()
        || init && (!endpoint || button.data.is_some())
        || endpoint && !db.flow_keys.contains_key(phone)
        || token.is_empty()
    {
        return Err(EngineError::Invalid(
            "Endpoint Flows require data API 3.0 and a phone public key; data_exchange starts without flow_action_data; flow_token must not be empty.",
        ));
    }
    let payload = (button.screen.is_some() && !init || button.data.is_some()).then(|| Start {
        screen: button.screen.filter(|_| !init).map(str::to_owned),
        data: button.data.clone(),
    });
    let (screen, data) = start(&definition, payload)?;
    let sent = Sent {
        id: flow.metadata.id.clone(),
        name: flow.metadata.name.clone(),
        mode: Mode::Published,
        token: Some(token),
        cta: button.cta.into(),
        header: None,
        footer: None,
        screen,
        data,
        definition,
        endpoint,
        init,
        completed: false,
        endpoint_uri: flow.metadata.endpoint_uri.clone(),
    };
    sent.validate()?;
    Ok(sent)
}

/// The first screen and its data. Meta: the screen "needs to be an entry screen",
/// and defaults to the first one.
fn start(
    definition: &Definition,
    payload: Option<Start>,
) -> Result<(String, Map<String, Value>), EngineError> {
    let (screen, data) = payload.map_or_else(|| Ok((None, Map::new())), Start::data)?;
    let Some(screen) = screen else {
        let entry = definition
            .screens
            .iter()
            .find(|s| definition.is_entry(&s.id))
            .ok_or(EngineError::Invalid(
                "The Flow has no entry screen: every screen is the next screen of a navigate action.",
            ))?;
        return Ok((entry.id.clone(), data));
    };
    if !definition.is_entry(&screen) {
        return Err(EngineError::Invalid(
            "flow_action_payload.screen must be an entry screen.",
        ));
    }
    Ok((screen, data))
}
impl Sent {
    pub(crate) fn validate(&self) -> Result<(), EngineError> {
        self.definition.validate()?;
        if self.endpoint != self.endpoint_uri.is_some()
            || self.endpoint != self.definition.data_api_version.is_some()
            || self.init && !self.endpoint
        {
            return Err(r#static::invalid());
        }
        if let Some(uri) = &self.endpoint_uri {
            super::endpoint_url(uri)?;
        }
        if self.endpoint && self.token.as_ref().is_none_or(String::is_empty) {
            return Err(r#static::invalid());
        }
        // Meta advises at most 30 characters; Palomar enforces that as its bound.
        if !r#static::bounded(&self.cta, 30)
            || self
                .token
                .as_ref()
                .is_some_and(|s| s.len() > 256 || s.chars().any(char::is_control))
            || self
                .header
                .as_ref()
                .is_some_and(|s| !r#static::bounded(s, 60))
            || self
                .footer
                .as_ref()
                .is_some_and(|s| !r#static::bounded(s, 60))
        {
            return Err(r#static::invalid());
        }
        r#static::check_data(&Value::Object(self.data.clone()))?;
        let screen = self.definition.screen(&self.screen)?;
        if !self.init {
            r#static::prepare(screen, &self.data)?;
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Completion {
    pub steps: Vec<Step>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reply {
    pub name: String,
    pub body: String,
    pub response_json: String,
}
impl Completion {
    pub(crate) fn parse(params: &Params) -> Result<Self, EngineError> {
        serde_json::from_value(Value::Object(
            params
                .object("flow_completion")?
                .ok_or(EngineError::Missing("flow_completion is required."))?,
        ))
        .map_err(|_| r#static::invalid())
    }
    pub(crate) fn render(
        self,
        db: &Db,
        phone: &str,
        user: &str,
        target: Option<&str>,
    ) -> Result<MessageContent, EngineError> {
        let flow = target
            .and_then(|id| {
                db.messages.iter().find(|message| {
                    message.id == id
                        && message.phone_number_id == phone
                        && message.wa_id == user
                        && message.direction == Direction::Outbound
                        && message.status.is_delivered()
                })
            })
            .and_then(|message| message.content.flow())
            .ok_or(EngineError::Invalid(
                "Flow completion must reference a retained, delivered Flow message in this conversation.",
            ))?;
        if flow.endpoint {
            return Err(EngineError::Invalid(
                "Use the server-owned endpoint Flow session.",
            ));
        }
        if flow.completed {
            return Err(EngineError::Invalid("Flow was already completed."));
        }
        let mut response =
            r#static::complete(&flow.definition, &flow.screen, &flow.data, &self.steps)?;
        // Meta's flow_token defaults to "unused" when the send omitted it.
        response.insert(
            "flow_token".into(),
            Value::String(flow.token.clone().unwrap_or_else(|| "unused".into())),
        );
        let response_json = serde_json::to_string(&response).map_err(|_| r#static::invalid())?;
        r#static::check_data(&Value::Object(response))?;
        Ok(crate::rich_messages::RichContent::NfmReply(Reply {
            name: "flow".into(),
            body: "Sent".into(),
            response_json,
        })
        .into_message())
    }
}
