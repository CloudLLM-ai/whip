#![no_main]
//! Fuzzes `--model` / `whip models pull` names: a parsed Hub reference never
//! escapes the cache (no `..`, backslashes or empty segments), always names a
//! .gguf file, and its id parses back to the same reference.

use libfuzzer_sys::fuzz_target;
use whip_models::{ModelRef, ModelSpec};

fuzz_target!(|text: &str| {
    match ModelRef::parse(text) {
        Ok(ModelRef::HuggingFace {
            repo,
            path,
            revision,
        }) => {
            for part in repo.split('/').chain(path.split('/')) {
                assert!(!part.is_empty() && part != "..", "{text:?}");
            }
            assert!(!path.contains('\\') && path.to_ascii_lowercase().ends_with(".gguf"));
            let reference = ModelRef::HuggingFace {
                repo: repo.clone(),
                path: path.clone(),
                revision: revision.clone(),
            };
            let id = reference.id();
            let again = ModelRef::parse(&id).expect("ids parse");
            assert_eq!(again.id(), id);
            let spec = ModelSpec {
                id,
                repo,
                revision: revision.unwrap_or_else(|| "main".into()),
                files: vec![],
                context_window: 0,
                format: Default::default(),
                summary: String::new(),
            };
            let dir = spec.dir_name();
            assert!(!dir.is_empty() && dir != "." && dir != "..");
            assert!(dir
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)));
        }
        Ok(ModelRef::Catalog(id)) => assert!(!id.trim().is_empty()),
        Err(err) => assert!(!err.to_string().is_empty()),
    }
});
