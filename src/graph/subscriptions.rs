//! Graph subscription operations share verification and precedence with the local control API.

use axum::http::Method;
use serde_json::{Value, json};

use crate::{
    engine::EngineError,
    events::EventKind,
    model::NodeKind,
    params::Params,
    state::AppState,
    subscriptions::{Activation, Endpoint, Scope},
};

pub(super) async fn dispatch(
    state: &AppState,
    kind: NodeKind,
    id: &str,
    edge: Option<&str>,
    method: &Method,
    params: &Params,
) -> Result<Value, EngineError> {
    if *method != Method::GET && state.inner.shutdown.is_cancelled() {
        return Err(EngineError::ShuttingDown);
    }
    match (kind, edge, method) {
        (NodeKind::App, Some("subscriptions"), &Method::POST) => {
            if params.required("object")? != "whatsapp_business_account" {
                return Err(EngineError::Invalid(
                    "object must be whatsapp_business_account.",
                ));
            }
            // Local controls can clear a callback with an empty URL. Graph POST
            // configures a verified endpoint; deletion has its own operation.
            // Validate before configure_callback's local empty-to-None handling
            // can discard the previously saved endpoint and replace its fields.
            Endpoint::parse(params.required("callback_url")?)?;
            state
                .configure_callback(Scope::App, params, Activation::Preserve)
                .await?;
        }
        (NodeKind::App, Some("subscriptions"), &Method::GET) => {
            let db = state.inner.db.read();
            let data: Vec<_> = db.subscriptions.app.iter().map(|endpoint| json!({"object":"whatsapp_business_account","callback_url":endpoint.display(),"active":true,"fields":db.subscriptions.fields.iter().map(|name|json!({"name":name,"version":db.subscriptions.versions.get(name).map_or(crate::webhook_console::VERSION, String::as_str)})).collect::<Vec<_>>()})).collect();
            return Ok(json!({"data":data}));
        }
        (NodeKind::App, Some("subscriptions"), &Method::DELETE) => state.mutate(|db, events| {
            db.subscriptions.app = None;
            db.subscriptions.fields.clear();
            db.subscriptions.versions.clear();
            events.publish(EventKind::SubscriptionsChanged(db.subscriptions.view()));
        }),
        (NodeKind::Waba, Some("subscribed_apps"), &Method::GET) => {
            let db = state.inner.db.read();
            let data = if db.subscriptions.subscribed(id) {
                let mut app =
                    json!({"whatsapp_business_api_data":{"id":db.app_id,"name":"Palomar"}});
                // Meta returns a WABA override beside the app data, not inside it.
                if let Some(endpoint) = db
                    .subscriptions
                    .binding(id)
                    .and_then(|binding| binding.callback.as_ref())
                {
                    app["override_callback_uri"] = json!(endpoint.display());
                }
                vec![app]
            } else {
                Vec::new()
            };
            return Ok(json!({"data":data}));
        }
        (NodeKind::Waba, Some("subscribed_apps"), &Method::POST) => {
            if params.value("override_callback_uri").is_some() {
                state
                    .configure_callback(Scope::Waba(id), params, Activation::WabaOnly)
                    .await?;
            } else {
                state.subscribe_waba(id, true)?;
            }
        }
        (NodeKind::Waba, Some("subscribed_apps"), &Method::DELETE) => {
            state.subscribe_waba(id, false)?;
        }
        (NodeKind::Phone, None, &Method::POST) => {
            let object = params
                .object("webhook_configuration")?
                .ok_or(EngineError::Missing("webhook_configuration is required."))?;
            state
                .configure_callback(
                    Scope::Phone(id),
                    &Params::from_object(object),
                    Activation::Preserve,
                )
                .await?;
        }
        _ => {
            return Err(EngineError::Invalid(
                "This subscription operation is not supported.",
            ));
        }
    }
    Ok(json!({"success":true}))
}
