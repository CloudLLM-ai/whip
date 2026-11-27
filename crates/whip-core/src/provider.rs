//! The model provider interface.
//!
//! [`ModelProvider`] is the thin, synchronous seam between the
//! [`Harness`](crate::Harness) and a model. It keeps whip-core free of async
//! runtimes and HTTP stacks. The real implementation lives in the `whip-llm`
//! crate, which drives [cloudllm](https://github.com/CloudLLM-ai/cloudllm)
//! (its `ClientWrapper` clients, `LLMSession` and planner) for both the
//! built-in local runtime and the cloud providers. [`EchoProvider`] is an
//! offline stand-in for tests and demos (`--provider echo`).

use std::error::Error;
use std::fmt;

/// Who wrote a [`Message`].
///
/// # Examples
///
/// ```
/// use whip_core::{Message, Role};
///
/// assert_eq!(Message::new(Role::System, "be brief").role, Role::System);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Instructions from Whip itself.
    System,
    /// The user's turn (carries the prompt envelope).
    User,
    /// A previous model reply.
    Assistant,
}

/// One turn of the conversation sent to a model.
///
/// # Examples
///
/// ```
/// use whip_core::{Message, Role};
///
/// let turn = Message::new(Role::User, "open my notes");
/// assert_eq!(turn.content, "open my notes");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Author of the turn.
    pub role: Role,
    /// Text of the turn.
    pub content: String,
}

impl Message {
    /// Creates a message.
    pub fn new(role: Role, content: impl Into<String>) -> Self {
        Self {
            role,
            content: content.into(),
        }
    }
}

/// A request to a model.
///
/// # Examples
///
/// ```
/// use whip_core::{Message, ModelRequest, Role};
///
/// let request = ModelRequest { messages: vec![Message::new(Role::User, "hi")], max_output_tokens: 256 };
/// assert_eq!(request.messages.len(), 1);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelRequest {
    /// The conversation, oldest first.
    pub messages: Vec<Message>,
    /// Upper bound on generated tokens.
    pub max_output_tokens: u32,
}

/// A model's reply.
///
/// # Examples
///
/// ```
/// use whip_core::ModelResponse;
///
/// let reply = ModelResponse { text: "done".into(), provider: "echo" };
/// assert_eq!(reply.provider, "echo");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelResponse {
    /// Generated text.
    pub text: String,
    /// Name of the provider that answered, e.g. `"echo"`.
    pub provider: &'static str,
}

/// Why a provider could not answer.
///
/// # Examples
///
/// ```
/// use whip_core::ProviderError;
///
/// let err = ProviderError::Unavailable("model not downloaded".into());
/// assert_eq!(err.to_string(), "model provider unavailable: model not downloaded");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    /// The request had no user message to answer.
    EmptyRequest,
    /// The backend could not be reached (process missing, network down).
    Unavailable(String),
    /// The backend answered with an error.
    Backend(String),
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyRequest => f.write_str("request has no user message"),
            Self::Unavailable(detail) => write!(f, "model provider unavailable: {detail}"),
            Self::Backend(detail) => write!(f, "model provider error: {detail}"),
        }
    }
}

impl Error for ProviderError {}

/// A model backend.
///
/// Kept synchronous and minimal on purpose; streaming and cancellation get
/// added when the first real backend needs them.
///
/// # Examples
///
/// A provider that always answers the same thing:
///
/// ```
/// use whip_core::{FocusLog, Harness, ModelProvider, ModelRequest, ModelResponse, Platform, ProviderError};
///
/// struct Fixed;
///
/// impl ModelProvider for Fixed {
///     fn name(&self) -> &'static str { "fixed" }
///     fn context_window(&self) -> u32 { 4_096 }
///     fn complete(&self, _: &ModelRequest) -> Result<ModelResponse, ProviderError> {
///         Ok(ModelResponse { text: "opening Notes".into(), provider: self.name() })
///     }
/// }
///
/// let reply = Harness::new(Fixed, Platform::MacOs).run("open notes", &FocusLog::default())?;
/// assert_eq!(reply.text, "opening Notes");
/// # Ok::<(), ProviderError>(())
/// ```
pub trait ModelProvider {
    /// Short stable name, e.g. `"echo"`.
    fn name(&self) -> &'static str;

    /// Largest context the backend accepts, in tokens, so the harness knows when to compact.
    fn context_window(&self) -> u32;

    /// Sends `request` and waits for the reply.
    ///
    /// # Errors
    ///
    /// Returns a [`ProviderError`] when the backend cannot produce a reply.
    fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError>;
}

/// Offline provider that echoes the last user message back.
///
/// # Examples
///
/// ```
/// use whip_core::{EchoProvider, Message, ModelProvider, ModelRequest, Role};
///
/// let request = ModelRequest { messages: vec![Message::new(Role::User, "hi")], max_output_tokens: 16 };
/// assert_eq!(EchoProvider.complete(&request)?.text, "hi");
/// # Ok::<(), whip_core::ProviderError>(())
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct EchoProvider;

impl ModelProvider for EchoProvider {
    fn name(&self) -> &'static str {
        "echo"
    }

    fn context_window(&self) -> u32 {
        8_192
    }

    fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        let last_user = request
            .messages
            .iter()
            .rev()
            .find(|m| m.role == Role::User)
            .ok_or(ProviderError::EmptyRequest)?;
        Ok(ModelResponse {
            text: last_user.content.clone(),
            provider: self.name(),
        })
    }
}

/// Boxed providers are providers, so a binary can pick one at run time
/// (`Harness<Box<dyn ModelProvider + Send + Sync>>`).
///
/// # Examples
///
/// ```
/// use whip_core::{EchoProvider, FocusLog, Harness, ModelProvider, Platform};
///
/// let provider: Box<dyn ModelProvider + Send + Sync> = Box::new(EchoProvider);
/// assert_eq!(provider.name(), "echo");
/// let reply = Harness::new(provider, Platform::Linux).run("hi", &FocusLog::default())?;
/// assert_eq!(reply.provider, "echo");
/// # Ok::<(), whip_core::ProviderError>(())
/// ```
impl<P: ModelProvider + ?Sized> ModelProvider for Box<P> {
    fn name(&self) -> &'static str {
        (**self).name()
    }

    fn context_window(&self) -> u32 {
        (**self).context_window()
    }

    fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        (**self).complete(request)
    }
}
