//! CloudllmProvider: whip-core's ModelProvider seam over a cloudllm planner turn.

use std::sync::{Arc, Mutex};

use cloudllm::planner::ToolCallRequest;
use cloudllm::planner::{PolicyDecision, PolicyEngine};
use cloudllm::tool_protocol::ToolRegistry;
use whip_core::{
    FocusLog, Harness, Message, ModelProvider, ModelRequest, Platform, ProviderError, Role,
};
use whip_llm::actions::{self, ProposalPolicy, DRY_RUN_REASON};
use whip_llm::{CloudllmProvider, LocalClient, ReplyReport, ScriptedEngine};

fn provider(replies: &[&str]) -> (CloudllmProvider, Arc<LocalClient<ScriptedEngine>>) {
    let client = Arc::new(LocalClient::new(ScriptedEngine::new(replies.to_vec())));
    let provider = CloudllmProvider::with_actions(client.clone(), 8_192).expect("provider");
    (provider, client)
}

fn request(system: &str, user: &str) -> ModelRequest {
    ModelRequest {
        messages: vec![
            Message::new(Role::System, system),
            Message::new(Role::User, user),
        ],
        max_output_tokens: 1_024,
    }
}

#[test]
fn provider_answers_in_prose_without_reasoning() {
    let (provider, client) = provider(&["<think>\n\n</think>\n\nIt is in Utilities."]);
    let reply = provider
        .complete(&request("You are Whip.", "where is Terminal?"))
        .expect("reply");
    assert_eq!(reply.text, "It is in Utilities.");
    assert_eq!(reply.provider, "cloudllm");
    assert_eq!(provider.name(), "cloudllm");
    assert_eq!(provider.context_window(), 8_192);
    let prompt = &client.engine().requests()[0].prompt;
    assert!(
        prompt.starts_with("<|im_start|>system\nYou are Whip."),
        "{prompt}"
    );
    assert!(
        prompt.contains("open_app"),
        "the tool catalog is in the prompt: {prompt}"
    );
    assert!(prompt.contains("where is Terminal?"), "{prompt}");
}

#[test]
fn provider_turns_tool_calls_into_proposals_and_runs_nothing() {
    let (provider, _) = provider(&[
        r#"{"tool_call": {"name": "open_url", "parameters": {"url": "https://example.com"}}}"#,
    ]);
    let reply = provider
        .complete(&request("s", "open example.com"))
        .expect("reply");
    assert_eq!(
        reply.text,
        format!(
            "Proposed action: open_url {{\"url\":\"https://example.com\"}}\n({DRY_RUN_REASON})"
        )
    );
}

#[test]
fn provider_requests_are_independent() {
    let (provider, client) = provider(&["One.", "Two."]);
    provider.complete(&request("s", "first")).expect("one");
    let reply = provider.complete(&request("s2", "second")).expect("two");
    assert_eq!(reply.text, "Two.");
    let prompt = &client.engine().requests()[1].prompt;
    assert!(!prompt.contains("first"), "history was cleared: {prompt}");
    assert!(prompt.starts_with("<|im_start|>system\ns2"), "{prompt}");
}

#[test]
fn provider_needs_a_user_message() {
    let (provider, _) = provider(&["x"]);
    let err = provider
        .complete(&ModelRequest {
            messages: vec![Message::new(Role::System, "only system")],
            max_output_tokens: 16,
        })
        .expect_err("no user message");
    assert_eq!(err, ProviderError::EmptyRequest);
}

#[test]
fn provider_reports_each_reply() {
    let reports = Arc::new(Mutex::new(Vec::<ReplyReport>::new()));
    let sink = reports.clone();
    let client = Arc::new(LocalClient::new(ScriptedEngine::new([
        "a b c",
        r#"{"tool_call": {"name": "open_app", "parameters": {"app": "Mail"}}}"#,
    ])));
    let provider = CloudllmProvider::with_actions(client, 4_096)
        .expect("provider")
        .on_reply(move |r| sink.lock().expect("lock").push(r.clone()));
    provider.complete(&request("s", "u")).expect("reply");
    provider.complete(&request("s", "u")).expect("reply");
    let reports = reports.lock().expect("lock");
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0].provider, "Local");
    assert_eq!(reports[0].model, "scripted");
    assert_eq!(reports[0].output_tokens, Some(3));
    assert_eq!(reports[0].proposals, 0);
    assert_eq!(reports[1].proposals, 1);
}

#[test]
fn provider_surfaces_engine_failures_as_backend_errors() {
    struct Failing;
    impl whip_llm::Engine for Failing {
        fn model_name(&self) -> &str {
            "failing"
        }
        fn context_window(&self) -> u32 {
            8
        }
        fn generate(
            &self,
            _: &whip_llm::GenerateRequest,
            _: &mut dyn FnMut(&str) -> bool,
        ) -> Result<whip_llm::GenerationStats, whip_llm::EngineError> {
            Err(whip_llm::EngineError::Inference("gpu fell over".into()))
        }
    }
    let provider =
        CloudllmProvider::with_actions(Arc::new(LocalClient::new(Failing)), 8).expect("provider");
    match provider.complete(&request("s", "u")) {
        Err(ProviderError::Backend(detail)) => {
            assert!(detail.contains("gpu fell over"), "{detail}")
        }
        other => panic!("expected a backend error, got {other:?}"),
    }
}

#[test]
fn provider_local_constrains_sampling_to_the_action_tools() {
    let engine = ScriptedEngine::new(["fine"]);
    let provider = CloudllmProvider::local(LocalClient::new(engine), 8_192).expect("provider");
    provider.complete(&request("s", "u")).expect("reply");
    assert_eq!(provider.client().provider_name(), "Local");
    let names: Vec<String> = provider
        .tools()
        .to_tool_definitions()
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert!(names.contains(&"open_app".to_string()));
}

#[test]
fn provider_with_an_empty_registry_just_chats() {
    let client = Arc::new(LocalClient::new(ScriptedEngine::new(["plain"])));
    let provider = CloudllmProvider::new(client, ToolRegistry::empty(), 1_024).expect("provider");
    assert!(provider.tools().to_tool_definitions().is_empty());
    assert_eq!(
        provider.complete(&request("s", "u")).expect("reply").text,
        "plain"
    );
}

#[test]
fn provider_plugs_into_the_whip_harness() {
    let (provider, client) = provider(&["Done."]);
    let harness = Harness::new(provider, Platform::Linux);
    let reply = harness
        .run("say done", &FocusLog::default())
        .expect("reply");
    assert_eq!(reply.text, "Done.");
    let prompt = &client.engine().requests()[0].prompt;
    assert!(prompt.contains("say done"));
}

#[tokio::test]
async fn proposal_policy_records_and_denies() {
    let policy = ProposalPolicy::default();
    let call = ToolCallRequest {
        name: "bash".into(),
        parameters: serde_json::json!({"command": "ls"}),
    };
    match policy.allow_tool_call(&call).await.expect("decision") {
        PolicyDecision::Deny(reason) => assert_eq!(reason, DRY_RUN_REASON),
        PolicyDecision::Allow => panic!("must deny"),
    }
    policy.allow_tool_call(&call).await.expect("decision");
    assert_eq!(policy.take().len(), 2);
    assert!(policy.take().is_empty());
    assert!(actions::describe(&[call.clone(), call])
        .starts_with("Proposed action: bash {\"command\":\"ls\"}\nProposed action: bash"));
}

#[tokio::test]
async fn action_tools_exist_but_do_not_run_yet() {
    let registry = actions::registry().await;
    let definitions = registry.to_tool_definitions();
    let names: Vec<&str> = definitions.iter().map(|t| t.name.as_str()).collect();
    assert!(names.contains(&"open_app") && names.contains(&"open_url"));
    if cfg!(unix) {
        assert!(names.contains(&"bash"), "{names:?}");
    }
    for (tool, params) in [
        ("open_app", serde_json::json!({"app": "Terminal"})),
        (
            "open_url",
            serde_json::json!({"url": "https://example.com"}),
        ),
    ] {
        let result = registry.execute_tool(tool, params).await.expect("result");
        assert!(!result.success);
        assert!(result
            .error
            .as_deref()
            .is_some_and(|e| e.contains("not implemented yet")));
    }
}
