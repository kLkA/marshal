//! A whole host with a fake extension behind it.

use marshal_client::{
    code, json::Value, profiles, Browser, Client, Error, Part, Request, Response, Sockets, State, Step, MAX_REQUEST,
    NO_GROUP,
};
use marshal_host::{read_frame, run_with, write_frame};
use marshal_testing::{soon, tabs_of, FakeBrowser, TempDir};
use std::fs::{self, DirBuilder};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_millis(20);

type Answer = Arc<dyn Fn(&Request) -> Response + Send + Sync>;

/// A running host. The browser closes the connection when this value is dropped.
struct Host {
    /// Leads to the host. A test can write into it.
    input: Option<Arc<Mutex<UnixStream>>>,
    ended: Receiver<Result<(), String>>,
}

impl Host {
    /// Starts a host. The extension answers each request in a thread of its own, as in the browser.
    fn start(sockets: &Sockets, answer: Answer) -> Self {
        let (mut from_host, host_out) = UnixStream::pair().unwrap();
        let (host_in, to_host) = UnixStream::pair().unwrap();
        let (sender, ended) = mpsc::channel();
        let sockets = sockets.clone();
        thread::spawn(move || sender.send(run_with(Box::new(host_in), Box::new(host_out), &sockets, RETRY)));
        let input = Arc::new(Mutex::new(to_host));
        let output = Arc::downgrade(&input);
        thread::spawn(move || {
            while let Ok(frame) = read_frame(&mut from_host) {
                let request = Request::from_message(std::str::from_utf8(&frame).unwrap()).unwrap();
                let (answer, output) = (answer.clone(), output.clone());
                thread::spawn(move || {
                    let response = answer(&request).to_message();
                    if let Some(output) = output.upgrade() {
                        let _ = write_frame(&mut *output.lock().unwrap(), response.as_bytes());
                    }
                });
            }
        });
        Host { input: Some(input), ended }
    }

    /// Closes the connection and returns how the host ended.
    fn stop(mut self) -> Result<(), String> {
        self.input = None;
        self.ended.recv_timeout(Duration::from_secs(5)).expect("the host did not end")
    }
}

/// A profile with one tab.
fn profile(id: &str, title: &str) -> Answer {
    let mut tabs = tabs_of(1, &[(1, NO_GROUP, "https://example.com")]);
    tabs[0].title = title.into();
    let browser = FakeBrowser::new(id, &State { tabs, ..Default::default() });
    Arc::new(move |request| browser.answer(request))
}

fn sockets(dir: &TempDir) -> Sockets {
    Sockets { dir: dir.path().join("run") }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_title(sockets: &Sockets, name: &str, title: &str) {
    let answers = || {
        let client = Client::connect(sockets, name, soon()).ok()?;
        Some(client.state(soon()).ok()?.tabs[0].title == title)
    };
    wait_for(&format!("the profile {name:?} does not answer with {title:?}"), || answers() == Some(true));
}

/// Writes a line to the socket and returns the answer.
fn send(sockets: &Sockets, id: &str, line: &str) -> Response {
    let mut stream = UnixStream::connect(sockets.socket_path(id).unwrap()).unwrap();
    let mut writer = stream.try_clone().unwrap();
    let line = line.to_string();
    thread::spawn(move || writer.write_all(line.as_bytes()));
    let mut answer = String::new();
    BufReader::new(&mut stream).read_line(&mut answer).unwrap();
    Response::from_message(&answer).unwrap()
}

#[test]
fn each_profile_has_its_own_socket() {
    let dir = TempDir::new();
    let sockets = sockets(&dir);
    let first = Host::start(&sockets, profile("aaaa", "first"));
    let _second = Host::start(&sockets, profile("bbbb", "second"));
    wait_for_title(&sockets, "aaaa", "first");
    wait_for_title(&sockets, "bbbb", "second");
    first.stop().unwrap();
    wait_for_title(&sockets, "", "second");
    assert!(!Path::new(&sockets.socket_path("aaaa").unwrap()).exists());
}

/// SECURITY.md: other users of the computer have no access, and the host sets the modes at each start.
#[test]
fn the_folder_is_closed_for_others() {
    let dir = TempDir::new();
    let sockets = sockets(&dir);
    DirBuilder::new().mode(0o755).create(&sockets.dir).unwrap();
    let _host = Host::start(&sockets, profile("aaaa", "x"));
    wait_for_title(&sockets, "", "x");
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&sockets.dir), 0o700);
    assert_eq!(mode(Path::new(&sockets.socket_path("aaaa").unwrap())), 0o600);
}

#[test]
fn a_link_in_the_place_of_the_folder_is_refused() {
    let dir = TempDir::new();
    let sockets = sockets(&dir);
    let other = dir.path().join("other");
    fs::create_dir(&other).unwrap();
    std::os::unix::fs::symlink(&other, &sockets.dir).unwrap();
    let error = Host::start(&sockets, profile("aaaa", "x")).stop().unwrap_err();
    assert!(error.contains("is not a folder"), "{error}");
}

#[test]
fn an_id_that_is_no_file_name_is_refused() {
    let dir = TempDir::new();
    let host = Host::start(&sockets(&dir), profile("../../evil", "x"));
    let ended = host.ended.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(ended.unwrap_err(), "the extension gave the id \"../../evil\", which is not valid");
}

#[test]
fn a_copied_profile_is_reported() {
    let dir = TempDir::new();
    let sockets = sockets(&dir);
    let first = Host::start(&sockets, profile("aaaa", "first"));
    wait_for_title(&sockets, "aaaa", "first");
    let second = Host::start(&sockets, profile("aaaa", "second"));
    wait_for("the second profile is not listed", || profiles(&sockets, soon()).unwrap().len() == 2);
    let found = profiles(&sockets, soon()).unwrap();
    assert!(found.iter().all(|profile| profile.id == "aaaa"));
    assert_eq!(found.iter().filter(|profile| profile.same_id && !profile.problem.is_empty()).count(), 1);
    // The id does not say which one is meant.
    assert!(matches!(Client::connect(&sockets, "aaaa", soon()).err(), Some(Error::Profile { .. })));

    first.stop().unwrap();
    wait_for_title(&sockets, "", "second");
    let found = profiles(&sockets, soon()).unwrap();
    assert_eq!((found.len(), found[0].same_id), (1, false));
    second.stop().unwrap();
}

#[test]
fn a_waiting_host_ends_with_its_browser() {
    let dir = TempDir::new();
    let sockets = sockets(&dir);
    let _first = Host::start(&sockets, profile("aaaa", "first"));
    wait_for_title(&sockets, "aaaa", "first");
    let waiting = Host::start(&sockets, profile("aaaa", "second"));
    thread::sleep(3 * RETRY);
    waiting.stop().unwrap();
}

#[test]
fn extensions_that_do_not_know_hello_are_reported() {
    let dir = TempDir::new();
    let sockets = sockets(&dir);
    let unknown: Answer = Arc::new(|request| Response::failure(&request.id, "", "no code"));
    let _first = Host::start(&sockets, unknown.clone());
    wait_for("the host does not answer", || profiles(&sockets, soon()).is_ok_and(|found| found.len() == 1));
    let error = Client::connect(&sockets, "", soon()).err();
    assert_eq!(error, Some(Error::Version { part: Part::Extension, found: 0 }));
    let _second = Host::start(&sockets, unknown);
    wait_for("the second one is not reported", || profiles(&sockets, soon()).unwrap().len() == 2);
}

#[test]
fn a_request_that_is_too_large_is_answered() {
    let dir = TempDir::new();
    let sockets = sockets(&dir);
    let _host = Host::start(&sockets, profile("aaaa", "x"));
    wait_for_title(&sockets, "", "x");
    let client = Client::connect(&sockets, "", soon()).unwrap();
    let huge = "x".repeat(MAX_REQUEST);
    assert_eq!(client.apply(&[Step::open(1, NO_GROUP, &huge, "", "")], soon()), Err(Error::TooLarge));
    // Another program can send a line that this library does not check. The second one fits the line, and not the frame.
    let near = &huge[..MAX_REQUEST - 41];
    let near = format!("{{\"id\":\"1\",\"op\":\"apply\",\"args\":{{\"a\":\"{near}<\"}}}}\n");
    for line in [format!("{{\"id\":\"{huge}\"}}\n"), near] {
        let answer = send(&sockets, "aaaa", &line);
        assert_eq!((answer.code.as_str(), answer.error), (code::TOO_LARGE, Error::TooLarge.to_string()));
    }
    client.apply(&[], soon()).expect("the host still answers after a refused request");
}

/// SECURITY.md: the host accepts only the operations `hello`, `state` and `apply`.
#[test]
fn bad_requests_are_refused() {
    let dir = TempDir::new();
    let sockets = sockets(&dir);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (inner, ops) = (profile("aaaa", "x"), seen.clone());
    let _host = Host::start(
        &sockets,
        Arc::new(move |request| {
            ops.lock().unwrap().push(request.op.clone());
            inner(request)
        }),
    );
    wait_for_title(&sockets, "", "x");
    for (line, want) in [
        ("not json\n", code::BAD_REQUEST),
        ("\u{0}\n", code::BAD_REQUEST),
        ("{\"id\":\"1\",\"op\":\"new_id\"}\n", code::UNKNOWN_OP),
        ("{\"id\":\"1\",\"op\":\"something\"}\n", code::UNKNOWN_OP),
        ("{}\n", code::UNKNOWN_OP),
    ] {
        let answer = send(&sockets, "aaaa", line);
        assert_eq!((answer.ok, answer.code.as_str()), (false, want), "{line:?}");
    }
    assert!(seen.lock().unwrap().iter().all(|op| ["hello", "state"].contains(&op.as_str())));
}

/// Two programs can use one id. Each gets the answer to its own request.
#[test]
fn two_requests_with_one_id() {
    let dir = TempDir::new();
    let sockets = sockets(&dir);
    let arrived = Arc::new(AtomicUsize::new(0));
    let hello = profile("aaaa", "x");
    let answer: Answer = Arc::new(move |request| {
        let Some(args) = &request.args else { return hello(request) };
        arrived.fetch_add(1, Ordering::SeqCst);
        while arrived.load(Ordering::SeqCst) < 2 {
            thread::sleep(Duration::from_millis(1));
        }
        Response::success(&request.id, &Value::from(args))
    });
    let _host = Host::start(&sockets, answer);
    wait_for("the host does not answer", || profiles(&sockets, soon()).is_ok_and(|found| found.len() == 1));
    thread::scope(|scope| {
        for args in ["1", "2"] {
            let sockets = &sockets;
            scope.spawn(move || {
                let line = format!("{{\"id\":\"same\",\"op\":\"state\",\"args\":{args}}}\n");
                let answer = send(sockets, "aaaa", &line);
                assert_eq!((answer.id.as_str(), answer.result), ("same", Some(format!("\"{args}\""))));
            });
        }
    });
}

#[test]
fn a_broken_frame_ends_the_host_and_an_odd_one_does_not() {
    let dir = TempDir::new();
    let sockets = sockets(&dir);
    let host = Host::start(&sockets, profile("aaaa", "x"));
    let input = host.input.clone().unwrap();
    for odd in [&b"not json"[..], b"{\"id\":5}", b"{\"id\":\"999\",\"ok\":true}", b""] {
        write_frame(&mut *input.lock().unwrap(), odd).unwrap();
    }
    wait_for_title(&sockets, "", "x");
    input.lock().unwrap().write_all(b"\xff\xff\xff\xff").unwrap();
    let ended = host.ended.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(ended.unwrap_err(), "a frame of 4294967295 bytes is over the limit");
}
