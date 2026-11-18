//! A bounded static Flow interpreter; expressions are references, never executable code.

mod evaluate;
pub(crate) use evaluate::Step;
pub(crate) use evaluate::{complete, prepare, step_action};

use crate::engine::EngineError;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub(crate) const DEFINITION_LIMIT: usize = 16 * 1024;
pub(crate) const DATA_LIMIT: usize = 8 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Definition {
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_api_version: Option<String>,
    pub screens: Vec<Screen>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routing_model: Option<Value>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Screen {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default)]
    pub terminal: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub refresh_on_back: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success: Option<bool>,
    #[serde(default)]
    pub data: Map<String, Value>,
    pub layout: Layout,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layout {
    pub r#type: String,
    pub children: Vec<Node>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) struct Node {
    pub r#type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Node>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_source: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub init_value: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_chars: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_chars: Option<usize>,
    /// `TextArea`'s limit; `TextInput` uses `max-chars`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_selected_items: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_selected_items: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_click_action: Option<Action>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "name", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Action {
    Navigate {
        next: Next,
        payload: Map<String, Value>,
    },
    Complete {
        payload: Map<String, Value>,
    },
    DataExchange {
        payload: Map<String, Value>,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Next {
    pub r#type: String,
    pub name: String,
}

pub(crate) fn invalid() -> EngineError {
    EngineError::Invalid(
        "Use a supported static Flow: text, Form, inputs, choices, OptIn, DatePicker, and one navigate/complete Footer per screen. Expressions must be exact data/form references.",
    )
}
pub(crate) fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= max
        && !value.chars().any(|c| c.is_control() && c != '\n')
}
pub(crate) fn name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
/// Whether the route graph has a cycle; recursion is bounded by the 16-screen limit.
fn cyclic(routes: &std::collections::BTreeMap<&str, Vec<&str>>) -> bool {
    fn visit<'a>(
        id: &'a str,
        routes: &std::collections::BTreeMap<&'a str, Vec<&'a str>>,
        path: &mut Vec<&'a str>,
        done: &mut std::collections::BTreeSet<&'a str>,
    ) -> bool {
        if path.contains(&id) {
            return true;
        }
        if !done.insert(id) {
            return false;
        }
        path.push(id);
        let found = routes
            .get(id)
            .is_some_and(|targets| targets.iter().any(|to| visit(to, routes, path, done)));
        path.pop();
        found
    }
    let mut done = std::collections::BTreeSet::new();
    routes
        .keys()
        .any(|id| visit(id, routes, &mut Vec::new(), &mut done))
}
pub(crate) fn check_data(value: &Value) -> Result<(), EngineError> {
    if serde_json::to_vec(value).map_err(|_| invalid())?.len() > DATA_LIMIT {
        return Err(EngineError::Invalid(
            "Flow data and results must fit 8 KiB.",
        ));
    }
    Ok(())
}
pub(crate) fn flatten(nodes: &[Node]) -> Vec<&Node> {
    nodes
        .iter()
        .flat_map(|node| {
            if node.r#type == "Form" {
                node.children.iter().collect()
            } else {
                vec![node]
            }
        })
        .collect()
}
pub(crate) fn is_input(node: &Node) -> bool {
    matches!(
        node.r#type.as_str(),
        "TextInput"
            | "TextArea"
            | "Dropdown"
            | "RadioButtonsGroup"
            | "CheckboxGroup"
            | "OptIn"
            | "DatePicker"
    )
}
impl Definition {
    pub(crate) fn parse(raw: &str) -> Result<Self, EngineError> {
        if raw.len() > DEFINITION_LIMIT {
            return Err(EngineError::Invalid(
                "Static Flow messages support definitions up to 16 KiB.",
            ));
        }
        let definition: Self = serde_json::from_str(raw).map_err(|_| invalid())?;
        definition.validate()?;
        Ok(definition)
    }
    pub(crate) fn validate(&self) -> Result<(), EngineError> {
        let canonical = serde_json::to_string(self).map_err(|_| invalid())?;
        if !super::json::validate(&canonical)?.is_empty() {
            return Err(invalid());
        }
        if self.data_api_version.as_deref().is_some_and(|v| v != "3.0") {
            return Err(invalid());
        }
        if serde_json::to_vec(self).map_err(|_| invalid())?.len() > DEFINITION_LIMIT
            || self.screens.is_empty()
            || self.screens.len() > 16
        {
            return Err(invalid());
        }
        let ids: std::collections::BTreeSet<_> =
            self.screens.iter().map(|s| s.id.as_str()).collect();
        if ids.len() != self.screens.len() || !self.screens.iter().any(|s| s.terminal) {
            return Err(invalid());
        }
        for screen in &self.screens {
            if !name(&screen.id)
                || screen.title.as_ref().is_some_and(|s| !bounded(s, 80))
                || self.data_api_version.is_some() && screen.id == "SUCCESS"
                || self.data_api_version.is_none() && screen.refresh_on_back
                || screen.layout.r#type != "SingleColumnLayout"
                || screen.layout.children.len() > 50
            {
                return Err(invalid());
            }
            for node in &screen.layout.children {
                if node.r#type == "Form" {
                    evaluate::validate_node(node)?;
                }
                if node.r#type == "Form"
                    && (node.name.as_deref().is_none_or(|n| !name(n))
                        || node.children.iter().any(|n| n.r#type == "Form"))
                {
                    return Err(invalid());
                }
            }
            let nodes = flatten(&screen.layout.children);
            // Meta allows at most five `OptIn` components per screen.
            if nodes.len() > 100
                || nodes.iter().filter(|n| n.r#type == "Footer").count() != 1
                || nodes.iter().filter(|n| n.r#type == "OptIn").count() > 5
            {
                return Err(invalid());
            }
            let mut fields = std::collections::BTreeSet::new();
            for node in nodes {
                evaluate::validate_node(node)?;
                if is_input(node) && !fields.insert(node.name.as_deref().ok_or_else(invalid)?) {
                    return Err(invalid());
                }
                if let Some(action) = &node.on_click_action {
                    match action {
                        Action::Complete { .. } if screen.terminal => {}
                        Action::DataExchange { .. }
                            if self.data_api_version.as_deref() == Some("3.0") => {}
                        Action::Navigate { next, .. }
                            if !screen.terminal
                                && next.r#type == "screen"
                                && ids.contains(next.name.as_str()) => {}
                        _ => return Err(invalid()),
                    }
                }
            }
        }
        self.validate_routes(&ids)?;
        Ok(())
    }
    /// Meta's routing rules: endpoint Flows declare a model that lists every screen and
    /// whose routes exist, never
    /// target their own screen, are forward-only, end at terminal screens, leave an
    /// entry screen, and number at most 10. Meta does not define a "branch"; Palomar
    /// counts routes.
    fn validate_routes(&self, ids: &std::collections::BTreeSet<&str>) -> Result<(), EngineError> {
        let Some(model) = &self.routing_model else {
            return if self.data_api_version.is_some() {
                Err(EngineError::Invalid(
                    "Flows powered by an endpoint require a routing_model.",
                ))
            } else {
                Ok(())
            };
        };
        let routes = self.routes().ok_or_else(invalid)?;
        let total: usize = routes.values().map(Vec::len).sum();
        let routing = |message| Err(EngineError::Invalid(message));
        if model
            .as_object()
            .is_some_and(|m| m.keys().any(|id| !ids.contains(id.as_str())))
            || routes.values().flatten().any(|to| !ids.contains(to))
        {
            return Err(invalid());
        }
        // Meta: "Following screens are missing in the routing model".
        if ids.iter().any(|id| !routes.contains_key(id)) {
            return routing("Every screen must appear in routing_model.");
        }
        if total > 10 {
            return routing("routing_model allows at most 10 routes.");
        }
        if routes.iter().any(|(from, targets)| targets.contains(from)) {
            return routing("A route cannot target its own screen.");
        }
        // A screen that routes nowhere ends its routes, so it must be terminal.
        if routes
            .iter()
            .flat_map(|(from, targets)| std::iter::once(*from).chain(targets.iter().copied()))
            .any(|id| {
                routes.get(id).is_none_or(Vec::is_empty)
                    && !self.screen(id).is_ok_and(|screen| screen.terminal)
            })
        {
            return routing("Every route must end at a terminal screen.");
        }
        // Forward-only: any cycle would route back to an earlier screen.
        if cyclic(&routes) {
            return routing("routing_model lists forward routes only.");
        }
        if !self.screens.iter().any(|screen| self.is_entry(&screen.id)) {
            return routing("routing_model needs an entry screen with no inbound route.");
        }
        Ok(())
    }
    /// Screen ID to the screens it routes to.
    fn routes(&self) -> Option<std::collections::BTreeMap<&str, Vec<&str>>> {
        self.routing_model
            .as_ref()?
            .as_object()?
            .iter()
            .map(|(id, targets)| {
                Some((
                    id.as_str(),
                    targets
                        .as_array()?
                        .iter()
                        .map(Value::as_str)
                        .collect::<Option<Vec<_>>>()?,
                ))
            })
            .collect()
    }
    /// Whether the endpoint may answer `from` with `to`: a declared route, or the same
    /// screen "refreshed" for validation.
    pub(crate) fn routes_to(&self, from: &str, to: &str) -> bool {
        from == to
            || self
                .routes()
                .is_some_and(|routes| routes.get(from).is_some_and(|t| t.contains(&to)))
    }
    /// Meta: an entry screen has no inbound route; without an endpoint, it is not the
    /// `next` screen of any navigate action.
    pub(crate) fn is_entry(&self, id: &str) -> bool {
        if let Some(routes) = self.routes() {
            return routes.values().flatten().all(|to| *to != id);
        }
        !self.screens.iter().any(|screen| {
            flatten(&screen.layout.children).iter().any(|node| {
                matches!(&node.on_click_action, Some(Action::Navigate { next, .. }) if next.name == id)
            })
        })
    }
    pub(crate) fn screen(&self, id: &str) -> Result<&Screen, EngineError> {
        self.screens
            .iter()
            .find(|s| s.id == id)
            .ok_or(EngineError::Invalid(
                "Flow screen is not part of this definition.",
            ))
    }
}
