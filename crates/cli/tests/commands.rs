//! The commands against a fake browser.

use marshal_cli::{command_names, exit, Answer, App, Build};
use marshal_client::json::{parse, Value};
use marshal_client::{
    group_of_step, op, Error, Group, Request, Response, State, Step, Tab, Transport, NO_GROUP, VERSION,
};
use marshal_setup::Paths;
use marshal_testing::{tabs_of, FakeBrowser, FakeTransport, TempDir, REFUSED_URL};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Instant;

const GROUP_RULES: &str = "groups:\n  - name: PR\n    color: blue\n    match: [\"code.example.com/*/*/pull/**\"]\n";
const NEW_REVIEW: &str = "https://code.example.com/a/b/pull/2";

fn keep_rules() -> String {
    format!("protected: [\"keep:\"]\n{GROUP_RULES}")
}

/// Executes one command. An empty rules text means no rules file.
fn run(transport: &dyn Transport, rules: &str, args: &[&str]) -> Answer {
    let home = TempDir::new();
    let mut rules_path = home.path().join("rules.yaml");
    if !rules.is_empty() {
        rules_path = home.write("rules.yaml", rules);
    }
    let paths = Paths {
        os: "linux".into(),
        config_dir: home.path().into(),
        binary: "/opt/marshal".into(),
        socket_dir: home.path().join("marshal/run"),
        extension: &[("manifest.json", b"{}")],
    };
    let build = Build { version: "v0.0.0".into(), ..Default::default() };
    let app = App { transport, paths, build, rules_path: rules_path.display().to_string() };
    app.run(&args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>())
}

/// Puts words behind the name of the command.
fn insert<'a>(args: &[&'a str], words: &[&'a str]) -> Vec<&'a str> {
    [&args[..1], words, &args[1..]].concat()
}

/// The strip 1 example | 2 example#top | PR(3) | keep: reading(4 5), and a second window with 6 pinned | 7.
fn demo() -> FakeBrowser {
    let mut tabs = tabs_of(
        1,
        &[
            (1, NO_GROUP, "https://example.com/x"),
            (2, NO_GROUP, "https://example.com/x#top"),
            (3, 10, "https://code.example.com/a/b/pull/1"),
            (4, 11, "https://example.org/read"),
            (5, 11, "https://example.org/read"),
        ],
    );
    tabs.swap(0, 1);
    tabs.extend(tabs_of(2, &[(6, NO_GROUP, "https://example.net/pinned"), (7, NO_GROUP, "https://example.net/loose")]));
    tabs[5].pinned = true;
    let group = |id, title: &str, color: &str| Group { id, window_id: 1, title: title.into(), color: color.into() };
    let groups = vec![group(10, "PR", "blue"), group(11, "keep: reading", "red")];
    FakeBrowser::new("aaaa", &State { tabs, groups, last_window_id: 2 })
}

fn json_of(answer: &Answer) -> Value {
    parse(&answer.stdout).unwrap_or_else(|error| panic!("{error}: {answer:?}"))
}

fn steps_of(report: &Value) -> Vec<Step> {
    report.list("steps", Step::from_json).unwrap()
}

#[test]
fn commands_that_change_tabs() {
    let reload_and_open = vec![Step::reload(&[3]), Step::open(2, 10, "PR", "purple", "https://example.com/new")];
    for (args, steps, stdout) in [
        (&["close", "1", "3"][..], vec![Step::close(&[1, 3])], "closed 2\n"),
        (&["close", "--match", "example.com/**", "--yes"], vec![Step::close(&[1, 2])], "closed 2\n"),
        (&["close", "--match", "absent.example.com/**", "--yes"], vec![], "closed 0\n"),
        (&["move", "3", "0"], vec![Step::move_tab(3, 0)], "moved 1\n"),
        (&["move", "3", "-1"], vec![Step::move_tab(3, -1)], "moved 1\n"),
        (&["unpin", "6"], vec![Step::unpin(&[6])], "unpinned 1\n"),
        (&["reload", "1", "2"], vec![Step::reload(&[1, 2])], "reloaded 2\n"),
        (&["reload", "--group", "PR"], vec![Step::reload(&[3])], "reloaded 1\n"),
        (&["group", "PR", "1"], vec![Step::group(1, 10, "PR", "grey", &[1])], "grouped 1\n"),
        (
            &["group", "--color", "red", "NEW", "7", "1"],
            vec![Step::group(2, NO_GROUP, "NEW", "red", &[7, 1])],
            "grouped 2\n",
        ),
        (
            &["open", "--group", "PR", "https://code.example.com/a/b/pull/1#note", "https://example.com/new"],
            reload_and_open,
            "reload\t3\tPR\thttps://code.example.com/a/b/pull/1#note\nopen\t1000\tPR\thttps://example.com/new\nopened 1, reloaded 1\n",
        ),
    ] {
        let browser = demo();
        let got = run(&FakeTransport::only(&browser), &keep_rules(), args);
        assert_eq!(got, Answer { stdout: stdout.into(), ..Default::default() }, "{args:?}");
        let want: Vec<_> = Some(steps.clone()).into_iter().filter(|steps| !steps.is_empty()).collect();
        assert_eq!(browser.applied(), want, "{args:?}");

        // The dry run has the same steps and changes nothing.
        let browser = demo();
        let got = run(&FakeTransport::only(&browser), &keep_rules(), &insert(args, &["--dry-run", "--json"]));
        let report = json_of(&got);
        assert_eq!((got.code, report.flag("dry_run")), (exit::OK, Ok(true)));
        assert_eq!((steps_of(&report), browser.applied().len()), (steps, 0), "{args:?}");
    }
}

#[test]
fn a_protected_group_is_not_touched() {
    for args in [
        &["close", "1", "4"][..],
        &["close", "--match", "example.org/**", "--yes"],
        &["move", "4", "0"],
        &["move", "1", "3"],
        &["reload", "5"],
        &["reload", "--group", "keep: reading"],
        &["group", "PR", "4"],
        &["group", "keep: reading", "1"],
        &["open", "--group", "keep: reading", "https://example.com/new"],
        &["open", "--group", "keep: reading", "https://example.org/read"],
    ] {
        for words in [&[][..], &["--dry-run"]] {
            let browser = demo();
            let got = run(&FakeTransport::only(&browser), &keep_rules(), &insert(args, words));
            assert_eq!(got.code, exit::PROTECTED, "{args:?} {got:?}");
            assert!(got.stderr.contains("\"keep: reading\"") && got.stderr.contains("--force"));
            assert!(browser.applied().is_empty(), "{args:?}");
        }
        let browser = demo();
        let got = run(&FakeTransport::only(&browser), &keep_rules(), &insert(args, &["--force"]));
        assert_eq!((got.code, browser.applied().len()), (exit::OK, 1), "{args:?} {got:?}");
        for rules in [format!("protection: relaxed\n{}", keep_rules()), String::new()] {
            assert_eq!(run(&FakeTransport::only(&demo()), &rules, args).code, exit::OK, "{args:?} {rules}");
        }
    }
}

#[test]
fn a_wrong_rules_file_stops_every_change() {
    let browser = demo();
    let transport = FakeTransport::only(&browser);
    for args in [&["close", "1"][..], &["sync"], &["open", "--group", "X", "https://example.com"]] {
        assert_eq!(run(&transport, "groups:\n  - name: PR\n", args).code, exit::FAILED, "{args:?}");
    }
    let got = run(&transport, "", &["sync"]);
    assert!(got.code == exit::FAILED && got.stderr.contains("no rules file"), "{got:?}");
    assert_eq!(run(&transport, "", &["close", "--rules", "/absent.yaml", "1"]).code, exit::FAILED);
    assert!(browser.ops().is_empty());
}

#[test]
fn close_by_mask_needs_a_choice() {
    let browser = demo();
    let transport = FakeTransport::only(&browser);
    let args = ["close", "--match", "example.com/**"];
    let got = run(&transport, &keep_rules(), &args);
    assert_eq!((got.code, got.stdout.as_str(), browser.ops().len()), (exit::USAGE, "", 0));
    assert!(got.stderr.contains("--yes"));
    let got = run(&transport, &keep_rules(), &insert(&args, &["--dry-run"]));
    let want = "close\t1\t\thttps://example.com/x\nclose\t2\t\thttps://example.com/x#top\nclosed 2 (dry run)\n";
    assert_eq!((got.stdout.as_str(), browser.applied().len()), (want, 0));
}

#[test]
fn open_finds_the_group() {
    let two_rules = keep_rules() + "  - name: Docs\n    color: green\n    match: [\"docs.example.com/**\"]\n";
    let relaxed = format!("protection: relaxed\n{two_rules}");
    let rule_for = |mask: &str| format!("groups: [{{name: PR, color: blue, match: [\"{mask}\"]}}]");
    let (net, org) = (rule_for("example.net/**"), rule_for("example.org/**"));
    let alone = |url: &str| Step::open(2, NO_GROUP, "", "", url);
    let docs = |group, page| Step::open(2, group, "Docs", "green", page);
    let new = |group, page| Step::open(2, group, "New", "purple", page);
    for (name, rules, args, steps) in [
        (
            "a new group is made once, in the window that had the focus last",
            "",
            &["--group", "New", "https://example.com/1", "https://example.com/2"][..],
            vec![new(NO_GROUP, "https://example.com/1"), new(group_of_step(0), "https://example.com/2")],
        ),
        (
            "the same page twice is one tab",
            "",
            &[
                "--group",
                "PR",
                "https://example.com/new",
                "https://example.com/new#part",
                "https://code.example.com/a/b/pull/1",
                "https://code.example.com/a/b/pull/1#note",
            ],
            vec![Step::open(2, 10, "PR", "purple", "https://example.com/new"), Step::reload(&[3])],
        ),
        ("the group of the rule exists", &two_rules, &[NEW_REVIEW], vec![Step::open(2, 10, "PR", "blue", NEW_REVIEW)]),
        (
            "each page has its own group",
            &two_rules,
            &["https://docs.example.com/1", NEW_REVIEW, "https://news.example.com/", "https://docs.example.com/2"],
            vec![
                docs(NO_GROUP, "https://docs.example.com/1"),
                Step::open(2, 10, "PR", "blue", NEW_REVIEW),
                alone("https://news.example.com/"),
                docs(group_of_step(0), "https://docs.example.com/2"),
            ],
        ),
        ("no rules file", "", &[NEW_REVIEW], vec![alone(NEW_REVIEW)]),
        (
            "the page is open in the group of the rule",
            &two_rules,
            &["https://code.example.com/a/b/pull/1#note"],
            vec![Step::reload(&[3])],
        ),
        (
            "no rule fits, and the page is open without a group",
            &two_rules,
            &["https://example.net/loose"],
            vec![alone("https://example.net/loose")],
        ),
        (
            "no rule fits, and the page is open in a group",
            &relaxed,
            &["https://example.org/read"],
            vec![alone("https://example.org/read")],
        ),
        (
            "a rule fits, and the page is open without a group",
            &net,
            &["https://example.net/loose"],
            vec![Step::open(2, 10, "PR", "blue", "https://example.net/loose")],
        ),
        (
            "a rule fits, and the page is open in another group",
            &org,
            &["https://example.org/read"],
            vec![Step::open(2, 10, "PR", "blue", "https://example.org/read")],
        ),
    ] {
        let browser = demo();
        let got = run(&FakeTransport::only(&browser), rules, &[&["open"], args].concat());
        assert_eq!((got.code, browser.applied()), (exit::OK, vec![steps]), "{name}: {got:?}");
    }
}

#[test]
fn open_without_a_window_opens_one() {
    let browser = FakeBrowser::new("aaaa", &State::default());
    let (first, second) = ("https://example.com/1", "https://example.com/2");
    let got = run(&FakeTransport::only(&browser), "", &["open", "--group", "New", first, second]);
    let want = format!("open\t1000\tNew\t{first}\nopen\t1001\tNew\t{second}\nopened 2, reloaded 0\n");
    assert_eq!((got.code, got.stdout), (exit::OK, want));
    let state = browser.state();
    assert_eq!(state.tabs.iter().map(|tab| tab.window_id).collect::<Vec<_>>(), [3000, 3000]);
    assert_eq!((state.groups.len(), state.groups[0].window_id), (1, 3000));
}

/// The next sync has nothing to do for a page that open put into its group.
#[test]
fn open_by_the_rules_needs_no_sync() {
    let tabs = tabs_of(1, &[(1, 10, "https://code.example.com/a/b/pull/1"), (2, NO_GROUP, "https://example.com/x")]);
    let groups = vec![Group { id: 10, window_id: 1, title: "PR".into(), color: "blue".into() }];
    let browser = FakeBrowser::new("aaaa", &State { tabs, groups, last_window_id: 1 });
    let transport = FakeTransport::only(&browser);
    let got = run(&transport, GROUP_RULES, &["open", NEW_REVIEW, "https://news.example.com/"]);
    let want = format!("open\t1000\tPR\t{NEW_REVIEW}\nopen\t1001\t\thttps://news.example.com/\nopened 2, reloaded 0\n");
    assert_eq!(got.stdout, want);
    assert_eq!(run(&transport, GROUP_RULES, &["sync"]).stdout, "closed 0, grouped 0, moved 0\n");
}

/// A browser that ends after some apply requests.
struct Ending<'a> {
    transport: FakeTransport<'a>,
    left: Mutex<Cell<usize>>,
}

impl Transport for Ending<'_> {
    fn addresses(&self) -> Result<Vec<String>, Error> {
        self.transport.addresses()
    }

    fn call(&self, address: &str, request: &Request, deadline: Instant) -> Result<Response, Error> {
        if request.op == op::APPLY {
            let left = self.left.lock().unwrap();
            if left.get() == 0 {
                return Err(Error::NotConnected(String::new()));
            }
            left.set(left.get() - 1);
        }
        self.transport.call(address, request, deadline)
    }
}

#[test]
fn a_sync_that_is_cut_off_shows_what_was_done() {
    let browser = demo();
    let ending = Ending { transport: FakeTransport::only(&browser), left: Mutex::new(Cell::new(1)) };
    let got = run(&ending, &keep_rules(), &["sync", "--json"]);
    let report = json_of(&got);
    let error = report.get("error").unwrap();
    assert_eq!(got.code, exit::NOT_CONNECTED);
    assert_eq!(report.get("summary").unwrap().number("closed"), Ok(1));
    assert_eq!((error.number("step"), error.get("kind")), (Ok(steps_of(&report).len() as i64), None));
}

#[test]
fn a_failed_step_shows_what_was_done() {
    let args = ["open", "--group", "PR", "https://example.com/1", REFUSED_URL, "https://example.com/3"];
    let got = run(&FakeTransport::only(&demo()), "", &args);
    assert_eq!(got.code, exit::FAILED);
    assert_eq!(got.stdout, "open\t1000\tPR\thttps://example.com/1\nopened 1, reloaded 0\n");
    assert!(got.stderr.contains("step 1 (open) failed: the browser refused the address; 1 steps were done"));

    let report = json_of(&run(&FakeTransport::only(&demo()), "", &insert(&args, &["--json"])));
    let error = report.get("error").unwrap();
    assert_eq!((error.number("step"), error.text("kind")), (Ok(1), Ok("open".into())));
    assert_eq!(report.list("tabs", |tab| tab.number("tab_id")), Ok(vec![1000]));
    assert_eq!(steps_of(&report).len(), 1);
}

#[test]
fn sync_and_its_dry_run() {
    let browser = demo();
    let transport = FakeTransport::only(&browser);
    let got = run(&transport, &keep_rules(), &["sync", "--dry-run"]);
    let want = "close\t2\t\thttps://example.com/x#top\nclosed 1, grouped 0, moved 3 (dry run)\n";
    assert_eq!((got.stdout.as_str(), browser.applied().len()), (want, 0));
    let report = json_of(&run(&transport, &keep_rules(), &["sync", "--json"]));
    let summary = report.get("summary").unwrap();
    assert_eq!((summary.number("closed"), summary.number("moved")), (Ok(1), Ok(3)));
    assert_eq!(report.get("profile").unwrap().text("id"), Ok("aaaa".into()));
    assert_eq!(run(&transport, &keep_rules(), &["sync"]).stdout, "closed 0, grouped 0, moved 0\n");
}

#[test]
fn several_profiles() {
    let work = demo().named("work");
    let tabs = tabs_of(1, &[(9, NO_GROUP, "https://example.com/home")]);
    let home = FakeBrowser::new("bbbb", &State { tabs, ..Default::default() });
    let transport = FakeTransport::both(&work, &home);
    for args in [&["tabs"][..], &["close", "1"], &["sync"], &["tabs", "--profile", "absent"]] {
        let got = run(&transport, &keep_rules(), args);
        assert_eq!(got.code, exit::PROFILE);
        assert!(["\"work\"", "\"bbbb\"", "--profile"].iter().all(|word| got.stderr.contains(word)), "{got:?}");
    }
    assert!(work.applied().is_empty() && home.applied().is_empty());
    let got = run(&transport, "", &["tabs", "--profile", "bbbb"]);
    assert_eq!(got.stdout, "9\t1\t\thttps://example.com/home\n");
    assert_eq!(run(&transport, "", &["close", "--profile", "work", "1"]).code, exit::OK);
    assert_eq!((work.applied().len(), home.applied().len()), (1, 0));
    let got = run(&transport, "", &["profiles"]);
    assert_eq!(got.stdout, "bbbb\tbbbb\tGoogle Chrome\t\nwork\taaaa\tGoogle Chrome\t\n");
}

/// Two running profiles with one id: which of them connected first depends on the start of the browsers, and not on which
/// one is the copy. So the same command must not change one of them today and the other one tomorrow.
#[test]
fn a_copied_profile_is_never_chosen_by_order() {
    const STEP: &str = "Make a new id";
    let (first, later) = (demo().named("work"), demo().named("work"));
    later.change_hello(|hello| hello.same_id = true);
    let transport = FakeTransport::both(&first, &later);
    for args in [&["sync"][..], &["sync", "--profile", "work"], &["sync", "--profile", "aaaa"], &["tabs"]] {
        let got = run(&transport, &keep_rules(), args);
        assert!(got.code == exit::PROFILE && got.stderr.contains(STEP) && got.stdout.is_empty(), "{got:?}");
    }
    assert!(first.applied().is_empty() && later.applied().is_empty());

    // A name that only one of them has is a clear choice.
    later.change_hello(|hello| hello.name = "copy".into());
    assert_eq!(run(&transport, &keep_rules(), &["sync", "--profile", "work"]).code, exit::OK);
    assert!(!first.applied().is_empty() && later.applied().is_empty());
    let got = run(&transport, &keep_rules(), &["sync", "--profile", "copy"]);
    assert!(got.code == exit::PROFILE && got.stderr.contains(STEP), "{got:?}");
}

/// The numbers are a promise to scripts, and 0, 1 and 2 mean the same in most programs.
#[test]
fn exit_codes_of_the_connection() {
    let codes = [exit::OK, exit::FAILED, exit::USAGE, exit::PROTECTED, exit::PROFILE, exit::NOT_CONNECTED];
    assert_eq!(codes, [0, 1, 2, 3, 4, 5]);
    for command in ["tabs", "profiles"] {
        let got = run(&FakeTransport::default(), "", &[command]);
        assert!(got.code == exit::NOT_CONNECTED && got.stderr.contains("doctor"), "{got:?}");
    }
    for (protocol, want) in [(VERSION - 1, "reload button"), (VERSION + 1, "update this program")] {
        let browser = demo();
        browser.change_hello(|hello| hello.protocol = protocol);
        let got = run(&FakeTransport::only(&browser), "", &["tabs"]);
        assert!(got.code == exit::FAILED && got.stderr.contains(want) && got.stdout.is_empty(), "{got:?}");
    }
}

#[test]
fn a_wrong_command_line_changes_nothing() {
    let page = "https://example.com";
    let browser = demo();
    for args in [
        &["unknown"][..],
        &["tabs", "x"],
        &["tabs", "--nope"],
        &["tabs", "--match", page],
        &["close"],
        &["close", "abc"],
        &["close", "--yes", "1"],
        &["close", "--match", "example.com/**", "1"],
        &["close", "--match", "["],
        &["move", "1"],
        &["move", "1", "2", "3"],
        &["move", "1", "-2"],
        &["sync", "foo", "--dry-run"],
        &["sync", "--force"],
        &["group", "PR"],
        &["group", "", "3"],
        &["group", "--color", "magenta", "X", "3"],
        &["reload"],
        &["reload", "--group", "PR", "3"],
        &["unpin"],
        &["unpin", "x"],
        &["open"],
        &["open", "--group", "", page],
        &["open", "--color", "red", page],
        &["open", "--group", "X"],
        &["open", "--group", "X", "example.com"],
        &["open", "--group", "X", "--color", "magenta", page],
        &["install", "x"],
        &["install", "--browser", "safari"],
        &["uninstall", "x"],
        &["doctor", "x"],
        &["profiles", "x"],
        &["version", "x"],
        &["completion"],
        &["completion", "tcsh"],
        &["completion", "bash", "zsh"],
        &["help", "unknown"],
        &["unknown", "--help"],
    ] {
        let got = run(&FakeTransport::only(&browser), &keep_rules(), args);
        assert!(got.code == exit::USAGE && got.stdout.is_empty() && !got.stderr.is_empty(), "{args:?} {got:?}");
    }
    assert!(browser.ops().is_empty());
    // The command line is right, and the command fails.
    for args in [&["close", "99"][..], &["reload", "--group", "ABSENT"], &["install"], &["doctor"]] {
        assert_eq!(run(&FakeTransport::only(&browser), &keep_rules(), args).code, exit::FAILED, "{args:?}");
    }
}

/// Lists the keys of a JSON value with their paths, so that a change of the schema fails a test.
fn keys_of(value: &Value, prefix: &str, into: &mut BTreeSet<String>) {
    match value {
        Value::Object(members) => {
            for (key, inner) in members {
                into.insert(format!("{prefix}{key}"));
                keys_of(inner, &format!("{prefix}{key}."), into);
            }
        }
        Value::List(items) => items.iter().for_each(|inner| keys_of(inner, prefix, into)),
        _ => {}
    }
}

#[test]
fn the_json_keeps_its_fields() {
    let summary = "summary summary.closed summary.grouped summary.moved summary.opened summary.reloaded summary.unpinned tabs tabs.action tabs.group tabs.tab_id tabs.url";
    let close = format!("dry_run profile profile.id profile.name steps steps.group_id steps.index steps.kind steps.tab_ids steps.window_id {summary}");
    let open = format!("dry_run profile profile.id profile.name steps steps.color steps.group_id steps.index steps.kind steps.title steps.url steps.window_id {summary}");
    for (command, want) in [
        ("tabs --json", "active group_id id index pinned title url window_id"),
        (
            "groups --json",
            "color id tabs tabs.active tabs.group_id tabs.id tabs.index tabs.pinned tabs.title tabs.url tabs.window_id title window_id",
        ),
        ("profiles --json", "browser id name"),
        ("close --json 1", close.as_str()),
        ("open --json --group X https://example.com/new", open.as_str()),
        ("install --browser chrome --json", "dry_run files files.action files.path"),
        ("doctor --json", "checks checks.detail checks.name checks.next checks.ok ok program protocol version"),
    ] {
        let args: Vec<&str> = command.split(' ').collect();
        let mut keys = BTreeSet::new();
        keys_of(&json_of(&run(&FakeTransport::only(&demo()), "", &args)), "", &mut keys);
        assert_eq!(keys.into_iter().collect::<Vec<_>>().join(" "), want, "{command}");
    }
    let args = ["tabs", "--json", "--match", "absent.example.com/**"];
    assert_eq!(run(&FakeTransport::only(&demo()), "", &args).stdout, "[]\n");
}

#[test]
fn the_help_stands_in_every_place() {
    let browser = demo();
    let transport = FakeTransport::only(&browser);
    // Each run has its own folder for the rules file.
    let help = |args: &[&str]| {
        let got = run(&transport, "", args);
        assert_eq!((got.code, got.stderr.as_str()), (exit::OK, ""), "{args:?}");
        let without_path = |line: &str| match line.split_once("/tmp/") {
            Some((before, _)) => before.trim_end_matches("/private").to_string(),
            None => line.to_string(),
        };
        got.stdout.lines().map(without_path).collect::<Vec<_>>()
    };
    let whole = help(&["--help"]);
    for args in [&["help", "--help"][..], &["help"], &[]] {
        assert_eq!(help(args), whole, "{args:?}");
    }
    for command in command_names() {
        assert!(whole.iter().any(|line| line.starts_with(&format!("  {command} "))), "{command}");
        let want = help(&[command, "--help"]);
        assert!(want[0].starts_with(&format!("usage: marshal {command}")));
        for args in [&["help", command][..], &[command, "-h"], &[command, "1", "x", "--help"]] {
            assert_eq!(help(args), want, "{args:?}");
        }
        assert!(command == "completion" || want.contains(&"flags:".to_string()), "{command}");
    }
    assert!(browser.ops().is_empty());
    // After "--" it is an argument.
    assert_eq!(run(&transport, "", &["group", "--", "--help", "1"]).stdout, "grouped 1\n");
}

/// Titles and addresses come from web pages. A terminal must not obey what stands in them.
#[test]
fn no_control_character_reaches_the_terminal() {
    const EVIL: &str = "a\x1b]0;x\x07\x1b[2J\u{9b}2J\r\n\tb\x7f";
    let tab = Tab {
        id: 1,
        window_id: 1,
        group_id: 5,
        url: format!("https://example.com/{EVIL}"),
        title: EVIL.into(),
        ..Default::default()
    };
    let groups = vec![Group { id: 5, window_id: 1, title: EVIL.into(), color: EVIL.into() }];
    let browser = FakeBrowser::new("aaaa", &State { tabs: vec![tab], groups, last_window_id: 1 }).named(EVIL);
    browser.change_hello(|hello| hello.browser = EVIL.into());
    let other = FakeBrowser::new("bbbb", &State::default()).named(EVIL);
    let (one, two) = (FakeTransport::only(&browser), FakeTransport::both(&browser, &other));
    let rules = "protected: [\"a\"]";
    for args in [
        &["tabs"][..],
        &["groups"],
        &["profiles"],
        &["doctor"],
        &["close", "1"],
        &["close", "--dry-run", "--force", "1"],
        &["open", "--group", EVIL, "https://example.com/new"],
        &["open", "--force", "--group", EVIL, "https://example.com/new"],
        &["reload", "--group", EVIL, "1"],
        &["tabs", EVIL],
        &[EVIL],
    ] {
        for transport in [&one, &two] {
            for words in [&[][..], &["--json"]] {
                let args = if args[0] == EVIL { args.to_vec() } else { insert(args, words) };
                let got = run(transport, rules, &args);
                let text = got.stdout + &got.stderr;
                let bad = text.chars().find(|c| c.is_control() && !matches!(c, '\n' | '\t'));
                assert_eq!(bad, None, "{args:?}: {text:?}");
            }
        }
    }
    // Each tab stays one line with its columns, and the JSON has the title as it is.
    let Value::List(tabs) = json_of(&run(&one, "", &["tabs", "--json"])) else { panic!("a list is expected") };
    let got = run(&one, "", &["tabs"]);
    assert_eq!(got.stdout.lines().count(), tabs.len(), "{got:?}");
    assert!(got.stdout.lines().all(|line| line.matches('\t').count() == 3), "{got:?}");
    assert_eq!(tabs[0].text("title"), Ok(EVIL.into()));
}

/// A person reads these lines before `--yes`. No page may make its line look like the one of another tab.
#[test]
fn no_invisible_character_hides_a_tab() {
    let hidden = ["\u{202e}", "\u{2067}", "\u{200b}", "\u{200d}", "\u{feff}"];
    let text = hidden.concat();
    let shown = r"\u202e\u2067\u200b\u200d\ufeff";
    let url = format!("https://example.com/{text}moc");
    let tab = Tab { id: 1, window_id: 1, group_id: 5, url: url.clone(), title: text.clone(), ..Default::default() };
    let title = format!("👩\u{200d}💻{text}x");
    let groups = vec![Group { id: 5, window_id: 1, title: title.clone(), color: "blue".into() }];
    let browser = FakeBrowser::new("aaaa", &State { tabs: vec![tab], groups, last_window_id: 1 }).named(&text);
    let transport = FakeTransport::only(&browser);

    let (group, address) = (format!("👩\u{200d}💻{shown}x"), format!("https://example.com/{shown}moc"));
    let list = run(&transport, "", &["close", "--match", "example.com/**", "--dry-run"]);
    assert_eq!(list.stdout, format!("close\t1\t{group}\t{address}\nclosed 1 (dry run)\n"));
    assert_eq!(run(&transport, "", &["tabs"]).stdout, format!("1\t1\t{group}\t{address}\n"));
    let refused = run(&transport, "protected: [\"👩\"]", &["close", "1"]);
    assert!(refused.stderr.contains(&format!("\"{group}\"")), "{refused:?}");

    let rules = format!("groups:\n  - {{name: \"{text}\", match: [\"{text}://\"]}}\n");
    for args in [&["groups"][..], &["profiles"], &["doctor"], &["sync"], &["tabs", "--json"], &["groups", "--json"]] {
        let got = run(&transport, &rules, args);
        let output = (got.stdout + &got.stderr).replace("👩\u{200d}💻", "");
        assert!(!hidden.iter().any(|c| output.contains(c)), "{args:?}: {output:?}");
        assert!(output.contains(r"\u202e"), "{args:?}: {output:?}");
    }
    let Value::List(tabs) = json_of(&run(&transport, "", &["tabs", "--json"])) else { panic!("a list is expected") };
    assert_eq!((tabs[0].text("title"), tabs[0].text("url")), (Ok(text), Ok(url)));
}

/// The name of a profile with an end of a line must not add a line to the report.
#[test]
fn a_name_adds_no_line_to_the_report_of_the_doctor() {
    let browser = FakeBrowser::new("aaaa", &State::default()).named("a\nok       rules file: b");
    let got = run(&FakeTransport::only(&browser), "", &["doctor"]);
    assert_eq!(got.stdout.lines().filter(|line| line.starts_with("ok       rules file")).count(), 1, "{got:?}");
}
