//! The models Whip knows how to fetch and run.
//!
//! Every entry is pinned to a repo **commit**, with each file's exact size
//! and sha256 taken from the Hub's LFS metadata, so a download is
//! reproducible and verifiable. All repos are public and ungated: anyone can
//! fetch them without a Hugging Face account.
//!
//! | Id | Repo | Download | Role |
//! |----|------|----------|------|
//! | `qwen3.6-35b-a3b` (**default**) | [ggml-org/Qwen3.6-35B-A3B-GGUF](https://huggingface.co/ggml-org/Qwen3.6-35B-A3B-GGUF) | 19.1 GiB | MoE, 3B active: fast on Apple Silicon (about 80 tok/s on an M4 Max with llama.cpp) |
//! | `qwen3.8-27b` | [ggml-org/Qwen3.8-27B-GGUF](https://huggingface.co/ggml-org/Qwen3.8-27B-GGUF) | 18.1 GiB | Dense: stronger, but well under 50 tok/s on an M4 Max |
//! | `qwen3.8-flash-next` | [ggml-org/Qwen3.8-Flash-Next-GGUF](https://huggingface.co/ggml-org/Qwen3.8-Flash-Next-GGUF) | 95.0 GiB | 125B MoE, 6B active: the most capable; about 30 tok/s with llama.cpp on an M4 Max, needs 128 GB |
//! | `qwen3.5-0.8b` | [ggml-org/Qwen3.5-0.8B-GGUF](https://huggingface.co/ggml-org/Qwen3.5-0.8B-GGUF) | 537 MiB | Tiny: smoke tests and low-memory machines |
//!
//! # Examples
//!
//! ```
//! use whip_models::catalog;
//!
//! assert!(catalog::all().iter().any(|m| m.id == whip_models::DEFAULT_MODEL));
//! assert!(catalog::find("nope").is_none());
//! ```

use crate::spec::{ModelFile, ModelSpec, PromptFormat};

/// The model Whip uses when `--model` is not given.
///
/// Qwen3.6-35B-A3B: an Apache-2.0 mixture-of-experts model with about 3B
/// parameters active per token, so it decodes above Whip's 50 tokens/s bar on
/// an M4 Max while fitting comfortably in 32 GB or more of memory.
///
/// # Examples
///
/// ```
/// assert_eq!(whip_models::DEFAULT_MODEL, "qwen3.6-35b-a3b");
/// ```
pub const DEFAULT_MODEL: &str = "qwen3.6-35b-a3b";

struct Entry {
    id: &'static str,
    repo: &'static str,
    revision: &'static str,
    files: &'static [(&'static str, u64, &'static str)],
    context_window: u32,
    summary: &'static str,
}

const ENTRIES: &[Entry] = &[
    Entry {
        id: "qwen3.6-35b-a3b",
        repo: "ggml-org/Qwen3.6-35B-A3B-GGUF",
        revision: "52f9f9b8052fb9c8b69bba4a95eda0f319ac3d2a",
        files: &[(
            "Qwen3.6-35B-A3B-Q4_K_M.gguf",
            20_542_732_576,
            "f4ffe03c9139e6a905a5d346f77d9fabdd179367c3280dfd005d1e75ca5ed8c8",
        )],
        context_window: 32_768,
        summary: "Qwen3.6 35B-A3B MoE, Q4_K_M. Default: fast (3B active), needs ~24 GB",
    },
    Entry {
        id: "qwen3.8-27b",
        repo: "ggml-org/Qwen3.8-27B-GGUF",
        revision: "c1869413dece09109e55b7dcc2c77ef382b0d0bd",
        files: &[(
            "Qwen3.8-27B-Q4_K_M.gguf",
            19_403_684_480,
            "d15d4b6de55f662ac40e867702d31afe738d032fa06b829b2b1a21a49d4a48ee",
        )],
        context_window: 32_768,
        summary: "Qwen3.8 27B dense, Q4_K_M. Stronger, but below 50 tok/s on an M4 Max",
    },
    Entry {
        id: "qwen3.8-flash-next",
        repo: "ggml-org/Qwen3.8-Flash-Next-GGUF",
        revision: "a3e717e66206086bffa2be26abbbf22e84e93f36",
        files: &[
            (
                "Qwen3.8-Flash-Next-IQ4_NL-00001-of-00002.gguf",
                10_945_568,
                "fff211678a8e954f8872998f549728653e3e4a285af2cee9c1d2e4017cc488f7",
            ),
            (
                "Qwen3.8-Flash-Next-IQ4_NL-00002-of-00002.gguf",
                102_037_963_584,
                "cda8655e452be8307cc4035a6aabe9c6e000ad0be5d6a9281f79d7573cd41a96",
            ),
        ],
        context_window: 32_768,
        summary: "Qwen3.8 Flash-Next 125B-A6B MoE, IQ4_NL. Most capable; ~30 tok/s, needs 128 GB",
    },
    Entry {
        id: "qwen3.5-0.8b",
        repo: "ggml-org/Qwen3.5-0.8B-GGUF",
        revision: "1c0b5292de5ccd62235595d1557c0d70d46c3d9d",
        files: &[(
            "Qwen3.5-0.8B-Q4_0.gguf",
            563_036_064,
            "57d1997790d1744fba5b40a7317df71ea5e2acee28c47e78f0cce39c0703f8cf",
        )],
        context_window: 8_192,
        summary: "Qwen3.5 0.8B, Q4_0. Tiny: smoke tests and low-memory machines",
    },
];

/// Every catalog model, default first.
///
/// # Examples
///
/// ```
/// let all = whip_models::catalog::all();
/// assert_eq!(all[0].id, whip_models::DEFAULT_MODEL);
/// assert!(all.iter().all(|m| m.files.iter().all(|f| f.sha256.len() == 64)));
/// ```
pub fn all() -> Vec<ModelSpec> {
    ENTRIES.iter().map(spec).collect()
}

/// The catalog model with this id.
///
/// # Examples
///
/// ```
/// let flash = whip_models::catalog::find("qwen3.8-flash-next").expect("in catalog");
/// assert_eq!(flash.files.len(), 2); // a split GGUF: first part first
/// assert!(flash.primary_file().path.contains("00001-of-00002"));
/// ```
pub fn find(id: &str) -> Option<ModelSpec> {
    ENTRIES.iter().find(|e| e.id == id).map(spec)
}

fn spec(entry: &Entry) -> ModelSpec {
    ModelSpec {
        id: entry.id.to_owned(),
        repo: entry.repo.to_owned(),
        revision: entry.revision.to_owned(),
        files: entry
            .files
            .iter()
            .map(|(path, size, sha)| ModelFile::new(*path, *size, *sha))
            .collect(),
        context_window: entry.context_window,
        format: PromptFormat::ChatMl { thinking: false },
        summary: entry.summary.to_owned(),
    }
}
