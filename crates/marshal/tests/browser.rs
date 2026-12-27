//! The whole way with a real browser that has its own home folder. `MARSHAL_TEST_BROWSER` names a Chromium or Chrome for
//! Testing binary; without it the tests do nothing. Google Chrome does not load an extension from the command line.

mod machine;

use machine::Machine;
use marshal::EXTENSION;
use marshal_client::json::{self, Value};
use marshal_client::{Outcome, Tab};
use marshal_setup::extension;
use marshal_testing::{cases, read_repository};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

/// The folder of the profiles of Chromium.
const DATA: &str = if cfg!(target_os = "macos") { "Chromium" } else { "chromium" };

fn browser() -> Option<String> {
    let found = std::env::var("MARSHAL_TEST_BROWSER").ok().filter(|path| !path.is_empty());
    if found.is_none() {
        eprintln!("MARSHAL_TEST_BROWSER is not set, so this test does nothing");
    }
    found
}

/// Answers every request on this computer with a small page, and gives on what was posted to /outcomes.
fn pages() -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (sender, posted) = mpsc::channel();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let sender = sender.clone();
            thread::spawn(move || {
                let mut reader = BufReader::new(&stream);
                let (mut first, mut length) = (String::new(), 0);
                let _ = reader.read_line(&mut first);
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) <= 2 {
                        break;
                    }
                    if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; length];
                let _ = reader.read_exact(&mut body);
                if first.starts_with("POST /outcomes") {
                    let _ = sender.send(String::from_utf8(body).unwrap());
                }
                let page = "<title>page</title>";
                let headers = "Content-Type: text/html\r\nAccess-Control-Allow-Origin: *\r\nConnection: close";
                let length = page.len();
                let _ = write!(&stream, "HTTP/1.1 200 OK\r\n{headers}\r\nContent-Length: {length}\r\n\r\n{page}");
            });
        }
    });
    (address, posted)
}

/// A running browser. It ends when this value is dropped.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        // The browser writes its profile when it is asked to end.
        let _ = Command::new("kill").arg("-INT").arg(self.0.id().to_string()).status();
        let _ = self.0.wait();
    }
}

/// Starts a browser with its own profile folder. Every host name leads to the local pages.
fn start(machine: &Machine, browser: &str, profile: &str, extension: &Path, pages: &str) -> Running {
    let child = machine
        .command(browser)
        .arg("--headless=new")
        .arg(format!("--user-data-dir={}", machine.config().join(profile).display()))
        .arg(format!("--load-extension={}", extension.display()))
        .arg("--disable-features=DisableLoadExtensionCommandLineSwitch,LocalNetworkAccessChecks")
        .args(["--no-first-run", "--no-default-browser-check", "--use-mock-keychain", "--password-store=basic"])
        .arg("--disable-background-networking")
        .arg(format!("--host-resolver-rules=MAP * {pages}"))
        .arg("about:blank")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    Running(child.unwrap())
}

/// Runs a command that must succeed.
fn run(machine: &Machine, args: &[&str]) -> String {
    let (code, output) = machine.run(args);
    assert_eq!(code, 0, "marshal {args:?}: {output}");
    output
}

fn tabs(machine: &Machine, profile: &str) -> Vec<Tab> {
    let output = run(machine, &["tabs", "--profile", profile, "--json"]);
    let Value::List(tabs) = json::parse(&output).unwrap() else { panic!("{output}") };
    tabs.iter().map(|tab| Tab::from_json(tab).unwrap()).collect()
}

fn id_of(tabs: &[Tab], url: &str) -> String {
    let found = tabs.iter().find(|tab| tab.url == url);
    found.unwrap_or_else(|| panic!("no tab with {url} in {tabs:?}")).id.to_string()
}

/// The tabs of the protected group with their groups.
fn kept(machine: &Machine, profile: &str) -> Vec<(i64, i64)> {
    let tabs = tabs(machine, profile);
    tabs.iter().filter(|tab| tab.url.contains("read.example.com")).map(|tab| (tab.id, tab.group_id)).collect()
}

#[test]
fn the_whole_way_with_a_browser() {
    let Some(browser) = browser() else { return };
    let (pages, _posted) = pages();
    let machine = Machine::new();
    run(&machine, &["install", "--browser", "chromium"]);
    let extension_dir = machine.config().join("marshal/extension");
    let _first = start(&machine, &browser, DATA, &extension_dir, &pages);
    let first = machine.wait_for_profiles(1)[0].text("id").unwrap();
    run(&machine, &["doctor"]);
    let rule =
        |name: &str, color: &str, host: &str| format!("  - {{name: {name}, color: {color}, match: [\"{host}/**\"]}}\n");
    let rules = rule("Reviews", "blue", "code.example.com") + &rule("Docs", "green", "docs.example.com");
    machine.home.write(".config/marshal/rules.yaml", &format!("protected: [\"keep:\"]\ngroups:\n{rules}"));

    // Tabs from the left: notes(mail docs/1 news), keep(read/1 read/2), docs/2, code/1, code/1#a, docs/3.
    let (mail, docs, news) = ("http://mail.example.com/", "http://docs.example.com/1", "http://news.example.com/");
    run(&machine, &["open", "--group", "notes", mail, docs, news]);
    run(&machine, &["open", "--group", "keep: reading", "http://read.example.com/1", "http://read.example.com/2"]);
    let single = ["docs.example.com/2", "code.example.com/1", "code.example.com/1#a", "docs.example.com/3"];
    for (number, page) in single.into_iter().enumerate() {
        run(&machine, &["open", "--group", &format!("single {number}"), &format!("http://{page}")]);
    }
    let opened = run(&machine, &["open", "--json", "--group", "late", "http://late.example.com/"]);
    let opened = json::parse(&opened).unwrap().list("tabs", |tab| tab.number("tab_id")).unwrap();
    assert_eq!(id_of(&tabs(&machine, &first), "http://late.example.com/"), opened[0].to_string());

    let before = kept(&machine, &first);
    assert_eq!(before.len(), 2);
    for args in [
        &["close", &before[0].0.to_string()][..],
        &["open", "--group", "keep: reading", "http://read.example.com/3"],
        &["close", "--match", "read.example.com/**", "--yes"],
    ] {
        assert_eq!(machine.run(args).0, 3, "{args:?}");
    }

    let preview = run(&machine, &["sync", "--dry-run"]);
    let done = run(&machine, &["sync"]);
    assert!(preview.ends_with(&format!("{} (dry run)\n", done.trim())), "preview {preview}, sync {done}");
    assert!(done.starts_with("closed 1, grouped 4,"), "{done}");
    assert_eq!(run(&machine, &["sync"]), "closed 0, grouped 0, moved 0\n");
    assert_eq!(kept(&machine, &first), before);

    let news = id_of(&tabs(&machine, &first), news);
    for args in [&["group", "News", &news][..], &["move", &news, "0"], &["reload", &news], &["close", &news]] {
        run(&machine, args);
    }

    // The browser refuses this address. The answer still has the tab that was opened before.
    let pages_with_a_wrong_one = ["http://one.example.com/", "javascript:void(0)", "http://three.example.com/"];
    let (code, output) = machine.run(&[&["open", "--group", "Partial"], &pages_with_a_wrong_one[..]].concat());
    assert!(code == 1 && output.contains("\nopened 1, reloaded 0\n"), "{output}");
    assert!(output.contains("step 1 (open) failed"), "{output}");

    let _second = several_profiles(&machine, &browser, &first, &extension_dir, &pages);

    // The sockets of the running browsers stay.
    let output = run(&machine, &["uninstall"]);
    assert_eq!(output.matches("keep\t").count(), 2, "{output}");
    assert!(tabs(&machine, &first).len() >= 5, "uninstall cut the connection of a running browser");
}

/// Starts a second profile, then a copy of it, and returns the second one, which still runs.
fn several_profiles(machine: &Machine, browser: &str, first: &str, extension_dir: &Path, pages: &str) -> Running {
    let hosts = "NativeMessagingHosts/io.github.klka.marshal.json";
    let manifest = machine.config().join(DATA).join(hosts);
    let own = machine.config().join("Other").join(hosts);
    fs::create_dir_all(own.parent().unwrap()).unwrap();
    fs::copy(manifest, own).unwrap();
    let id_of_other = || {
        let profiles = machine.wait_for_profiles(2);
        profiles.iter().map(|profile| profile.text("id").unwrap()).find(|id| id != first).unwrap()
    };
    let other = start(machine, browser, "Other", extension_dir, pages);
    let second = id_of_other();
    // The command makes no choice.
    let (code, output) = machine.run(&["tabs"]);
    assert!(code == 4 && output.contains(first), "{output}");
    assert!(tabs(machine, first).len() >= 5);

    // A restart keeps the id. A copy of the profile has the same one, and is reported while both run.
    drop(other);
    machine.wait_for_profiles(1);
    let folders = [machine.config().join("Other"), machine.config().join("Copy")];
    assert!(Command::new("cp").arg("-R").args(folders).status().unwrap().success());
    let other = start(machine, browser, "Other", extension_dir, pages);
    assert_eq!(id_of_other(), second);
    let copy = start(machine, browser, "Copy", extension_dir, pages);
    let is_reported =
        |profile: &&Value| profile.flag("same_id") == Ok(true) && profile.text("id").as_ref() == Ok(&second);
    assert_eq!(machine.wait_for_profiles(3).iter().filter(is_reported).count(), 1);
    let (code, output) = machine.run(&["doctor"]);
    assert!(code == 1 && output.contains("Make a new id"), "{output}");
    drop(copy);
    machine.wait_for_profiles(2);
    other
}

/// The model of the tab strip decides what the guard allows, so it must move tabs like a real browser.
#[test]
fn the_strip_cases_in_a_browser() {
    let Some(browser) = browser() else { return };
    let (pages, posted) = pages();
    let machine = Machine::new();
    let dir = machine.home.path().join("extension");
    extension::export(EXTENSION, &dir).unwrap();
    for (name, path) in [
        ("strip_cases.json", "test/strip_cases.json"),
        ("cases.html", "test/browser/cases.html"),
        ("cases.js", "test/browser/cases.js"),
    ] {
        fs::write(dir.join(name), read_repository(path)).unwrap();
    }
    // In this copy the service worker only opens the page with the cases, and the page runs background.js. The page reads
    // the cases and posts the outcomes, which the policy of the extension forbids.
    let manifest = fs::read_to_string(dir.join("manifest.json")).unwrap();
    let policy = manifest.find("\"content_security_policy\"").unwrap();
    let after_policy = policy + manifest[policy..].find("},").unwrap() + 2;
    let worker = "\"service_worker\": \"background.js\"";
    assert!(manifest.contains(worker));
    let manifest = [&manifest[..policy], &manifest[after_policy..]].concat();
    let manifest = manifest.replace(worker, "\"service_worker\": \"start.js\"");
    fs::write(dir.join("manifest.json"), manifest).unwrap();
    let report = format!("http%3A%2F%2F{}%2Foutcomes", pages.replace(':', "%3A"));
    let script = format!("chrome.tabs.create({{ url: \"cases.html?report={report}\" }});");
    fs::write(dir.join("start.js"), script).unwrap();

    let _running = start(&machine, &browser, "Cases", &dir, &pages);
    let outcomes = posted.recv_timeout(Duration::from_secs(60)).expect("the browser sent no outcomes");
    let Value::List(outcomes) = json::parse(&outcomes).unwrap() else { panic!("{outcomes}") };
    let cases = cases();
    assert_eq!(outcomes.len(), cases.len());
    let mut wrong = Vec::new();
    for (case, got) in cases.iter().zip(&outcomes) {
        let failed = got.get("error").map(|error| Outcome::from_json(error).unwrap());
        let after = got.get("after").cloned().unwrap_or(Value::Null);
        wrong.extend(case.compare(&after, failed.as_ref()).err());
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
