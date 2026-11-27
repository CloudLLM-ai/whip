//! [`LlamaEngine`]: llama.cpp in-process, through `llama-cpp-2`.
//!
//! The model and its context live on one dedicated worker thread (llama.cpp
//! contexts are not shareable); [`Engine::generate`] sends it a job and
//! streams pieces back. Apple Silicon builds use Metal automatically and
//! offload every layer; other builds run on the CPU unless built with the
//! `cuda` or `vulkan` feature.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::Instant;

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::data::LlamaTokenData;
use llama_cpp_2::token::data_array::LlamaTokenDataArray;
use llama_cpp_2::token::LlamaToken;

use crate::engine::{Engine, EngineError, GenerateRequest, GenerationStats, Utf8Buffer};

/// How to load a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlamaOptions {
    /// Context window in tokens.
    pub context_window: u32,
    /// Layers to offload to the GPU (`u32::MAX` = all; ignored on CPU builds).
    pub gpu_layers: u32,
    /// CPU threads for decoding and prompt processing.
    pub threads: u32,
    /// Prompt tokens per decode call.
    pub batch: u32,
}

impl Default for LlamaOptions {
    fn default() -> Self {
        let threads = thread::available_parallelism().map_or(4, |n| n.get() as u32);
        Self {
            context_window: 8_192,
            gpu_layers: 999,
            threads,
            batch: 2_048,
        }
    }
}

enum Event {
    Piece(String),
    Done(Result<GenerationStats, EngineError>),
}

struct Job {
    request: GenerateRequest,
    events: mpsc::Sender<Event>,
    cancel: Arc<AtomicBool>,
}

/// A GGUF model loaded into llama.cpp.
pub struct LlamaEngine {
    name: String,
    context_window: u32,
    jobs: Mutex<mpsc::Sender<Job>>,
}

impl std::fmt::Debug for LlamaEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LlamaEngine")
            .field("name", &self.name)
            .field("context_window", &self.context_window)
            .finish_non_exhaustive()
    }
}

fn backend() -> Result<&'static LlamaBackend, EngineError> {
    static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();
    BACKEND
        .get_or_init(|| {
            let mut backend = LlamaBackend::init().map_err(|e| e.to_string())?;
            if std::env::var_os("WHIP_LLAMA_LOG").is_none() {
                backend.void_logs();
            }
            Ok(backend)
        })
        .as_ref()
        .map_err(|e| EngineError::Load(format!("llama.cpp backend: {e}")))
}

impl LlamaEngine {
    /// Loads `path` (the first file of a split model is enough) and starts
    /// the worker thread. Blocks until the model is in memory.
    ///
    /// # Errors
    ///
    /// [`EngineError::Load`] when the file is missing or not a model
    /// llama.cpp can run, or the context does not fit in memory.
    pub fn load(
        name: impl Into<String>,
        path: impl AsRef<Path>,
        options: LlamaOptions,
    ) -> Result<Self, EngineError> {
        let name = name.into();
        let path: PathBuf = path.as_ref().to_path_buf();
        if !path.is_file() {
            return Err(EngineError::Load(format!("{} not found", path.display())));
        }
        let backend = backend()?;
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, EngineError>>();
        let worker_options = options.clone();
        thread::Builder::new()
            .name(format!("whip-llama-{name}"))
            .spawn(move || worker(backend, &path, &worker_options, &ready_tx, &inbox))
            .map_err(|e| EngineError::Load(format!("worker thread: {e}")))?;
        let context_window = ready_rx
            .recv()
            .map_err(|_| EngineError::Load("worker stopped while loading".into()))??;
        Ok(Self {
            name,
            context_window,
            jobs: Mutex::new(jobs),
        })
    }
}

fn worker(
    backend: &'static LlamaBackend,
    path: &Path,
    options: &LlamaOptions,
    ready: &mpsc::Sender<Result<u32, EngineError>>,
    inbox: &mpsc::Receiver<Job>,
) {
    let params = LlamaModelParams::default().with_n_gpu_layers(options.gpu_layers);
    let model = match LlamaModel::load_from_file(backend, path, &params) {
        Ok(model) => model,
        Err(e) => {
            let _ = ready.send(Err(EngineError::Load(format!("{}: {e}", path.display()))));
            return;
        }
    };
    let n_ctx = options
        .context_window
        .clamp(512, model.n_ctx_train().max(512));
    let threads = i32::try_from(options.threads.max(1)).unwrap_or(i32::MAX);
    let batch = options.batch.clamp(32, n_ctx);
    let ctx_params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(n_ctx))
        .with_n_batch(batch)
        .with_n_ubatch(batch.min(512))
        .with_n_threads(threads)
        .with_n_threads_batch(threads);
    let mut ctx = match model.new_context(backend, ctx_params) {
        Ok(ctx) => ctx,
        Err(e) => {
            let _ = ready.send(Err(EngineError::Load(format!(
                "context of {n_ctx} tokens: {e}"
            ))));
            return;
        }
    };
    if ready.send(Ok(n_ctx)).is_err() {
        return;
    }
    while let Ok(job) = inbox.recv() {
        let result = run(&model, &mut ctx, batch, &job);
        let _ = job.events.send(Event::Done(result));
    }
}

fn run(
    model: &LlamaModel,
    ctx: &mut LlamaContext<'_>,
    batch_size: u32,
    job: &Job,
) -> Result<GenerationStats, EngineError> {
    let request = &job.request;
    let n_ctx = ctx.n_ctx();
    let vocab = model.vocab();
    ctx.clear_kv_cache();
    let prompt = vocab.tokenize(request.prompt.as_bytes(), true, true);
    let prompt_len = u32::try_from(prompt.len()).unwrap_or(u32::MAX);
    if prompt.is_empty() || prompt_len >= n_ctx {
        return Err(EngineError::PromptTooLong {
            tokens: prompt_len,
            context: n_ctx,
        });
    }
    let budget = request.max_tokens.min(n_ctx - prompt_len);

    let mut grammar = match &request.grammar {
        Some(gbnf) => Some(
            LlamaSampler::grammar(model, gbnf, "root")
                .map_err(|e| EngineError::Grammar(e.to_string()))?,
        ),
        None => None,
    };
    let mut chain = if request.temperature <= 0.0 {
        LlamaSampler::greedy()
    } else {
        let mut stages = Vec::new();
        if request.top_k > 0 {
            stages.push(LlamaSampler::top_k(request.top_k));
        }
        stages.push(LlamaSampler::top_p(request.top_p, 1));
        stages.push(LlamaSampler::temp(request.temperature));
        stages.push(LlamaSampler::dist(request.seed));
        LlamaSampler::chain_simple(stages)
    };

    // Prefill.
    let started = Instant::now();
    let chunk = batch_size as usize;
    let mut batch = LlamaBatch::new(chunk.max(1), 1);
    let last = prompt.len() - 1;
    for (start, tokens) in prompt
        .chunks(chunk)
        .enumerate()
        .map(|(i, c)| (i * chunk, c))
    {
        batch.clear();
        for (offset, token) in tokens.iter().enumerate() {
            let pos = start + offset;
            batch
                .add(*token, pos as i32, &[0], pos == last)
                .map_err(|e| EngineError::Inference(e.to_string()))?;
        }
        ctx.decode(&mut batch)
            .map_err(|e| EngineError::Inference(format!("prompt: {e}")))?;
    }
    let prompt_duration = started.elapsed();

    // Decode.
    let started = Instant::now();
    let mut text = Utf8Buffer::default();
    let mut generated = 0u32;
    let mut pos = prompt.len() as i32;
    let mut logits_at = batch.n_tokens() - 1;
    while generated < budget && !job.cancel.load(Ordering::Relaxed) {
        let token = pick(ctx, logits_at, &mut chain, grammar.as_mut())?;
        if vocab.is_eog(token) {
            break;
        }
        generated += 1;
        let piece = text.push(&vocab.token_to_piece(token, false, None));
        if !piece.is_empty() && job.events.send(Event::Piece(piece)).is_err() {
            break;
        }
        batch.clear();
        batch
            .add(token, pos, &[0], true)
            .map_err(|e| EngineError::Inference(e.to_string()))?;
        pos += 1;
        logits_at = 0;
        ctx.decode(&mut batch)
            .map_err(|e| EngineError::Inference(e.to_string()))?;
    }
    let rest = text.finish();
    if !rest.is_empty() {
        let _ = job.events.send(Event::Piece(rest));
    }
    Ok(GenerationStats {
        prompt_tokens: prompt_len,
        generated_tokens: generated,
        prompt_duration,
        decode_duration: started.elapsed(),
    })
}

/// Samples with the fast chain first and consults the grammar only to check
/// that token (re-sampling over the grammar-masked vocabulary when it is
/// rejected), the way llama.cpp's own `common_sampler` keeps grammars cheap.
fn pick(
    ctx: &LlamaContext<'_>,
    idx: i32,
    chain: &mut LlamaSampler,
    grammar: Option<&mut LlamaSampler>,
) -> Result<LlamaToken, EngineError> {
    let token = chain.sample(ctx, idx);
    let Some(grammar) = grammar else {
        return Ok(token);
    };
    let mut one = LlamaTokenDataArray::new(vec![LlamaTokenData::new(token, 1.0, 0.0)], false);
    one.apply_sampler(grammar);
    let token = if one.data[0].logit().is_finite() {
        token
    } else {
        let mut all = ctx.token_data_array_ith(idx);
        all.apply_sampler(grammar);
        all.apply_sampler(chain);
        all.selected_token()
            .ok_or_else(|| EngineError::Grammar("no token satisfies the grammar".into()))?
    };
    grammar.accept(token);
    Ok(token)
}

impl Engine for LlamaEngine {
    fn model_name(&self) -> &str {
        &self.name
    }

    fn context_window(&self) -> u32 {
        self.context_window
    }

    fn generate(
        &self,
        request: &GenerateRequest,
        on_piece: &mut dyn FnMut(&str) -> bool,
    ) -> Result<GenerationStats, EngineError> {
        let (events, replies) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(Job {
                request: request.clone(),
                events,
                cancel: cancel.clone(),
            })
            .map_err(|_| EngineError::Inference("the model worker stopped".into()))?;
        for event in replies {
            match event {
                Event::Piece(piece) => {
                    if !cancel.load(Ordering::Relaxed) && !on_piece(&piece) {
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
                Event::Done(result) => return result,
            }
        }
        Err(EngineError::Inference("the model worker stopped".into()))
    }
}
