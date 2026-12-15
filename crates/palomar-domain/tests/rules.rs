//! Domain contracts run synchronously without HTTP, a runtime, shared state, or clock sleeps.
use palomar_domain::{
    messages::MessageStatus,
    phone::{Command, ManagedPhone, Pin, Registration, Verification},
    templates::components::{
        BodyExample, Component, NamedExample, ParameterFormat, validate, variables,
    },
    templates::{Category, DEFAULT_TTL_SECONDS, effective_ttl, ttl_allowed},
    validation::{account_name, session_name, wa_id},
};
use serde_json::json;

#[test]
fn delivery_cannot_skip_steps_rewind_or_leave_a_terminal_state() {
    let mut status = MessageStatus::Accepted;
    assert!(!status.transition_to(MessageStatus::Read));
    assert_eq!(status, MessageStatus::Accepted);
    assert!(status.transition_to(MessageStatus::Sent));
    assert!(!status.transition_to(MessageStatus::Accepted));
    assert!(status.transition_to(MessageStatus::Delivered));
    assert!(!status.transition_to(MessageStatus::Failed));
    assert!(status.transition_to(MessageStatus::Read));
    assert!(!status.transition_to(MessageStatus::Read));
    assert!(status.transition_to(MessageStatus::Played));
    assert!(status.is_delivered());
    for next in [
        MessageStatus::Accepted,
        MessageStatus::Sent,
        MessageStatus::Delivered,
        MessageStatus::Read,
        MessageStatus::Played,
        MessageStatus::Failed,
    ] {
        assert!(!status.transition_to(next));
        let mut failed = MessageStatus::Failed;
        assert!(!failed.transition_to(next));
        assert_eq!(failed, MessageStatus::Failed);
    }
    for start in [MessageStatus::Accepted, MessageStatus::Sent] {
        let mut failed = start;
        assert!(failed.transition_to(MessageStatus::Failed));
    }
}

#[test]
fn verification_expiry_is_exact_and_failed_commands_leave_state_unchanged() {
    let mut phone = ManagedPhone::unregistered();
    phone.apply(Command::RequestCode, 100).unwrap();
    let expected = Verification::CodeRequested { expires_at: 700 };
    assert_eq!(phone.verification(), expected);
    assert!(
        phone
            .apply(Command::VerifyCode("wrong".into()), 699)
            .is_err()
    );
    assert_eq!(phone.verification(), expected);
    let mut expired = phone.clone();
    assert!(
        expired
            .apply(Command::VerifyCode("123456".into()), 700)
            .is_err()
    );
    assert_eq!(expired.verification(), expected);
    assert!(
        phone
            .apply(Command::Register(Pin::parse("091827").unwrap()), 699)
            .is_err()
    );
    assert_eq!(phone.registration(), Registration::Deregistered);
    phone
        .apply(Command::VerifyCode("123456".into()), 699)
        .unwrap();
    phone
        .apply(Command::Register(Pin::parse("091827").unwrap()), 699)
        .unwrap();
    phone.apply(Command::Deregister, 700).unwrap();
    assert!(
        phone
            .apply(Command::Register(Pin::parse("000000").unwrap()), 701)
            .is_err()
    );
    assert_eq!(phone.registration(), Registration::Deregistered);
    phone
        .apply(Command::Register(Pin::parse("091827").unwrap()), 701)
        .unwrap();
}

#[test]
fn phone_serialization_and_debug_hide_pins_while_private_restore_is_explicit() {
    let mut phone = ManagedPhone::default();
    phone.apply(set_pin("091827"), 0).unwrap();
    let public = serde_json::to_value(&phone).unwrap();
    assert_eq!(public["two_step_enabled"], true);
    assert!(!public.to_string().contains("091827"));
    assert!(!format!("{phone:?}").contains("091827"));
    let command = set_pin("091827");
    assert!(!format!("{command:?}").contains("091827"));
    let mut restored: ManagedPhone = serde_json::from_value(public).unwrap();
    assert!(restored.persisted_pin().is_none());
    restored
        .restore_pin(&phone.persisted_pin().unwrap())
        .unwrap();
    assert_eq!(restored.persisted_pin().as_deref(), Some("091827"));
    assert_eq!(
        serde_json::to_value(restored.view("phone")).unwrap()["two_step_enabled"],
        true
    );
}

#[test]
fn identities_preserve_normalization_unicode_names_and_validation_messages() {
    assert_eq!(wa_id("+15551230001").unwrap(), "15551230001");
    assert_eq!(account_name("  Tienda Peña  ").unwrap(), "Tienda Peña");
    assert_eq!(session_name(" Ana ").unwrap(), "Ana");
    for invalid in ["+12", "１２３", "1555 123", "++15551230001"] {
        assert!(wa_id(invalid).is_err());
    }
    assert!(account_name(&"é".repeat(100)).is_ok());
    assert!(account_name(&"é".repeat(101)).is_err());
    assert!(session_name(&"é".repeat(81)).is_err());
    assert_eq!(
        account_name("a\nb").unwrap_err().to_string(),
        "Account names require 1 to 100 characters without control characters."
    );
}

#[test]
fn template_components_validate_examples_and_retain_the_existing_wire_shape() {
    let valid = Component::Body {
        text: "Hi {{1}}, order {{2}} is ready.".into(),
        example: Some(BodyExample {
            body_text: Some(vec![vec!["Ana".into(), "42".into()]]),
            body_text_named_params: None,
        }),
    };
    let positional = ParameterFormat::Positional;
    validate(positional, std::slice::from_ref(&valid)).unwrap();
    let encoded = serde_json::to_value(&valid).unwrap();
    assert_eq!(
        encoded,
        json!({"type":"BODY","text":"Hi {{1}}, order {{2}} is ready.","example":{"body_text":[["Ana","42"]]}})
    );
    let decoded = serde_json::from_value(encoded).unwrap();
    validate(positional, &[decoded]).unwrap();
    assert!(validate(positional, &[valid.clone(), valid.clone()]).is_err());
    assert!(validate(ParameterFormat::Named, &[valid]).is_err());
    for text in [
        "Hi {{2}}",
        "Hi {{01}}",
        "Hi {{1}}",
        "Hi {name}",
        "Hi {{name}}",
    ] {
        assert!(
            validate(
                positional,
                &[Component::Body {
                    text: text.into(),
                    example: None
                }]
            )
            .is_err()
        );
    }
}

#[test]
fn named_variables_follow_meta_rules_and_examples_name_each_variable_once() {
    let named = ParameterFormat::Named;
    assert_eq!(
        variables(
            "Thank you, {{first_name}}! Order {{order_number}}.",
            named,
            10
        )
        .unwrap(),
        ["first_name", "order_number"]
    );
    for text in [
        "{{1}}",
        "{{First}}",
        "{{first-name}}",
        "{{a}} {{a}}",
        "{{}}",
        "{{a2}}",
    ] {
        assert!(variables(text, named, 10).is_err(), "{text}");
    }
    let example = |pairs: &[(&str, &str)]| {
        Some(BodyExample {
            body_text: None,
            body_text_named_params: Some(
                pairs
                    .iter()
                    .map(|(name, value)| NamedExample {
                        param_name: (*name).into(),
                        example: (*value).into(),
                    })
                    .collect(),
            ),
        })
    };
    let body = |example| Component::Body {
        text: "Thank you, {{first_name}}! Order {{order_number}}.".into(),
        example,
    };
    // Meta's fundamentals example; named examples may appear in any order.
    validate(
        named,
        &[body(example(&[
            ("order_number", "860198-230332"),
            ("first_name", "Pablo"),
        ]))],
    )
    .unwrap();
    for pairs in [
        &[("first_name", "Pablo")][..],
        &[
            ("first_name", "Pablo"),
            ("first_name", "Ana"),
            ("order_number", "1"),
        ],
        &[("first_name", "Pablo"), ("order", "1")],
        &[("first_name", ""), ("order_number", "1")],
    ] {
        assert!(validate(named, &[body(example(pairs))]).is_err());
    }
    assert!(
        validate(
            ParameterFormat::Positional,
            &[body(example(&[("first_name", "P"), ("order_number", "1")]))]
        )
        .is_err()
    );
    assert_eq!(
        serde_json::to_value(body(example(&[
            ("first_name", "Pablo"),
            ("order_number", "1")
        ])))
        .unwrap()["example"],
        json!({"body_text_named_params":[{"param_name":"first_name","example":"Pablo"},{"param_name":"order_number","example":"1"}]})
    );
}

#[test]
fn template_buttons_follow_metas_counts_grouping_and_url_variable_rules() {
    let positional = ParameterFormat::Positional;
    let with = |buttons: serde_json::Value| -> Vec<Component> {
        serde_json::from_value(json!([
            {"type":"BODY","text":"Hello"},
            {"type":"BUTTONS","buttons":buttons}
        ]))
        .unwrap()
    };
    // Meta's documented valid groupings and per-type examples.
    for buttons in [
        json!([{"type":"QUICK_REPLY","text":"Unsubscribe from Promos"},{"type":"QUICK_REPLY","text":"Yes"}]),
        json!([{"type":"QUICK_REPLY","text":"A"},{"type":"QUICK_REPLY","text":"B"},{"type":"URL","text":"Shop Now","url":"https://www.luckyshrub.com/shop?promo={{1}}","example":["summer2023"]},{"type":"PHONE_NUMBER","text":"Call","phone_number":"15550051310"}]),
        json!([{"type":"URL","text":"Shop Now","url":"https://www.luckyshrub.com/shop/"},{"type":"PHONE_NUMBER","text":"Call","phone_number":"15550051310"},{"type":"QUICK_REPLY","text":"A"},{"type":"QUICK_REPLY","text":"B"}]),
        json!([{"type":"COPY_CODE","example":"250FF"}]),
        json!([{"type":"quick_reply","text":"Lowercase types"}]),
    ] {
        validate(positional, &with(buttons.clone()))
            .unwrap_or_else(|error| panic!("{buttons}: {error}"));
    }
    let quick = json!({"type":"QUICK_REPLY","text":"Q"});
    let url = json!({"type":"URL","text":"U","url":"https://x.test/"});
    for buttons in [
        json!([]),
        json!(vec![quick.clone(); 11]),
        json!([quick, url, quick]),
        json!([url, quick, url]),
        json!([url, url, url]),
        json!([{"type":"PHONE_NUMBER","text":"A","phone_number":"1"},{"type":"PHONE_NUMBER","text":"B","phone_number":"2"}]),
        json!([{"type":"COPY_CODE","example":"A"},{"type":"COPY_CODE","example":"B"}]),
        json!([{"type":"QUICK_REPLY","text":"x".repeat(26)}]),
        json!([{"type":"PHONE_NUMBER","text":"Call","phone_number":"1".repeat(21)}]),
        json!([{"type":"COPY_CODE","example":"x".repeat(21)}]),
        json!([{"type":"URL","text":"U","url":"https://x.test/{{1}}"}]),
        json!([{"type":"URL","text":"U","url":"https://x.test/{{1}}/end","example":["a"]}]),
        json!([{"type":"URL","text":"U","url":"https://x.test/","example":["a"]}]),
        json!([{"type":"URL","text":"U","url":"https://x.test/{{1}}{{2}}","example":["a"]}]),
    ] {
        assert!(
            validate(positional, &with(buttons.clone())).is_err(),
            "{buttons}"
        );
    }
    // URL variables follow the template's parameter format.
    let named = with(
        json!([{"type":"URL","text":"U","url":"https://x.test/{{customer_name}}","example":["Ana"]}]),
    );
    validate(ParameterFormat::Named, &named).unwrap();
    assert!(validate(positional, &named).is_err());
    let twice: Vec<Component> = serde_json::from_value(json!([
        {"type":"BODY","text":"Hello"},
        {"type":"BUTTONS","buttons":[{"type":"QUICK_REPLY","text":"A"}]},
        {"type":"BUTTONS","buttons":[{"type":"QUICK_REPLY","text":"B"}]}
    ]))
    .unwrap();
    assert!(validate(positional, &twice).is_err());
}

fn set_pin(pin: &str) -> Command {
    Command::Configure {
        pin: Some(Pin::parse(pin).unwrap()),
        display_name: None,
        search_visibility: None,
    }
}

#[test]
fn display_name_requests_wait_for_one_review_and_visibility_persists() {
    use palomar_domain::phone::{NameStatus, SearchVisibility, display_name};
    let mut phone = ManagedPhone::default();
    assert!(phone.name_change().is_none());
    assert!(
        phone
            .apply(Command::ReviewName(NameStatus::Approved), 0)
            .is_err()
    );
    assert!(display_name("A").is_err());
    assert!(display_name(&"x".repeat(76)).is_err());
    phone
        .apply(
            Command::Configure {
                pin: None,
                display_name: Some(display_name("  Lucky Shrub ").unwrap()),
                search_visibility: Some(SearchVisibility::parse("HIDDEN").unwrap()),
            },
            0,
        )
        .unwrap();
    let change = phone.name_change().unwrap();
    assert_eq!(change.display_name, "Lucky Shrub");
    assert_eq!(change.status, NameStatus::PendingReview);
    assert!(SearchVisibility::parse("NON_VISIBLE").is_err());
    phone
        .apply(Command::ReviewName(NameStatus::Declined), 0)
        .unwrap();
    assert!(
        phone
            .apply(Command::ReviewName(NameStatus::Approved), 0)
            .is_err()
    );
    let restored: ManagedPhone =
        serde_json::from_value(serde_json::to_value(&phone).unwrap()).unwrap();
    assert_eq!(restored.search_visibility(), SearchVisibility::Hidden);
    assert_eq!(restored.name_change().unwrap().status, NameStatus::Declined);
    // Checkpoints written before these fields existed still load.
    let mut old = serde_json::to_value(ManagedPhone::default()).unwrap();
    old.as_object_mut().unwrap().remove("search_visibility");
    old.as_object_mut().unwrap().remove("name_change");
    let old: ManagedPhone = serde_json::from_value(old).unwrap();
    assert_eq!(old.search_visibility(), SearchVisibility::Visible);
}

#[test]
fn template_ttl_follows_metas_category_ranges_and_defaults() {
    for seconds in [30, 43_200, -1] {
        assert!(ttl_allowed(Category::Utility, seconds), "{seconds}");
    }
    for seconds in [29, 43_201, 0, -2] {
        assert!(!ttl_allowed(Category::Utility, seconds), "{seconds}");
    }
    for seconds in [43_200, 2_592_000] {
        assert!(ttl_allowed(Category::Marketing, seconds), "{seconds}");
    }
    for seconds in [43_199, 2_592_001, -1] {
        assert!(!ttl_allowed(Category::Marketing, seconds), "{seconds}");
    }
    assert_eq!(
        effective_ttl(Category::Utility, None, false),
        DEFAULT_TTL_SECONDS
    );
    assert_eq!(effective_ttl(Category::Utility, Some(60), false), 60);
    assert_eq!(
        effective_ttl(Category::Utility, Some(-1), false),
        DEFAULT_TTL_SECONDS
    );
    // A custom marketing TTL applies only through the Marketing Messages API.
    assert_eq!(
        effective_ttl(Category::Marketing, Some(43_200), false),
        DEFAULT_TTL_SECONDS
    );
    assert_eq!(
        effective_ttl(Category::Marketing, Some(43_200), true),
        43_200
    );
}
