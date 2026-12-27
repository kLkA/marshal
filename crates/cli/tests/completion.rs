//! Asks real shells for the words of a completion script. A shell that is not installed is skipped, and with
//! REQUIRE_SHELLS=1, as in CI, it is a failure.

use marshal_cli::completion::{script, Command, Flag, SHELLS};
use marshal_testing::TempDir;
use std::io::ErrorKind;
use std::process;

const BASH: &str = r#"source "$1"; shift
COMP_WORDS=("$@"); COMP_CWORD=$(($# - 1))
$(complete -p "$1" | sed 's/.*-F \([^ ]*\).*/\1/')
[[ ${#COMPREPLY[@]} -eq 0 ]] || printf '%s\n' "${COMPREPLY[@]}""#;

/// The functions of the completion system print their words here, so that no terminal is needed.
const ZSH: &str = r#"compdef() { function=$1 }
_describe() { [[ $1 == -o ]] && shift; local item; for item in "${(@P)2}"; do item=${item%%:*}; [[ $item == ${words[CURRENT]}* ]] && print -r -- $item; done }
_files() { local file; for file in ${words[CURRENT]}*(N); do print -r -- $file; done }
_message() { }
source "$1"; shift
words=("$@"); CURRENT=$#
$function; true"#;

const FISH: &str = r"source $argv[1]; complete -C (string join ' ' -- $argv[2..-1]) | string split -f1 \t; true";

/// Returns the sorted words that the shell offers for the last one of the line, or `None` when it is not installed.
fn words(dir: &TempDir, shell: &str, script: &str, line: &[&str]) -> Option<String> {
    let file = dir.write("scripts/script", script);
    let options = match shell {
        "bash" => &["--noprofile", "--norc", "-c", BASH, "bash"][..],
        "zsh" => &["-f", "-c", ZSH, "zsh"],
        _ => &["--no-config", "-c", FISH],
    };
    let output = process::Command::new(shell).args(options).arg(file).args(line).current_dir(dir.path()).output();
    let output = match output {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            assert!(std::env::var_os("REQUIRE_SHELLS").is_none_or(|value| value.is_empty()), "{shell} is missing");
            return None;
        }
        output => output.unwrap(),
    };
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && errors.is_empty(), "{shell} {line:?}: {errors}");
    let text = String::from_utf8(output.stdout).unwrap();
    // fish also offers the short flags at a single hyphen.
    let is_short = |word: &str| shell == "fish" && word.len() == 2 && word.starts_with('-');
    let mut words: Vec<&str> = text.lines().filter(|word| !is_short(word)).collect();
    words.sort();
    Some(words.join(" "))
}

fn commands() -> Vec<Command> {
    let flag = |name: &str, help: &str, value: bool| Flag {
        name: name.into(),
        help: help.into(),
        value,
        ..Default::default()
    };
    let command = |name: &str, help: &str| Command { name: name.into(), help: help.into(), ..Default::default() };
    let flags = vec![
        Flag { words: vec!["text", "json"], ..flag("format", "form of the output", true) },
        flag("json", "print \"JSON\"", false),
        flag("name", "a name", true),
        Flag { file: true, ..flag("o", "file for the output", true) },
        Flag { file: true, ..flag("rules", "read the rules from this file", true) },
    ];
    vec![
        Command { flags, ..command("show", "read a thing: it's here and costs $5") },
        command("plan send", "plan a message"),
        command("plan set", "plan a set"),
        Command { file: true, ..command("check", "") },
        Command { words: SHELLS.to_vec(), ..command("completion", "") },
    ]
}

#[test]
fn the_words_in_each_place() {
    let dir = TempDir::new();
    dir.write("rules one.yaml", "");
    let version = Flag { name: "version".into(), ..Default::default() };
    let root = [version, Flag { name: "timeout".into(), value: true, ..Default::default() }];
    for shell in SHELLS {
        let script = script(shell, "my-tool", &root, &commands()).unwrap();
        for (line, want) in [
            ("", "check completion help plan show"),
            ("p", "plan"),
            ("--v", "--version"),
            ("-", "--help --timeout --version"),
            ("plan", "plan"),
            ("plan ", "send set"),
            ("plan se", "send set"),
            ("plan --help sen", "send"),
            ("help ", "check completion help plan show"),
            ("help plan s", "send set"),
            ("--timeout 5s pl", "plan"),
            ("--timeout ", ""),
            ("show --", "--format --help --json --name --rules"),
            ("show --name plan --j", "--json"),
            ("show --format ", "json text"),
            ("show --format j", "json"),
            ("show --name ", ""),
            ("show 7 ", ""),
            ("show --rules ru", "rules one.yaml"),
            ("show -o ru", "rules one.yaml"),
            ("plan send --", "--help"),
            ("check ru", "rules one.yaml"),
            ("check --", "--help"),
            ("completion ", "bash fish zsh"),
            ("nothing ", "check completion help plan show"),
        ] {
            let line: Vec<&str> = ["my-tool"].into_iter().chain(line.split(' ')).collect();
            let Some(got) = words(&dir, shell, &script, &line) else { break };
            assert_eq!(got, want, "{shell} {line:?}");
        }
        // bash cuts a word at "=".
        for (line, want) in
            [(["my-tool", "show", "--format", "=", "te"], "text"), (["my-tool", "--timeout", "=", "5s", "pl"], "plan")]
        {
            if shell == "bash" {
                assert_eq!(words(&dir, shell, &script, &line).as_deref().unwrap_or(want), want, "{line:?}");
            }
        }
    }
    assert!(script("tcsh", "my-tool", &root, &commands()).is_err());
}
