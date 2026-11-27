//! Choosing a provider: the built-in local runtime or one of cloudllm's
//! cloud clients.
//!
//! Cloud providers come straight from cloudllm (`cloudllm::clients`); Whip
//! only maps `--provider` names to them and reads keys from the environment.
//!
//! | `--provider` | cloudllm client | Key variables (first set wins) | Default model |
//! |--------------|-----------------|--------------------------------|---------------|
//! | `local` | [`LocalClient`](crate::LocalClient) | none | [`whip_models::DEFAULT_MODEL`] |
//! | `openai` | `OpenAIClient` | `OPENAI_API_KEY`, `OPEN_AI_SECRET` | `gpt-5.6-terra` |
//! | `claude` | `ClaudeClient` | `ANTHROPIC_API_KEY`, `CLAUDE_API_KEY` | `claude-sonnet-5` |
//! | `gemini` | `GeminiClient` | `GEMINI_API_KEY` | `gemini-3.8-flash` |
//! | `grok` | `GrokClient` | `XAI_API_KEY`, `XAI_KEY` | `grok-4-1-fast-non-reasoning` |
//! | `openrouter` | `OpenRouterClient` | `OPENROUTER_API_KEY` | `deepseek/deepseek-v4-flash-0731` |
//! | `echo` | none (prints the envelope) | none | none |
//!
//! # Examples
//!
//! ```
//! use whip_llm::cloud::{self, ProviderKind};
//!
//! assert_eq!("claude".parse::<ProviderKind>(), Ok(ProviderKind::Claude));
//! let env = |name: &str| (name == "ANTHROPIC_API_KEY").then(|| "sk-test".to_string());
//! let client = cloud::client(ProviderKind::Claude, None, env)?;
//! assert_eq!(client.model_name(), "claude-sonnet-5");
//! # Ok::<(), whip_core::ProviderError>(())
//! ```

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use cloudllm::clients::claude::{self, ClaudeClient};
use cloudllm::clients::gemini::{self, GeminiClient};
use cloudllm::clients::grok::{self, GrokClient};
use cloudllm::clients::openai::{self, OpenAIClient};
use cloudllm::clients::openrouter::{self, OpenRouterClient};
use cloudllm::ClientWrapper;
use whip_core::ProviderError;

/// A `--provider` value.
///
/// # Examples
///
/// ```
/// use whip_llm::cloud::ProviderKind;
///
/// assert_eq!(ProviderKind::default(), ProviderKind::Local);
/// assert_eq!(ProviderKind::Grok.to_string(), "grok");
/// assert!("nope".parse::<ProviderKind>().is_err());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProviderKind {
    /// The built-in local runtime.
    #[default]
    Local,
    /// No model: the reply is the prompt envelope.
    Echo,
    /// OpenAI.
    OpenAi,
    /// Anthropic Claude.
    Claude,
    /// Google Gemini.
    Gemini,
    /// xAI Grok.
    Grok,
    /// OpenRouter (hundreds of upstream models).
    OpenRouter,
}

impl ProviderKind {
    /// Every provider, in `--help` order.
    pub const ALL: [Self; 7] = [
        Self::Local,
        Self::Echo,
        Self::OpenAi,
        Self::Claude,
        Self::Gemini,
        Self::Grok,
        Self::OpenRouter,
    ];

    /// The name `--provider` takes.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Echo => "echo",
            Self::OpenAi => "openai",
            Self::Claude => "claude",
            Self::Gemini => "gemini",
            Self::Grok => "grok",
            Self::OpenRouter => "openrouter",
        }
    }

    /// Environment variables holding this provider's API key.
    ///
    /// # Examples
    ///
    /// ```
    /// use whip_llm::cloud::ProviderKind;
    ///
    /// assert_eq!(ProviderKind::Grok.key_variables(), ["XAI_API_KEY", "XAI_KEY"]);
    /// assert!(ProviderKind::Local.key_variables().is_empty());
    /// ```
    pub fn key_variables(self) -> &'static [&'static str] {
        match self {
            Self::Local | Self::Echo => &[],
            Self::OpenAi => &["OPENAI_API_KEY", "OPEN_AI_SECRET"],
            Self::Claude => &["ANTHROPIC_API_KEY", "CLAUDE_API_KEY"],
            Self::Gemini => &["GEMINI_API_KEY"],
            Self::Grok => &["XAI_API_KEY", "XAI_KEY"],
            Self::OpenRouter => &["OPENROUTER_API_KEY"],
        }
    }

    /// True for providers reached over the network.
    pub fn is_cloud(self) -> bool {
        !matches!(self, Self::Local | Self::Echo)
    }
}

impl fmt::Display for ProviderKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An unknown `--provider` name.
///
/// # Examples
///
/// ```
/// let err = "nope".parse::<whip_llm::cloud::ProviderKind>().unwrap_err();
/// assert!(err.to_string().contains("local, echo, openai"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownProvider(pub String);

impl fmt::Display for UnknownProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = ProviderKind::ALL.iter().map(|k| k.as_str()).collect();
        write!(
            f,
            "unknown provider {:?}; expected one of {}",
            self.0,
            names.join(", ")
        )
    }
}

impl std::error::Error for UnknownProvider {}

impl FromStr for ProviderKind {
    type Err = UnknownProvider;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let wanted = text.trim().to_ascii_lowercase();
        let alias = match wanted.as_str() {
            "anthropic" => "claude",
            "xai" => "grok",
            "google" => "gemini",
            other => other,
        };
        Self::ALL
            .into_iter()
            .find(|k| k.as_str() == alias)
            .ok_or_else(|| UnknownProvider(text.to_owned()))
    }
}

/// A cloudllm client for a cloud provider, keyed from `env`.
///
/// # Errors
///
/// [`ProviderError::Unavailable`] when no key variable is set, or when
/// `kind` is not a cloud provider.
pub fn client(
    kind: ProviderKind,
    model: Option<&str>,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Arc<dyn ClientWrapper>, ProviderError> {
    if !kind.is_cloud() {
        return Err(ProviderError::Unavailable(format!(
            "{kind} is not a cloud provider"
        )));
    }
    let key = kind
        .key_variables()
        .iter()
        .find_map(|name| env(name).filter(|v| !v.trim().is_empty()))
        .ok_or_else(|| {
            ProviderError::Unavailable(format!(
                "{kind} needs an API key in {}",
                kind.key_variables().join(" or ")
            ))
        })?;
    let model = model.map(str::trim).filter(|m| !m.is_empty());
    Ok(match (kind, model) {
        (ProviderKind::OpenAi, Some(m)) => Arc::new(OpenAIClient::new_with_model_string(&key, m)),
        (ProviderKind::OpenAi, None) => Arc::new(OpenAIClient::new_with_model_enum(
            &key,
            openai::Model::GPT56Terra,
        )),
        (ProviderKind::Claude, Some(m)) => Arc::new(ClaudeClient::new_with_model_str(&key, m)),
        (ProviderKind::Claude, None) => Arc::new(ClaudeClient::new_with_model_enum(
            &key,
            claude::Model::ClaudeSonnet5,
        )),
        (ProviderKind::Gemini, Some(m)) => Arc::new(GeminiClient::new_with_model_string(&key, m)),
        (ProviderKind::Gemini, None) => Arc::new(GeminiClient::new_with_model_enum(
            &key,
            gemini::Model::Gemini38Flash,
        )),
        (ProviderKind::Grok, Some(m)) => Arc::new(GrokClient::new_with_model_str(&key, m)),
        (ProviderKind::Grok, None) => Arc::new(GrokClient::new_with_model_enum(
            &key,
            grok::Model::Grok41FastNonReasoning,
        )),
        (ProviderKind::OpenRouter, Some(m)) => {
            Arc::new(OpenRouterClient::new_with_model_str(&key, m))
        }
        (_, _) => Arc::new(OpenRouterClient::new_with_model_enum(
            &key,
            openrouter::Model::DeepSeekV4Flash,
        )),
    })
}
