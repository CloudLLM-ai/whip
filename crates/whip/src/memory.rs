//! Opens the memory store the command line asked for.
//!
//! Default: Whip's MentisDB chain in the per-user data directory (or
//! `--memory-dir`). `--no-memory`, or a build without the `mentisdb`
//! feature, gets an in-process store that forgets on exit.

use std::sync::Arc;

use whip_core::memory::{InMemory, Memory};
use whip_core::options::Options;

/// The store for this run.
pub fn open(options: &Options) -> Result<Arc<dyn Memory>, String> {
    if !options.memory {
        return Ok(Arc::new(InMemory::new()));
    }
    persistent(options)
}

#[cfg(feature = "mentisdb")]
fn persistent(options: &Options) -> Result<Arc<dyn Memory>, String> {
    use whip_memory::MentisMemory;

    let opened = match &options.memory_dir {
        Some(dir) => MentisMemory::open(dir),
        None => MentisMemory::open_default(),
    };
    let memory = opened.map_err(|err| format!("{err}; run with --no-memory to skip it"))?;
    if options.verbose {
        eprintln!(
            "[memory] mentisdb chain {:?} in {}",
            memory.chain_key(),
            memory.dir().display()
        );
    }
    Ok(Arc::new(memory))
}

#[cfg(not(feature = "mentisdb"))]
fn persistent(_options: &Options) -> Result<Arc<dyn Memory>, String> {
    eprintln!("whip: built without the mentisdb feature; memory lasts for this run only.");
    Ok(Arc::new(InMemory::new()))
}
