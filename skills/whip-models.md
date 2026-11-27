---
name: whip-models
description: How Whip talks to models. Everything goes through cloudllm; Whip adds the in-process local runtime, the Hugging Face downloader and its action tools. Read before touching providers, models, downloads, sampling, tool calls or tok/s.
triggers: model, local model, llama, llama.cpp, gguf, hugging face, download, provider, cloudllm, tok/s, tool call, grammar
---

# Whip models

## Rule one: cloudllm first

Whip is built on [cloudllm](https://github.com/CloudLLM-ai/cloudllm). Before
writing model code, check whether cloudllm already has it (clients,
`LLMSession`, context strategies, `Agent`, `BasicPlanner`, `PolicyEngine`,
tool protocols, MCP, events). Use it. Whip adds only what cloudllm lacks,
written generically so it can move upstream.

| Layer | Where | Notes |
|-------|-------|-------|
| `ModelProvider` seam | whip-core | sync, dependency-free; `Box<P>` implements it |
| `CloudllmProvider` | whip-llm `provider.rs` | tokio runtime + `LLMSession` + `BasicPlanner` per request; history cleared per request (memory gives continuity) |
| Actions | whip-llm `actions.rs` | cloudllm `ToolRegistry`: `CustomToolProtocol` (`open_app`, `open_url`), `BashProtocol` on unix; `ProposalPolicy` denies + records (dry run) |
| Cloud | whip-llm `cloud.rs` | cloudllm's clients; keys from env; default models from cloudllm's enums |
| `LocalClient` | whip-llm `local.rs` | cloudllm `ClientWrapper` over an `Engine`: ChatML render, `<think>` split, GBNF, streaming, usage |
| `LlamaEngine` | whip-llm `llama.rs`, feature `llama` | llama-cpp-2; one worker thread owns model + context; grammar checked only on the sampled token (resample on reject) |
| Catalog / downloads | whip-models | pinned repo + revision + size + sha256; anonymous; `.part` + Range resume |

## Local runtime facts

- Default: `qwen3.6-35b-a3b` (`ggml-org/Qwen3.6-35B-A3B-GGUF`, Q4_K_M). MoE
  with 3B active is what clears 50 tok/s on Apple Silicon; dense 27B does not.
- Prompts are ChatML rendered by `chat::render`; `<|` in content becomes
  `< |` (no forged turns). Thinking is off (empty `<think>` block).
- Tool calls must start with cloudllm's literal `{"tool_call": {"name": `
  (BasicPlanner finds them by that prefix); `grammar.rs` pins it.
- Release builds only for speed checks. x86 CPU builds without
  `-C target-cpu=native` lack AVX2 kernels (about 1.6× slower on CPU).
- Tests never load a model: `ScriptedEngine` for whip-llm, a local HTTP
  server for whip-models. `make smoke` is the real end-to-end check.

## Upstream to cloudllm (when ready)

`LocalClient` + `Engine` + `chat` + `grammar` (a `cloudllm::clients::local`),
the HF downloader, a Windows `BashTool` shell, `parse_tool_call` made public,
and optional features for mentisdb (and its audio/embedding defaults) so
`cloudllm` stops pulling ALSA, ONNX Runtime and a second MentisDB.

## Version history

- **2026-11-27**: First version: local runtime as a cloudllm client,
  anonymous HF downloads, cloud providers via cloudllm, dry-run actions.
