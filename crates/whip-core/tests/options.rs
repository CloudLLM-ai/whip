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

#[test]
fn options_accept_provider_model_and_models_dir() {
    let options = run(&[
        "--provider",
        "grok",
        "--model",
        "hf:ggml-org/Qwen3.5-0.8B-GGUF/Qwen3.5-0.8B-Q4_0.gguf",
        "--models-dir",
        "/tmp/m",
        "--yes",
    ]);
    assert_eq!(options.provider.as_deref(), Some("grok"));
    assert_eq!(
        options.model.as_deref(),
        Some("hf:ggml-org/Qwen3.5-0.8B-GGUF/Qwen3.5-0.8B-Q4_0.gguf")
    );
    assert_eq!(
        options.models_dir.as_deref(),
        Some(std::path::Path::new("/tmp/m"))
    );
    assert!(options.assume_yes);
    assert!(run(&["-y"]).assume_yes);
    assert_eq!(Options::default().provider, None);
    assert!(!Options::default().assume_yes);
}

#[test]
fn options_reject_empty_or_missing_provider_and_model() {
    assert_eq!(
        parse(["--provider"]),
        Err(OptionsError::MissingValue("--provider"))
    );
    assert_eq!(
        parse(["--model", " "]),
        Err(OptionsError::EmptyValue("--model"))
    );
    assert_eq!(
        parse(["--models-dir", ""]),
        Err(OptionsError::EmptyValue("--models-dir"))
    );
}

#[test]
fn options_parse_the_models_subcommand() {
    use std::path::Path;
    use whip_core::options::{ModelsAction, ModelsCommand};

    let models = |args: &[&str]| match parse(args) {
        Ok(Command::Models(cmd)) => cmd,
        other => panic!("expected Models, got {other:?}"),
    };
    assert_eq!(
        models(&["models", "list"]),
        ModelsCommand {
            action: ModelsAction::List,
            models_dir: None
        }
    );
    assert_eq!(models(&["models", "ls"]).action, ModelsAction::List);
    assert_eq!(models(&["models", "pull"]).action, ModelsAction::Pull(None));
    let pull = models(&["models", "pull", "qwen3.5-0.8b", "--models-dir", "/tmp/m"]);
    assert_eq!(pull.action, ModelsAction::Pull(Some("qwen3.5-0.8b".into())));
    assert_eq!(pull.models_dir.as_deref(), Some(Path::new("/tmp/m")));
    assert_eq!(
        models(&["models", "rm", "qwen3.5-0.8b"]).action,
        ModelsAction::Remove("qwen3.5-0.8b".into())
    );
    assert_eq!(
        models(&["models", "remove", "x"]).action,
        ModelsAction::Remove("x".into())
    );
    assert_eq!(parse(["models", "--help"]), Ok(Command::Help));
    assert_eq!(parse(["models", "pull", "-h"]), Ok(Command::Help));
}

#[test]
fn options_reject_bad_models_subcommands() {
    assert_eq!(
        parse(["models"]),
        Err(OptionsError::UnknownModelsAction(String::new()))
    );
    let err = parse(["models", "frob"]).expect_err("must fail");
    assert_eq!(err, OptionsError::UnknownModelsAction("frob".into()));
    assert!(err.to_string().contains("list, pull or rm"), "{err}");
    assert_eq!(
        parse(["models", "rm"]),
        Err(OptionsError::MissingValue("rm"))
    );
    assert_eq!(
        parse(["models", "list", "extra"]),
        Err(OptionsError::UnknownArgument("extra".into()))
    );
    assert_eq!(
        parse(["models", "pull", "a", "b"]),
        Err(OptionsError::UnknownArgument("b".into()))
    );
    assert_eq!(
        parse(["models", "pull", "--stdin"]),
        Err(OptionsError::UnknownArgument("--stdin".into()))
    );
    assert_eq!(
        parse(["models", "list", "--models-dir"]),
        Err(OptionsError::MissingValue("--models-dir"))
    );
}
