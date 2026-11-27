//! Downloads against a local server: resume, verification, gated repos,
//! `hf:` resolution, and no credentials on the wire.

mod common;

use std::fs;

use common::{sha256_hex, Route, Server};
use whip_models::{
    DownloadError, Downloader, ModelFile, ModelRef, ModelSpec, ModelStore, Progress, PromptFormat,
};

fn spec(files: Vec<ModelFile>) -> ModelSpec {
    ModelSpec {
        id: "test-model".into(),
        repo: "acme/tiny-GGUF".into(),
        revision: "abc123".into(),
        files,
        context_window: 2048,
        format: PromptFormat::default(),
        summary: "test".into(),
    }
}

fn body(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 7 % 251) as u8).collect()
}

const FILE_PATH: &str = "/acme/tiny-GGUF/resolve/abc123/tiny.gguf";

#[test]
fn pull_downloads_verifies_marks_installed_and_reports_progress() {
    let server = Server::start();
    let data = body(3 << 20);
    server.route(FILE_PATH, Route::ok(data.clone()));
    let dir = tempfile::tempdir().expect("tempdir");
    let store = ModelStore::new(dir.path());
    let spec = spec(vec![ModelFile::new(
        "tiny.gguf",
        data.len() as u64,
        sha256_hex(&data),
    )]);

    let mut seen: Vec<Progress> = Vec::new();
    let path = Downloader::with_endpoint(&server.url)
        .expect("client")
        .pull(&spec, &store, &mut |p| seen.push(p.clone()))
        .expect("pull");

    assert_eq!(fs::read(&path).expect("read"), data);
    assert!(store.is_installed(&spec));
    assert_eq!(seen.first().map(|p| p.done), Some(0));
    assert_eq!(seen.last().map(|p| p.done), Some(data.len() as u64));
    assert!(
        seen.len() >= 4,
        "start, a report per MiB, end: {}",
        seen.len()
    );
    assert_eq!(store.list().expect("list")[0].spec, spec);

    // No Authorization header, ever.
    for (_, headers) in server.requests() {
        assert!(!headers.iter().any(|h| h.starts_with("authorization")));
    }

    // A second pull is a no-op: nothing more is requested.
    let before = server.requests().len();
    Downloader::with_endpoint(&server.url)
        .expect("client")
        .pull(&spec, &store, &mut |_| {})
        .expect("again");
    assert_eq!(server.requests().len(), before);
}

#[test]
fn an_interrupted_download_resumes_with_a_range_request() {
    let server = Server::start();
    let data = body(200_000);
    let dir = tempfile::tempdir().expect("tempdir");
    let store = ModelStore::new(dir.path());
    let spec = spec(vec![ModelFile::new(
        "tiny.gguf",
        data.len() as u64,
        sha256_hex(&data),
    )]);
    let hub = Downloader::with_endpoint(&server.url).expect("client");

    server.route(
        FILE_PATH,
        Route {
            cut_after: Some(70_000),
            ..Route::ok(data.clone())
        },
    );
    let err = hub
        .pull(&spec, &store, &mut |_| {})
        .expect_err("connection dropped");
    assert!(
        matches!(
            err,
            DownloadError::Http(_) | DownloadError::SizeMismatch { .. }
        ),
        "{err}"
    );
    let part = store.model_dir(&spec).join("tiny.gguf.part");
    let kept = fs::metadata(&part).expect("partial file kept").len();
    assert!(kept > 0 && kept < data.len() as u64);
    assert!(!store.is_installed(&spec));

    server.route(FILE_PATH, Route::ok(data.clone()));
    let mut resumed = None;
    hub.pull(&spec, &store, &mut |p| {
        resumed.get_or_insert(p.resumed_from);
    })
    .expect("resume");
    assert_eq!(resumed, Some(kept));
    assert_eq!(fs::read(store.primary_path(&spec)).expect("read"), data);
    let (_, headers) = server.requests().last().cloned().expect("a request");
    assert!(headers.contains(&format!("range: bytes={kept}-")));
}

#[test]
fn a_server_that_ignores_ranges_restarts_the_file() {
    let server = Server::start();
    let data = body(50_000);
    let dir = tempfile::tempdir().expect("tempdir");
    let store = ModelStore::new(dir.path());
    let spec = spec(vec![ModelFile::new(
        "tiny.gguf",
        data.len() as u64,
        sha256_hex(&data),
    )]);
    fs::create_dir_all(store.model_dir(&spec)).expect("mkdir");
    fs::write(store.model_dir(&spec).join("tiny.gguf.part"), &data[..1000]).expect("seed");
    server.route(
        FILE_PATH,
        Route {
            ignore_range: true,
            ..Route::ok(data.clone())
        },
    );

    Downloader::with_endpoint(&server.url)
        .expect("client")
        .pull(&spec, &store, &mut |_| {})
        .expect("pull");
    assert_eq!(fs::read(store.primary_path(&spec)).expect("read"), data);
}

#[test]
fn a_checksum_mismatch_deletes_the_file_and_says_so() {
    let server = Server::start();
    let data = body(10_000);
    server.route(FILE_PATH, Route::ok(data.clone()));
    let dir = tempfile::tempdir().expect("tempdir");
    let store = ModelStore::new(dir.path());
    let spec = spec(vec![ModelFile::new(
        "tiny.gguf",
        data.len() as u64,
        "0".repeat(64),
    )]);

    let err = Downloader::with_endpoint(&server.url)
        .expect("client")
        .pull(&spec, &store, &mut |_| {})
        .expect_err("bad hash");
    assert!(matches!(err, DownloadError::ChecksumMismatch { .. }));
    assert!(err.to_string().contains("sha256 mismatch"));
    assert!(!store.model_dir(&spec).join("tiny.gguf.part").exists());
    assert!(!store.primary_path(&spec).exists());
}

#[test]
fn a_short_body_is_a_size_mismatch() {
    let server = Server::start();
    let data = body(1000);
    server.route(FILE_PATH, Route::ok(data.clone()));
    let dir = tempfile::tempdir().expect("tempdir");
    let store = ModelStore::new(dir.path());
    let spec = spec(vec![ModelFile::new("tiny.gguf", 2000, sha256_hex(&data))]);
    let err = Downloader::with_endpoint(&server.url)
        .expect("client")
        .pull(&spec, &store, &mut |_| {})
        .expect_err("short");
    assert!(
        matches!(
            err,
            DownloadError::SizeMismatch {
                expected: 2000,
                actual: 1000,
                ..
            }
        ),
        "{err}"
    );
}

#[test]
fn an_oversized_partial_file_is_discarded() {
    let server = Server::start();
    let data = body(1000);
    server.route(FILE_PATH, Route::ok(data.clone()));
    let dir = tempfile::tempdir().expect("tempdir");
    let store = ModelStore::new(dir.path());
    let spec = spec(vec![ModelFile::new("tiny.gguf", 1000, sha256_hex(&data))]);
    fs::create_dir_all(store.model_dir(&spec)).expect("mkdir");
    fs::write(store.model_dir(&spec).join("tiny.gguf.part"), body(5000)).expect("seed");
    Downloader::with_endpoint(&server.url)
        .expect("client")
        .pull(&spec, &store, &mut |_| {})
        .expect("pull");
    assert_eq!(fs::read(store.primary_path(&spec)).expect("read"), data);
}

#[test]
fn a_complete_but_unmarked_file_is_verified_not_refetched() {
    let server = Server::start();
    let data = body(4096);
    let dir = tempfile::tempdir().expect("tempdir");
    let store = ModelStore::new(dir.path());
    let spec = spec(vec![ModelFile::new("tiny.gguf", 4096, sha256_hex(&data))]);
    fs::create_dir_all(store.model_dir(&spec)).expect("mkdir");
    fs::write(store.primary_path(&spec), &data).expect("seed");
    Downloader::with_endpoint(&server.url)
        .expect("client")
        .pull(&spec, &store, &mut |_| {})
        .expect("pull");
    assert!(store.is_installed(&spec));
    assert!(server.requests().is_empty());
}

#[test]
fn gated_and_missing_files_are_explained() {
    let server = Server::start();
    server.route(FILE_PATH, Route::status(401));
    let dir = tempfile::tempdir().expect("tempdir");
    let store = ModelStore::new(dir.path());
    let spec = spec(vec![ModelFile::new("tiny.gguf", 1, "0".repeat(64))]);
    let hub = Downloader::with_endpoint(&server.url).expect("client");
    let err = hub.pull(&spec, &store, &mut |_| {}).expect_err("gated");
    assert!(matches!(err, DownloadError::Gated { .. }), "{err}");

    server.route(FILE_PATH, Route::status(500));
    let err = hub.pull(&spec, &store, &mut |_| {}).expect_err("500");
    assert!(
        matches!(err, DownloadError::Status { status: 500, .. }),
        "{err}"
    );
    assert!(err.to_string().contains("HTTP 500"));
}

#[test]
fn split_ggufs_download_every_part() {
    let server = Server::start();
    let one = body(3000);
    let two = body(5000);
    server.route(
        "/acme/tiny-GGUF/resolve/abc123/q/m-00001-of-00002.gguf",
        Route::ok(one.clone()),
    );
    server.route(
        "/acme/tiny-GGUF/resolve/abc123/q/m-00002-of-00002.gguf",
        Route::ok(two.clone()),
    );
    let dir = tempfile::tempdir().expect("tempdir");
    let store = ModelStore::new(dir.path());
    let spec = spec(vec![
        ModelFile::new("q/m-00001-of-00002.gguf", 3000, sha256_hex(&one)),
        ModelFile::new("q/m-00002-of-00002.gguf", 5000, sha256_hex(&two)),
    ]);
    let primary = Downloader::with_endpoint(&server.url)
        .expect("client")
        .pull(&spec, &store, &mut |_| {})
        .expect("pull");
    assert!(primary.ends_with("m-00001-of-00002.gguf"));
    assert_eq!(fs::read(store.file_path(&spec, 1)).expect("part 2"), two);
}

#[test]
fn resolve_reads_sizes_and_hashes_from_the_tree_api() {
    let server = Server::start();
    let sha = "a".repeat(64);
    let listing = format!(
        r#"[{{"type":"directory","path":"q","size":0}},
            {{"type":"file","path":"README.md","size":10}},
            {{"type":"file","path":"q/m-00001-of-00002.gguf","size":3000,"lfs":{{"oid":"{sha}","size":3000}}}},
            {{"type":"file","path":"q/m-00002-of-00002.gguf","size":5000,"lfs":{{"oid":"{sha}","size":5000}}}},
            {{"type":"file","path":"nohash.gguf","size":5}}]"#
    );
    server.route(
        "/api/models/acme/tiny-GGUF/tree/main?recursive=true",
        Route::ok(listing),
    );
    let hub = Downloader::with_endpoint(&format!("{}/", server.url)).expect("client");
    assert_eq!(hub.endpoint(), server.url);

    let model = ModelRef::parse("hf:acme/tiny-GGUF/q/m-00001-of-00002.gguf").expect("ref");
    let spec = hub.resolve(&model).expect("resolve");
    assert_eq!(spec.id, "hf:acme/tiny-GGUF/q/m-00001-of-00002.gguf@main");
    assert_eq!(spec.files.len(), 2);
    assert_eq!(spec.total_size(), 8000);
    assert_eq!(spec.revision, "main");

    let missing = ModelRef::parse("hf:acme/tiny-GGUF/absent.gguf").expect("ref");
    assert!(matches!(
        hub.resolve(&missing),
        Err(DownloadError::MissingFile { .. })
    ));
    let unhashed = ModelRef::parse("hf:acme/tiny-GGUF/nohash.gguf").expect("ref");
    let err = hub.resolve(&unhashed).expect_err("no sha");
    assert!(err.to_string().contains("cannot be verified"));

    server.route(
        "/api/models/acme/bad/tree/main?recursive=true",
        Route::ok("{not json"),
    );
    let bad = ModelRef::parse("hf:acme/bad/x.gguf").expect("ref");
    assert!(matches!(hub.resolve(&bad), Err(DownloadError::Hub(_))));
}

#[test]
fn resolve_knows_catalog_ids_offline() {
    let hub = Downloader::with_endpoint("http://127.0.0.1:9").expect("client");
    let spec = hub
        .resolve(&ModelRef::Catalog("qwen3.5-0.8b".into()))
        .expect("catalog");
    assert_eq!(spec.repo, "ggml-org/Qwen3.5-0.8B-GGUF");
    let err = hub
        .resolve(&ModelRef::Catalog("nope".into()))
        .expect_err("unknown");
    assert!(err.to_string().contains("whip models list"));
}

#[test]
fn network_failures_are_http_errors() {
    // Port 9 (discard) on localhost: nothing listens, the connect fails fast.
    let hub = Downloader::with_endpoint("http://127.0.0.1:9").expect("client");
    let model = ModelRef::parse("hf:a/b/c.gguf").expect("ref");
    assert!(matches!(hub.resolve(&model), Err(DownloadError::Http(_))));
}

#[test]
fn the_default_endpoint_honours_hf_endpoint() {
    // Only reads the variable; other tests never set it.
    let hub = Downloader::new().expect("client");
    let expected = std::env::var(whip_models::ENDPOINT_ENV)
        .ok()
        .filter(|e| !e.trim().is_empty())
        .unwrap_or_else(|| whip_models::DEFAULT_ENDPOINT.into());
    assert_eq!(hub.endpoint(), expected.trim_end_matches('/'));
}

#[test]
fn download_errors_read_well() {
    let cases: Vec<(DownloadError, &str)> = vec![
        (
            DownloadError::Http("reset".into()),
            "download failed: reset",
        ),
        (
            DownloadError::MissingFile {
                repo: "a/b".into(),
                path: "c".into(),
            },
            "\"c\" is not in a/b",
        ),
        (
            DownloadError::Unverifiable("c".into()),
            "cannot be verified",
        ),
        (
            DownloadError::SizeMismatch {
                file: "f".into(),
                expected: 2,
                actual: 1,
            },
            "f: expected 2 bytes, got 1",
        ),
        (
            DownloadError::Io("/x".into(), std::io::Error::other("disk full")),
            "/x: disk full",
        ),
        (
            DownloadError::Store(whip_models::StoreError::NotInstalled("m".into())),
            "not downloaded",
        ),
        (
            DownloadError::Spec(whip_models::SpecError::Empty),
            "model name is empty",
        ),
    ];
    for (err, text) in cases {
        assert!(err.to_string().contains(text), "{err} lacks {text}");
    }
    assert!(DownloadError::from(whip_models::SpecError::Empty)
        .to_string()
        .contains("empty"));
}
