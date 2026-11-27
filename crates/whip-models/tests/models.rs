//! Catalog, references, hub parsing and the store.

use std::fs;

use whip_models::hub::{self, HubFile};
use whip_models::{
    catalog, format_bytes, ModelFile, ModelRef, ModelSpec, ModelStore, PromptFormat, SpecError,
    StoreError, DEFAULT_MODEL, MARKER_FILE,
};

#[test]
fn the_catalog_is_pinned_and_verifiable() {
    let all = catalog::all();
    assert_eq!(all[0].id, DEFAULT_MODEL);
    for spec in &all {
        assert_eq!(spec.revision.len(), 40, "{} must pin a commit", spec.id);
        assert!(!spec.files.is_empty());
        for file in &spec.files {
            assert!(hub::is_sha256(&file.sha256), "{}", file.path);
            assert!(file.size > 0);
            assert!(file.path.ends_with(".gguf"));
        }
        assert!(spec.context_window >= 4096);
        assert_eq!(spec.format, PromptFormat::ChatMl { thinking: false });
        assert!(!spec.summary.is_empty());
        assert_eq!(catalog::find(&spec.id).as_ref(), Some(spec));
    }
    assert!(catalog::find(DEFAULT_MODEL).expect("default").total_size() > 10_000_000_000);
}

#[test]
fn model_refs_parse_strictly() {
    assert_eq!(
        ModelRef::parse("  qwen3.5-0.8b "),
        Ok(ModelRef::Catalog("qwen3.5-0.8b".into()))
    );
    assert_eq!(ModelRef::parse(" "), Err(SpecError::Empty));
    let nested = ModelRef::parse("hf:a/b/dir/x.GGUF").expect("nested");
    assert_eq!(
        nested,
        ModelRef::HuggingFace {
            repo: "a/b".into(),
            path: "dir/x.GGUF".into(),
            revision: None
        }
    );
    for bad in [
        "hf:a/b",
        "hf:a/b/readme.md",
        "hf:a/../x.gguf",
        "hf:a//x.gguf",
        "hf:a/b/x.gguf@",
        "hf:a/b/x y.gguf",
        "hf:a/b/x.gguf@re v",
        "hf:a\\b/c/x.gguf",
    ] {
        assert!(
            matches!(ModelRef::parse(bad), Err(SpecError::BadHubReference(_))),
            "{bad}"
        );
    }
    assert_eq!(ModelRef::Catalog("x".into()).id(), "x");
    assert!(ModelRef::parse("hf:a/b")
        .expect_err("bad")
        .to_string()
        .contains("hf:OWNER/REPO"));
    assert!(SpecError::UnknownModel("z".into())
        .to_string()
        .contains("\"z\""));
}

#[test]
fn hub_listings_parse_and_never_trust_bad_hashes() {
    let files = hub::parse_tree(
        r#"[{"path":"a.gguf","size":3,"lfs":{"oid":"not-a-hash"}},
            {"path":"b.gguf","size":3,"lfs":{"oid":"ABCDEF0123456789abcdef0123456789ABCDEF0123456789abcdef0123456789"}}]"#,
    )
    .expect("parse");
    assert_eq!(files[0].sha256, None);
    assert_eq!(files[0].size, 3);
    assert_eq!(files[1].sha256.as_deref().map(str::len), Some(64));
    assert!(hub::parse_tree("[1]").is_err());
    assert!(hub::parse_tree("{")
        .expect_err("bad")
        .to_string()
        .contains("Hugging Face"));
}

#[test]
fn split_parts_must_all_be_present() {
    let f = |p: &str| HubFile {
        path: p.into(),
        size: 1,
        sha256: None,
    };
    let listing = [f("m-00001-of-00003.gguf"), f("m-00003-of-00003.gguf")];
    assert!(hub::model_files(&listing, "m-00001-of-00003.gguf").is_none());
    let odd = [f("m-1-of-x.gguf")];
    assert_eq!(
        hub::model_files(&odd, "m-1-of-x.gguf").map(|v| v.len()),
        Some(1)
    );
    let zero = [f("m-00001-of-00000.gguf")];
    assert_eq!(
        hub::model_files(&zero, "m-00001-of-00000.gguf").map(|v| v.len()),
        Some(1)
    );
}

fn tiny_spec(id: &str) -> ModelSpec {
    ModelSpec {
        id: id.into(),
        repo: "a/b".into(),
        revision: "main".into(),
        files: vec![ModelFile::new("dir/m.gguf", 4, "0".repeat(64))],
        context_window: 4096,
        format: PromptFormat::default(),
        summary: String::new(),
    }
}

#[test]
fn the_store_tracks_finished_models_only() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = ModelStore::new(dir.path().join("models"));
    assert!(store.list().expect("empty").is_empty());
    let spec = tiny_spec("hf:a/b/dir/m.gguf@main");
    assert_eq!(spec.dir_name(), "hf_a_b_dir_m.gguf_main");
    assert!(store
        .primary_path(&spec)
        .ends_with("hf_a_b_dir_m.gguf_main/m.gguf"));

    fs::create_dir_all(store.model_dir(&spec)).expect("mkdir");
    fs::write(store.primary_path(&spec), b"abcd").expect("write");
    assert!(!store.is_installed(&spec), "no marker yet");
    store.mark_installed(&spec).expect("mark");
    assert!(store.is_installed(&spec));
    fs::write(store.primary_path(&spec), b"abc").expect("truncate");
    assert!(!store.is_installed(&spec), "wrong size");

    // Junk directories are ignored by list().
    fs::create_dir_all(store.root().join("junk")).expect("junk");
    fs::write(store.root().join("junk").join(MARKER_FILE), "not json").expect("junk marker");
    let listed = store.list().expect("list");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].spec.id, spec.id);

    let removed = store.remove(&spec).expect("rm");
    assert!(!removed.exists());
    assert!(matches!(
        store.remove(&spec),
        Err(StoreError::NotInstalled(_))
    ));
}

#[test]
fn store_errors_carry_the_path() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("a-file");
    fs::write(&file, b"x").expect("write");
    let store = ModelStore::new(&file);
    let err = store.list().expect_err("not a dir");
    assert!(err.to_string().contains("a-file"));
    let err = store
        .mark_installed(&tiny_spec("m"))
        .expect_err("cannot mkdir");
    assert!(matches!(err, StoreError::Io(..)));
}

#[test]
fn sizes_format_in_binary_units() {
    assert_eq!(format_bytes(0), "0 B");
    assert_eq!(format_bytes(1023), "1023 B");
    assert_eq!(format_bytes(1 << 20), "1.0 MiB");
    assert!(format_bytes(u64::MAX).ends_with(" TiB"));
}

#[test]
fn prompt_formats_round_trip_through_json() {
    let spec = tiny_spec("m");
    let json = serde_json::to_string(&spec).expect("json");
    assert!(json.contains(r#""kind":"chat_ml""#));
    let back: ModelSpec = serde_json::from_str(&json).expect("back");
    assert_eq!(back, spec);
}

#[test]
fn the_default_store_lives_in_the_data_dir() {
    if let Some(store) = ModelStore::open_default() {
        assert!(store.root().ends_with("models"));
    }
}

/// Fuzz finding (model_ref): the extension check is case-insensitive, so a
/// `.GGUF` file on the Hub is accepted as written.
#[test]
fn hub_references_accept_any_case_extension() {
    let reference = whip_models::ModelRef::parse("hf:o/r/Model.GGUF").expect("parses");
    assert_eq!(reference.id(), "hf:o/r/Model.GGUF@main");
}
