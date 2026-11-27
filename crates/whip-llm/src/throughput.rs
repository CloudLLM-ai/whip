//! Tokens-per-second reporting and the 50 tok/s bar.

use std::fmt;
use std::time::Duration;

use crate::engine::GenerationStats;

/// Decode speed below which Whip warns: a hotkey command should finish a
/// typical one-paragraph answer in about two seconds.
///
/// # Examples
///
/// ```
/// assert_eq!(whip_llm::MIN_TOKENS_PER_SECOND, 50.0);
/// ```
pub const MIN_TOKENS_PER_SECOND: f64 = 50.0;

/// One reply's speed, ready to log.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use whip_llm::{GenerationStats, Throughput};
///
/// let stats = GenerationStats { prompt_tokens: 900, generated_tokens: 64, prompt_duration: Duration::from_millis(600), decode_duration: Duration::from_secs(2) };
/// let t = Throughput::from_stats("qwen3.6-35b-a3b", &stats);
/// assert!(t.is_slow());
/// assert_eq!(
///     t.to_string(),
///     "qwen3.6-35b-a3b: 64 tokens at 32.0 tok/s (prompt 900 tokens at 1500 tok/s)"
/// );
/// assert!(t.warning().is_some_and(|w| w.contains("below 50 tok/s")));
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Throughput {
    /// Model that answered.
    pub model: String,
    /// Tokens generated.
    pub tokens: u64,
    /// Generated tokens per second.
    pub tokens_per_second: f64,
    /// Prompt tokens and prefill speed, when the engine measured them.
    pub prompt: Option<(u64, f64)>,
    /// Measured on-device decode (true) or wall clock incl. network (false).
    pub on_device: bool,
}

impl Throughput {
    /// From a local engine's measured stats.
    pub fn from_stats(model: &str, stats: &GenerationStats) -> Self {
        Self {
            model: model.to_owned(),
            tokens: u64::from(stats.generated_tokens),
            tokens_per_second: stats.decode_tokens_per_second(),
            prompt: Some((
                u64::from(stats.prompt_tokens),
                stats.prompt_tokens_per_second(),
            )),
            on_device: true,
        }
    }

    /// From wall-clock time (cloud replies: includes network and queueing).
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::Duration;
    /// let t = whip_llm::Throughput::from_wall_clock("grok-4", 200, Duration::from_secs(2));
    /// assert_eq!(t.to_string(), "grok-4: 200 tokens at 100.0 tok/s (wall clock)");
    /// assert!(t.warning().is_none()); // only on-device speed is held to the bar
    /// ```
    pub fn from_wall_clock(model: &str, tokens: u64, elapsed: Duration) -> Self {
        let secs = elapsed.as_secs_f64();
        Self {
            model: model.to_owned(),
            tokens,
            tokens_per_second: if secs > 0.0 {
                tokens as f64 / secs
            } else {
                0.0
            },
            prompt: None,
            on_device: false,
        }
    }

    /// Below [`MIN_TOKENS_PER_SECOND`] (only meaningful with enough tokens
    /// to measure: replies under 8 tokens never count as slow).
    pub fn is_slow(&self) -> bool {
        self.on_device && self.tokens >= 8 && self.tokens_per_second < MIN_TOKENS_PER_SECOND
    }

    /// A warning for slow on-device decoding, with what to try.
    pub fn warning(&self) -> Option<String> {
        self.is_slow().then(|| {
            format!(
                "{} decoded at {:.1} tok/s, below {MIN_TOKENS_PER_SECOND:.0} tok/s; try a smaller or MoE model (`whip models list`), close memory-hungry apps, or a GPU build",
                self.model, self.tokens_per_second
            )
        })
    }
}

impl fmt::Display for Throughput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {} tokens at {:.1} tok/s",
            self.model, self.tokens, self.tokens_per_second
        )?;
        match self.prompt {
            Some((tokens, rate)) => write!(f, " (prompt {tokens} tokens at {rate:.0} tok/s)"),
            None => f.write_str(" (wall clock)"),
        }
    }
}
