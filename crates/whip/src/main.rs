//! `whip`: the Whip helper binary.
//!
//! Parses the shared command line ([`whip_core::options`]) and hands off to
//! the platform module for the OS it was built for, with the memory store
//! from [`memory::open`] and the model provider from [`provider::open`]
//! (Whip's built-in local runtime by default; cloud providers and `echo` on
//! request). `whip models ...` manages downloaded local models.

use std::process::ExitCode;

use whip_core::options::{self, Command, Options, USAGE};

mod memory;
#[cfg(feature = "llm")]
mod models;
mod platform;
mod provider;

fn main() -> ExitCode {
    match options::parse(std::env::args().skip(1)) {
        Ok(Command::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::Run(options)) => run(options),
        Ok(Command::Models(command)) => models(&command),
        Err(err) => {
            eprintln!("whip: {err}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn run(options: Options) -> ExitCode {
    match platform::run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("whip: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(feature = "llm")]
fn models(command: &options::ModelsCommand) -> ExitCode {
    match models::run(command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("whip: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(feature = "llm"))]
fn models(_command: &options::ModelsCommand) -> ExitCode {
    eprintln!("whip: this build has no model support (built without the `llm` feature)");
    ExitCode::FAILURE
}
