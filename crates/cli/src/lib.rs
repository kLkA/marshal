//! The marshal commands, their help and the exit codes.

mod change;
pub mod completion;
mod flags;
mod help;
mod read;
mod setup;
mod version;

pub use help::{command_names, forms};
pub use version::Build;

use flags::{Flags, ParseError, HELP_WORDS};
use help::Command;
use marshal_client::{Error, Transport};
use marshal_protocol::text::{clean_lines, quote};
use marshal_setup::Paths;
use std::time::{Duration, Instant};

/// The exit codes.
pub mod exit {
    pub const OK: i32 = 0;
    pub const FAILED: i32 = 1;
    /// The command line is wrong.
    pub const USAGE: i32 = 2;
    pub const PROTECTED: i32 = 3;
    pub const PROFILE: i32 = 4;
    pub const NOT_CONNECTED: i32 = 5;
}

/// The longest time of one command.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// The command line with everything it needs from outside.
pub struct App<'a> {
    pub transport: &'a dyn Transport,
    pub paths: Paths,
    /// For the commands version and doctor.
    pub build: Build,
    pub rules_path: String,
}

/// What a command prints, the standard output first, and its exit code.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Why a command did not succeed.
enum Failure {
    /// The person asks for the help of the command.
    Help,
    /// A mistake in the command line; the usage of the command is printed after it.
    Usage(String),
    /// The doctor found a problem. Its report has the text.
    Unhealthy,
    Failed(Error),
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Failure::Failed(error)
    }
}

impl From<ParseError> for Failure {
    fn from(error: ParseError) -> Self {
        match error {
            ParseError::Help => Failure::Help,
            ParseError::Usage(message) => Failure::Usage(message),
        }
    }
}

fn usage<T>(message: impl Into<String>) -> Result<T, Failure> {
    Err(Failure::Usage(message.into()))
}

fn failed<T>(message: impl Into<String>) -> Result<T, Failure> {
    Err(Failure::Failed(Error::Other(message.into())))
}

/// One call of a command.
struct Call<'a> {
    app: &'a App<'a>,
    flags: Flags,
    deadline: Instant,
    /// The standard output.
    out: String,
}

impl App<'_> {
    /// Executes one command.
    pub fn run(&self, args: &[String]) -> Answer {
        let print_help = |code| {
            let text = help::overview(&self.rules_path);
            let (stdout, stderr) = if code == exit::OK { (text, String::new()) } else { (String::new(), text) };
            Answer { code, stdout, stderr }
        };
        let Some((mut name, mut rest)) = args.split_first().map(|(name, rest)| (name.as_str(), rest)) else {
            return print_help(exit::USAGE);
        };
        let help = ["--help".to_string()];
        if name == "help" || HELP_WORDS.contains(&name) {
            match rest.first() {
                Some(command) if !command.starts_with('-') => (name, rest) = (command, &help),
                _ => return print_help(exit::OK),
            }
        }
        if name == "--version" || name == "-version" {
            name = "version";
        }
        match help::COMMANDS.iter().find(|command| command.name == name) {
            Some(command) => self.run_command(command, rest),
            None => Answer {
                code: exit::USAGE,
                stderr: format!("unknown command {}, run \"marshal --help\" for the list\n", quote(name)),
                ..Default::default()
            },
        }
    }

    fn run_command(&self, command: &Command, args: &[String]) -> Answer {
        let flags = command.flags(self);
        let mut call = Call { app: self, flags, deadline: Instant::now() + TIMEOUT, out: String::new() };
        let parsed = call.flags.parse(args, command.least, command.most);
        let result = parsed.map_err(Failure::from).and_then(|()| (command.run)(&mut call));
        let mut answer = Answer { stdout: call.out, ..Default::default() };
        match result {
            Ok(()) => {}
            Err(Failure::Help) => answer.stdout = help::of_command(command, &call.flags),
            Err(Failure::Unhealthy) => answer.code = exit::FAILED,
            Err(Failure::Usage(message)) => {
                answer.code = exit::USAGE;
                answer.stderr = clean_lines(&message) + "\n";
                for form in command.forms {
                    answer.stderr += &format!("usage: marshal {form}\n");
                }
            }
            Err(Failure::Failed(error)) => {
                let (code, next) = next_step(&error, call.flags.has(change::FORCE));
                answer.code = code;
                answer.stderr = clean_lines(&error.to_string()) + "\n";
                if !next.is_empty() {
                    answer.stderr += &format!("{next}\n");
                }
            }
        }
        answer
    }
}

/// Returns the exit code of an error, and what the person can do.
fn next_step(error: &Error, has_force: bool) -> (i32, String) {
    match error {
        Error::NotConnected(_) => (
            exit::NOT_CONNECTED,
            "start the browser and wait up to 30 seconds; \"marshal doctor\" shows what is missing".into(),
        ),
        Error::Protected { .. } if has_force => {
            (exit::PROTECTED, "the group belongs to a person or to another program; use --force to do it anyway".into())
        }
        Error::Protected { .. } => (exit::PROTECTED, String::new()),
        Error::Profile { running, .. } if !running.iter().any(|profile| profile.same_id) => {
            (exit::PROFILE, "use --profile <name>; the name is set in the options of the extension".into())
        }
        Error::SameId(_) | Error::Profile { .. } => {
            let step = marshal_setup::NEW_ID_STEP;
            (exit::PROFILE, format!("two running profiles have one id, because one is a copy of the other: {step}"))
        }
        Error::Version { .. } if error.is_newer_version() => {
            (exit::FAILED, "update this program; \"marshal doctor\" shows which program the browser uses".into())
        }
        Error::Version { .. } => (
            exit::FAILED,
            "run \"marshal install\", then click the reload button of marshal in chrome://extensions".into(),
        ),
        _ => (exit::FAILED, String::new()),
    }
}
