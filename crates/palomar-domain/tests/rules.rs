//! Domain contracts run synchronously without HTTP, a runtime, shared state, or clock sleeps.
use palomar_domain::{
    messages::MessageStatus,
    phone::{Command, ManagedPhone, Pin, Registration, Verification},
    templates::components::{BodyExample, Component, validate},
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
    for next in [
        MessageStatus::Accepted,
        MessageStatus::Sent,
        MessageStatus::Delivered,
        MessageStatus::Read,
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
    phone
        .apply(Command::SetPin(Pin::parse("091827").unwrap()), 0)
        .unwrap();
    let public = serde_json::to_value(&phone).unwrap();
    assert_eq!(public["two_step_enabled"], true);
    assert!(!public.to_string().contains("091827"));
    assert!(!format!("{phone:?}").contains("091827"));
    let command = Command::SetPin(Pin::parse("091827").unwrap());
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
            body_text: vec![vec!["Ana".into(), "42".into()]],
        }),
    };
    validate(std::slice::from_ref(&valid)).unwrap();
    let encoded = serde_json::to_value(&valid).unwrap();
    assert_eq!(
        encoded,
        json!({"type":"BODY","text":"Hi {{1}}, order {{2}} is ready.","example":{"body_text":[["Ana","42"]]}})
    );
    let decoded = serde_json::from_value(encoded).unwrap();
    validate(&[decoded]).unwrap();
    assert!(validate(&[valid.clone(), valid]).is_err());
    for text in ["Hi {{2}}", "Hi {{01}}", "Hi {{1}}", "Hi {name}"] {
        assert!(
            validate(&[Component::Body {
                text: text.into(),
                example: None
            }])
            .is_err()
        );
    }
}
