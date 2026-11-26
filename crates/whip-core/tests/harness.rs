//! Harness and provider interface.

use std::time::SystemTime;

use whip_core::{
    EchoProvider, FocusEvent, FocusLog, Harness, Message, ModelProvider, ModelRequest, Platform,
    ProviderError, Role,
};

#[test]
fn harness_sends_the_envelope_as_the_user_turn() {
    let mut focus = FocusLog::default();
    focus.record(FocusEvent::new(
        "Notes",
        Some("com.apple.Notes"),
        3,
        SystemTime::now(),
    ));
    let reply = Harness::new(EchoProvider, Platform::MacOs)
        .run("open notes", &focus)
        .expect("echo answers");
    assert_eq!(reply.provider, "echo");
    assert!(reply.text.contains("1. Notes | id=com.apple.Notes | pid=3"));
    assert!(reply
        .text
        .ends_with("<user_request>\nopen notes\n</user_request>"));
}

#[test]
fn harness_limits_focus_history_in_the_prompt() {
    let mut focus = FocusLog::default();
    for pid in 1..=5 {
        focus.record(FocusEvent::new(
            format!("App{pid}"),
            None,
            pid,
            SystemTime::now(),
        ));
    }
    let rendered = Harness::new(EchoProvider, Platform::Linux)
        .with_history_limit(2)
        .render("x", &focus);
    assert!(rendered.contains("count=\"2\""));
    assert!(rendered.contains("App5") && rendered.contains("App4") && !rendered.contains("App3"));
}

#[test]
fn echo_provider_rejects_a_request_without_a_user_turn() {
    let request = ModelRequest {
        messages: vec![Message::new(Role::System, "only instructions")],
        max_output_tokens: 8,
    };
    assert_eq!(
        EchoProvider.complete(&request),
        Err(ProviderError::EmptyRequest)
    );
    assert_eq!(
        ProviderError::EmptyRequest.to_string(),
        "request has no user message"
    );
}

#[test]
fn echo_provider_reports_name_and_context_window() {
    assert_eq!(EchoProvider.name(), "echo");
    assert_eq!(EchoProvider.context_window(), 8_192);
}

#[test]
fn provider_errors_explain_themselves() {
    assert_eq!(
        ProviderError::Unavailable("no network".into()).to_string(),
        "model provider unavailable: no network"
    );
    assert_eq!(
        ProviderError::Backend("429".into()).to_string(),
        "model provider error: 429"
    );
}
