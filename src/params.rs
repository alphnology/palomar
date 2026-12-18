//! Parse Graph parameters once, with a body bound and explicit token precedence.

use axum::{
    body::to_bytes,
    extract::Request,
    http::{HeaderMap, header},
};
use serde_json::{Map, Value};

use crate::engine::{EngineError, MessageContext, Outbound, Submission, Text};
use crate::{errors::GraphError, state::RequestId};

const MAX_BODY_BYTES: usize = 1024 * 1024;

pub(crate) struct Params {
    values: Map<String, Value>,
    authorization: Option<String>,
}

impl Params {
    pub(crate) fn from_headers_query(
        headers: &HeaderMap,
        query: Option<&str>,
        id: &RequestId,
    ) -> Result<Self, GraphError> {
        let mut values = Map::new();
        if let Some(query) = query {
            merge_form(&mut values, query.as_bytes(), id)?;
        }
        Ok(Self {
            values,
            authorization: bearer(headers),
        })
    }
    pub(crate) fn extend(&mut self, fields: Map<String, Value>) {
        self.values.extend(fields);
    }
    pub(crate) fn value(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }
    pub(crate) fn from_object(values: Map<String, Value>) -> Self {
        Self {
            values,
            authorization: None,
        }
    }
    pub async fn parse(request: Request, id: &RequestId) -> Result<Self, GraphError> {
        Self::parse_accepting_multipart(request, id, None).await
    }
    /// Parse like [`Params::parse`], also accepting a multipart form of text fields named
    /// in `multipart` (any other part is refused), for edges Meta documents that way.
    pub async fn parse_accepting_multipart(
        request: Request,
        id: &RequestId,
        multipart: Option<&[&str]>,
    ) -> Result<Self, GraphError> {
        let (parts, body) = request.into_parts();
        let mut values = Map::new();
        if let Some(query) = parts.uri.query() {
            merge_form(&mut values, query.as_bytes(), id)?;
        }
        let bytes = to_bytes(body, MAX_BODY_BYTES).await.map_err(|_| {
            GraphError::invalid(id, "Request body exceeds the limit or could not be read.")
        })?;
        if !bytes.is_empty() {
            let header_value = parts
                .headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            let content_type = header_value.split(';').next().unwrap_or_default().trim();
            match content_type {
                "multipart/form-data" if multipart.is_some() => {
                    let allowed = multipart.unwrap_or_default();
                    let fields =
                        crate::multipart::decode_text_fields(&bytes, header_value, allowed)
                            .map_err(|error| {
                                GraphError::invalid(
                                    id,
                                    match error {
                                        crate::media::MediaError::Invalid(details) => details,
                                        _ => "Malformed or unsupported multipart/form-data body.",
                                    },
                                )
                            })?;
                    values.extend(fields);
                }
                "application/json" => {
                    let object: Map<String, Value> =
                        serde_json::from_slice(&bytes).map_err(|_| {
                            GraphError::invalid(id, "Request body must be a valid JSON object.")
                        })?;
                    values.extend(object);
                }
                "application/x-www-form-urlencoded" => merge_form(&mut values, &bytes, id)?,
                _ => {
                    return Err(GraphError::invalid(
                        id,
                        "Supported body types are JSON and URL-encoded form data; multipart is supported only on media, Flow asset and business encryption key uploads.",
                    ));
                }
            }
        }
        Ok(Self {
            values,
            authorization: bearer(&parts.headers),
        })
    }

    pub fn token(&self) -> Option<&str> {
        self.authorization
            .as_deref()
            .or_else(|| self.values.get("access_token").and_then(Value::as_str))
    }

    pub fn fields(&self) -> Option<&str> {
        self.values.get("fields").and_then(Value::as_str)
    }

    pub fn string(&self, key: &str) -> Result<Option<&str>, EngineError> {
        match self.values.get(key) {
            None => Ok(None),
            Some(Value::String(value)) => Ok(Some(value)),
            Some(_) => Err(EngineError::Invalid("Expected a string parameter.")),
        }
    }

    pub fn required(&self, key: &str) -> Result<&str, EngineError> {
        self.string(key)?
            .ok_or(EngineError::Missing("A required parameter is missing."))
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.values.iter()
    }

    pub(crate) fn contains(&self, key: &str) -> bool {
        self.values.contains_key(key)
    }

    pub fn boolean(&self, key: &str) -> Result<bool, EngineError> {
        match self.values.get(key) {
            Some(Value::Bool(value)) => Ok(*value),
            Some(Value::String(value)) if value == "true" => Ok(true),
            Some(Value::String(value)) if value == "false" => Ok(false),
            None => Err(EngineError::Missing("The online parameter is required.")),
            _ => Err(EngineError::Invalid("Expected a boolean parameter.")),
        }
    }

    pub(crate) fn object(&self, key: &str) -> Result<Option<Map<String, Value>>, EngineError> {
        match self.values.get(key) {
            // Clients and SDKs that serialize unset fields send `"context": null`; Meta does not
            // document null handling, so treat it as omitted rather than as a malformed object.
            None | Some(Value::Null) => Ok(None),
            Some(Value::Object(object)) => Ok(Some(object.clone())),
            Some(Value::String(value)) => serde_json::from_str(value)
                .map(Some)
                .map_err(|_| EngineError::Invalid("Expected a JSON object parameter.")),
            Some(_) => Err(EngineError::Invalid("Expected a JSON object parameter.")),
        }
    }

    pub fn text(&self) -> Result<Text, EngineError> {
        if self.string("type")?.unwrap_or("text") != "text" {
            return Err(EngineError::UnsupportedType);
        }
        let text = self
            .object("text")?
            .ok_or(EngineError::Missing("The text object is required."))?;
        let body = text
            .get("body")
            .and_then(Value::as_str)
            .ok_or(EngineError::Missing(
                "text.body is required and must be a string.",
            ))?;
        if body.trim().is_empty() || body.chars().count() > 4096 {
            return Err(EngineError::Invalid(
                "Text must contain 1 to 4096 characters and cannot be whitespace only.",
            ));
        }
        if text
            .get("preview_url")
            .is_some_and(|value| !value.is_boolean())
        {
            return Err(EngineError::Invalid("text.preview_url must be a boolean."));
        }
        Ok(Text {
            body: body.into(),
            context: self.message_context()?,
        })
    }

    pub(crate) fn outbound(&self) -> Result<Outbound, EngineError> {
        match self.string("type")?.unwrap_or("text") {
            "text" => self.text().map(Into::into),
            "reaction" => {
                let context = self.message_context()?;
                if context.reply_to.is_some() {
                    return Err(EngineError::Invalid(
                        "Use reaction.message_id instead of reply context for reactions.",
                    ));
                }
                Ok(Outbound {
                    content: Submission::Rich(crate::rich_messages::RichContent::Reaction(
                        crate::reactions::Reaction::parse(self)?,
                    )),
                    context,
                })
            }
            "interactive"
                if self
                    .object("interactive")?
                    .is_some_and(|v| v.get("type").and_then(Value::as_str) == Some("flow")) =>
            {
                Ok(Outbound {
                    content: Submission::Flow(Box::new(crate::flows::messaging::Send::parse(
                        self,
                    )?)),
                    context: self.message_context()?,
                })
            }
            "interactive" => Ok(Outbound {
                content: Submission::Rich(crate::rich_messages::RichContent::Interactive(
                    crate::interactive::Interactive::parse(self)?,
                )),
                context: self.message_context()?,
            }),
            kind @ ("location" | "contacts") => Ok(Outbound {
                content: Submission::Rich(crate::rich_messages::RichContent::parse(kind, self)?),
                context: self.message_context()?,
            }),
            "template" => {
                let context = self.message_context()?;
                let template = self
                    .object("template")?
                    .ok_or(EngineError::Missing("template is required."))?;
                let send = serde_json::from_value(serde_json::Value::Object(template)).map_err(|_| {
                    EngineError::Template(crate::template_send::SendError::ParameterFormat(
                        "Template sends require name, language.code, and optional components whose parameters match the template.",
                    ))
                })?;
                Ok(Outbound {
                    content: Submission::Template(send),
                    context,
                })
            }
            kind if crate::media_send::MediaKind::from_name(kind).is_some() => {
                let context = self.message_context()?;
                let media_kind = crate::media_send::MediaKind::from_name(kind)
                    .ok_or(EngineError::UnsupportedType)?;
                let object = self.object(kind)?.ok_or(EngineError::Missing(
                    "A media object matching type is required.",
                ))?;
                let input = serde_json::from_value(Value::Object(object)).map_err(|_|EngineError::Invalid("Media sends require an uploaded id or a link, an optional caption, a document-only filename, and an audio-only voice flag."))?;
                Ok(Outbound {
                    content: Submission::Media(crate::media_send::MediaSend {
                        kind: media_kind,
                        input,
                    }),
                    context,
                })
            }
            _ => Err(EngineError::UnsupportedType),
        }
    }

    pub(crate) fn inbound(&self) -> Result<Outbound, EngineError> {
        let input = if self.string("type")? == Some("flow_completion") {
            Outbound {
                content: Submission::FlowCompletion(crate::flows::messaging::Completion::parse(
                    self,
                )?),
                context: self.message_context()?,
            }
        } else if self.string("type")? == Some("interactive") {
            Outbound {
                content: Submission::Rich(crate::rich_messages::RichContent::Reply(
                    crate::interactive::Reply::parse(self)?,
                )),
                context: self.message_context()?,
            }
        } else if self.string("type")? == Some("share_contact_info") {
            Outbound {
                content: Submission::ContactShare,
                context: self.message_context()?,
            }
        } else if self.string("type")? == Some("button") {
            Outbound {
                content: Submission::Rich(crate::rich_messages::RichContent::Button(
                    crate::template_send::ButtonReply::parse(self)?,
                )),
                context: self.message_context()?,
            }
        } else {
            self.outbound()?
        };
        if matches!(input.content, Submission::Template(_) | Submission::Flow(_)) {
            return Err(EngineError::Invalid(
                "Simulated users cannot send business templates or Flow invitations.",
            ));
        }
        if input.context.callback_data.is_some() {
            return Err(EngineError::Invalid(
                "Inbound messages do not support business callback data.",
            ));
        }
        Ok(input)
    }

    fn message_context(&self) -> Result<MessageContext, EngineError> {
        if self
            .string("recipient_type")?
            .is_some_and(|value| value != "individual")
        {
            return Err(EngineError::Invalid(
                "Only individual recipients are supported.",
            ));
        }
        let reply_to = self
            .object("context")?
            .map(|context| {
                context
                    .get("message_id")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or(EngineError::Invalid("context.message_id must be a string."))
            })
            .transpose()?;
        let callback_data = self.string("biz_opaque_callback_data")?.map(str::to_owned);
        if callback_data
            .as_ref()
            .is_some_and(|value| value.chars().count() > 512)
        {
            return Err(EngineError::Invalid(
                "Callback data must contain at most 512 characters.",
            ));
        }
        let identity_hash = self
            .string("recipient_identity_key_hash")?
            .map(str::to_owned);
        if identity_hash
            .as_deref()
            .is_some_and(|hash| !crate::identity::valid_hash(hash))
        {
            return Err(EngineError::Parameter(
                "recipient_identity_key_hash must be a nonempty opaque hash of at most 1024 bytes without whitespace.",
            ));
        }
        Ok(MessageContext {
            recipient_identity_key_hash: identity_hash,
            reply_to,
            callback_data,
            to_user_id: false,
            marketing_lite: false,
        })
    }
}

/// Accept a JSON integer or its base-10 string form: query and form values arrive as strings.
pub(crate) fn unsigned(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

pub(crate) fn wa_id(value: &str) -> Result<&str, EngineError> {
    palomar_domain::validation::wa_id(value).map_err(Into::into)
}

fn merge_form(
    values: &mut Map<String, Value>,
    bytes: &[u8],
    id: &RequestId,
) -> Result<(), GraphError> {
    let pairs: Vec<(String, String)> = serde_urlencoded::from_bytes(bytes)
        .map_err(|_| GraphError::invalid(id, "Invalid URL-encoded parameters."))?;
    values.extend(
        pairs
            .into_iter()
            .map(|(key, value)| (key, Value::String(value))),
    );
    Ok(())
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    // A supplied but malformed Authorization header takes precedence over parameters.
    headers.get(header::AUTHORIZATION).map(|value| {
        value
            .to_str()
            .ok()
            .and_then(|v| v.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Bearer"))
            .map_or_else(String::new, |(_, token)| token.to_owned())
    })
}
