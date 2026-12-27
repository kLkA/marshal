//! The real program with a real host: the use cases of the documentation in a shell, the version and the end of a pipe.

mod machine;

use machine::{Machine, PROGRAM};
use marshal_client::json;
use marshal_client::{Group, State, Tab, NO_GROUP};
use marshal_testing::{read_repository, tabs_of, FakeBrowser, TempDir};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Stdio;

/// One command of the page and the output that the page shows.
struct Transcript {
    command: String,
    output: String,
}

/// Returns the contents of the code blocks of a language.
fn blocks<'a>(section: &'a str, language: &str) -> Vec<&'a str> {
    let start = format!("```{language}\n");
    section.split(start.as_str()).skip(1).filter_map(|rest| rest.split("```").next()).collect()
}

fn transcripts(section: &str) -> Vec<Transcript> {
    let mut found = Vec::new();
    for block in blocks(section, "console") {
        for part in format!("\n{block}").split("\n$ ").skip(1) {
            let (command, output) = part.split_once('\n').unwrap_or((part, ""));
            let output = output.strip_suffix('\n').unwrap_or(output);
            found.push(Transcript { command: command.into(), output: output.into() });
        }
    }
    found
}

/// Makes a state from the output of `marshal tabs`.
fn state_from(output: &str) -> State {
    let mut state = State { last_window_id: 1, ..Default::default() };
    for (index, line) in output.lines().enumerate() {
        let columns: Vec<&str> = line.split('\t').collect();
        let [id, window_id, title, url] = columns[..] else { panic!("{line:?}") };
        let (id, window_id, index) = (id.parse().unwrap(), window_id.parse().unwrap(), index as i64);
        let mut group_id = NO_GROUP;
        if !title.is_empty() {
            let known = state.groups.iter().find(|group| group.title == title).map(|group| group.id);
            group_id = known.unwrap_or(500 + index);
            if known.is_none() {
                let group = Group { id: group_id, window_id, title: title.into(), color: "grey".into() };
                state.groups.push(group);
            }
        }
        state.tabs.push(Tab { id, window_id, index, group_id, url: url.into(), ..Default::default() });
    }
    state
}

/// Makes the browsers and the files that a section starts with: the output of its first `marshal tabs` are the tabs, `marshal
/// profiles` the profiles, `cat` a file, and the yaml block the rules.
fn browsers_of(machine: &Machine, section: &str, commands: &[Transcript]) -> Vec<FakeBrowser> {
    if let Some(rules) = blocks(section, "yaml").first() {
        machine.home.write(".config/marshal/rules.yaml", rules);
    }
    let start = tabs_of(1, &[(1, NO_GROUP, "https://start.example.com/")]);
    let mut state = State { tabs: start, last_window_id: 1, ..Default::default() };
    let mut names = BTreeMap::from([("5f0c2d9a71b3e846", "")]);
    for Transcript { command, output } in commands {
        if command == "marshal tabs" && state.tabs[0].id == 1 {
            state = state_from(output);
        } else if command == "marshal profiles" {
            names = output
                .lines()
                .map(|line| line.split('\t').collect())
                .map(|columns: Vec<_>| (columns[1], columns[0]))
                .collect();
        } else if command.contains(" > ") {
            // A file that a command before has written is not part of the scene.
            break;
        } else if let Some(file) = command.strip_prefix("cat ") {
            machine.home.write(file, &format!("{output}\n"));
        }
    }
    names.into_iter().map(|(id, name)| FakeBrowser::new(id, &state).named(name)).collect()
}

#[test]
fn the_use_cases_show_the_real_output() {
    let page = read_repository("docs/use-cases.md");
    let readme = read_repository("README.md");
    let folder = Path::new(PROGRAM).parent().unwrap().display().to_string();
    let path = format!("{folder}:{}", std::env::var("PATH").unwrap());
    let sections: Vec<&str> = page.split("\n## ").skip(1).collect();
    for section in &sections {
        let title = section.lines().next().unwrap();
        let commands = transcripts(section);
        assert!(commands.len() >= 3, "{title}: only {} commands were found", commands.len());
        let machine = Machine::new();
        let browsers = browsers_of(&machine, section, &commands);
        let count = browsers.len();
        let _connections: Vec<_> = browsers.into_iter().map(|browser| machine.connect(browser)).collect();
        machine.wait_for_profiles(count);
        for Transcript { command, output } in &commands {
            // One pipe for both, so that the order of the lines is the one of a terminal.
            let line = format!("{{ {command}\n}} 2>&1");
            let got = machine.command("/bin/sh").args(["-c", &line]).env("PATH", &path).output().unwrap();
            let got = String::from_utf8(got.stdout).unwrap();
            assert_eq!(got.strip_suffix('\n').unwrap_or(&got), output, "{title}: $ {command}");
        }

        let anchor = format!("#{})", title.to_lowercase().replace(' ', "-"));
        assert!(readme.contains(&format!("(docs/use-cases.md{anchor}")), "the README has no link to {title:?}");
        assert!(page.contains(&format!("({anchor}")), "the list at the top has no link to {title:?}");
    }
    assert_eq!(readme.matches("(docs/use-cases.md#").count(), sections.len());
}

#[test]
fn the_version_of_the_program() {
    let machine = Machine::new();
    let (code, line) = machine.run(&["version"]);
    let start = concat!("marshal v", env!("CARGO_PKG_VERSION"), ", ");
    assert!(code == 0 && line.starts_with(start) && line.contains(", rust 1."), "{line}");
    assert_eq!(machine.run(&["--version"]), (0, line.clone()));
    let (_, report) = machine.run(&["--version", "--json"]);
    let report = json::parse(&report).unwrap();
    let system = format!("{}/{}", report.text("os").unwrap(), report.text("arch").unwrap());
    assert!(line.contains(&system), "{line}");
    assert_eq!(report.number("protocol"), Ok(2));
}

/// Without the signal a shell would not see that `marshal ... | head -1` was cut off.
#[test]
fn a_reader_that_is_gone_ends_the_program() {
    use std::os::unix::process::ExitStatusExt;
    let machine = Machine::new();
    let mut child = machine.command("/bin/sh");
    child.args(["-c", "sleep 0.2; exec \"$0\" --help", PROGRAM]).stdout(Stdio::piped());
    let mut child = child.spawn().unwrap();
    drop(child.stdout.take());
    assert_eq!(child.wait().unwrap().signal(), Some(13));
}

#[test]
fn the_program_needs_a_home() {
    let dir = TempDir::new();
    let run = |args: &[&str]| {
        let mut command = std::process::Command::new(PROGRAM);
        command.env_clear().current_dir(dir.path()).args(args).output().unwrap()
    };
    let output = run(&["tabs"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("$HOME"));
}
