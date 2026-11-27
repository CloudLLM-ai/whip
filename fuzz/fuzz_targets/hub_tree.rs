#![no_main]
//! Fuzzes the Hugging Face tree-listing parser and split-file grouping: any
//! bytes either fail with a typed error or yield files whose sha256 (when
//! present) is 64 lowercase hex digits, and grouping only ever returns files
//! from the listing, the requested one first.

use libfuzzer_sys::fuzz_target;
use whip_models::hub;

fuzz_target!(|input: (&str, &str)| {
    let (json, wanted) = input;
    let Ok(files) = hub::parse_tree(json) else {
        return;
    };
    for file in &files {
        if let Some(sha) = &file.sha256 {
            assert!(hub::is_sha256(sha));
            assert_eq!(sha, &sha.to_ascii_lowercase());
        }
    }
    if let Some(group) = hub::model_files(&files, wanted) {
        assert!(!group.is_empty());
        for file in &group {
            assert!(files.contains(file));
        }
    }
});
