//! Picks the model provider from `--provider` / `--model`: Whip's built-in
//! local runtime, a cloud provider through cloudllm, or the echo provider.

use whip_core::options::Options;
use whip_core::{EchoProvider, ModelProvider};

/// A provider any platform's harness can own.
pub type BoxedProvider = Box<dyn ModelProvider + Send + Sync>;

#[cfg(feature = "llm")]
const DEFAULT_PROVIDER: &str = if cfg!(feature = "local") {
    "local"
} else {
    "echo"
};
#[cfg(not(feature = "llm"))]
const DEFAULT_PROVIDER: &str = "echo";

/// The provider for this run (downloading the local model if needed).
pub fn open(options: &Options) -> Result<BoxedProvider, String> {
    let name = options.provider.as_deref().unwrap_or(DEFAULT_PROVIDER);
    if name.eq_ignore_ascii_case("echo") {
        return Ok(Box::new(EchoProvider));
    }
    open_model(name, options)
}

#[cfg(not(feature = "llm"))]
fn open_model(name: &str, _options: &Options) -> Result<BoxedProvider, String> {
    Err(format!(
        "provider {name:?} needs a build with the `llm` feature; this build has only `echo`"
    ))
}

#[cfg(feature = "llm")]
fn open_model(name: &str, options: &Options) -> Result<BoxedProvider, String> {
    use std::time::Duration;
    use whip_llm::cloud::{self, ProviderKind};
    use whip_llm::{CloudllmProvider, ReplyReport, Throughput};

    /// Context budget handed to cloudllm's session for cloud models.
    const CLOUD_CONTEXT: u32 = 128_000;

    let kind: ProviderKind = name
        .parse()
        .map_err(|e: cloud::UnknownProvider| e.to_string())?;
    match kind {
        ProviderKind::Echo => Ok(Box::new(EchoProvider)),
        ProviderKind::Local => local(options),
        _ => {
            let client = cloud::client(kind, options.model.as_deref(), |var| {
                std::env::var(var).ok()
            })
            .map_err(|e| e.to_string())?;
            let provider = CloudllmProvider::with_actions(client, CLOUD_CONTEXT)
                .map_err(|e| e.to_string())?
                .on_reply(|report: &ReplyReport| {
                    let tokens = report.output_tokens.unwrap_or(0) as u64;
                    let elapsed = report.elapsed.max(Duration::from_millis(1));
                    eprintln!(
                        "[{}] {}",
                        report.provider,
                        Throughput::from_wall_clock(&report.model, tokens, elapsed)
                    );
                });
            Ok(Box::new(provider))
        }
    }
}

#[cfg(all(feature = "llm", not(feature = "local")))]
fn local(_options: &Options) -> Result<BoxedProvider, String> {
    Err("this build has no local runtime (built without the `local` feature); use --provider openai|claude|gemini|grok|openrouter|echo".into())
}

#[cfg(feature = "local")]
fn local(options: &Options) -> Result<BoxedProvider, String> {
    use whip_llm::{CloudllmProvider, LlamaEngine, LlamaOptions, LocalClient, Throughput};

    let store = crate::models::store(options.models_dir.as_deref())?;
    let spec = crate::models::resolve(options.model.as_deref())?;
    crate::models::ensure(&spec, &store, options.assume_yes)?;
    eprintln!("whip: loading {} ...", spec.id);
    let started = std::time::Instant::now();
    let engine = LlamaEngine::load(
        spec.id.clone(),
        store.primary_path(&spec),
        LlamaOptions {
            context_window: spec.context_window,
            ..LlamaOptions::default()
        },
    )
    .map_err(|e| e.to_string())?;
    eprintln!(
        "whip: {} ready in {:.1}s",
        spec.id,
        started.elapsed().as_secs_f64()
    );
    let context = whip_llm::Engine::context_window(&engine);
    let model = spec.id.clone();
    let client = LocalClient::new(engine)
        .with_format(spec.format)
        .on_stats(move |stats| {
            let speed = Throughput::from_stats(&model, stats);
            eprintln!("[local] {speed}");
            if let Some(warning) = speed.warning() {
                eprintln!("whip: warning: {warning}");
            }
        });
    let provider = CloudllmProvider::local(client, context).map_err(|e| e.to_string())?;
    Ok(Box::new(provider))
}
