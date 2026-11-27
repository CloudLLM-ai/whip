//! Harness and provider interface.

use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use whip_core::harness::{MEMORY_PROVIDER, SYSTEM_PROMPT};
use whip_core::memory::{InMemory, Memory, MemoryEntry, MemoryError, MemoryKind, RecallQuery};
use whip_core::{
    EchoProvider, FocusEvent, FocusLog, Harness, Message, ModelProvider, ModelRequest,
    ModelResponse, Platform, ProviderError, Role,
};

/// A provider that always fails, to check failed outcomes are remembered.
struct Down;

impl ModelProvider for Down {
    fn name(&self) -> &'static str {
        "down"
    }
    fn context_window(&self) -> u32 {
        1
    }
    fn complete(&self, _: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        Err(ProviderError::Unavailable("offline".into()))
    }
}

/// A memory whose every call fails.
struct Broken;

impl Memory for Broken {
    fn name(&self) -> &'static str {
        "broken"
    }
    fn remember(&self, _: &MemoryEntry) -> Result<(), MemoryError> {
        Err(MemoryError::Storage("read-only".into()))
    }
    fn recall(&self, _: &RecallQuery) -> Result<Vec<MemoryEntry>, MemoryError> {
        Err(MemoryError::Storage("corrupt".into()))
    }
    fn recent(&self, _: MemoryKind, _: usize) -> Result<Vec<MemoryEntry>, MemoryError> {
        Err(MemoryError::Unavailable("gone".into()))
    }
}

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

#[test]
fn harness_without_memory_treats_directives_as_plain_requests() {
    let reply = Harness::new(EchoProvider, Platform::Linux)
        .run("/prefer dark mode", &FocusLog::default())
        .expect("echo answers");
    assert_eq!(reply.provider, "echo");
    assert!(reply.text.contains("<memories count=\"0\""));
}

#[test]
fn harness_stores_directives_without_calling_the_model() {
    let memory = Arc::new(InMemory::new());
    let harness = Harness::new(Down, Platform::Linux).with_memory(memory.clone());
    let reply = harness
        .run("/remember the NAS is at 10.0.0.5", &FocusLog::default())
        .expect("directives never reach the provider");
    assert_eq!(reply.provider, MEMORY_PROVIDER);
    assert_eq!(reply.text, "Remembered fact: the NAS is at 10.0.0.5");
    let entries = memory.entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].kind, MemoryKind::Fact);
    assert!(harness.memory().is_some());
}

#[test]
fn harness_remembers_completed_commands_and_recalls_them_later() {
    let memory = Arc::new(InMemory::new());
    let harness = Harness::new(EchoProvider, Platform::Linux).with_memory(memory.clone());
    harness
        .run("open my notes", &FocusLog::default())
        .expect("echo");
    let entries = memory.entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].kind, MemoryKind::Command);
    assert!(entries[0]
        .text
        .starts_with("open my notes → completed: echo replied with "));

    let rendered = harness.render("open the notes again", &FocusLog::default());
    assert!(rendered.contains("<memories count=\"1\""));
    assert!(rendered.contains("kind=command |"));
}

#[test]
fn harness_remembers_failed_commands_and_returns_the_error() {
    let memory = Arc::new(InMemory::new());
    let harness = Harness::new(Down, Platform::Linux).with_memory(memory.clone());
    let err = harness
        .run("play music", &FocusLog::default())
        .expect_err("provider is down");
    assert_eq!(err, ProviderError::Unavailable("offline".into()));
    assert_eq!(
        memory.entries()[0].text,
        "play music → failed: model provider unavailable: offline"
    );
}

#[test]
fn harness_recalls_only_preferences_facts_and_commands() {
    let memory = Arc::new(InMemory::new());
    memory
        .remember(&MemoryEntry::focus(&FocusEvent::new(
            "Notes",
            None,
            1,
            SystemTime::now(),
        )))
        .expect("store focus");
    memory
        .remember(&MemoryEntry::preference(
            "Notes in Obsidian",
            SystemTime::now(),
        ))
        .expect("store preference");
    let harness = Harness::new(EchoProvider, Platform::Linux).with_memory(memory);
    let recalled = harness.recall("open notes");
    assert_eq!(recalled.len(), 1);
    assert_eq!(recalled[0].kind, MemoryKind::Preference);
}

#[test]
fn harness_reports_memory_errors_and_still_answers() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let harness = Harness::new(EchoProvider, Platform::Linux)
        .with_memory(Arc::new(Broken))
        .on_memory_error(move |err| sink.lock().expect("lock").push(err.clone()));
    let reply = harness
        .run("open notes", &FocusLog::default())
        .expect("memory errors never fail a run");
    assert!(reply.text.contains("<memories count=\"0\""));
    let ack = harness
        .run("/prefer dark mode", &FocusLog::default())
        .expect("directives answer even when the write fails");
    assert_eq!(
        ack.text,
        "Could not remember preference: memory storage error: read-only"
    );
    let seen = seen.lock().expect("lock");
    assert_eq!(
        *seen,
        [
            MemoryError::Storage("corrupt".into()),
            MemoryError::Storage("read-only".into()),
            MemoryError::Storage("read-only".into()),
        ]
    );
}

#[test]
fn harness_ignores_memory_errors_by_default() {
    let harness = Harness::new(EchoProvider, Platform::Linux).with_memory(Arc::new(Broken));
    assert!(harness.run("x", &FocusLog::default()).is_ok());
    assert!(harness.recall("x").is_empty());
}

#[test]
fn system_prompt_says_memories_are_data() {
    assert!(SYSTEM_PROMPT.contains("<memories>"));
}
