//! `whip models list|pull|rm`, and making sure the local model is on disk
//! before the first request.

use std::io::{self, IsTerminal, Write};
use std::path::Path;

use whip_core::options::{ModelsAction, ModelsCommand};
use whip_models::{
    catalog, format_bytes, Downloader, ModelRef, ModelSpec, ModelStore, Progress, DEFAULT_MODEL,
};

/// Runs a `whip models` subcommand.
pub fn run(command: &ModelsCommand) -> Result<(), String> {
    let store = store(command.models_dir.as_deref())?;
    match &command.action {
        ModelsAction::List => list(&store),
        ModelsAction::Pull(name) => {
            let spec = resolve(name.as_deref())?;
            pull(&spec, &store)
        }
        ModelsAction::Remove(name) => {
            let spec = installed_or_catalog(&store, name)?;
            let dir = store.remove(&spec).map_err(|e| e.to_string())?;
            println!("removed {} ({})", spec.id, dir.display());
            Ok(())
        }
    }
}

/// The model cache, from `--models-dir` or the OS data directory.
pub fn store(dir: Option<&Path>) -> Result<ModelStore, String> {
    match dir {
        Some(dir) => Ok(ModelStore::new(dir)),
        None => ModelStore::open_default()
            .ok_or_else(|| "no home directory for the model cache; pass --models-dir".to_owned()),
    }
}

/// A catalog id or `hf:` reference (default: [`DEFAULT_MODEL`]) as a spec;
/// `hf:` references ask the Hub for sizes and checksums.
pub fn resolve(name: Option<&str>) -> Result<ModelSpec, String> {
    let reference = ModelRef::parse(name.unwrap_or(DEFAULT_MODEL)).map_err(|e| e.to_string())?;
    let downloader = Downloader::new().map_err(|e| e.to_string())?;
    downloader.resolve(&reference).map_err(|e| e.to_string())
}

fn installed_or_catalog(store: &ModelStore, name: &str) -> Result<ModelSpec, String> {
    let installed = store.list().map_err(|e| e.to_string())?;
    if let Some(found) = installed.into_iter().find(|m| m.spec.id == name) {
        return Ok(found.spec);
    }
    resolve(Some(name))
}

fn list(store: &ModelStore) -> Result<(), String> {
    let installed = store.list().map_err(|e| e.to_string())?;
    println!("Models in {}", store.root().display());
    println!();
    for spec in catalog::all() {
        let mark = if store.is_installed(&spec) { "*" } else { " " };
        let default = if spec.id == DEFAULT_MODEL {
            " (default)"
        } else {
            ""
        };
        println!(
            "{mark} {:<20} {:>10}  {}{default}",
            spec.id,
            format_bytes(spec.total_size()),
            spec.summary
        );
    }
    for model in installed
        .iter()
        .filter(|m| catalog::find(&m.spec.id).is_none())
    {
        println!(
            "* {:<20} {:>10}  {}",
            model.spec.id,
            format_bytes(model.spec.total_size()),
            model.spec.repo
        );
    }
    println!();
    println!("* = downloaded. `whip models pull NAME` downloads, `whip models rm NAME` deletes.");
    Ok(())
}

/// Downloads `spec` into `store` with a progress line on stderr.
pub fn pull(spec: &ModelSpec, store: &ModelStore) -> Result<(), String> {
    let downloader = Downloader::new().map_err(|e| e.to_string())?;
    eprintln!(
        "whip: downloading {} ({}) from {}/{} into {}",
        spec.id,
        format_bytes(spec.total_size()),
        downloader.endpoint(),
        spec.repo,
        store.model_dir(spec).display()
    );
    let tty = io::stderr().is_terminal();
    let mut last_file = usize::MAX;
    let mut report = |p: &Progress| {
        if p.file_index != last_file {
            if last_file != usize::MAX && tty {
                eprintln!();
            }
            last_file = p.file_index;
            if p.resumed_from > 0 {
                eprintln!(
                    "whip: resuming {} at {}",
                    p.file,
                    format_bytes(p.resumed_from)
                );
            }
        }
        if tty {
            eprint!("\r\x1b[2K{p}");
            let _ = io::stderr().flush();
        } else if p.done == p.total {
            eprintln!("{p}");
        }
    };
    let result = downloader.pull(spec, store, &mut report);
    if tty {
        eprintln!();
    }
    let path = result.map_err(|e| e.to_string())?;
    eprintln!("whip: {} verified (sha256) at {}", spec.id, path.display());
    Ok(())
}

/// Makes sure `spec` is downloaded, asking first when a terminal is
/// attached (or downloading straight away with `--yes`).
#[cfg(feature = "local")]
pub fn ensure(spec: &ModelSpec, store: &ModelStore, assume_yes: bool) -> Result<(), String> {
    if store.is_installed(spec) {
        return Ok(());
    }
    let what = format!(
        "{} ({}, https://huggingface.co/{})",
        spec.id,
        format_bytes(spec.total_size()),
        spec.repo
    );
    if !assume_yes {
        use std::io::BufRead;

        let stdin = io::stdin();
        if !stdin.is_terminal() {
            return Err(format!(
                "model {what} is not downloaded; run `whip models pull {}` or pass --yes",
                spec.id
            ));
        }
        eprint!("whip: the local model {what} is not downloaded yet. Download it now? [Y/n] ");
        let _ = io::stderr().flush();
        let mut answer = String::new();
        stdin
            .lock()
            .read_line(&mut answer)
            .map_err(|e| e.to_string())?;
        let answer = answer.trim().to_ascii_lowercase();
        if !(answer.is_empty() || answer == "y" || answer == "yes") {
            return Err(format!(
                "no model to run; `whip models pull {}` downloads it, or pick another with --model / --provider",
                spec.id
            ));
        }
    }
    pull(spec, store)
}
