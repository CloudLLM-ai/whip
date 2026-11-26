//! End-to-end tests of the whip binary.

use std::process::Command;

fn whip() -> Command {
    Command::new(env!("CARGO_BIN_EXE_whip"))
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
    use std::io::Write;
    use std::process::Stdio;

    let mut child = whip()
        .arg("--stdin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run whip");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"open notes\n\nplay <music>\n")
        .expect("write stdin");
    let out = child.wait_with_output().expect("wait");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout.matches("\n---\n").count(), 2);
    assert!(stdout.contains("<focus_history count=\"0\""));
    assert!(stdout.contains("<user_request>\nplay &lt;music&gt;\n</user_request>"));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn cli_hotkey_mode_is_refused_until_the_native_helper_exists() {
    let out = whip().output().expect("run whip");
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("run with --stdin"));
}
