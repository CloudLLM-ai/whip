//! [`CloudllmProvider`]: whip-core's [`ModelProvider`] seam, implemented
//! with cloudllm.
//!
//! The Whip [`Harness`](whip_core::Harness) stays synchronous and light; this
//! adapter owns a tokio runtime and, for each request, runs one cloudllm
//! [`BasicPlanner`] turn over an [`LLMSession`] with Whip's action tools
//! ([`crate::actions`]) and the [`ProposalPolicy`]. Any cloudllm
//! `ClientWrapper` works: [`LocalClient`](crate::LocalClient) or a cloud
//! client from [`crate::cloud`].

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cloudllm::planner::{
    BasicPlanner, NoopMemory, NoopStream, Planner, PlannerContext, UserMessage,
};
use cloudllm::tool_protocol::ToolRegistry;
use cloudllm::{ClientWrapper, LLMSession};
use whip_core::{ModelProvider, ModelRequest, ModelResponse, ProviderError, Role};

use crate::actions::{self, ProposalPolicy};
use crate::chat::strip_thinking;
use crate::engine::Engine;
use crate::local::LocalClient;

/// What one request cost, for logging.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// let report = whip_llm::ReplyReport { provider: "Local".into(), model: "m".into(), elapsed: Duration::from_secs(1), output_tokens: Some(10), proposals: 0 };
/// assert_eq!(report.output_tokens, Some(10));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyReport {
    /// cloudllm provider name (`Local`, `OpenAI`, `Claude`...).
    pub provider: String,
    /// Model name.
    pub model: String,
    /// Wall-clock time of the whole planner turn.
    pub elapsed: Duration,
    /// Output tokens of the last model call, when the client reports usage.
    pub output_tokens: Option<usize>,
    /// Actions the model proposed.
    pub proposals: usize,
}

type ReplyHandler = Box<dyn Fn(&ReplyReport) + Send + Sync>;

/// A [`ModelProvider`] that answers through cloudllm.
///
/// Each [`complete`](ModelProvider::complete):
///
/// 1. sets the system prompt from the request and clears the session
///    history (Whip commands are independent; continuity comes from Whip's
///    memory, which the harness already put in the envelope);
/// 2. runs one `BasicPlanner` turn with the envelope as the user message and
///    Whip's action tools in the registry;
/// 3. returns the model's answer with reasoning stripped, or, when the
///    model called a tool, the proposed actions ([`actions::describe`]).
///
/// The output cap is the client's own (cloudllm's `ClientWrapper` has no
/// per-call limit): [`LocalClient`] defaults to 1024 tokens, the same as
/// `ModelRequest::max_output_tokens` from Whip's harness.
///
/// # Examples
///
/// ```
/// use std::sync::Arc;
/// use whip_core::{FocusLog, Harness, Platform};
/// use whip_llm::{CloudllmProvider, LocalClient, ScriptedEngine};
///
/// let engine = ScriptedEngine::new([r#"{"tool_call": {"name": "open_app", "parameters": {"app": "Terminal"}}}"#]);
/// let provider = CloudllmProvider::with_actions(Arc::new(LocalClient::new(engine)), 8_192)?;
/// let reply = Harness::new(provider, Platform::MacOs).run("open Terminal", &FocusLog::default())?;
/// assert!(reply.text.starts_with("Proposed action: open_app {\"app\":\"Terminal\"}"));
/// # Ok::<(), whip_core::ProviderError>(())
/// ```
pub struct CloudllmProvider {
    runtime: tokio::runtime::Runtime,
    client: Arc<dyn ClientWrapper>,
    session: Mutex<LLMSession>,
    tools: ToolRegistry,
    policy: ProposalPolicy,
    planner: BasicPlanner,
    context_window: u32,
    on_reply: Option<ReplyHandler>,
}

impl CloudllmProvider {
    /// A provider over `client` with Whip's action tools ([`actions::registry`]).
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`] when the async runtime cannot start.
    pub fn with_actions(
        client: Arc<dyn ClientWrapper>,
        context_window: u32,
    ) -> Result<Self, ProviderError> {
        let runtime = runtime()?;
        let tools = runtime.block_on(actions::registry());
        Ok(Self::assemble(runtime, client, tools, context_window))
    }

    /// A provider over a local model with Whip's action tools, its sampling
    /// constrained by [`grammar::reply_or_tool_call`](crate::grammar::reply_or_tool_call)
    /// so every tool call it makes is well-formed and names a real tool.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`] when the async runtime cannot start.
    ///
    /// # Examples
    ///
    /// ```
    /// use whip_llm::{CloudllmProvider, LocalClient, ScriptedEngine};
    ///
    /// let engine = ScriptedEngine::new(["Hi."]);
    /// let provider = CloudllmProvider::local(LocalClient::new(engine), 8_192)?;
    /// assert!(provider.tools().to_tool_definitions().iter().any(|t| t.name == "open_url"));
    /// # Ok::<(), whip_core::ProviderError>(())
    /// ```
    pub fn local<E: Engine>(
        client: LocalClient<E>,
        context_window: u32,
    ) -> Result<Self, ProviderError> {
        let runtime = runtime()?;
        let tools = runtime.block_on(actions::registry());
        let client = client.with_tool_grammar(&tools.to_tool_definitions());
        Ok(Self::assemble(
            runtime,
            Arc::new(client),
            tools,
            context_window,
        ))
    }

    /// A provider over `client` with your own tool registry.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`] when the async runtime cannot start.
    pub fn new(
        client: Arc<dyn ClientWrapper>,
        tools: ToolRegistry,
        context_window: u32,
    ) -> Result<Self, ProviderError> {
        Ok(Self::assemble(runtime()?, client, tools, context_window))
    }

    fn assemble(
        runtime: tokio::runtime::Runtime,
        client: Arc<dyn ClientWrapper>,
        tools: ToolRegistry,
        context_window: u32,
    ) -> Self {
        let session = LLMSession::new(client.clone(), String::new(), context_window as usize);
        Self {
            runtime,
            client,
            session: Mutex::new(session),
            tools,
            policy: ProposalPolicy::default(),
            planner: BasicPlanner::new(),
            context_window,
            on_reply: None,
        }
    }

    /// Calls `handler` after every request (timing, tokens, proposals).
    pub fn on_reply(mut self, handler: impl Fn(&ReplyReport) + Send + Sync + 'static) -> Self {
        self.on_reply = Some(Box::new(handler));
        self
    }

    /// The tools the model is offered.
    pub fn tools(&self) -> &ToolRegistry {
        &self.tools
    }

    /// The cloudllm client.
    pub fn client(&self) -> &Arc<dyn ClientWrapper> {
        &self.client
    }
}

fn runtime() -> Result<tokio::runtime::Runtime, ProviderError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| ProviderError::Unavailable(format!("async runtime: {e}")))
}

impl ModelProvider for CloudllmProvider {
    fn name(&self) -> &'static str {
        "cloudllm"
    }

    fn context_window(&self) -> u32 {
        self.context_window
    }

    fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        let user = request
            .messages
            .iter()
            .rev()
            .find(|m| m.role == Role::User)
            .ok_or(ProviderError::EmptyRequest)?;
        let system: Vec<&str> = request
            .messages
            .iter()
            .filter(|m| m.role == Role::System)
            .map(|m| m.content.as_str())
            .collect();
        let mut session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        session.set_system_prompt(system.join("\n\n"));
        session.clear_history();
        self.policy.take();
        let started = Instant::now();
        let outcome = self.runtime.block_on(self.planner.plan(
            UserMessage::from(user.content.as_str()),
            PlannerContext {
                session: &mut session,
                tools: &self.tools,
                policy: &self.policy,
                memory: &NoopMemory,
                streamer: &NoopStream,
                grok_tools: None,
                openai_tools: None,
                event_handler: None,
            },
        ));
        drop(session);
        let outcome = outcome.map_err(|e| ProviderError::Backend(e.to_string()))?;
        let proposals = self.policy.take();
        if let Some(handler) = &self.on_reply {
            handler(&ReplyReport {
                provider: self.client.provider_name().to_owned(),
                model: self.client.model_name().to_owned(),
                elapsed: started.elapsed(),
                output_tokens: outcome.tokens_used.as_ref().map(|u| u.output_tokens),
                proposals: proposals.len(),
            });
        }
        let text = if proposals.is_empty() {
            strip_thinking(&outcome.final_message)
        } else {
            actions::describe(&proposals)
        };
        Ok(ModelResponse {
            text,
            provider: self.name(),
        })
    }
}
