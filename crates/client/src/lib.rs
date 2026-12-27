//! Reads and changes the tabs of a Chrome browser that runs the marshal extension.
//!
//! [`Client::connect`] finds the browser profile, [`Browser::state`] reads its tabs, and [`Browser::apply`] executes steps. The
//! crate `marshal-rules` has the planner of `marshal sync` and the guard of the protected groups.
//!
//! ```no_run
//! use marshal_client::{Browser, Client, Error, Sockets};
//! use std::time::{Duration, Instant};
//!
//! fn main() -> Result<(), Error> {
//!     let deadline = Instant::now() + Duration::from_secs(30);
//!     let sockets = Sockets::of_this_user()?;
//!     let browser = Client::connect(&sockets, "", deadline)?;
//!     for tab in browser.state(deadline)?.tabs {
//!         println!("{}", tab.id);
//!     }
//!     Ok(())
//! }
//! ```

pub use marshal_protocol::{
    apply_args, code, group_of_step, json, kind, op, text, Browser, Error, Group, Hello, OpenedTab, Outcome, Part,
    Profile, Request, Response, Sockets, State, Step, StepError, Tab, Transport, MAX_REQUEST, NO_GROUP, VERSION,
};
use marshal_protocol::{json::Value, SOCKET_SUFFIX};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::thread;
use std::time::{Duration, Instant};

const HELLO_TIMEOUT: Duration = Duration::from_secs(5);

/// A profile that answered, or that should have answered.
struct Candidate {
    profile: Profile,
    address: String,
    error: Option<Error>,
}

/// Lists the running profiles.
pub fn profiles(transport: &dyn Transport, deadline: Instant) -> Result<Vec<Profile>, Error> {
    Ok(discover(transport, deadline)?.into_iter().map(|candidate| candidate.profile).collect())
}

/// Asks every address for its profile. An address that nobody serves is left out, every other error stays with its
/// profile: a silent profile must not make another one look like the only one.
fn discover(transport: &dyn Transport, deadline: Instant) -> Result<Vec<Candidate>, Error> {
    let addresses = transport.addresses()?;
    let deadline = deadline.min(Instant::now() + HELLO_TIMEOUT);
    let mut found: Vec<Candidate> = thread::scope(|scope| {
        let greetings: Vec<_> =
            addresses.into_iter().map(|address| scope.spawn(move || greet(transport, address, deadline))).collect();
        greetings.into_iter().filter_map(|greeting| greeting.join().ok()).collect()
    });
    found.retain(|candidate| !matches!(candidate.error, Some(Error::NotConnected(_))));
    found.sort_by(|a, b| (&a.profile.name, &a.profile.id).cmp(&(&b.profile.name, &b.profile.id)));
    Ok(found)
}

fn greet(transport: &dyn Transport, address: String, deadline: Instant) -> Candidate {
    let file = address.rsplit('/').next().unwrap_or_default();
    let id = file.strip_suffix(SOCKET_SUFFIX).unwrap_or(file).to_string();
    let mut profile = Profile { name: id.clone(), id, ..Default::default() };
    let hello = call(transport, &address, op::HELLO, None, deadline)
        .and_then(|value| Hello::from_json(&value).map_err(|error| Error::Other(error.to_string())));
    let error = match hello {
        Ok(hello) => {
            if !hello.instance.is_empty() {
                (profile.id, profile.name) = (hello.instance.clone(), hello.instance);
            }
            if !hello.name.is_empty() {
                profile.name = hello.name;
            }
            (profile.browser, profile.same_id) = (hello.browser, hello.same_id);
            if hello.host_protocol != VERSION {
                Some(Error::Version { part: Part::Host, found: hello.host_protocol })
            } else if hello.protocol != VERSION {
                Some(Error::Version { part: Part::Extension, found: hello.protocol })
            } else {
                hello.same_id.then(|| Error::SameId(profile.id.clone()))
            }
        }
        Err(error) => Some(error),
    };
    profile.problem = error.as_ref().map(Error::to_string).unwrap_or_default();
    Candidate { profile, address, error }
}

/// Talks to one browser profile.
pub struct Client<'a> {
    transport: &'a dyn Transport,
    address: String,
    profile: Profile,
}

impl<'a> Client<'a> {
    /// Finds the profile with this name or id. The name can be empty when only one profile is running; with several, the
    /// error is [`Error::Profile`] and lists them.
    pub fn connect(transport: &'a dyn Transport, name: &str, deadline: Instant) -> Result<Self, Error> {
        let mut running = discover(transport, deadline)?;
        if running.is_empty() {
            return Err(Error::NotConnected(String::new()));
        }
        let fits =
            |candidate: &Candidate| name.is_empty() || candidate.profile.name == name || candidate.profile.id == name;
        let chosen: Vec<usize> = (0..running.len()).filter(|at| fits(&running[*at])).collect();
        let [chosen] = chosen[..] else {
            let running = running.into_iter().map(|candidate| candidate.profile).collect();
            return Err(Error::Profile { name: name.into(), running });
        };
        let Candidate { profile, address, error } = running.swap_remove(chosen);
        match error {
            Some(error) => Err(error),
            None => Ok(Client { transport, address, profile }),
        }
    }

    /// Returns the profile of this client.
    pub fn profile(&self) -> &Profile {
        &self.profile
    }
}

impl Browser for Client<'_> {
    fn state(&self, deadline: Instant) -> Result<State, Error> {
        let value = call(self.transport, &self.address, op::STATE, None, deadline)?;
        State::from_json(&value).map_err(|error| Error::Other(error.to_string()))
    }

    fn apply(&self, steps: &[Step], deadline: Instant) -> Result<Outcome, Error> {
        match call(self.transport, &self.address, op::APPLY, Some(apply_args(steps)), deadline) {
            Ok(value) => Outcome::from_json(&value).map_err(|error| Error::Other(error.to_string())),
            Err(Error::Step(mut failed)) => {
                if let Some(step) = steps.get(failed.step) {
                    failed.kind = step.kind.clone();
                }
                Err(Error::Step(failed))
            }
            Err(error) => Err(error),
        }
    }
}

fn call(
    transport: &dyn Transport,
    address: &str,
    op: &str,
    args: Option<String>,
    deadline: Instant,
) -> Result<Value, Error> {
    let request = Request { id: new_request_id(), op: op.into(), args };
    let response = transport.call(address, &request, deadline)?;
    if !response.ok {
        return Err(failure_of(response));
    }
    response.value().map_err(|error| Error::Other(error.to_string()))
}

fn failure_of(response: Response) -> Error {
    match response.code.as_str() {
        code::TIMED_OUT => Error::TimedOut,
        code::TOO_LARGE => Error::TooLarge,
        code::STEP_FAILED => match response.value().and_then(|value| Outcome::from_json(&value)) {
            Ok(outcome) => Error::Step(StepError {
                step: usize::try_from(outcome.done).unwrap_or(0),
                kind: String::new(),
                message: response.error,
                outcome,
            }),
            Err(error) => {
                let message = text::clean(&response.error);
                Error::Other(format!("{message} (the answer does not say what was done: {error})"))
            }
        },
        _ => Error::Request { code: response.code, message: response.error },
    }
}

/// The id only has to differ from the ones of other requests. It is no secret.
fn new_request_id() -> String {
    format!("{:016x}", RandomState::new().build_hasher().finish())
}
