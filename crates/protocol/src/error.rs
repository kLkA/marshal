use crate::text::{clean, quote};
use crate::{Outcome, VERSION};
use std::fmt;

/// A browser profile with the extension.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    /// It stays the same until the extension is removed from the profile.
    pub id: String,
    /// The name from the options page of the extension, or the id.
    pub name: String,
    pub browser: String,
    /// This profile connected while another one with the same id was running.
    pub same_id: bool,
    /// Why this profile cannot be used. It is empty when it can.
    pub problem: String,
}

/// The part that has another version of the protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Extension,
    Host,
}

/// A step failed. The steps before it are done, the steps after it were not started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepError {
    /// The position of the failed step in the request.
    pub step: usize,
    /// The kind of the failed step.
    pub kind: String,
    /// The text of the browser. It is foreign text.
    pub message: String,
    /// What was done before.
    pub outcome: Outcome,
}

/// Every error of the library. The text is for people, the variant is for programs.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// No browser with the extension is running. The text can say more and can be empty.
    NotConnected(String),
    /// The answer did not come in time. The steps may still be running.
    TimedOut,
    /// A request is over the limit of native messaging. It was not sent.
    TooLarge,
    Step(StepError),
    /// A failed request with a code that has no variant of its own.
    Request {
        code: String,
        message: String,
    },
    /// This program and a part on the side of the browser speak different versions of the protocol.
    Version {
        part: Part,
        found: i64,
    },
    /// The name does not lead to exactly one running profile. It is empty when the caller made no choice.
    Profile {
        name: String,
        running: Vec<Profile>,
    },
    /// Two running profiles have one id, because a profile folder was copied. Nobody but the person knows which one is
    /// the original, so the one that connected later cannot be used.
    SameId(String),
    /// A step would change a protected group. No step of the request was sent.
    Protected {
        step: String,
        group: String,
    },
    /// The rules file does not exist.
    NoRulesFile(String),
    Other(String),
}

impl Error {
    /// Reports whether the other part is newer than this program.
    pub fn is_newer_version(&self) -> bool {
        matches!(self, Error::Version { found, .. } if *found > VERSION)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotConnected(more) => {
                let colon = if more.is_empty() { "" } else { ": " };
                write!(f, "no browser with the marshal extension is connected{colon}{more}")
            }
            Error::TimedOut => f.write_str("the extension did not answer in time, its steps may still be running"),
            Error::TooLarge => f.write_str("the request is larger than 1 MB, the browser does not accept it"),
            Error::Step(StepError { step, kind, message, outcome }) => {
                let (message, done) = (clean(message), outcome.done);
                write!(f, "step {step} ({kind}) failed: {message}; {done} steps were done before it")
            }
            Error::Request { message, .. } => f.write_str(&clean(message)),
            Error::Version { part, found } => {
                let part = match part {
                    Part::Extension => "extension",
                    Part::Host => "host",
                };
                let age = if self.is_newer_version() { "newer" } else { "older" };
                write!(f, "the marshal {part} in the browser is {age} than this program: ")?;
                write!(f, "it has protocol version {found}, the program needs {VERSION}")
            }
            Error::Profile { name, running } => {
                let one = |profile: &Profile| format!("{} (id {})", quote(&profile.name), clean(&profile.id));
                let names = running.iter().map(one).collect::<Vec<_>>().join(", ");
                if name.is_empty() {
                    return write!(f, "several browser profiles are connected, choose one: {names}");
                }
                write!(f, "{} is not the name or id of exactly one connected profile, ", quote(name))?;
                write!(f, "connected are: {names}")
            }
            Error::SameId(id) => {
                write!(f, "another running profile has the same id {}, one is a copy of the other", clean(id))
            }
            Error::Protected { step, group } => {
                let (step, group) = (quote(step), quote(group));
                write!(f, "the step {step} would touch the protected group {group}, nothing was changed")
            }
            Error::NoRulesFile(message) | Error::Other(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {}
