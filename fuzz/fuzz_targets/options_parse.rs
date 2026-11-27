#![no_main]
//! Fuzzes command-line parsing: any argument list either parses into options
//! with positive sizes and a non-blank memory directory, a `models`
//! subcommand, or a typed error with a non-empty message.

use libfuzzer_sys::fuzz_target;
use whip_core::options::{parse, Command};

fuzz_target!(|args: Vec<String>| {
    match parse(args.iter().take(32)) {
        Ok(Command::Run(options)) => {
            assert!(options.log_capacity > 0);
            assert!(options.prompt_history > 0);
            if let Some(dir) = &options.memory_dir {
                assert!(!dir.as_os_str().to_string_lossy().trim().is_empty());
            }
            if !args.iter().take(32).any(|a| a == "--no-memory") {
                assert!(options.memory);
            }
        }
        Ok(Command::Models(command)) => {
            assert_eq!(args.first().map(String::as_str), Some("models"));
            if let Some(dir) = &command.models_dir {
                assert!(!dir.as_os_str().to_string_lossy().trim().is_empty());
            }
        }
        Ok(Command::Help) => assert!(args.iter().any(|a| a == "--help" || a == "-h")),
        Err(err) => assert!(!err.to_string().is_empty()),
    }
});
