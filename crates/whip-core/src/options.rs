//! Command-line options shared by every platform helper.
//!
//! Parsing is hand-rolled (no dependency) and returns typed errors, so the
//! binary decides how to report them and the parser can be tested and fuzzed.

use std::fmt;

use crate::harness::DEFAULT_HISTORY_LIMIT;
use crate::FocusLog;

/// Usage text printed by `whip --help`.
///
/// # Examples
///
/// ```
/// assert!(whip_core::options::USAGE.starts_with("Usage: whip"));
/// ```
pub const USAGE: &str = "\
Usage: whip [--stdin] [--capacity N] [--history N] [--verbose]

  (default)     Option+Space opens a floating prompt (macOS). On Return, the
                prompt envelope (focus history + your text) is printed to stdout.
  --stdin       Read prompts line by line from stdin instead of the hotkey panel.
  --capacity N  Size of the rolling focus log (default 50).
  --history N   Focus events included in each prompt (default 10).
  --verbose     Log each focus change to stderr.
  --help        Show this help.";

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
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// Where prompts come from.
    pub input: InputMode,
    /// Size of the rolling focus log.
    pub log_capacity: usize,
    /// Focus events included in each prompt.
    pub prompt_history: usize,
    /// Log each focus change to stderr.
    pub verbose: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            input: InputMode::default(),
            log_capacity: FocusLog::DEFAULT_CAPACITY,
            prompt_history: DEFAULT_HISTORY_LIMIT,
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
    /// A flag's value is not a positive integer.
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
            Self::InvalidNumber { flag, value } => {
                write!(f, "{flag} expects a positive integer, got {value:?}")
            }
        }
    }
}

impl std::error::Error for OptionsError {}

/// Parses arguments, without the program name.
///
/// # Errors
///
/// Returns an [`OptionsError`] for unknown flags, missing values, or values
/// that are not positive integers.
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
/// # Ok::<(), whip_core::options::OptionsError>(())
/// ```
pub fn parse<I, S>(args: I) -> Result<Command, OptionsError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_ref() {
            "--help" | "-h" => return Ok(Command::Help),
            "--stdin" => options.input = InputMode::Stdin,
            "--verbose" | "-v" => options.verbose = true,
            "--capacity" => options.log_capacity = positive(&mut args, "--capacity")?,
            "--history" => options.prompt_history = positive(&mut args, "--history")?,
            other => return Err(OptionsError::UnknownArgument(other.to_owned())),
        }
    }
    Ok(Command::Run(options))
}

fn positive<S: AsRef<str>>(
    args: &mut impl Iterator<Item = S>,
    flag: &'static str,
) -> Result<usize, OptionsError> {
    let value = args.next().ok_or(OptionsError::MissingValue(flag))?;
    match value.as_ref().parse::<usize>() {
        Ok(n) if n > 0 => Ok(n),
        _ => Err(OptionsError::InvalidNumber {
            flag,
            value: value.as_ref().to_owned(),
        }),
    }
}
