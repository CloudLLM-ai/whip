//! Command-line parsing: defaults, flags, typed errors.

use whip_core::options::{parse, Command, InputMode, Options, OptionsError, USAGE};

fn run(args: &[&str]) -> Options {
    match parse(args) {
        Ok(Command::Run(options)) => options,
        other => panic!("expected Run, got {other:?}"),
    }
}

#[test]
fn options_default_to_hotkey_mode_with_documented_sizes() {
    let options = run(&[]);
    assert_eq!(options, Options::default());
    assert_eq!(options.input, InputMode::HotKey);
    assert_eq!(
        (
            options.log_capacity,
            options.prompt_history,
            options.verbose
        ),
        (50, 10, false)
    );
}

#[test]
fn options_accept_every_flag() {
    let options = run(&["--stdin", "--capacity", "7", "--history", "3", "-v"]);
    assert_eq!(options.input, InputMode::Stdin);
    assert_eq!(
        (
            options.log_capacity,
            options.prompt_history,
            options.verbose
        ),
        (7, 3, true)
    );
    assert!(run(&["--verbose"]).verbose);
}

#[test]
fn options_help_wins_wherever_it_appears() {
    assert_eq!(parse(["--stdin", "--help"]), Ok(Command::Help));
    assert_eq!(parse(["-h"]), Ok(Command::Help));
    assert!(USAGE.contains("--stdin") && USAGE.contains("--capacity N"));
}

#[test]
fn options_reject_unknown_arguments() {
    let err = parse(["--frobnicate"]).expect_err("must fail");
    assert_eq!(err, OptionsError::UnknownArgument("--frobnicate".into()));
    assert_eq!(err.to_string(), r#"unknown argument "--frobnicate""#);
}

#[test]
fn options_reject_missing_and_non_positive_values() {
    assert_eq!(
        parse(["--history"]),
        Err(OptionsError::MissingValue("--history"))
    );
    assert_eq!(
        OptionsError::MissingValue("--history").to_string(),
        "--history expects a value"
    );
    for bad in ["0", "-3", "ten", ""] {
        let err = parse(["--capacity", bad]).expect_err("must fail");
        assert_eq!(
            err,
            OptionsError::InvalidNumber {
                flag: "--capacity",
                value: bad.into()
            }
        );
        assert!(err
            .to_string()
            .starts_with("--capacity expects a positive integer"));
    }
}

#[test]
fn options_parse_the_memory_flags() {
    let options = run(&["--memory-dir", "/data/whip", "--memories", "0"]);
    assert_eq!(
        options.memory_dir,
        Some(std::path::PathBuf::from("/data/whip"))
    );
    assert_eq!(options.prompt_memories, 0);
    assert!(options.memory);
    assert!(!run(&["--no-memory"]).memory);
    assert!(USAGE.contains("--memory-dir PATH") && USAGE.contains("/prefer"));
}

#[test]
fn options_reject_missing_or_blank_memory_dirs_and_bad_memory_counts() {
    assert_eq!(
        parse(["--memory-dir"]),
        Err(OptionsError::MissingValue("--memory-dir"))
    );
    let err = parse(["--memory-dir", "  "]).expect_err("blank path");
    assert_eq!(err, OptionsError::EmptyValue("--memory-dir"));
    assert_eq!(err.to_string(), "--memory-dir expects a non-empty value");
    let err = parse(["--memories", "-1"]).expect_err("negative count");
    assert_eq!(
        err.to_string(),
        r#"--memories expects a non-negative integer, got "-1""#
    );
}
