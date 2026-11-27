//! Command-line options shared by every platform helper.
//!
//! Parsing is hand-rolled (no dependency) and returns typed errors, so the
//! binary decides how to report them and the parser can be tested and fuzzed.

use std::fmt;
use std::path::PathBuf;

use crate::harness::{DEFAULT_HISTORY_LIMIT, DEFAULT_MEMORY_LIMIT};
use crate::FocusLog;

/// Usage text printed by `whip --help`.
///
/// # Examples
///
/// ```
/// assert!(whip_core::options::USAGE.starts_with("Usage: whip"));
/// ```
pub const USAGE: &str = "\
Usage: whip [--stdin] [--provider NAME] [--model NAME] [--models-dir PATH] [--yes]
            [--capacity N] [--history N] [--memories N]
            [--memory-dir PATH | --no-memory] [--verbose]
       whip models list|pull [NAME]|rm NAME [--models-dir PATH]

  (default)          Option+Space opens a floating prompt (macOS). On Return, the
                     request goes to the model with the prompt envelope (focus
                     history + memories + your text); the reply is printed to stdout.
  --stdin            Read prompts line by line from stdin instead of the hotkey panel.
  --provider NAME    local (default: built-in runtime, no install), openai, claude,
                     gemini, grok, openrouter, or echo (print the envelope, no model).
                     Cloud providers read their key from the environment.
  --model NAME       Model for the provider. For local: a catalog id (`whip models
                     list`) or hf:OWNER/REPO/FILE.gguf[@REVISION].
  --models-dir PATH  Where downloaded models live (default: the OS data directory,
                     e.g. ~/.local/share/whip/models).
  --yes              Download a missing local model without asking.
  --capacity N       Size of the rolling focus log (default 50).
  --history N        Focus events included in each prompt (default 10).
  --memories N       Memories recalled into each prompt (default 5).
  --memory-dir PATH  Where the MentisDB memory chain lives (default: the OS data
                     directory, e.g. ~/.local/share/whip/memory).
  --no-memory        Remember nothing beyond this run (wins over --memory-dir).
  --verbose          Log each focus change to stderr.
  --help             Show this help.

  models list        Show the catalog, what is downloaded, and the default.
  models pull [NAME] Download a model (default: the default model); resumable.
  models rm NAME     Delete a downloaded model.

  Requests starting with /prefer or /remember are stored in memory instead of
  being sent to the model, e.g. `/prefer open links in Firefox`.";

/// Where prompts come from.
///
/// # Examples
///
/// ```
/// use whip_core::options::InputMode;
///
/// assert_eq!(InputMode::default(), InputMode::HotKey);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InputMode {
    /// A global hotkey opens a prompt panel.
    #[default]
    HotKey,
    /// Prompts are read line by line from stdin.
    Stdin,
}

/// Settings for one helper run.
///
/// # Examples
///
/// ```
/// use whip_core::options::Options;
///
/// let defaults = Options::default();
/// assert_eq!((defaults.log_capacity, defaults.prompt_history), (50, 10));
/// assert_eq!(defaults.prompt_memories, 5);
/// assert!(defaults.memory && defaults.memory_dir.is_none());
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// Where prompts come from.
    pub input: InputMode,
    /// Size of the rolling focus log.
    pub log_capacity: usize,
    /// Focus events included in each prompt.
    pub prompt_history: usize,
    /// Memories recalled into each prompt.
    pub prompt_memories: usize,
    /// Persist memory across runs (`false` with `--no-memory`).
    pub memory: bool,
    /// Overrides the memory directory ([`crate::paths::default_memory_dir`]).
    pub memory_dir: Option<PathBuf>,
    /// Model backend (`--provider`); `None` picks the build's default.
    pub provider: Option<String>,
    /// Model for the provider (`--model`); `None` picks the provider's default.
    pub model: Option<String>,
    /// Overrides the model cache ([`crate::paths::default_models_dir`]).
    pub models_dir: Option<PathBuf>,
    /// Download a missing local model without asking (`--yes`).
    pub assume_yes: bool,
    /// Log each focus change to stderr.
    pub verbose: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            input: InputMode::default(),
            log_capacity: FocusLog::DEFAULT_CAPACITY,
            prompt_history: DEFAULT_HISTORY_LIMIT,
            prompt_memories: DEFAULT_MEMORY_LIMIT,
            memory: true,
            memory_dir: None,
            provider: None,
            model: None,
            models_dir: None,
            assume_yes: false,
            verbose: false,
        }
    }
}

/// What the command line asked for.
///
/// # Examples
///
/// ```
/// use whip_core::options::{parse, Command};
///
/// assert!(matches!(parse(["--verbose"]), Ok(Command::Run(o)) if o.verbose));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Run the helper with these options.
    Run(Options),
    /// Print [`USAGE`] and exit successfully.
    Help,
    /// `whip models ...`: manage downloaded models.
    Models(ModelsCommand),
}

/// What `whip models` should do.
///
/// # Examples
///
/// ```
/// use whip_core::options::{parse, Command, ModelsAction};
///
/// let Command::Models(cmd) = parse(["models", "pull", "qwen3.5-0.8b"])? else { unreachable!() };
/// assert_eq!(cmd.action, ModelsAction::Pull(Some("qwen3.5-0.8b".into())));
/// # Ok::<(), whip_core::options::OptionsError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelsAction {
    /// `whip models list`.
    List,
    /// `whip models pull [NAME]`; `None` means the default model.
    Pull(Option<String>),
    /// `whip models rm NAME`.
    Remove(String),
}

/// A parsed `whip models` command line.
///
/// # Examples
///
/// ```
/// use whip_core::options::{parse, Command, ModelsAction};
///
/// let Command::Models(cmd) = parse(["models", "list", "--models-dir", "/tmp/m"])? else { unreachable!() };
/// assert_eq!(cmd.action, ModelsAction::List);
/// assert_eq!(cmd.models_dir.as_deref(), Some(std::path::Path::new("/tmp/m")));
/// # Ok::<(), whip_core::options::OptionsError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelsCommand {
    /// The subcommand.
    pub action: ModelsAction,
    /// Overrides the model cache directory.
    pub models_dir: Option<PathBuf>,
}

/// Why the command line was rejected.
///
/// # Examples
///
/// ```
/// use whip_core::options::{parse, OptionsError};
///
/// assert_eq!(parse(["--capacity"]), Err(OptionsError::MissingValue("--capacity")));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionsError {
    /// An argument that is not a known flag.
    UnknownArgument(String),
    /// A flag that needs a value was last on the line.
    MissingValue(&'static str),
    /// A flag's value is empty or blank.
    EmptyValue(&'static str),
    /// `whip models` without a known subcommand (`list`, `pull`, `rm`).
    UnknownModelsAction(String),
    /// A flag's value is not a positive integer (or, for `--memories`, a
    /// non-negative one).
    InvalidNumber {
        /// The flag, e.g. `--capacity`.
        flag: &'static str,
        /// The rejected value.
        value: String,
    },
}

impl fmt::Display for OptionsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownArgument(arg) => write!(f, "unknown argument {arg:?}"),
            Self::MissingValue(flag) => write!(f, "{flag} expects a value"),
            Self::EmptyValue(flag) => write!(f, "{flag} expects a non-empty value"),
            Self::UnknownModelsAction(action) if action.is_empty() => {
                f.write_str("models expects list, pull or rm")
            }
            Self::UnknownModelsAction(action) => {
                write!(f, "models expects list, pull or rm, got {action:?}")
            }
            Self::InvalidNumber { flag, value } => {
                let kind = if *flag == "--memories" {
                    "non-negative"
                } else {
                    "positive"
                };
                write!(f, "{flag} expects a {kind} integer, got {value:?}")
            }
        }
    }
}

impl std::error::Error for OptionsError {}

/// Parses arguments, without the program name.
///
/// # Errors
///
/// Returns an [`OptionsError`] for unknown flags, missing or blank values,
/// or counts that are not positive integers. `--memories` also accepts 0.
///
/// # Examples
///
/// ```
/// use whip_core::options::{parse, Command, InputMode};
///
/// let Command::Run(options) = parse(["--stdin", "--history", "3"])? else { unreachable!() };
/// assert_eq!(options.input, InputMode::Stdin);
/// assert_eq!(options.prompt_history, 3);
/// assert_eq!(parse(["--help"])?, Command::Help);
/// assert!(parse(["--capacity", "0"]).is_err());
///
/// let Command::Run(options) = parse(["--memory-dir", "/tmp/whip", "--memories", "0"])? else { unreachable!() };
/// assert_eq!(options.memory_dir.as_deref(), Some(std::path::Path::new("/tmp/whip")));
/// assert_eq!(options.prompt_memories, 0);
/// let Command::Run(options) = parse(["--no-memory"])? else { unreachable!() };
/// assert!(!options.memory);
/// # Ok::<(), whip_core::options::OptionsError>(())
/// ```
pub fn parse<I, S>(args: I) -> Result<Command, OptionsError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut options = Options::default();
    let mut args = args.into_iter().peekable();
    if args.peek().is_some_and(|first| first.as_ref() == "models") {
        args.next();
        return parse_models(args);
    }
    while let Some(arg) = args.next() {
        match arg.as_ref() {
            "--help" | "-h" => return Ok(Command::Help),
            "--stdin" => options.input = InputMode::Stdin,
            "--verbose" | "-v" => options.verbose = true,
            "--capacity" => options.log_capacity = positive(&mut args, "--capacity")?,
            "--history" => options.prompt_history = positive(&mut args, "--history")?,
            "--memories" => options.prompt_memories = count(&mut args, "--memories")?,
            "--no-memory" => options.memory = false,
            "--memory-dir" => options.memory_dir = Some(text(&mut args, "--memory-dir")?.into()),
            "--models-dir" => options.models_dir = Some(text(&mut args, "--models-dir")?.into()),
            "--provider" => options.provider = Some(text(&mut args, "--provider")?),
            "--model" => options.model = Some(text(&mut args, "--model")?),
            "--yes" | "-y" => options.assume_yes = true,
            other => return Err(OptionsError::UnknownArgument(other.to_owned())),
        }
    }
    Ok(Command::Run(options))
}

fn parse_models<S: AsRef<str>>(mut args: impl Iterator<Item = S>) -> Result<Command, OptionsError> {
    let action = args
        .next()
        .map(|a| a.as_ref().to_owned())
        .unwrap_or_default();
    if matches!(action.as_str(), "--help" | "-h") {
        return Ok(Command::Help);
    }
    let takes_name = !matches!(action.as_str(), "list" | "ls");
    let mut name = None;
    let mut models_dir = None;
    while let Some(arg) = args.next() {
        match arg.as_ref() {
            "--models-dir" => models_dir = Some(text(&mut args, "--models-dir")?.into()),
            "--help" | "-h" => return Ok(Command::Help),
            flag if flag.starts_with('-') => {
                return Err(OptionsError::UnknownArgument(flag.to_owned()))
            }
            value if name.is_none() && takes_name => name = Some(value.to_owned()),
            other => return Err(OptionsError::UnknownArgument(other.to_owned())),
        }
    }
    let action = match action.as_str() {
        "list" | "ls" => ModelsAction::List,
        "pull" => ModelsAction::Pull(name),
        "rm" | "remove" => ModelsAction::Remove(name.ok_or(OptionsError::MissingValue("rm"))?),
        _ => return Err(OptionsError::UnknownModelsAction(action)),
    };
    Ok(Command::Models(ModelsCommand { action, models_dir }))
}

fn text<S: AsRef<str>>(
    args: &mut impl Iterator<Item = S>,
    flag: &'static str,
) -> Result<String, OptionsError> {
    let value = args.next().ok_or(OptionsError::MissingValue(flag))?;
    if value.as_ref().trim().is_empty() {
        return Err(OptionsError::EmptyValue(flag));
    }
    Ok(value.as_ref().to_owned())
}

fn positive<S: AsRef<str>>(
    args: &mut impl Iterator<Item = S>,
    flag: &'static str,
) -> Result<usize, OptionsError> {
    number(args, flag, 1)
}

fn count<S: AsRef<str>>(
    args: &mut impl Iterator<Item = S>,
    flag: &'static str,
) -> Result<usize, OptionsError> {
    number(args, flag, 0)
}

fn number<S: AsRef<str>>(
    args: &mut impl Iterator<Item = S>,
    flag: &'static str,
    min: usize,
) -> Result<usize, OptionsError> {
    let value = args.next().ok_or(OptionsError::MissingValue(flag))?;
    match value.as_ref().parse::<usize>() {
        Ok(n) if n >= min => Ok(n),
        _ => Err(OptionsError::InvalidNumber {
            flag,
            value: value.as_ref().to_owned(),
        }),
    }
}
