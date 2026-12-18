//! A deterministic sample for each Rust wire variant is consumed by the TypeScript validators.
use super::*;
use crate::{
    config::Config,
    model::{PHONE_ID, WABA_ID},
};
use clap::{CommandFactory, FromArgMatches};

fn snapshot() -> Snapshot {
    let matches = Config::command()
        .mut_args(|arg| arg.env(None::<&str>))
        .get_matches_from(["palomar"]);
    let mut db = Db::seeded();
    db.subscriptions.fields.insert("messages".into());
    db.subscriptions
        .versions
        .insert("messages".into(), "v26.0".into());
    Snapshot {
        data: db,
        settings: Settings::from_config(&Config::from_arg_matches(&matches).unwrap()),
        requests: vec![],
    }
}
#[allow(
    clippy::too_many_lines,
    reason = "One typed sample per wire variant makes coverage and fixture updates reviewable."
)]
fn samples() -> Vec<EventKind> {
    let db = Db::seeded();
    let phone = db.phone_numbers[PHONE_ID].clone();
    let view = db.phone_settings[PHONE_ID].view(PHONE_ID);
    let session = db.sessions["15551230001"].clone();
    let business = db.businesses[crate::accounts::BUSINESS_ID].clone();
    let waba = db.wabas[WABA_ID].clone();
    let message=serde_json::from_value(serde_json::json!({"id":"wamid.fixture","waba_id":WABA_ID,"phone_number_id":PHONE_ID,"wa_id":"15551230001","direction":"inbound","body":"hello","status":"delivered","timestamp":"1700000000","error":null,"callback_data":null,"reply_to":null})).unwrap();
    let media = crate::media::Media {
        id: "2000000000000001".into(),
        phone_number_id: PHONE_ID.into(),
        filename: "sample.txt".into(),
        mime_type: "text/plain".into(),
        sha256: "a".repeat(64),
        file_size: 5,
        created_at: "1700000000".into(),
        expires_at: Some(1_702_592_000),
        use_case: None,
    };
    let qr = crate::qr::QrCode {
        code: "fixture".into(),
        phone_number_id: PHONE_ID.into(),
        prefilled_message: "hello".into(),
        deep_link_url: "https://wa.me/message/fixture".into(),
        sequence: 1,
    };
    let template = crate::templates::Template {
        id: "2000000000000002".into(),
        waba_id: WABA_ID.into(),
        name: "fixture".into(),
        language: "en_US".into(),
        category: crate::templates::Category::Utility,
        parameter_format: crate::template_components::ParameterFormat::Positional,
        status: crate::templates::Status::Approved,
        components: vec![crate::template_components::Component::Body {
            text: "hello".into(),
            example: None,
        }],
        rejected_reason: None,
        authentication: None,
        previous_status: None,
        message_send_ttl_seconds: None,
        revision: 1,
    };
    let mut webhook = Webhook::capture(
        "hook.fixture".into(),
        "1700000000".into(),
        WABA_ID,
        &serde_json::json!({"metadata":{"phone_number_id":PHONE_ID}}),
        "fixture-secret",
    )
    .unwrap();
    webhook.test = Some(crate::webhook_console::TestEvent {
        field: "messages".into(),
        version: "v26.0".into(),
        scenario: "received".into(),
        phone_number_id: None,
        flow_id: None,
    });
    // A capture held because neither subscription level is in place.
    let mut held = webhook.clone();
    held.test = None;
    held.status = crate::webhook::CaptureStatus::NotSubscribed;
    held.missing_subscription = Some(crate::webhook::MissingSubscription {
        waba: true,
        field: Some("messages".into()),
    });
    webhook.status = crate::webhook::CaptureStatus::Dropped;
    webhook.scenario = Some(crate::scenarios::Plan {
        seed: 42,
        sequence: 1,
        delay_ms: 25,
        copies: 0,
        dropped: true,
    });
    let fault = crate::faults::Fault {
        waba_id: Some(WABA_ID.into()),
        id: "2000000000000003".into(),
        recipient: None,
        message_type: crate::model::MessageType::Text,
        remaining: 1,
        code: 131_049,
        mode: crate::faults::Mode::Async,
    };
    vec![
        EventKind::Snapshot {
            state: snapshot(),
            missed_events: 0,
        },
        EventKind::StateReset(snapshot()),
        EventKind::BusinessChanged(business.clone()),
        EventKind::BusinessDeleted(business.id),
        EventKind::WabaChanged(waba.clone()),
        EventKind::WabaDeleted(waba.id),
        EventKind::SettingsChanged(snapshot().settings),
        EventKind::RequestRecorded(RequestLog {
            id: "palomar-fixture".into(),
            method: "GET".into(),
            route: "/{version}/{id}/{edge}".into(),
            status: 400,
            waba_id: Some(WABA_ID.into()),
            timestamp: "1700000000".into(),
            edge: Some("messages".into()),
            error: Some(crate::state::LoggedError {
                code: 131_026,
                message: "(#131026) Message undeliverable".into(),
                details: "Unable to deliver message.",
            }),
            fault: Some(crate::faults::FiredFault {
                waba_id: Some(WABA_ID.into()),
                id: "2000000000000003".into(),
                message_type: crate::model::MessageType::Text,
                recipient: Some("15551230001".into()),
            }),
        }),
        EventKind::MessageChanged(message),
        EventKind::MediaStored(media.clone()),
        EventKind::MediaDeleted(media.id),
        EventKind::SessionChanged(session.clone()),
        EventKind::SessionDeleted(session.wa_id),
        EventKind::PhoneChanged(view.clone()),
        EventKind::PhoneNumberChanged(phone.clone()),
        EventKind::PhoneCreated {
            phone,
            settings: view,
        },
        EventKind::BlocklistChanged {
            phone_number_id: PHONE_ID.into(),
            users: vec!["15551230001".into()],
        },
        EventKind::QrChanged(qr.clone()),
        EventKind::QrDeleted(qr.code),
        EventKind::TemplateChanged(template.clone()),
        EventKind::TemplateDeleted(template.id),
        EventKind::FlowChanged(crate::flows::Flow {
            updated_at: 1_700_000_000,
            metadata: palomar_domain::flows::Metadata {
                id: "2000000000000010".into(),
                waba_id: WABA_ID.into(),
                name: "Survey".into(),
                categories: vec![crate::flows::Category::Survey],
                status: crate::flows::Status::Draft,
                endpoint_uri: None,
            },
            asset: None,
            validation_errors: vec![],
            asset_revision: 0,
            preview: None,
        }),
        EventKind::FlowDeleted("2000000000000010".into()),
        EventKind::WebhookRecorded(webhook.clone()),
        EventKind::WebhookUpdated(held),
        EventKind::SubscriptionsChanged(db.subscriptions.view()),
        EventKind::FaultsChanged(vec![fault]),
        EventKind::TypingChanged {
            phone_number_id: PHONE_ID.into(),
            wa_id: "15551230001".into(),
            active: true,
        },
        EventKind::CallChanged({
            let mut call = palomar_domain::calls::Call::user_initiated(
                "wacid.palomar.0000000000000001".into(),
                PHONE_ID.into(),
                "15551230001".into(),
                1_700_000_000,
            );
            call.act(
                palomar_domain::calls::Action::Accept {
                    sdp: "v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\n".into(),
                    callback_data: Some("ticket-7".into()),
                },
                1_700_000_005,
            )
            .unwrap();
            call.act(palomar_domain::calls::Action::Terminate, 1_700_000_065)
                .unwrap();
            call
        }),
    ]
}

fn variant(event: &EventKind) -> &'static str {
    match event {
        EventKind::Snapshot { .. } => "snapshot",
        EventKind::PhoneCreated { .. } => "phone_created",
        EventKind::BlocklistChanged { .. } => "blocklist_changed",
        EventKind::StateReset(..) => "state_reset",
        EventKind::BusinessChanged(..) => "business_changed",
        EventKind::BusinessDeleted(..) => "business_deleted",
        EventKind::WabaChanged(..) => "waba_changed",
        EventKind::WabaDeleted(..) => "waba_deleted",
        EventKind::SettingsChanged(..) => "settings_changed",
        EventKind::RequestRecorded(..) => "request_recorded",
        EventKind::MessageChanged(..) => "message_changed",
        EventKind::TypingChanged { .. } => "typing_changed",
        EventKind::CallChanged(..) => "call_changed",
        EventKind::MediaStored(..) => "media_stored",
        EventKind::MediaDeleted(..) => "media_deleted",
        EventKind::SessionChanged(..) => "session_changed",
        EventKind::SessionDeleted(..) => "session_deleted",
        EventKind::PhoneChanged(..) => "phone_changed",
        EventKind::PhoneNumberChanged(..) => "phone_number_changed",
        EventKind::QrChanged(..) => "qr_changed",
        EventKind::QrDeleted(..) => "qr_deleted",
        EventKind::TemplateChanged(..) => "template_changed",
        EventKind::TemplateDeleted(..) => "template_deleted",
        EventKind::FlowChanged(..) => "flow_changed",
        EventKind::FlowDeleted(..) => "flow_deleted",
        EventKind::WebhookRecorded(..) => "webhook_recorded",
        EventKind::WebhookUpdated(..) => "webhook_updated",
        EventKind::SubscriptionsChanged(..) => "subscriptions_changed",
        EventKind::FaultsChanged(..) => "faults_changed",
    }
}
#[test]
fn rust_event_samples_match_the_shared_fixture() {
    let samples = samples();
    let kinds: std::collections::BTreeSet<_> = samples.iter().map(variant).collect();
    assert_eq!(kinds.len(), samples.len());
    let events: Vec<_> = samples
        .into_iter()
        .enumerate()
        .map(|(index, kind)| {
            serde_json::to_value(Event {
                id: index as u64 + 1,
                kind,
            })
            .unwrap()
        })
        .collect();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/protocol-events.json");
    let encoded = serde_json::to_string_pretty(&events).unwrap() + "\n";
    if std::env::var("PALOMAR_UPDATE_PROTOCOL_FIXTURES").as_deref() == Ok("1") {
        std::fs::write(&path, &encoded).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path)
            .expect("Regenerate the protocol fixture using the documented command"),
        encoded
    );
    let catalog_path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/webhook-fields.json");
    let catalog =
        serde_json::to_string_pretty(&crate::webhook_console::catalog_fixture()).unwrap() + "\n";
    if std::env::var("PALOMAR_UPDATE_PROTOCOL_FIXTURES").as_deref() == Ok("1") {
        std::fs::write(&catalog_path, &catalog).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(catalog_path).expect("Regenerate protocol fixtures"),
        catalog
    );
}

#[test]
fn static_flow_messages_match_the_shared_fixture() {
    use crate::{
        flows::{
            messaging::{Mode, Reply, Sent},
            r#static::Definition,
        },
        model::{Direction, MessageContent},
    };
    use serde_json::{Map, json};
    let definition=Definition::parse(r#"{"version":"7.3","screens":[{"id":"WELCOME","terminal":true,"layout":{"type":"SingleColumnLayout","children":[{"type":"TextInput","name":"name","label":"Your name","required":true},{"type":"Footer","label":"Done","on-click-action":{"name":"complete","payload":{"name":"${form.name}"}}}]}}]}"#).unwrap();
    let mut message:Message=serde_json::from_value(json!({"id":"wamid.flow-fixture","waba_id":WABA_ID,"phone_number_id":PHONE_ID,"wa_id":"15551230001","direction":"outbound","body":"Welcome","status":"delivered","timestamp":"1700000000","error":null,"callback_data":null,"reply_to":null})).unwrap();
    message.content = MessageContent::Flow {
        body: "Welcome".into(),
        flow: Box::new(Sent {
            id: "2000000000000010".into(),
            name: "Survey".into(),
            mode: Mode::Published,
            endpoint: false,
            init: false,
            completed: false,
            endpoint_uri: None,
            token: Some("fixture-token".into()),
            cta: "Open".into(),
            header: None,
            footer: None,
            screen: "WELCOME".into(),
            data: Map::new(),
            definition,
        }),
    };
    let invitation = Event {
        id: 1,
        kind: EventKind::MessageChanged(message.clone()),
    };
    message.direction = Direction::Inbound;
    message.reply_to = Some(message.id.clone());
    message.id = "wamid.flow-reply-fixture".into();
    message.content = crate::rich_messages::RichContent::NfmReply(Reply {
        name: "flow".into(),
        body: "Sent".into(),
        response_json: json!({"name":"Ana","flow_token":"fixture-token"}).to_string(),
    })
    .into_message();
    let completion = Event {
        id: 2,
        kind: EventKind::MessageChanged(message),
    };
    let duplicate = |event: &Event, id| {
        let EventKind::MessageChanged(message) = &event.kind else {
            panic!("message fixture required")
        };
        Event {
            id,
            kind: EventKind::MessageChanged(message.clone()),
        }
    };
    let mut endpoint = duplicate(&invitation, 3);
    endpoint.id = 3;
    if let EventKind::MessageChanged(message) = &mut endpoint.kind {
        message.id = "wamid.endpoint-fixture".into();
        if let MessageContent::Flow { flow, .. } = &mut message.content {
            flow.endpoint = true;
            flow.init = true;
            flow.endpoint_uri = Some("https://endpoint.test/private?token=hidden".into());
            flow.definition.data_api_version = Some("3.0".into());
            flow.definition.screens[0].layout.children[1].on_click_action =
                Some(crate::flows::r#static::Action::DataExchange {
                    payload: serde_json::from_value(json!({"name":"${form.name}"})).unwrap(),
                });
        }
    }
    let mut completed = duplicate(&endpoint, 4);
    completed.id = 4;
    if let EventKind::MessageChanged(message) = &mut completed.kind
        && let MessageContent::Flow { flow, .. } = &mut message.content
    {
        flow.completed = true;
    }
    let encoded = serde_json::to_string_pretty(&[invitation, completion, endpoint, completed])
        .unwrap()
        + "\n";
    assert!(!encoded.contains("endpoint.test"));
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/protocol-flow-messages.json");
    if std::env::var("PALOMAR_UPDATE_PROTOCOL_FIXTURES").as_deref() == Ok("1") {
        std::fs::write(&path, &encoded).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path).expect("Regenerate protocol fixtures"),
        encoded
    );
}

#[test]
fn interactive_messages_match_the_shared_fixture() {
    use crate::{
        interactive::Interactive,
        model::Direction,
        rich_messages::{ContactShare, RichContent},
    };
    use serde_json::json;
    let interactive = [
        json!({"type":"voice_call","body":{"text":"Call us"},"action":{"name":"voice_call","parameters":{"display_text":"Call on WhatsApp","ttl_minutes":100,"payload":"payload data"}}}),
        json!({"type":"address_message","body":{"text":"Your address"},"action":{"name":"address_message","parameters":{"country":"IN","values":{"name":"Ana","in_pin_code":"400063"},"saved_addresses":[{"id":"address1","value":{"city":"Mumbai","building_name":""}}],"validation_errors":{"in_pin_code":"We could not locate this pin code."}}}}),
        json!({"type":"request_contact_info","body":{"text":"Share your contact"},"action":{"name":"request_contact_info"}}),
        json!({"type":"carousel","body":{"text":"Products"},"action":{"cards":[{"card_index":0,"type":"product","action":{"product_retailer_id":"sku1","catalog_id":"1000000000000301"}},{"card_index":1,"type":"product","action":{"product_retailer_id":"sku2","catalog_id":"1000000000000301"}}]}}),
        json!({"type":"carousel","body":{"text":"New arrivals"},"action":{"cards":[{"card_index":0,"type":"cta_url","header":{"type":"image","image":{"link":"https://example.test/a.jpeg"}},"body":{"text":"First"},"action":{"name":"cta_url","parameters":{"display_text":"Buy now","url":"https://example.test/a"}}},{"card_index":1,"type":"cta_url","header":{"type":"video","video":{"link":"https://example.test/b.mp4"}},"action":{"buttons":[{"type":"quick_reply","quick_reply":{"id":"b","title":"More"}}]}}]}}),
        json!({"type":"product","action":{"catalog_id":"1000000000000301","product_retailer_id":"sku1"}}),
        json!({"type":"product_list","header":{"type":"text","text":"Shop"},"body":{"text":"Our products"},"action":{"catalog_id":"1000000000000301","sections":[{"title":"Top","product_items":[{"product_retailer_id":"sku1"}]},{"title":"New","product_items":[{"product_retailer_id":"sku2"}]}]}}),
        json!({"type":"catalog_message","body":{"text":"See our catalog"},"action":{"name":"catalog_message","parameters":{"thumbnail_product_retailer_id":"sku1"}},"footer":{"text":"Deals"}}),
    ];
    let mut events: Vec<Event> = interactive
        .into_iter()
        .map(|value| RichContent::Interactive(serde_json::from_value::<Interactive>(value).unwrap()))
        .chain([RichContent::ContactShare(ContactShare {
            wa_id: "15551230001".into(),
        })])
        .enumerate()
        .map(|(index, rich)| {
            let mut message: Message = serde_json::from_value(json!({"id":format!("wamid.interactive-fixture-{index}"),"waba_id":WABA_ID,"phone_number_id":PHONE_ID,"wa_id":"15551230001","direction":"outbound","body":"","status":"delivered","timestamp":"1700000000","error":null,"callback_data":null,"reply_to":null})).unwrap();
            message.content = rich.into_message();
            Event {
                id: index as u64 + 1,
                kind: EventKind::MessageChanged(message),
            }
        })
        .collect();
    if let Some(Event {
        kind: EventKind::MessageChanged(share),
        ..
    }) = events.last_mut()
    {
        share.direction = Direction::Inbound;
    }
    let encoded = serde_json::to_string_pretty(&events).unwrap() + "\n";
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/protocol-interactive-messages.json");
    if std::env::var("PALOMAR_UPDATE_PROTOCOL_FIXTURES").as_deref() == Ok("1") {
        std::fs::write(&path, &encoded).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path).expect("Regenerate protocol fixtures"),
        encoded
    );
}

#[test]
fn authentication_templates_match_the_shared_fixture() {
    use palomar_domain::templates::authentication::Authentication;
    use serde_json::json;
    let template = crate::templates::Template {
        id: "2000000000000020".into(),
        waba_id: WABA_ID.into(),
        name: "verification_code".into(),
        language: "en_US".into(),
        category: crate::templates::Category::Authentication,
        parameter_format: crate::template_components::ParameterFormat::Positional,
        status: crate::templates::Status::Approved,
        components: Vec::new(),
        rejected_reason: None,
        authentication: Some(Authentication {
            add_security_recommendation: true,
            code_expiration_minutes: Some(5),
            button_text: None,
        }),
        previous_status: None,
        message_send_ttl_seconds: Some(60),
        revision: 1,
    };
    let mut db = crate::model::Db::seeded();
    db.templates.insert(template.id.clone(), template.clone());
    // Rendered by the real send path, from Meta's example request.
    let send: crate::template_send::TemplateSend = serde_json::from_value(json!({
        "name":"verification_code","language":{"code":"en_US"},
        "components":[
            {"type":"body","parameters":[{"type":"text","text":"J$FpnYnP"}]},
            {"type":"button","sub_type":"url","index":"0","parameters":[{"type":"text","text":"J$FpnYnP"}]}
        ]
    }))
    .unwrap();
    let mut message: Message = serde_json::from_value(json!({"id":"wamid.otp-fixture","waba_id":WABA_ID,"phone_number_id":PHONE_ID,"wa_id":"15551230001","direction":"outbound","body":"","status":"delivered","timestamp":"1700000000","error":null,"callback_data":null,"reply_to":null})).unwrap();
    message.content = send.render(&db, PHONE_ID).unwrap();
    let events = [
        Event {
            id: 1,
            kind: EventKind::TemplateChanged(template),
        },
        Event {
            id: 2,
            kind: EventKind::MessageChanged(message),
        },
    ];
    let encoded = serde_json::to_string_pretty(&events).unwrap() + "\n";
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/protocol-authentication.json");
    if std::env::var("PALOMAR_UPDATE_PROTOCOL_FIXTURES").as_deref() == Ok("1") {
        std::fs::write(&path, &encoded).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path).expect("Regenerate protocol fixtures"),
        encoded
    );
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one fixture covering every new template component"
)]
fn template_buttons_match_the_shared_fixture() {
    use crate::{
        flows::{Flow, Status},
        template_components::{Component, ParameterFormat},
        templates::{Category, Template},
    };
    use serde_json::json;
    let definition = json!({"version":"7.3","screens":[{"id":"WELCOME","terminal":true,"layout":{"type":"SingleColumnLayout","children":[
        {"type":"TextHeading","text":"Hello"},
        {"type":"Footer","label":"Complete","on-click-action":{"name":"complete","payload":{}}}]}}]});
    let mut db = crate::model::Db::seeded();
    let asset = definition.to_string();
    let flow = Flow {
        metadata: palomar_domain::flows::Metadata {
            id: "1000000000000901".into(),
            waba_id: WABA_ID.into(),
            name: "welcome".into(),
            categories: vec![crate::flows::Category::Other],
            status: Status::Published,
            endpoint_uri: None,
        },
        validation_errors: crate::flows::json::validate(&asset).unwrap(),
        asset: Some(asset.into()),
        updated_at: 1_700_000_000,
        asset_revision: 0,
        preview: None,
    };
    db.flows.insert(flow.metadata.id.clone(), flow);
    let template = |id: &str, name: &str, category, components: serde_json::Value| Template {
        id: id.into(),
        waba_id: WABA_ID.into(),
        name: name.into(),
        language: "en_US".into(),
        category,
        parameter_format: ParameterFormat::Positional,
        status: crate::templates::Status::Approved,
        components: serde_json::from_value::<Vec<Component>>(components).unwrap(),
        rejected_reason: None,
        authentication: None,
        previous_status: None,
        message_send_ttl_seconds: None,
        revision: 1,
    };
    let templates = [
        template(
            "2000000000000030",
            "buttons",
            Category::Utility,
            json!([{"type":"BODY","text":"Choose"},{"type":"BUTTONS","buttons":[
                {"type":"FLOW","text":"Open flow!","flow_id":"1000000000000901","flow_action":"navigate","navigate_screen":"WELCOME"},
                {"type":"VOICE_CALL","text":"Call Now","ttl_minutes":1440},
                {"type":"REQUEST_CONTACT_INFO"}]}]),
        ),
        template(
            "2000000000000031",
            "permission",
            Category::Marketing,
            json!([{"type":"BODY","text":"Can we call you?"},{"type":"call_permission_request"}]),
        ),
        template(
            "2000000000000032",
            "offer",
            Category::Marketing,
            json!([{"type":"limited_time_offer","limited_time_offer":{"text":"Expiring offer!","has_expiration":true}},
                {"type":"BODY","text":"Use the code"},
                {"type":"BUTTONS","buttons":[{"type":"COPY_CODE","example":"CARIBE25"}]}]),
        ),
        template(
            "2000000000000033",
            "appointment",
            Category::Utility,
            json!([{"type":"HEADER","format":"TEXT","text":"Appointment"},{"type":"BODY","text":"Your appointment is confirmed."},{"type":"BUTTONS","buttons":[{"type":"booking_status","booking_url":{"url":"https://example.com/booking/{{1}}","example":["ABC"]},"notes":{"text":"Please arrive early."}}]}]),
        ),
    ];
    for template in &templates {
        db.templates.insert(template.id.clone(), template.clone());
    }
    // Rendered by the real send path, from Meta's example requests.
    let sends = [
        json!({"name":"buttons","language":{"code":"en_US"},"components":[
            {"type":"button","sub_type":"flow","index":"0","parameters":[{"type":"action","action":{"flow_token":"FLOW_TOKEN"}}]},
            {"type":"button","sub_type":"voice_call","parameters":[{"type":"ttl_minutes","ttl_minutes":100},{"type":"payload","payload":"payload data"}]}]}),
        json!({"name":"permission","language":{"code":"en_US"}}),
        json!({"name":"offer","language":{"code":"en_US"},"components":[
            {"type":"limited_time_offer","parameters":[{"type":"limited_time_offer","limited_time_offer":{"expiration_time_ms":1_698_562_800_000_i64}}]},
            {"type":"button","sub_type":"copy_code","index":0,"parameters":[{"type":"coupon_code","coupon_code":"CARIBE25"}]},
            {"type":"tap_target_configuration","parameters":[{"type":"tap_target_configuration","tap_target_configuration":[{"url":"https://www.luckyshrubs.com/","title":"Offer Details"}]}]}]}),
        json!({"name":"appointment","language":{"code":"en_US"},"components":[
            {"type":"header"},{"type":"body"},{"type":"button","sub_type":"booking_status","index":0,"parameters":[{"type":"action","action":{"booking_status":{"start_datetime":"2026-03-15T09:00:00-07:00","location":"123 Main St","booking_url":"ABC"}}}]}]}),
    ];
    let mut kinds: Vec<EventKind> = templates
        .into_iter()
        .map(EventKind::TemplateChanged)
        .collect();
    for (index, send) in sends.into_iter().enumerate() {
        let send: crate::template_send::TemplateSend = serde_json::from_value(send).unwrap();
        let mut message: Message = serde_json::from_value(json!({"id":format!("wamid.template-buttons-{index}"),"waba_id":WABA_ID,"phone_number_id":PHONE_ID,"wa_id":"15551230001","direction":"outbound","body":"","status":"delivered","timestamp":"1700000000","error":null,"callback_data":null,"reply_to":null})).unwrap();
        message.content = send.render(&db, PHONE_ID).unwrap();
        kinds.push(EventKind::MessageChanged(message));
    }
    let mut call = palomar_domain::calls::Call::user_initiated(
        "wacid.template-buttons".into(),
        PHONE_ID.into(),
        "15551230001".into(),
        1_700_000_000,
    );
    call.cta_payload = Some("payload data".into());
    kinds.push(EventKind::CallChanged(call));
    let events: Vec<Event> = kinds
        .into_iter()
        .enumerate()
        .map(|(index, kind)| Event {
            id: index as u64 + 1,
            kind,
        })
        .collect();
    let encoded = serde_json::to_string_pretty(&events).unwrap() + "\n";
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/protocol-template-buttons.json");
    if std::env::var("PALOMAR_UPDATE_PROTOCOL_FIXTURES").as_deref() == Ok("1") {
        std::fs::write(&path, &encoded).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path).expect("Regenerate protocol fixtures"),
        encoded
    );
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "One fixture: five templates and Meta's example sends."
)]
fn catalog_templates_match_the_shared_fixture() {
    use crate::{
        template_components::{Component, ParameterFormat},
        templates::{Category, Template},
    };
    use serde_json::json;
    let mut db = crate::model::Db::seeded();
    let catalog = db
        .wabas
        .get(WABA_ID)
        .and_then(|waba| waba.catalog_id.clone())
        .unwrap();
    let template = |id: &str, name: &str, components: serde_json::Value| Template {
        id: id.into(),
        waba_id: WABA_ID.into(),
        name: name.into(),
        language: "en_US".into(),
        category: Category::Marketing,
        parameter_format: ParameterFormat::Positional,
        status: crate::templates::Status::Approved,
        components: serde_json::from_value::<Vec<Component>>(components).unwrap(),
        rejected_reason: None,
        authentication: None,
        previous_status: None,
        message_send_ttl_seconds: None,
        revision: 1,
    };
    let media_card = json!({"components":[
        {"type":"HEADER","format":"IMAGE","example":{"header_handle":["4::aW1hZ2U="]}},
        {"type":"BODY","text":"Meet {{1}}","example":{"body_text":[["Aloe"]]}},
        {"type":"BUTTONS","buttons":[
            {"type":"QUICK_REPLY","text":"Send me more like this!"},
            {"type":"URL","text":"Shop","url":"https://www.luckyshrub.com/rare-succulents/{{1}}","example":["BUDDHA"]}]}]});
    let product_card = json!({"components":[{"type":"HEADER","format":"PRODUCT"},{"type":"BUTTONS","buttons":[{"type":"SPM","text":"View"}]}]});
    let templates = [
        template(
            "2000000000000040",
            "intro_catalog_offer",
            json!([{"type":"BODY","text":"Now shop for your favorite products right here on WhatsApp!"},
                {"type":"FOOTER","text":"Best grocery deals on WhatsApp!"},
                {"type":"BUTTONS","buttons":[{"type":"CATALOG","text":"View catalog"}]}]),
        ),
        template(
            "2000000000000041",
            "spm_template",
            json!([{"type":"HEADER","format":"PRODUCT"},
                {"type":"BODY","text":"Use code 15OFF to get 15% off our newest succulent!"},
                {"type":"BUTTONS","buttons":[{"type":"SPM","text":"View"}]}]),
        ),
        template(
            "2000000000000042",
            "abandoned_cart",
            json!([{"type":"HEADER","format":"TEXT","text":"Forget something?"},
                {"type":"BODY","text":"Looks like you left these items in your cart."},
                {"type":"BUTTONS","buttons":[{"type":"MPM","text":"View items"}]}]),
        ),
        template(
            "2000000000000043",
            "media_cards",
            json!([{"type":"BODY","text":"Rare succulents for sale!"},
                {"type":"CAROUSEL","cards":[media_card, media_card]}]),
        ),
        template(
            "2000000000000044",
            "product_cards",
            json!([{"type":"BODY","text":"Rare succulents for sale!"},
                {"type":"CAROUSEL","cards":[product_card, product_card]}]),
        ),
    ];
    for template in &templates {
        db.templates.insert(template.id.clone(), template.clone());
    }
    let media = |index: usize, plant: &str| {
        json!({"card_index":index,"components":[
        {"type":"header","parameters":[{"type":"image","image":{"link":format!("https://www.luckyshrub.com/{plant}.png")}}]},
        {"type":"body","parameters":[{"type":"text","text":plant}]},
        {"type":"button","sub_type":"quick_reply","index":0,"parameters":[{"type":"payload","payload":format!("more-{plant}")}]},
        {"type":"button","sub_type":"url","index":1,"parameters":[{"type":"text","text":plant}]}]})
    };
    let product = |index: usize| {
        json!({"card_index":index,"components":[
        {"type":"header","parameters":[{"type":"product","product":{"product_retailer_id":format!("sku{index}"),"catalog_id":catalog}}]}]})
    };
    // Rendered by the real send path, from Meta's example requests.
    let sends = [
        json!({"name":"intro_catalog_offer","language":{"code":"en_US"},"components":[
            {"type":"button","sub_type":"CATALOG","index":0,"parameters":[{"type":"action","action":{"thumbnail_product_retailer_id":"2lc20305pt"}}]}]}),
        json!({"name":"spm_template","language":{"code":"en_US"},"components":[
            {"type":"header","parameters":[{"type":"product","product":{"product_retailer_id":"nqryix03ez","catalog_id":catalog}}]}]}),
        json!({"name":"abandoned_cart","language":{"code":"en_US"},"components":[
            {"type":"button","sub_type":"mpm","index":0,"parameters":[{"type":"action","action":{"thumbnail_product_retailer_id":"2lc20305pt","sections":[
                {"title":"Popular Bundles","product_items":[{"product_retailer_id":"2lc20305pt"},{"product_retailer_id":"nqryix03ez"}]},
                {"title":"Premium Succulents","product_items":[{"product_retailer_id":"vrpj01fvwp"}]}]}}]}]}),
        json!({"name":"media_cards","language":{"code":"en_US"},"components":[
            {"type":"carousel","cards":[media(0, "aloe"), media(1, "echeveria")]}]}),
        json!({"name":"product_cards","language":{"code":"en_US"},"components":[
            {"type":"carousel","cards":[product(0), product(1), product(2)]}]}),
    ];
    let mut kinds: Vec<EventKind> = templates
        .into_iter()
        .map(EventKind::TemplateChanged)
        .collect();
    for (index, send) in sends.into_iter().enumerate() {
        let send: crate::template_send::TemplateSend = serde_json::from_value(send).unwrap();
        let mut message: Message = serde_json::from_value(json!({"id":format!("wamid.catalog-templates-{index}"),"waba_id":WABA_ID,"phone_number_id":PHONE_ID,"wa_id":"15551230001","direction":"outbound","body":"","status":"delivered","timestamp":"1700000000","error":null,"callback_data":null,"reply_to":null})).unwrap();
        message.content = send.render(&db, PHONE_ID).unwrap();
        kinds.push(EventKind::MessageChanged(message));
    }
    let events: Vec<Event> = kinds
        .into_iter()
        .enumerate()
        .map(|(index, kind)| Event {
            id: index as u64 + 1,
            kind,
        })
        .collect();
    let encoded = serde_json::to_string_pretty(&events).unwrap() + "\n";
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/protocol-catalog-templates.json");
    if std::env::var("PALOMAR_UPDATE_PROTOCOL_FIXTURES").as_deref() == Ok("1") {
        std::fs::write(&path, &encoded).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path).expect("Regenerate protocol fixtures"),
        encoded
    );
}

#[test]
fn status_journals_match_the_shared_fixture() {
    use palomar_domain::messages::history::{Entry, Journal, Origin};
    let mut message: Message = serde_json::from_value(serde_json::json!({
        "id":"wamid.journal","waba_id":WABA_ID,"phone_number_id":PHONE_ID,"wa_id":"15551230001",
        "direction":"outbound","body":"Hello","status":"sent","timestamp":"1700000000",
        "error":null,"callback_data":null,"reply_to":null
    }))
    .unwrap();
    let mut journal = Journal::started(crate::model::Direction::Outbound, 1_700_000_000);
    journal
        .record(Entry {
            status: crate::model::MessageStatus::Sent,
            timestamp: 1_700_000_005,
            origin: Origin::Transition,
            error_code: None,
        })
        .unwrap();
    message.status_journal = Some(journal);
    let event = Event {
        id: 1,
        kind: EventKind::MessageChanged(message),
    };
    let encoded = serde_json::to_string_pretty(&[event]).unwrap() + "\n";
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/protocol-status-journal.json");
    if std::env::var("PALOMAR_UPDATE_PROTOCOL_FIXTURES").as_deref() == Ok("1") {
        std::fs::write(&path, &encoded).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path).expect("Regenerate protocol fixtures"),
        encoded
    );
}

#[test]
fn identity_hash_messages_match_the_shared_fixture() {
    let message: Message = serde_json::from_value(serde_json::json!({
        "id":"wamid.identity", "waba_id":WABA_ID, "phone_number_id":PHONE_ID,
        "wa_id":"15551230001", "direction":"outbound", "body":"Statement",
        "status":"accepted", "timestamp":"1700000000", "error":null,
        "callback_data":null, "reply_to":null, "recipient_identity_key_hash":"opaque-fixture"
    }))
    .unwrap();
    let event = Event {
        id: 1,
        kind: EventKind::MessageChanged(message),
    };
    let encoded = serde_json::to_string_pretty(&[event]).unwrap() + "\n";
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/protocol-identity.json");
    if std::env::var("PALOMAR_UPDATE_PROTOCOL_FIXTURES").as_deref() == Ok("1") {
        std::fs::write(&path, &encoded).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path).expect("Regenerate protocol fixtures"),
        encoded
    );
}
