//! A fake browser for the tests: a model of the tab strips behind the operations of the extension.

mod layout;
mod random;

pub use layout::{cases, layout_of, Case};
pub use random::Random;

use marshal_protocol::json::{self, Value};
use marshal_protocol::{
    code, kind, op, Error, Hello, OpenedTab, Outcome, Request, Response, State, Step, Tab, Transport, NO_GROUP, VERSION,
};
use marshal_rules::strip::Strip;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Makes an open step fail.
pub const REFUSED_URL: &str = "https://refused.example.com/";

/// Enough time for every test.
pub fn soon() -> Instant {
    Instant::now() + Duration::from_secs(20)
}

/// Returns a file of the repository.
pub fn repository(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)
}

/// Reads a file of the repository.
pub fn read_repository(path: &str) -> String {
    fs::read_to_string(repository(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// Makes the state of a window from ids and URLs.
pub fn tabs_of(window_id: i64, tabs: &[(i64, i64, &str)]) -> Vec<Tab> {
    let tab = |(index, (id, group_id, url)): (usize, &(i64, i64, &str))| Tab {
        id: *id,
        window_id,
        index: index as i64,
        group_id: *group_id,
        url: url.to_string(),
        ..Default::default()
    };
    tabs.iter().enumerate().map(tab).collect()
}

/// A folder that goes with the test. Its path is short, because the path of a unix socket is limited to about 100 bytes.
pub struct TempDir(PathBuf);

impl TempDir {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        static NUMBER: AtomicUsize = AtomicUsize::new(0);
        let number = NUMBER.fetch_add(1, Ordering::SeqCst);
        let path = PathBuf::from(format!("/tmp/marshal-{}-{number}", std::process::id()));
        fs::create_dir(&path).unwrap();
        // On macOS /tmp is a link.
        TempDir(path.canonicalize().unwrap())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Writes a file and the folders before it.
    pub fn write(&self, name: &str, content: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        // A browser can write for a moment after it was stopped.
        for _ in 0..20 {
            if fs::remove_dir_all(&self.0).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// A browser profile with an extension that answers.
pub struct FakeBrowser {
    inside: Mutex<Inside>,
}

struct Inside {
    hello: Hello,
    model: Strip,
    ops: Vec<String>,
    applied: Vec<Vec<Step>>,
}

impl FakeBrowser {
    /// Makes a profile with the current protocol version.
    pub fn new(id: &str, state: &State) -> Self {
        let mut model = Strip::new(state);
        (model.next_tab, model.next_group, model.next_window) = (1000, 2000, 3000);
        let hello = Hello {
            protocol: VERSION,
            host_protocol: VERSION,
            instance: id.into(),
            browser: "Google Chrome".into(),
            ..Default::default()
        };
        FakeBrowser { inside: Mutex::new(Inside { hello, model, ops: Vec::new(), applied: Vec::new() }) }
    }

    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap()
    }

    /// Changes the answer to `hello`.
    pub fn change_hello(&self, change: impl FnOnce(&mut Hello)) {
        change(&mut self.inside().hello);
    }

    /// Returns the profile with this name.
    pub fn named(self, name: &str) -> Self {
        self.change_hello(|hello| hello.name = name.into());
        self
    }

    pub fn state(&self) -> State {
        self.inside().model.state()
    }

    /// Lists the operations that arrived.
    pub fn ops(&self) -> Vec<String> {
        self.inside().ops.clone()
    }

    /// Lists the steps of each apply request.
    pub fn applied(&self) -> Vec<Vec<Step>> {
        self.inside().applied.clone()
    }

    /// Does what the extension does with a request.
    pub fn answer(&self, request: &Request) -> Response {
        let mut inside = self.inside();
        inside.ops.push(request.op.clone());
        match request.op.as_str() {
            op::HELLO => Response::success(&request.id, &inside.hello.to_json()),
            op::STATE => Response::success(&request.id, &inside.model.state().to_json()),
            op::APPLY => {
                let args = json::parse(request.args.as_deref().unwrap_or("null")).unwrap_or(Value::Null);
                let steps = args.list("steps", Step::from_json).unwrap();
                match inside.apply(&steps) {
                    (outcome, None) => Response::success(&request.id, &outcome.to_json()),
                    (outcome, Some(message)) => {
                        let failure = Response::failure(&request.id, code::STEP_FAILED, message);
                        Response { result: Some(outcome.to_json().to_message()), ..failure }
                    }
                }
            }
            other => Response::failure(&request.id, code::UNKNOWN_OP, format!("unknown op: {other}")),
        }
    }
}

impl Inside {
    fn apply(&mut self, steps: &[Step]) -> (Outcome, Option<String>) {
        self.applied.push(steps.to_vec());
        self.model.new_request();
        let mut outcome = Outcome::default();
        for (position, step) in steps.iter().enumerate() {
            if let Some(id) = step.tab_ids.iter().find(|id| self.model.tab(**id).is_none()) {
                return (outcome, Some(format!("No tab with id: {id}.")));
            }
            if step.group_id != NO_GROUP && !self.model.has_group(step.group_id) {
                return (outcome, Some(format!("no group with id: {}", step.group_id)));
            }
            if step.url == REFUSED_URL {
                return (outcome, Some("the browser refused the address".into()));
            }
            if step.kind == kind::OPEN {
                outcome.opened.push(OpenedTab { step: position as i64, tab_id: self.model.next_tab });
            }
            self.model.apply(step);
            outcome.done += 1;
        }
        (outcome, None)
    }
}

/// Reaches fake browsers without a socket. The key is the address, and `None` is a browser that has ended.
#[derive(Default)]
pub struct FakeTransport<'a>(pub BTreeMap<&'static str, Option<&'a FakeBrowser>>);

impl<'a> FakeTransport<'a> {
    /// Has one running browser.
    pub fn only(browser: &'a FakeBrowser) -> Self {
        FakeTransport(BTreeMap::from([("1", Some(browser))]))
    }

    /// Has two running browsers.
    pub fn both(first: &'a FakeBrowser, second: &'a FakeBrowser) -> Self {
        FakeTransport(BTreeMap::from([("1", Some(first)), ("2", Some(second))]))
    }
}

impl Transport for FakeTransport<'_> {
    fn addresses(&self) -> Result<Vec<String>, Error> {
        Ok(self.0.keys().map(|address| address.to_string()).collect())
    }

    fn call(&self, address: &str, request: &Request, _: Instant) -> Result<Response, Error> {
        match self.0.get(address).copied().flatten() {
            Some(browser) => Ok(browser.answer(request)),
            None => Err(Error::NotConnected(String::new())),
        }
    }
}
