//! LocalClient: a cloudllm ClientWrapper over an in-process engine.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use cloudllm::{ClientWrapper, LLMSession, Message, Role, ToolDefinition};
use whip_llm::{
    collect_stream, parse_tool_call, Engine, EngineError, GenerateRequest, GenerationStats,
    LocalClient, ScriptedEngine,
};
use whip_models::PromptFormat;

fn user(text: &str) -> Message {
    Message {
        role: Role::User,
        content: Arc::from(text),
        tool_calls: vec![],
    }
}

fn tool(name: &str) -> ToolDefinition {
    ToolDefinition {
        name: name.into(),
        description: format!("{name} tool"),
        parameters_schema: serde_json::json!({"type": "object"}),
    }
}

/// Fails every request.
struct Broken;

impl Engine for Broken {
    fn model_name(&self) -> &str {
        "broken"
    }
    fn context_window(&self) -> u32 {
        16
    }
    fn generate(
        &self,
        _request: &GenerateRequest,
        on_piece: &mut dyn FnMut(&str) -> bool,
    ) -> Result<GenerationStats, EngineError> {
        on_piece("partial ");
        Err(EngineError::PromptTooLong {
            tokens: 20,
            context: 16,
        })
    }
}

#[tokio::test]
async fn local_send_message_returns_the_answer_without_reasoning() {
    let engine = ScriptedEngine::new(["<think>user wants a greeting</think>\n\nHello there."]);
    let client = LocalClient::new(engine);
    let reply = client
        .send_message(&[user("hi")], None)
        .await
        .expect("reply");
    assert!(matches!(reply.role, Role::Assistant));
    assert_eq!(&*reply.content, "Hello there.");
    assert!(reply.tool_calls.is_empty());
    assert_eq!(client.model_name(), "scripted");
    assert_eq!(client.provider_name(), "Local");
}

#[tokio::test]
async fn local_send_message_renders_chatml_and_passes_sampling_settings() {
    let client = LocalClient::new(ScriptedEngine::new(["ok"]))
        .with_format(PromptFormat::ChatMl { thinking: true })
        .with_max_tokens(0)
        .with_temperature(0.0);
    client
        .send_message(&[user("hi")], None)
        .await
        .expect("reply");
    let request = &client.engine().requests()[0];
    assert_eq!(
        request.prompt,
        "<|im_start|>user\nhi<|im_end|>\n<|im_start|>assistant\n"
    );
    assert_eq!(request.max_tokens, 1, "max tokens is at least one");
    assert_eq!(request.temperature, 0.0);
    assert!(request.grammar.is_none());
}

#[tokio::test]
async fn local_tool_grammar_is_used_for_planner_turns() {
    let client =
        LocalClient::new(ScriptedEngine::new(["ok"])).with_tool_grammar(&[tool("open_app")]);
    let grammar = client.tool_grammar().expect("grammar").to_owned();
    assert!(grammar.starts_with("root ::= reply | toolcall"));
    client
        .send_message(&[user("hi")], None)
        .await
        .expect("reply");
    assert_eq!(
        client.engine().requests()[0].grammar.as_deref(),
        Some(grammar.as_str())
    );
    // No tools, no grammar.
    let plain = LocalClient::new(ScriptedEngine::new(["ok"])).with_tool_grammar(&[]);
    assert!(plain.tool_grammar().is_none());
}

#[tokio::test]
async fn local_native_tool_calls_are_forced_and_parsed() {
    let engine = ScriptedEngine::new([
        r#"{"tool_call": {"name": "open_url", "parameters": {"url": "https://example.com"}}}"#,
    ]);
    let client = LocalClient::new(engine);
    let tools = [tool("open_url")];
    let reply = client
        .send_message(&[user("open example.com")], Some(&tools))
        .await
        .expect("reply");
    assert_eq!(&*reply.content, "");
    assert_eq!(reply.tool_calls.len(), 1);
    assert_eq!(reply.tool_calls[0].name, "open_url");
    assert_eq!(reply.tool_calls[0].arguments["url"], "https://example.com");
    let grammar = client.engine().requests()[0]
        .grammar
        .clone()
        .expect("forced");
    assert!(grammar.starts_with("root ::= toolcall"));

    // A stream is not offered when native tools are requested.
    assert!(client
        .send_message_stream(&[user("x")], Some(&tools))
        .await
        .expect("ok")
        .is_none());
}

#[tokio::test]
async fn local_native_tool_reply_that_is_not_a_call_stays_text() {
    let client = LocalClient::new(ScriptedEngine::new(["sorry"]));
    let reply = client
        .send_message(&[user("x")], Some(&[tool("a")]))
        .await
        .expect("reply");
    assert_eq!(&*reply.content, "sorry");
    assert!(reply.tool_calls.is_empty());
    // An empty tool list is the same as none.
    let reply = client
        .send_message(&[user("x")], Some(&[]))
        .await
        .expect("reply");
    assert!(client.engine().requests()[1].grammar.is_none());
    assert_eq!(&*reply.content, "sorry");
}

#[tokio::test]
async fn local_stream_separates_reasoning_and_reports_usage() {
    let engine = ScriptedEngine::new(["<think>plan it</think>Done now."]);
    let client = LocalClient::new(engine);
    let stream = client
        .send_message_stream(&[user("hi")], None)
        .await
        .expect("ok")
        .expect("stream");
    let (content, reasoning, usage) = collect_stream(stream).await.expect("chunks");
    assert_eq!(content, "Done now.");
    assert_eq!(reasoning, "plan it");
    let usage = usage.expect("usage");
    assert_eq!(usage.output_tokens, 3);
    assert_eq!(usage.total_tokens, usage.input_tokens + 3);
    let slot = client.usage_slot().expect("slot").lock().await.clone();
    assert_eq!(slot.map(|u| u.output_tokens), Some(3));
}

#[tokio::test]
async fn local_stream_marks_length_when_the_budget_runs_out() {
    let client = LocalClient::new(ScriptedEngine::new(["a b c d"])).with_max_tokens(4);
    let mut stream = client
        .send_message_stream(&[user("hi")], None)
        .await
        .expect("ok")
        .expect("stream");
    use futures_util::StreamExt;
    let mut finish = None;
    while let Some(chunk) = stream.next().await {
        if let Some(reason) = chunk.expect("chunk").finish_reason {
            finish = Some(reason);
        }
    }
    assert_eq!(finish.as_deref(), Some("length"));

    let client = LocalClient::new(ScriptedEngine::new(["a"]));
    let mut stream = client
        .send_message_stream(&[user("hi")], None)
        .await
        .expect("ok")
        .expect("stream");
    let mut finish = None;
    while let Some(chunk) = stream.next().await {
        if let Some(reason) = chunk.expect("chunk").finish_reason {
            finish = Some(reason);
        }
    }
    assert_eq!(finish.as_deref(), Some("stop"));
}

#[tokio::test]
async fn local_reports_stats_to_the_handler_and_keeps_the_last() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let client =
        LocalClient::new(ScriptedEngine::new(["one two three"]).with_tokens_per_second(60.0))
            .on_stats(move |stats| sink.lock().expect("lock").push(*stats));
    assert!(client.last_stats().is_none());
    client
        .send_message(&[user("hi")], None)
        .await
        .expect("reply");
    let stats = client.last_stats().expect("stats");
    assert_eq!(stats.generated_tokens, 3);
    assert!((stats.decode_tokens_per_second() - 60.0).abs() < 0.5);
    assert_eq!(seen.lock().expect("lock").len(), 1);
}

#[tokio::test]
async fn local_engine_errors_reach_the_caller() {
    let client = LocalClient::new(Broken);
    let Err(err) = client.send_message(&[user("hi")], None).await else {
        panic!("must fail")
    };
    assert!(err.to_string().contains("20 tokens"), "{err}");
    let stream = client
        .send_message_stream(&[user("hi")], None)
        .await
        .expect("ok")
        .expect("stream");
    let err = collect_stream(stream).await.expect_err("fails");
    assert!(err.to_string().contains("context"), "{err}");
    assert!(client.last_stats().is_none());
}

#[tokio::test]
async fn local_client_works_inside_a_cloudllm_session() {
    let client = Arc::new(LocalClient::new(ScriptedEngine::new(["First.", "Second."])));
    let mut session = LLMSession::new(client.clone(), "Be brief.".into(), 8_192);
    let first = session
        .send_message(Role::User, "one".into(), None)
        .await
        .expect("first");
    assert_eq!(&*first.content, "First.");
    session
        .send_message(Role::User, "two".into(), None)
        .await
        .expect("second");
    let prompt = &client.engine().requests()[1].prompt;
    assert!(
        prompt.starts_with("<|im_start|>system\nBe brief."),
        "{prompt}"
    );
    assert!(
        prompt.contains("<|im_start|>assistant\nFirst.<|im_end|>"),
        "{prompt}"
    );
}

#[test]
fn parse_tool_call_accepts_surrounding_text_and_defaults_parameters() {
    let call = parse_tool_call(r#"sure: {"tool_call": {"name": " bash "}} done"#, 3).expect("call");
    assert_eq!(call.name, "bash");
    assert_eq!(call.id, "local_call_3");
    assert_eq!(call.arguments, serde_json::json!({}));
    for bad in [
        "",
        "}{",
        r#"{"tool_call": {"name": ""}}"#,
        r#"{"tool_call": {"name": 3}}"#,
        r#"{"other": {}}"#,
        "{not json}",
    ] {
        assert!(parse_tool_call(bad, 0).is_none(), "{bad}");
    }
}

#[test]
fn scripted_engine_repeats_the_last_reply_and_honours_cancellation() {
    let engine = ScriptedEngine::new(["a b c"]);
    let mut pieces = 0;
    let stats = engine
        .generate(&GenerateRequest::new("p"), &mut |_| {
            pieces += 1;
            pieces < 2
        })
        .expect("ok");
    assert_eq!(stats.generated_tokens, 2);
    let mut text = String::new();
    engine
        .generate(&GenerateRequest::new("p"), &mut |p| {
            text.push_str(p);
            true
        })
        .expect("ok");
    assert_eq!(text, "a b c");
    assert_eq!(engine.context_window(), 8_192);
    let stats = GenerationStats {
        prompt_tokens: 0,
        generated_tokens: 5,
        prompt_duration: Duration::ZERO,
        decode_duration: Duration::ZERO,
    };
    assert_eq!(stats.decode_tokens_per_second(), 0.0);
    assert_eq!(stats.prompt_tokens_per_second(), 0.0);
}
