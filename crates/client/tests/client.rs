//! The choice of a profile, the unix sockets and the errors.

use marshal_client::{
    code, op, profiles, Browser, Client, Error, Outcome, Part, Request, Response, Sockets, State, Step, Transport,
    NO_GROUP, VERSION,
};
use marshal_testing::{cases, layout_of, soon, tabs_of, FakeBrowser, FakeTransport, TempDir};
use std::fs::{self, Permissions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

fn one_tab(id: i64) -> State {
    State { tabs: tabs_of(1, &[(id, NO_GROUP, "https://example.com")]), ..Default::default() }
}

fn error_of(transport: &dyn Transport, name: &str) -> Error {
    Client::connect(transport, name, soon()).err().expect("an error")
}

#[test]
fn a_profile_is_chosen_by_name_or_id() {
    let work = FakeBrowser::new("aaaa", &one_tab(1)).named("work");
    let home = FakeBrowser::new("bbbb", &one_tab(2));
    let mut transport = FakeTransport::both(&work, &home);
    transport.0.insert("ended", None);
    for (name, want) in [("work", 1), ("aaaa", 1), ("bbbb", 2)] {
        let client = Client::connect(&transport, name, soon()).unwrap();
        assert_eq!(client.state(soon()).unwrap().tabs[0].id, want);
    }
    // Without a clear name nothing is chosen.
    for name in ["", "other"] {
        let error = error_of(&transport, name);
        assert!(matches!(&error, Error::Profile { name: given, running } if given == name && running.len() == 2));
        let text = error.to_string();
        assert!(text.contains("\"work\" (id aaaa)") && text.contains("\"bbbb\" (id bbbb)"), "{text}");
    }
    home.change_hello(|hello| hello.name = "work".into());
    assert!(matches!(error_of(&transport, "work"), Error::Profile { .. }));
}

#[test]
fn no_browser_is_running() {
    let mut ended = FakeTransport::default();
    ended.0.insert("ended", None);
    let absent = Sockets { dir: "/tmp/marshal-absent".into() };
    for transport in [&FakeTransport::default() as &dyn Transport, &ended, &absent] {
        assert!(matches!(error_of(transport, ""), Error::NotConnected(_)));
    }
}

#[test]
fn another_version_stops_every_request() {
    for (extension, host, part, found) in [
        (VERSION - 1, VERSION, Part::Extension, VERSION - 1),
        (VERSION + 1, VERSION, Part::Extension, VERSION + 1),
        (VERSION, VERSION - 1, Part::Host, VERSION - 1),
    ] {
        let browser = FakeBrowser::new("aaaa", &one_tab(1));
        browser.change_hello(|hello| (hello.protocol, hello.host_protocol) = (extension, host));
        let transport = FakeTransport::only(&browser);
        let error = error_of(&transport, "");
        assert_eq!(error, Error::Version { part, found });
        assert_eq!(browser.ops(), [op::HELLO]);
        assert_eq!(profiles(&transport, soon()).unwrap()[0].problem, error.to_string());
    }
}

/// The fake browser is the model behind the messages, so this tests the model.
#[test]
fn the_model_moves_tabs_like_the_browser() {
    let cases = cases();
    assert!(cases.len() > 30);
    for case in cases {
        let browser = FakeBrowser::new("aaaa", &case.before);
        let transport = FakeTransport::only(&browser);
        let client = Client::connect(&transport, "", soon()).unwrap();
        let failed = match client.apply(&case.steps, soon()) {
            Ok(_) => None,
            Err(Error::Step(failed)) => Some(failed.outcome),
            Err(error) => panic!("{}: {error}", case.name),
        };
        case.compare(&layout_of(&browser.state()), failed.as_ref()).unwrap();
    }
}

/// Answers on the socket of a profile. Without an answer the connection stays open and says nothing.
fn serve(sockets: &Sockets, id: &str, answer: impl Fn(&Request) -> Option<Response> + Send + Sync + 'static) {
    let listener = UnixListener::bind(sockets.socket_path(id).unwrap()).unwrap();
    let answer = Arc::new(answer);
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let answer = answer.clone();
            thread::spawn(move || {
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                match answer(&Request::from_message(&line).unwrap()) {
                    Some(response) => writeln!(stream, "{}", response.to_message()).unwrap(),
                    None => drop(stream.read(&mut [0])),
                }
            });
        }
    });
}

fn private_folder() -> (TempDir, Sockets) {
    let dir = TempDir::new();
    fs::set_permissions(dir.path(), Permissions::from_mode(0o700)).unwrap();
    let sockets = Sockets { dir: dir.path().into() };
    (dir, sockets)
}

#[test]
fn sockets_carry_requests() {
    let (dir, sockets) = private_folder();
    let browser = FakeBrowser::new("aaaa", &one_tab(7));
    serve(&sockets, "aaaa", move |request| Some(browser.answer(request)));
    // A socket file without a process is what a crash leaves.
    dir.write("crashed.sock", "");

    let client = Client::connect(&sockets, "", soon()).unwrap();
    let outcome = client.apply(&[Step::open(1, NO_GROUP, "News", "red", "https://example.org")], soon()).unwrap();
    assert_eq!(outcome.opened[0].tab_id, 1000);
    let steps = [Step::open(1, NO_GROUP, "Docs", "", "https://example.org/2"), Step::close(&[99]), Step::close(&[7])];
    let Err(Error::Step(failed)) = client.apply(&steps, soon()) else { panic!("the step must fail") };
    assert_eq!((failed.step, failed.kind.as_str(), failed.outcome.done), (1, "close", 1));
    assert_eq!(failed.outcome.opened[0].tab_id, 1001);
}

#[test]
fn a_silent_profile_is_not_skipped() {
    let (_dir, sockets) = private_folder();
    serve(&sockets, "silent", |_| None);
    let browser = FakeBrowser::new("aaaa", &one_tab(7));
    serve(&sockets, "aaaa", move |request| Some(browser.answer(request)));
    let connect = |name: &str| Client::connect(&sockets, name, Instant::now() + Duration::from_millis(300)).err();
    assert!(matches!(connect(""), Some(Error::Profile { .. })));
    assert_eq!(connect("silent"), Some(Error::TimedOut));
}

#[test]
fn a_folder_that_others_can_open_is_refused() {
    let (dir, sockets) = private_folder();
    fs::set_permissions(dir.path(), Permissions::from_mode(0o755)).unwrap();
    let text = profiles(&sockets, soon()).unwrap_err().to_string();
    assert!(text.contains("drwxr-xr-x") && text.contains("chmod 700"), "{text}");

    let (dir, private) = private_folder();
    let link = dir.path().join("link");
    symlink(&private.dir, &link).unwrap();
    assert!(profiles(&Sockets { dir: link }, soon()).is_err(), "a symbolic link was accepted");
}

#[test]
fn codes_become_errors() {
    let (_dir, sockets) = private_folder();
    let given = Arc::new(Mutex::new(String::new()));
    let code_now = given.clone();
    let browser = FakeBrowser::new("aaaa", &one_tab(7));
    serve(&sockets, "aaaa", move |request| {
        if request.op == op::STATE {
            return Some(Response::failure(&request.id, &code_now.lock().unwrap(), "any \x1b[2Jtext"));
        }
        Some(browser.answer(request))
    });
    let client = Client::connect(&sockets, "", soon()).unwrap();
    let other = Error::Request { code: code::FAILED.into(), message: "any \x1b[2Jtext".into() };
    assert_eq!(other.to_string(), "any \\x1b[2Jtext");
    for (code, want) in [(code::TIMED_OUT, Error::TimedOut), (code::TOO_LARGE, Error::TooLarge), (code::FAILED, other)]
    {
        *given.lock().unwrap() = code.into();
        assert_eq!(client.state(soon()), Err(want));
    }
}

#[test]
fn the_number_of_steps_from_outside_is_no_index() {
    let (_dir, sockets) = private_folder();
    let browser = FakeBrowser::new("aaaa", &one_tab(7));
    serve(&sockets, "aaaa", move |request| match request.op.as_str() {
        op::APPLY => {
            let outcome = Outcome { done: 5, ..Default::default() };
            let failure = Response::failure(&request.id, code::STEP_FAILED, "x");
            Some(Response { result: Some(outcome.to_json().to_message()), ..failure })
        }
        _ => Some(browser.answer(request)),
    });
    let client = Client::connect(&sockets, "", soon()).unwrap();
    assert!(matches!(client.apply(&[Step::close(&[7])], soon()), Err(Error::Step(failed)) if failed.kind.is_empty()));
}
