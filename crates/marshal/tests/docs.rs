//! Runs the commands of the README and of the pages in `docs`, and compares the output. It also holds the files together that
//! must say the same.

use marshal::{EXAMPLE_RULES, EXTENSION, SKILL};
use marshal_cli::{command_names, exit, forms, App, Build};
use marshal_client::json::{self, Value};
use marshal_client::{Group, State, NO_GROUP, VERSION};
use marshal_setup::{browser_names, extension, Paths};
use marshal_testing::{read_repository, tabs_of, FakeBrowser, FakeTransport, TempDir};
use std::fs;

const DOCS_HOME: &str = "/home/ada";
/// The end of the line that makes the first rules file.
const COPY_RULES: &str = "main/examples/rules.yaml -o ~/.config/marshal/rules.yaml";

/// Returns the code blocks of these languages. A block in a list loses its indentation.
fn blocks(page: &str, languages: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    let mut lines = page.lines();
    while let Some(line) = lines.next() {
        let Some((indentation, language)) = line.split_once("```") else { continue };
        if !indentation.trim().is_empty() {
            continue;
        }
        let block: Vec<&str> = lines
            .by_ref()
            .take_while(|line| line.trim() != "```")
            .map(|line| line.strip_prefix(indentation).unwrap_or(line))
            .collect();
        if languages.contains(&language) {
            found.push(block.join("\n") + "\n");
        }
    }
    found
}

/// The computer of the documents: Chrome with eight tabs, and the example rules.
struct Computer {
    home: TempDir,
    browser: FakeBrowser,
}

impl Computer {
    fn new() -> Self {
        let tabs = tabs_of(
            1,
            &[
                (101, NO_GROUP, "https://docs.example.com/guide/install"),
                (102, NO_GROUP, "https://code.example.com/acme/site/pull/12"),
                (103, NO_GROUP, "https://news.example.com/today"),
                (104, 11, "https://blog.example.com/long-article"),
                (105, NO_GROUP, "https://ci.example.com/acme/site/runs/481"),
                (106, NO_GROUP, "https://code.example.com/acme/site/pull/12#comment-3"),
                (107, NO_GROUP, "https://mail.example.com/inbox"),
                (108, NO_GROUP, "https://docs.example.com/api/tabs"),
            ],
        );
        let groups = vec![Group { id: 11, window_id: 1, title: "keep: reading".into(), color: "grey".into() }];
        let browser = FakeBrowser::new("5f0c2d9a71b3e846", &State { tabs, groups, last_window_id: 1 });
        let home = TempDir::new();
        home.write(".config/google-chrome/Local State", "");
        let computer = Computer { home, browser };
        computer.copy_rules();
        computer
    }

    fn copy_rules(&self) {
        self.home.write(".config/marshal/rules.yaml", EXAMPLE_RULES);
    }

    /// Runs a command line of the documents and returns the exit code and the whole output.
    fn run(&self, line: &str) -> (i32, String) {
        let config = self.home.path().join(".config");
        let transport = FakeTransport::only(&self.browser);
        let app = App {
            transport: &transport,
            build: Build { version: concat!("v", env!("CARGO_PKG_VERSION")).into(), ..Default::default() },
            rules_path: config.join("marshal/rules.yaml").display().to_string(),
            paths: Paths {
                os: "linux".into(),
                binary: self.home.path().join(".local/bin/marshal"),
                socket_dir: config.join("marshal/run"),
                config_dir: config,
                extension: EXTENSION,
            },
        };
        let answer = app.run(&arguments(line)[1..]);
        let output = answer.stdout + &answer.stderr;
        (answer.code, output.replace(&self.home.path().display().to_string(), DOCS_HOME))
    }
}

/// Splits a command line. Only double quotes are used in the documents.
fn arguments(line: &str) -> Vec<String> {
    let parts = line.split('"').enumerate();
    let words = parts.flat_map(|(position, part)| match position % 2 {
        0 => part.split_whitespace().map(str::to_string).collect(),
        _ => vec![part.to_string()],
    });
    words.collect()
}

/// Each page is run on a new computer. When it has the step that copies the rules, there is no rules file before it.
#[test]
fn the_pages_show_the_real_output() {
    let mut commands = 0;
    for path in ["README.md", "docs/guide.md", "docs/commands.md", "docs/rules.md"] {
        let page = read_repository(path);
        let computer = Computer::new();
        if page.contains(COPY_RULES) {
            fs::remove_file(computer.home.path().join(".config/marshal/rules.yaml")).unwrap();
        }
        for block in blocks(&page, &["console", "sh"]) {
            if block.contains(COPY_RULES) {
                computer.copy_rules();
            }
            for part in format!("\n{block}").split("\n$ ").skip(1) {
                let (line, want) = part.split_once('\n').unwrap();
                let (_, got) = computer.run(line);
                assert_eq!(got.trim(), want.trim(), "{path}: $ {line}");
                commands += 1;
            }
        }
    }
    assert!(commands >= 15, "only {commands} commands were found");
}

/// Each command of a sh block runs on a new computer and must succeed.
#[test]
fn the_commands_of_the_pages_work() {
    let mut commands = 0;
    for path in [
        "README.md",
        "docs/guide.md",
        "docs/commands.md",
        "docs/rules.md",
        "docs/library.md",
        "CONTRIBUTING.md",
        "SECURITY.md",
        "skills/marshal/SKILL.md",
    ] {
        for line in blocks(&read_repository(path), &["sh"]).join("").lines() {
            if line.starts_with("marshal ") {
                let (code, output) = Computer::new().run(line);
                assert_eq!(code, exit::OK, "{path}: {line}: {output}");
                commands += 1;
            }
        }
    }
    assert!(commands >= 10, "only {commands} commands were found");
}

#[test]
fn the_examples_of_the_help_work() {
    for command in command_names() {
        let (_, help) = Computer::new().run(&format!("marshal {command} --help"));
        let example = help.split_once("\nexample:\n").unwrap().1.trim();
        assert!(example.starts_with(&format!("marshal {command}")), "{example}");
        let (code, output) = Computer::new().run(example);
        assert!(code == exit::OK || command == "doctor", "{example}: {output}");
    }
}

/// The version stands in Cargo.toml. The browser needs it in the manifest of the extension, and the other files name it. A
/// plugin is updated only when its version changes.
#[test]
fn one_version() {
    let version = env!("CARGO_PKG_VERSION");
    let field = format!("\"version\": \"{version}\"");
    for (path, want) in [
        ("extension/manifest.json", field.clone()),
        (".claude-plugin/plugin.json", field.clone()),
        ("plugin.json", field),
        ("docs/guide.md", format!("marshal v{version}, protocol ")),
        ("docs/library.md", format!("tag = \"v{version}\"")),
    ] {
        assert!(read_repository(path).contains(&want), "{path} does not have {want:?}");
    }
    // An entry without a date is not released yet.
    let changes = read_repository("CHANGELOG.md");
    let newest = changes.lines().find(|line| line.starts_with("## ") && line.contains(" - 20"));
    assert!(newest.is_some_and(|line| line.starts_with(&format!("## {version} - "))), "{newest:?} is not {version}");
    assert!(SKILL.contains(&format!("needs `marshal` v{version} or later")));
    for path in [".claude-plugin/marketplace.json", ".agents/plugins/marketplace.json"] {
        assert!(!read_repository(path).contains("\"version\""), "{path} has a version of its own");
    }
}

#[test]
fn the_tables_are_complete() {
    let table = read_repository("docs/commands.md");
    for form in forms() {
        assert!(table.contains(&format!("\n| `{form}` |")), "the table of commands has no line for {form:?}");
    }
    let table = read_repository("docs/browsers.md");
    for name in browser_names() {
        assert!(table.contains(&format!("| `{name}` |")), "the table of browsers has no line for {name:?}");
    }
}

#[test]
fn the_library_page_shows_the_example() {
    let example = read_repository("examples/library.rs");
    let (_, code) = example.split_once('\n').unwrap();
    assert_eq!(blocks(&read_repository("docs/library.md"), &["rust"]), [code]);
}

fn extension_file(name: &str) -> String {
    let (_, content) = EXTENSION.iter().find(|(file, _)| *file == name).unwrap();
    String::from_utf8(content.to_vec()).unwrap()
}

#[test]
fn the_program_and_the_extension_agree() {
    let script = extension_file("background.js");
    assert!(script.contains(&format!("\"{}\"", extension::HOST_NAME)));
    assert!(script.contains(&format!("PROTOCOL_VERSION = {VERSION};")));
    // Every file of the folder is inside the program.
    let folder = fs::read_dir(marshal_testing::repository("extension")).unwrap();
    assert_eq!(folder.count(), EXTENSION.len());
}

/// What the extension cannot do is a promise to the person who loads it. The browser enforces it by the manifest.
#[test]
fn the_manifest_gives_nothing_more() {
    let manifest = json::parse(&extension_file("manifest.json")).unwrap();
    let id = extension::ID;
    let checked = [
        ("permissions", r#"["tabs","tabGroups","nativeMessaging","alarms","storage"]"#.to_string()),
        ("incognito", "\"not_allowed\"".into()),
        // Only its own id: no other extension and no web page can send a message. For an empty list Chrome shows an error
        // button next to the extension.
        ("externally_connectable", format!("{{\"ids\":[\"{id}\"]}}")),
        (
            "content_security_policy",
            "{\"extension_pages\":\"default-src 'none'; script-src 'self'; connect-src 'none'; form-action 'none'; base-uri 'none'\"}".into(),
        ),
        // Only the key can give the id. The browser derives the id from it.
        ("key", format!("\"{KEY}\"")),
    ];
    for (name, want) in &checked {
        assert_eq!(manifest.get(name).map(Value::to_message).as_ref(), Some(want), "{name}");
    }
    let known =
        ["manifest_version", "name", "version", "description", "minimum_chrome_version", "background", "options_ui"];
    let Value::Object(members) = &manifest else { panic!("the manifest is an object") };
    for (key, _) in members {
        let is_checked = checked.iter().any(|(name, _)| name == key);
        assert!(
            is_checked || known.contains(&key.as_str()),
            "the manifest has the key {key:?}, which can open a new way"
        );
    }
}

/// The test of the extension in Node.js computes the id from this key.
const KEY: &str = "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAlWQdXC4b6Iyp3Y5qprxah+XtHnGWCAwf6sA+jH5MYb2qcC2WfBmCccSYJTWUYndKTuwekT0y8+Kv5gIdo25Pnu+MGKgRHXqswAVgt5CZQs3AH92LAXqkHJgBOSmGJTgQQab3u5i+xF80kTa1C/0Z46j/gReEzV2Q3yC09Dh8XmhWhzwh/DugfoFyjbrKxtrehGqau+NgbMBJfgh54Rcu841d0r6YYqoM1i6tusOLbl4tM7sRJpYdg8KnOCkw4Ez/iwxqrKN2Bp6OsFPmKft4+LBxSUR459W3FV4jVt3AfkPN/1N06JjXx7BXxxYB6JSnZeIO62CSXQZuN/PI1brICQIDAQAB";

/// SECURITY.md: nothing listens on a network port, and the program opens no connection to the network.
#[test]
fn no_part_uses_the_network() {
    let crates = marshal_testing::repository("crates");
    for entry in fs::read_dir(crates).unwrap().flatten() {
        let source = entry.path().join("src");
        for file in fs::read_dir(source).unwrap().flatten() {
            let code = fs::read_to_string(file.path()).unwrap();
            for word in ["TcpStream", "TcpListener", "UdpSocket"] {
                assert!(!code.contains(word), "{} has {word}", file.path().display());
            }
        }
    }
}
