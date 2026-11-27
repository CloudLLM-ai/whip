//! [`LocalClient`]: a cloudllm `ClientWrapper` backed by an in-process
//! [`Engine`], so local models plug into `LLMSession`, `Agent`, the planner
//! and orchestration exactly like the cloud clients.

use std::error::Error;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use cloudllm::client_wrapper::TokenUsage;
use cloudllm::{
    ClientWrapper, Message, MessageChunk, MessageChunkStream, MessageStreamFuture, NativeToolCall,
    Role, ToolDefinition,
};
use futures_util::StreamExt;
use whip_models::PromptFormat;

use crate::chat::{self, ThinkSplitter};
use crate::engine::{Engine, GenerateRequest, GenerationStats};
use crate::grammar;

type StatsHandler = Arc<dyn Fn(&GenerationStats) + Send + Sync>;
type ChunkResult = Result<MessageChunk, Box<dyn Error + Send + Sync>>;

/// A cloudllm [`ClientWrapper`] that runs a model on this machine.
///
/// - **Prompting**: the conversation is rendered with [`chat::render`] in
///   the model's [`PromptFormat`] (ChatML for every catalog model, with
///   reasoning off by default).
/// - **Streaming**: [`ClientWrapper::send_message_stream`] yields pieces as
///   the engine decodes them; `<think>` text goes to
///   [`MessageChunk::reasoning`], the rest to `content`; the last chunk
///   carries the finish reason and [`TokenUsage`].
/// - **Tools**: with [`LocalClient::with_tool_grammar`], every generation is
///   constrained to prose or a well-formed cloudllm text-protocol tool call
///   ([`grammar::reply_or_tool_call`]). When cloudllm asks for native tool
///   calling (`tools` non-empty), the reply is forced to one tool call
///   ([`grammar::tool_call_only`]) and returned as [`Message::tool_calls`].
/// - **Accounting**: usage goes to [`ClientWrapper::get_last_usage`], full
///   [`GenerationStats`] (prefill and decode speed) to
///   [`LocalClient::last_stats`] and to the [`LocalClient::on_stats`] handler.
///
/// Nothing here is Whip-specific: it is meant to move into cloudllm.
///
/// # Examples
///
/// ```
/// use std::sync::Arc;
/// use cloudllm::{ClientWrapper, LLMSession, Role};
/// use whip_llm::{LocalClient, ScriptedEngine};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let client = Arc::new(LocalClient::new(ScriptedEngine::new(["Hello from your Mac."])));
/// let mut session = LLMSession::new(client.clone(), "Be brief.".into(), 8_192);
/// let reply = session.send_message(Role::User, "hi".into(), None).await?;
/// assert_eq!(&*reply.content, "Hello from your Mac.");
/// assert_eq!(client.get_last_usage().await.map(|u| u.output_tokens), Some(4));
/// # Ok(())
/// # }
/// ```
pub struct LocalClient<E: Engine> {
    engine: Arc<E>,
    format: PromptFormat,
    model_name: String,
    max_tokens: u32,
    temperature: f32,
    tool_grammar: Option<String>,
    usage: Arc<tokio::sync::Mutex<Option<TokenUsage>>>,
    last_stats: Arc<Mutex<Option<GenerationStats>>>,
    on_stats: Option<StatsHandler>,
}

impl<E: Engine> LocalClient<E> {
    /// A client over `engine`: ChatML, no reasoning, 1024 tokens max,
    /// temperature 0.7, no grammar.
    pub fn new(engine: E) -> Self {
        let model_name = engine.model_name().to_owned();
        Self {
            engine: Arc::new(engine),
            format: PromptFormat::default(),
            model_name,
            max_tokens: 1024,
            temperature: 0.7,
            tool_grammar: None,
            usage: Arc::new(tokio::sync::Mutex::new(None)),
            last_stats: Arc::new(Mutex::new(None)),
            on_stats: None,
        }
    }

    /// Uses this prompt layout (from the model's catalog entry).
    pub fn with_format(mut self, format: PromptFormat) -> Self {
        self.format = format;
        self
    }

    /// Caps generated tokens per reply.
    pub fn with_max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = max_tokens.max(1);
        self
    }

    /// Sets the sampling temperature (`0.0` = greedy, deterministic).
    pub fn with_temperature(mut self, temperature: f32) -> Self {
        self.temperature = temperature.max(0.0);
        self
    }

    /// Constrains every reply to prose or a valid tool call naming one of
    /// `tools` (the text protocol cloudllm's planner and agents parse). With
    /// no tools there is nothing to call, so replies stay unconstrained.
    ///
    /// # Examples
    ///
    /// ```
    /// use cloudllm::ToolDefinition;
    /// use whip_llm::{LocalClient, ScriptedEngine};
    ///
    /// let tools = [ToolDefinition { name: "bash".into(), description: "Run".into(), parameters_schema: serde_json::json!({}) }];
    /// let client = LocalClient::new(ScriptedEngine::new(["ok"])).with_tool_grammar(&tools);
    /// assert!(client.tool_grammar().is_some_and(|g| g.contains("\\\"bash\\\"")));
    /// ```
    pub fn with_tool_grammar(mut self, tools: &[ToolDefinition]) -> Self {
        self.tool_grammar = (!tools.is_empty()).then(|| grammar::reply_or_tool_call(tools));
        self
    }

    /// The grammar set by [`with_tool_grammar`](Self::with_tool_grammar).
    pub fn tool_grammar(&self) -> Option<&str> {
        self.tool_grammar.as_deref()
    }

    /// Calls `handler` with the stats of every finished generation, e.g. to
    /// log tokens per second.
    pub fn on_stats(mut self, handler: impl Fn(&GenerationStats) + Send + Sync + 'static) -> Self {
        self.on_stats = Some(Arc::new(handler));
        self
    }

    /// Stats of the most recent generation.
    pub fn last_stats(&self) -> Option<GenerationStats> {
        *self
            .last_stats
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The engine.
    pub fn engine(&self) -> &E {
        &self.engine
    }

    fn request(&self, messages: &[Message], grammar: Option<String>) -> GenerateRequest {
        let mut request = GenerateRequest::new(chat::render(messages, self.format));
        request.max_tokens = self.max_tokens;
        request.temperature = self.temperature;
        request.grammar = grammar;
        request
    }

    /// Runs `request` on the blocking pool, sending chunks to `tx`; returns
    /// the finished stats.
    fn spawn(
        &self,
        request: GenerateRequest,
        tx: tokio::sync::mpsc::UnboundedSender<ChunkResult>,
    ) -> tokio::task::JoinHandle<Option<GenerationStats>> {
        let engine = self.engine.clone();
        let slot = self.last_stats.clone();
        let usage_slot = self.usage.clone();
        let handler = self.on_stats.clone();
        tokio::task::spawn_blocking(move || {
            let mut split = ThinkSplitter::default();
            let send = |reasoning: String, content: String| {
                if reasoning.is_empty() && content.is_empty() {
                    return true;
                }
                tx.send(Ok(MessageChunk {
                    content,
                    reasoning,
                    ..MessageChunk::default()
                }))
                .is_ok()
            };
            let result = engine.generate(&request, &mut |piece| {
                let (reasoning, content) = split.push(piece);
                send(reasoning, content)
            });
            let (reasoning, content) = split.finish();
            send(reasoning, content);
            match result {
                Ok(stats) => {
                    *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(stats);
                    *usage_slot.blocking_lock() = Some(usage(&stats));
                    if let Some(handler) = &handler {
                        handler(&stats);
                    }
                    let _ = tx.send(Ok(MessageChunk {
                        finish_reason: Some(finish_reason(&stats, request.max_tokens).into()),
                        usage: Some(usage(&stats)),
                        ..MessageChunk::default()
                    }));
                    Some(stats)
                }
                Err(err) => {
                    let _ = tx.send(Err(Box::new(err)));
                    None
                }
            }
        })
    }

    async fn complete(
        &self,
        messages: &[Message],
        grammar: Option<String>,
    ) -> Result<String, Box<dyn Error + Send + Sync>> {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let job = self.spawn(self.request(messages, grammar), tx);
        let mut text = String::new();
        while let Some(chunk) = rx.recv().await {
            text.push_str(&chunk?.content);
        }
        job.await
            .map_err(|e| Box::new(e) as Box<dyn Error + Send + Sync>)?;
        Ok(text)
    }
}

fn finish_reason(stats: &GenerationStats, max_tokens: u32) -> &'static str {
    if stats.generated_tokens >= max_tokens {
        "length"
    } else {
        "stop"
    }
}

fn usage(stats: &GenerationStats) -> TokenUsage {
    let input = stats.prompt_tokens as usize;
    let output = stats.generated_tokens as usize;
    TokenUsage {
        input_tokens: input,
        output_tokens: output,
        total_tokens: input + output,
    }
}

/// Parses a forced tool-call reply into a native call.
///
/// # Examples
///
/// ```
/// let call = whip_llm::parse_tool_call(r#"{"tool_call": {"name": "bash", "parameters": {"command": "ls"}}}"#, 0)
///     .expect("valid");
/// assert_eq!(call.name, "bash");
/// assert_eq!(call.id, "local_call_0");
/// assert_eq!(call.arguments["command"], "ls");
/// assert!(whip_llm::parse_tool_call("not json", 0).is_none());
/// ```
pub fn parse_tool_call(text: &str, index: usize) -> Option<NativeToolCall> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end < start {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(&text[start..=end]).ok()?;
    let call = value.get("tool_call")?;
    let name = call.get("name")?.as_str()?.trim();
    if name.is_empty() {
        return None;
    }
    let arguments = call
        .get("parameters")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    Some(NativeToolCall {
        id: format!("local_call_{index}"),
        name: name.to_owned(),
        arguments,
    })
}

#[async_trait]
impl<E: Engine> ClientWrapper for LocalClient<E> {
    async fn send_message(
        &self,
        messages: &[Message],
        tools: Option<&[ToolDefinition]>,
    ) -> Result<Message, Box<dyn Error>> {
        let native = tools.filter(|t| !t.is_empty());
        let grammar = match native {
            Some(tools) => Some(grammar::tool_call_only(tools)),
            None => self.tool_grammar.clone(),
        };
        let text = self
            .complete(messages, grammar)
            .await
            .map_err(|e| e as Box<dyn Error>)?;
        let tool_calls = match native {
            Some(_) => parse_tool_call(&text, 0).into_iter().collect(),
            None => Vec::new(),
        };
        Ok(Message {
            role: Role::Assistant,
            content: if tool_calls.is_empty() {
                text.into()
            } else {
                "".into()
            },
            tool_calls,
        })
    }

    fn send_message_stream<'a>(
        &'a self,
        messages: &'a [Message],
        tools: Option<&[ToolDefinition]>,
    ) -> MessageStreamFuture<'a> {
        let native = tools.is_some_and(|t| !t.is_empty());
        Box::pin(async move {
            if native {
                // Native tool calls come back whole from send_message.
                return Ok(None);
            }
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<ChunkResult>();
            let request = self.request(messages, self.tool_grammar.clone());
            drop(self.spawn(request, tx));
            let stream = futures_util::stream::unfold(rx, |mut rx| async move {
                rx.recv().await.map(|item| (item, rx))
            });
            let stream: MessageChunkStream = Box::pin(stream);
            Ok(Some(stream))
        })
    }

    fn model_name(&self) -> &str {
        &self.model_name
    }

    fn provider_name(&self) -> &str {
        "Local"
    }

    fn usage_slot(&self) -> Option<&tokio::sync::Mutex<Option<TokenUsage>>> {
        Some(&*self.usage)
    }
}

/// Collects a stream into text and usage (used in tests and examples).
///
/// # Errors
///
/// The first error chunk.
pub async fn collect_stream(
    mut stream: MessageChunkStream,
) -> Result<(String, String, Option<TokenUsage>), Box<dyn Error + Send + Sync>> {
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut usage = None;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        content.push_str(&chunk.content);
        reasoning.push_str(&chunk.reasoning);
        if chunk.usage.is_some() {
            usage = chunk.usage;
        }
    }
    Ok((content, reasoning, usage))
}
