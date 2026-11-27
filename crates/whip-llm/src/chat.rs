//! Rendering a cloudllm conversation into a local model's prompt, and
//! separating reasoning from the answer in what comes back.
//!
//! The local runtime renders prompts itself (instead of running the GGUF's
//! Jinja chat template) so the layout is explicit, tested on every OS and
//! independent of the engine. Every catalog model uses ChatML
//! ([`PromptFormat::ChatMl`]).
//!
//! # Examples
//!
//! ```
//! use std::sync::Arc;
//! use cloudllm::{Message, Role};
//! use whip_llm::chat;
//! use whip_models::PromptFormat;
//!
//! let messages = [
//!     Message { role: Role::System, content: Arc::from("Be brief."), tool_calls: vec![] },
//!     Message { role: Role::User, content: Arc::from("open Terminal"), tool_calls: vec![] },
//! ];
//! let prompt = chat::render(&messages, PromptFormat::ChatMl { thinking: false });
//! assert_eq!(
//!     prompt,
//!     "<|im_start|>system\nBe brief.<|im_end|>\n\
//!      <|im_start|>user\nopen Terminal<|im_end|>\n\
//!      <|im_start|>assistant\n<think>\n\n</think>\n\n"
//! );
//! ```

use cloudllm::{Message, Role};
use whip_models::PromptFormat;

/// Renders `messages` and opens the assistant's turn.
///
/// Text inside messages cannot forge turns: every `<|` in content becomes
/// `< |`, so `<|im_start|>` typed by a user (or found on a web page) is
/// plain text to the model. Tool results are wrapped in
/// `<tool_response>` inside a user turn, the way Qwen templates do it.
pub fn render(messages: &[Message], format: PromptFormat) -> String {
    let PromptFormat::ChatMl { thinking } = format;
    let mut prompt = String::new();
    for message in messages {
        let role = match &message.role {
            Role::System => "system",
            Role::User | Role::Tool { .. } => "user",
            Role::Assistant => "assistant",
        };
        prompt.push_str("<|im_start|>");
        prompt.push_str(role);
        prompt.push('\n');
        let content = neutralize(&message.content);
        if matches!(message.role, Role::Tool { .. }) {
            prompt.push_str("<tool_response>\n");
            prompt.push_str(&content);
            prompt.push_str("\n</tool_response>");
        } else {
            prompt.push_str(&content);
        }
        for call in &message.tool_calls {
            prompt.push_str("\n<tool_call>\n");
            let json = serde_json::json!({ "name": call.name, "arguments": call.arguments });
            prompt.push_str(&neutralize(&json.to_string()));
            prompt.push_str("\n</tool_call>");
        }
        prompt.push_str("<|im_end|>\n");
    }
    prompt.push_str("<|im_start|>assistant\n");
    if !thinking {
        prompt.push_str("<think>\n\n</think>\n\n");
    }
    prompt
}

fn neutralize(text: &str) -> String {
    text.replace("<|", "< |")
}

/// Splits streamed model output into reasoning (`<think>...</think>`) and
/// answer text, even when a tag is cut across two pieces.
///
/// # Examples
///
/// ```
/// use whip_llm::chat::ThinkSplitter;
///
/// let mut split = ThinkSplitter::default();
/// let mut answer = String::new();
/// let mut reasoning = String::new();
/// for piece in ["<thi", "nk>user wants Term", "inal</th", "ink>\n\nOpening", " Terminal."] {
///     let (r, a) = split.push(piece);
///     reasoning += &r;
///     answer += &a;
/// }
/// let (r, a) = split.finish();
/// reasoning += &r;
/// answer += &a;
/// assert_eq!(reasoning, "user wants Terminal");
/// assert_eq!(answer, "Opening Terminal.");
/// ```
#[derive(Debug, Default, Clone)]
pub struct ThinkSplitter {
    pending: String,
    in_think: bool,
    /// False until answer text other than whitespace has been emitted (at
    /// the start, and again after each `</think>`).
    started: bool,
}

const OPEN: &str = "<think>";
const CLOSE: &str = "</think>";

impl ThinkSplitter {
    /// Feeds one piece; returns the `(reasoning, answer)` text it completes.
    /// Text that might be the start of a tag is held back until the next piece.
    pub fn push(&mut self, piece: &str) -> (String, String) {
        self.pending.push_str(piece);
        let mut reasoning = String::new();
        let mut answer = String::new();
        loop {
            let tag = if self.in_think { CLOSE } else { OPEN };
            if let Some(at) = self.pending.find(tag) {
                let before: String = self.pending.drain(..at).collect();
                self.pending.drain(..tag.len());
                self.emit(&before, &mut reasoning, &mut answer);
                self.in_think = !self.in_think;
                if !self.in_think {
                    // Drop the blank lines templates put after </think>, in
                    // whichever later pieces they arrive.
                    self.started = false;
                }
                continue;
            }
            let keep = partial_suffix(&self.pending, tag);
            let ready: String = self.pending.drain(..self.pending.len() - keep).collect();
            self.emit(&ready, &mut reasoning, &mut answer);
            return (reasoning, answer);
        }
    }

    /// Flushes whatever was held back.
    pub fn finish(&mut self) -> (String, String) {
        let rest = std::mem::take(&mut self.pending);
        let mut reasoning = String::new();
        let mut answer = String::new();
        self.emit(&rest, &mut reasoning, &mut answer);
        (reasoning, answer)
    }

    fn emit(&mut self, text: &str, reasoning: &mut String, answer: &mut String) {
        if text.is_empty() {
            return;
        }
        if self.in_think {
            reasoning.push_str(text);
        } else if self.started {
            answer.push_str(text);
        } else {
            let text = text.trim_start();
            if !text.is_empty() {
                self.started = true;
                answer.push_str(text);
            }
        }
    }
}

/// Length of the longest suffix of `text` that is a proper prefix of `tag`.
fn partial_suffix(text: &str, tag: &str) -> usize {
    (1..tag.len())
        .rev()
        .find(|&n| text.is_char_boundary(text.len().saturating_sub(n)) && text.ends_with(&tag[..n]))
        .unwrap_or(0)
}

/// The answer part of a complete reply: reasoning removed, outer
/// whitespace trimmed.
///
/// # Examples
///
/// ```
/// assert_eq!(whip_llm::chat::strip_thinking("<think>hmm</think>\n\nDone."), "Done.");
/// assert_eq!(whip_llm::chat::strip_thinking("  plain  "), "plain");
/// ```
pub fn strip_thinking(text: &str) -> String {
    let mut split = ThinkSplitter::default();
    let (_, mut answer) = split.push(text);
    answer.push_str(&split.finish().1);
    answer.trim().to_owned()
}
