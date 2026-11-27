//! End-to-end tests of the whip binary.

use std::process::Command;

fn whip() -> Command {
    Command::new(env!("CARGO_BIN_EXE_whip"))
}

/// Runs `whip --stdin --provider echo` with `args`, feeding `input`. Tests
/// always pass `--memory-dir` or `--no-memory` so they never touch the real
/// per-user chain, and use the echo provider so no model is needed.
#[cfg(not(target_os = "macos"))]
fn stdin_run(
    args: &[&str],
    memory_dir: Option<&std::path::Path>,
    input: &[u8],
) -> std::process::Output {
    use std::io::Write;
    use std::process::Stdio;

    let mut command = whip();
    command.args(["--stdin", "--provider", "echo"]).args(args);
    match memory_dir {
        Some(dir) => command.arg("--memory-dir").arg(dir),
        None => command.arg("--no-memory"),
    };
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run whip");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input)
        .expect("write stdin");
    child.wait_with_output().expect("wait")
}

#[test]
fn cli_help_prints_usage_and_succeeds() {
    let out = whip().arg("--help").output().expect("run whip");
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Usage: whip"));
}

#[test]
fn cli_rejects_unknown_arguments_with_exit_code_2() {
    let out = whip().arg("--nope").output().expect("run whip");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains(r#"unknown argument "--nope""#));
}

// macOS stdin mode starts the AppKit event loop, which CI runners without a
// window server may not allow; the envelope itself is covered by whip-core.
#[cfg(not(target_os = "macos"))]
#[test]
fn cli_stdin_mode_prints_one_envelope_per_line() {
    let out = stdin_run(&[], None, b"open notes\n\nplay <music>\n");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout.matches("\n---\n").count(), 2);
    assert!(stdout.contains("<focus_history count=\"0\""));
    assert!(stdout.contains("<user_request>\nplay &lt;music&gt;\n</user_request>"));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn cli_no_memory_still_remembers_within_the_run() {
    let out = stdin_run(&[], None, b"/prefer dark mode\nturn on dark mode\n");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.starts_with("Remembered preference: dark mode\n---\n"));
    assert!(stdout.contains("kind=preference |"));
}

#[cfg(all(feature = "mentisdb", not(target_os = "macos")))]
#[test]
fn cli_remembers_preferences_and_commands_across_runs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let first = stdin_run(
        &[],
        Some(dir.path()),
        b"/prefer open web links in Firefox\nopen my notes\n",
    );
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );

    let second = stdin_run(
        &[],
        Some(dir.path()),
        b"open this web link\nopen my notes again\n",
    );
    assert!(second.status.success());
    let stdout = String::from_utf8_lossy(&second.stdout);
    let records: Vec<&str> = stdout.split("\n---\n").collect();
    assert!(records[0].contains("kind=preference |"));
    assert!(records[0].contains("| open web links in Firefox\n"));
    assert!(records[1].contains("kind=command |"));
    assert!(records[1].contains("| open my notes → completed: echo replied with "));
}

#[cfg(all(feature = "mentisdb", not(target_os = "macos")))]
#[test]
fn cli_memories_zero_keeps_memory_out_of_the_prompt() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = b"/remember notes live in ~/notes\nopen notes\n";
    let out = stdin_run(&["--memories", "0"], Some(dir.path()), input);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("<memories count=\"0\""));
}

#[cfg(all(feature = "mentisdb", not(target_os = "macos")))]
#[test]
fn cli_reports_an_unusable_memory_dir() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("file");
    std::fs::write(&file, b"x").expect("write");
    let out = stdin_run(&[], Some(&file), b"x\n");
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("run with --no-memory"));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn cli_hotkey_mode_is_refused_until_the_native_helper_exists() {
    let out = whip().output().expect("run whip");
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("run with --stdin"));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn cli_rejects_an_unknown_provider() {
    let out = stdin_run(&["--provider", "nope"], None, b"hi\n");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("unknown provider"), "{err}");
}

#[cfg(all(not(target_os = "macos"), feature = "llm"))]
#[test]
fn cli_cloud_provider_without_a_key_explains_which_variable_to_set() {
    let out = whip()
        .args(["--stdin", "--no-memory", "--provider", "openrouter"])
        .env_remove("OPENROUTER_API_KEY")
        .stdin(std::process::Stdio::null())
        .output()
        .expect("run whip");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("OPENROUTER_API_KEY"), "{err}");
}

#[cfg(all(not(target_os = "macos"), feature = "local"))]
#[test]
fn cli_local_provider_without_a_model_and_no_terminal_says_how_to_get_one() {
    let models = tempfile::tempdir().expect("tempdir");
    let out = whip()
        .args([
            "--stdin",
            "--no-memory",
            "--model",
            "qwen3.5-0.8b",
            "--models-dir",
        ])
        .arg(models.path())
        .stdin(std::process::Stdio::null())
        .output()
        .expect("run whip");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("whip models pull qwen3.5-0.8b"), "{err}");
    assert!(err.contains("--yes"), "{err}");
}

#[cfg(feature = "llm")]
#[test]
fn cli_models_list_shows_the_catalog_and_the_default() {
    let models = tempfile::tempdir().expect("tempdir");
    let out = whip()
        .args(["models", "list", "--models-dir"])
        .arg(models.path())
        .output()
        .expect("run whip");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("qwen3.6-35b-a3b"), "{text}");
    assert!(text.contains("(default)"), "{text}");
    assert!(text.contains("qwen3.5-0.8b"), "{text}");
}

#[cfg(feature = "llm")]
#[test]
fn cli_models_rm_of_a_missing_model_fails_cleanly() {
    let models = tempfile::tempdir().expect("tempdir");
    let out = whip()
        .args(["models", "rm", "qwen3.5-0.8b", "--models-dir"])
        .arg(models.path())
        .output()
        .expect("run whip");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not downloaded"));
}

#[test]
fn cli_models_rejects_unknown_actions_with_exit_code_2() {
    let out = whip()
        .args(["models", "frobnicate"])
        .output()
        .expect("run whip");
    assert_eq!(out.status.code(), Some(2));
}
