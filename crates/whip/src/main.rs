//! `whip`: the Whip helper binary.
//!
//! Parses the shared command line ([`whip_core::options`]) and hands off to
//! the platform module for the OS it was built for, with the memory store
//! from [`memory::open`]. Today every platform prints the prompt envelope
//! (focus history, recalled memories, the request) instead of calling a
//! model.

use std::process::ExitCode;

use whip_core::options::{self, Command, Options, USAGE};

mod memory;
mod platform;

fn main() -> ExitCode {
    match options::parse(std::env::args().skip(1)) {
        Ok(Command::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::Run(options)) => run(options),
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
