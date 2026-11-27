//! Whip's model layer, built on [cloudllm](https://github.com/CloudLLM-ai/cloudllm).
//!
//! Whip talks to every model, local or cloud, through cloudllm's
//! `ClientWrapper`, and runs each request as a cloudllm planner turn. This
//! crate adds only what cloudllm lacks:
//!
//! - [`LocalClient`]: a `ClientWrapper` over an in-process [`Engine`], so a
//!   model on this machine is just another cloudllm client (sessions,
//!   agents, planner, orchestration all work). Streaming, `<think>`
//!   separation ([`chat`]), grammar-constrained tool calls ([`grammar`]) and
//!   token accounting included. Generic on purpose, to move upstream.
//! - `LlamaEngine` (feature `llama`): llama.cpp in-process via
//!   `llama-cpp-2`; Metal on Apple Silicon, CPU on Windows and Linux,
//!   CUDA (`cuda`) and Vulkan (`vulkan`) as opt-in features. No daemon, no
//!   Ollama: the binary is the runtime.
//! - [`CloudllmProvider`]: implements whip-core's synchronous
//!   [`ModelProvider`](whip_core::ModelProvider) seam with a cloudllm
//!   `LLMSession` + `BasicPlanner`.
//! - [`actions`]: Whip's actions as cloudllm tools, behind a dry-run
//!   `PolicyEngine`.
//! - [`cloud`]: `--provider` names to cloudllm's cloud clients.
//! - [`Throughput`]: tokens per second per reply, and the 50 tok/s bar.
//!
//! Model files come from the `whip-models` crate (catalog, downloads, cache).
//!
//! # Examples
//!
//! Local model, end to end, with a scripted engine standing in for llama.cpp:
//!
//! ```
//! use std::sync::Arc;
//! use whip_core::{FocusLog, Harness, Platform};
//! use whip_llm::{CloudllmProvider, LocalClient, ScriptedEngine};
//!
//! let client = LocalClient::new(ScriptedEngine::new(["<think>\n\n</think>\n\nTerminal is in Applications/Utilities."]));
//! let provider = CloudllmProvider::with_actions(Arc::new(client), 8_192)?;
//! let reply = Harness::new(provider, Platform::MacOs).run("where is Terminal?", &FocusLog::default())?;
//! assert_eq!(reply.text, "Terminal is in Applications/Utilities.");
//! # Ok::<(), whip_core::ProviderError>(())
//! ```

pub mod actions;
pub mod chat;
pub mod cloud;
mod engine;
pub mod grammar;
#[cfg(feature = "llama")]
mod llama;
mod local;
mod provider;
mod throughput;

pub use engine::{
    Engine, EngineError, GenerateRequest, GenerationStats, ScriptedEngine, Utf8Buffer,
};
#[cfg(feature = "llama")]
pub use llama::{LlamaEngine, LlamaOptions};
pub use local::{collect_stream, parse_tool_call, LocalClient};
pub use provider::{CloudllmProvider, ReplyReport};
pub use throughput::{Throughput, MIN_TOKENS_PER_SECOND};
