//! The inference engine seam under [`LocalClient`](crate::LocalClient).
//!
//! An [`Engine`] turns a fully rendered prompt into text, one piece at a
//! time, on the calling thread. It knows nothing about chat roles, tools or
//! cloudllm: [`LocalClient`](crate::LocalClient) renders the conversation
//! ([`crate::chat`]), builds the grammar ([`crate::grammar`]) and adapts the
//! result to cloudllm's `ClientWrapper`. Today's engines:
//!
//! - `LlamaEngine` (feature `llama`): llama.cpp in-process, Metal on Apple
//!   Silicon, CPU elsewhere, CUDA/Vulkan behind features.
//! - [`ScriptedEngine`]: canned replies for tests and examples.

use std::collections::VecDeque;
use std::fmt;
use std::sync::Mutex;
use std::time::Duration;

/// One generation.
///
/// # Examples
///
/// ```
/// use whip_llm::GenerateRequest;
///
/// let request = GenerateRequest::new("<|im_start|>user\nhi<|im_end|>\n");
/// assert_eq!(request.max_tokens, 1024);
/// assert!(request.grammar.is_none());
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct GenerateRequest {
    /// The rendered prompt; special tokens in it are parsed as such.
    pub prompt: String,
    /// Stop after this many generated tokens.
    pub max_tokens: u32,
    /// Sampling temperature; `0.0` means greedy.
    pub temperature: f32,
    /// Nucleus sampling cutoff.
    pub top_p: f32,
    /// Keep only the `top_k` most likely tokens (0 = off).
    pub top_k: i32,
    /// GBNF grammar with a `root` rule the output must match.
    pub grammar: Option<String>,
    /// Seed for the sampler (reproducible runs).
    pub seed: u32,
}

impl GenerateRequest {
    /// A request with Whip's defaults: up to 1024 tokens, temperature 0.7,
    /// top-p 0.8, top-k 20 (Qwen's recommended non-thinking settings).
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            prompt: prompt.into(),
            max_tokens: 1024,
            temperature: 0.7,
            top_p: 0.8,
            top_k: 20,
            grammar: None,
            seed: 0x5EED,
        }
    }
}

/// What a generation cost.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use whip_llm::GenerationStats;
///
/// let stats = GenerationStats {
///     prompt_tokens: 500,
///     generated_tokens: 120,
///     prompt_duration: Duration::from_millis(400),
///     decode_duration: Duration::from_secs(2),
/// };
/// assert_eq!(stats.decode_tokens_per_second(), 60.0);
/// assert_eq!(stats.prompt_tokens_per_second(), 1250.0);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GenerationStats {
    /// Tokens in the prompt.
    pub prompt_tokens: u32,
    /// Tokens generated.
    pub generated_tokens: u32,
    /// Time to process the prompt (prefill), up to the first sampled token.
    pub prompt_duration: Duration,
    /// Time spent generating after the prompt.
    pub decode_duration: Duration,
}

impl GenerationStats {
    /// Decode speed: generated tokens per second of decode time (0 when
    /// nothing was generated).
    pub fn decode_tokens_per_second(&self) -> f64 {
        rate(self.generated_tokens, self.decode_duration)
    }

    /// Prefill speed: prompt tokens per second of prompt time.
    pub fn prompt_tokens_per_second(&self) -> f64 {
        rate(self.prompt_tokens, self.prompt_duration)
    }
}

fn rate(tokens: u32, time: Duration) -> f64 {
    let secs = time.as_secs_f64();
    if tokens == 0 || secs <= 0.0 {
        0.0
    } else {
        f64::from(tokens) / secs
    }
}

/// Why an engine failed.
///
/// # Examples
///
/// ```
/// use whip_llm::EngineError;
///
/// assert_eq!(EngineError::Load("no file".into()).to_string(), "could not load the model: no file");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    /// The model could not be loaded.
    Load(String),
    /// The prompt does not fit in the context window.
    PromptTooLong {
        /// Prompt tokens.
        tokens: u32,
        /// Context window.
        context: u32,
    },
    /// The grammar did not compile.
    Grammar(String),
    /// Inference failed mid-way.
    Inference(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(detail) => write!(f, "could not load the model: {detail}"),
            Self::PromptTooLong { tokens, context } => write!(
                f,
                "prompt is {tokens} tokens, more than the {context}-token context window"
            ),
            Self::Grammar(detail) => write!(f, "invalid grammar: {detail}"),
            Self::Inference(detail) => write!(f, "inference failed: {detail}"),
        }
    }
}

impl std::error::Error for EngineError {}

/// A text generator over a loaded model.
///
/// Implementations block the calling thread (the [`LocalClient`](crate::LocalClient)
/// runs them on tokio's blocking pool) and call `on_piece` with each decoded
/// piece of text as soon as it exists; returning `false` from `on_piece`
/// stops generation early.
pub trait Engine: Send + Sync + 'static {
    /// Model identifier, e.g. `qwen3.6-35b-a3b`.
    fn model_name(&self) -> &str;

    /// Context window in tokens.
    fn context_window(&self) -> u32;

    /// Generates a completion of `request.prompt`.
    ///
    /// # Errors
    ///
    /// An [`EngineError`] when the prompt is too long, the grammar is
    /// invalid or inference fails.
    fn generate(
        &self,
        request: &GenerateRequest,
        on_piece: &mut dyn FnMut(&str) -> bool,
    ) -> Result<GenerationStats, EngineError>;
}

/// An [`Engine`] that plays back canned replies, for tests and examples.
///
/// Each call to [`Engine::generate`] pops the next reply (or repeats the
/// last one), streams it word by word and records the request. Stats report
/// one token per piece and a fixed [`ScriptedEngine::with_tokens_per_second`]
/// decode speed (default 100).
///
/// # Examples
///
/// ```
/// use whip_llm::{Engine, GenerateRequest, ScriptedEngine};
///
/// let engine = ScriptedEngine::new(["Opening Terminal."]);
/// let mut text = String::new();
/// let stats = engine.generate(&GenerateRequest::new("p"), &mut |piece| { text.push_str(piece); true })?;
/// assert_eq!(text, "Opening Terminal.");
/// assert_eq!(stats.generated_tokens, 2);
/// assert_eq!(engine.requests()[0].prompt, "p");
/// # Ok::<(), whip_llm::EngineError>(())
/// ```
#[derive(Debug)]
pub struct ScriptedEngine {
    replies: Mutex<VecDeque<String>>,
    last: Mutex<String>,
    requests: Mutex<Vec<GenerateRequest>>,
    tokens_per_second: f64,
    context_window: u32,
}

impl ScriptedEngine {
    /// Plays `replies` in order, then repeats the last one.
    pub fn new<I, S>(replies: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            replies: Mutex::new(replies.into_iter().map(Into::into).collect()),
            last: Mutex::new(String::new()),
            requests: Mutex::new(Vec::new()),
            tokens_per_second: 100.0,
            context_window: 8_192,
        }
    }

    /// Reports this decode speed in the stats (to test slow-model warnings).
    pub fn with_tokens_per_second(mut self, tokens_per_second: f64) -> Self {
        self.tokens_per_second = tokens_per_second.max(0.001);
        self
    }

    /// Every request received so far.
    pub fn requests(&self) -> Vec<GenerateRequest> {
        lock(&self.requests).clone()
    }
}

impl Engine for ScriptedEngine {
    fn model_name(&self) -> &str {
        "scripted"
    }

    fn context_window(&self) -> u32 {
        self.context_window
    }

    fn generate(
        &self,
        request: &GenerateRequest,
        on_piece: &mut dyn FnMut(&str) -> bool,
    ) -> Result<GenerationStats, EngineError> {
        lock(&self.requests).push(request.clone());
        let reply = match lock(&self.replies).pop_front() {
            Some(next) => {
                *lock(&self.last) = next.clone();
                next
            }
            None => lock(&self.last).clone(),
        };
        let mut generated = 0u32;
        for piece in reply.split_inclusive(' ') {
            generated += 1;
            if !on_piece(piece) {
                break;
            }
        }
        Ok(GenerationStats {
            prompt_tokens: request.prompt.split_whitespace().count() as u32,
            generated_tokens: generated,
            prompt_duration: Duration::from_millis(1),
            decode_duration: Duration::from_secs_f64(f64::from(generated) / self.tokens_per_second),
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Turns token bytes into text without splitting a UTF-8 character.
///
/// Tokenizers often cut a multi-byte character (an emoji, an accented
/// letter) across two tokens. Push each token's bytes; [`push`](Self::push)
/// returns only the complete characters so far and keeps the rest.
///
/// # Examples
///
/// ```
/// use whip_llm::Utf8Buffer;
///
/// let mut buf = Utf8Buffer::default();
/// let e_acute = "é".as_bytes();
/// assert_eq!(buf.push(&[b'c', b'a', b'f', e_acute[0]]), "caf");
/// assert_eq!(buf.push(&e_acute[1..]), "é");
/// buf.push(&[0xF0, 0x9F]);
/// assert_eq!(buf.finish(), "\u{FFFD}"); // a truncated character at the end
/// ```
#[derive(Debug, Default, Clone)]
pub struct Utf8Buffer {
    pending: Vec<u8>,
}

impl Utf8Buffer {
    /// Adds bytes and returns the text that is now complete.
    pub fn push(&mut self, bytes: &[u8]) -> String {
        self.pending.extend_from_slice(bytes);
        let mut out = String::new();
        loop {
            match std::str::from_utf8(&self.pending) {
                Ok(text) => {
                    out.push_str(text);
                    self.pending.clear();
                    return out;
                }
                Err(err) => {
                    let valid = err.valid_up_to();
                    // Safe: `valid` bytes were just validated.
                    out.push_str(&String::from_utf8_lossy(&self.pending[..valid]));
                    match err.error_len() {
                        // Incomplete character at the end: wait for more.
                        None => {
                            self.pending.drain(..valid);
                            return out;
                        }
                        Some(bad) => {
                            out.push(char::REPLACEMENT_CHARACTER);
                            self.pending.drain(..valid + bad);
                        }
                    }
                }
            }
        }
    }

    /// Flushes what is left (an incomplete character becomes U+FFFD).
    pub fn finish(&mut self) -> String {
        let rest = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending.clear();
        rest
    }
}
