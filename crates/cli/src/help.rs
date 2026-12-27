use crate::flags::Flags;
use crate::{change, exit, read, setup, version, App, Call, Failure};

/// One command: its help, its flags and what it does.
pub(crate) struct Command {
    pub name: &'static str,
    pub forms: &'static [&'static str],
    pub summary: &'static str,
    pub details: &'static str,
    /// The arguments of an example. The help writes the program and the command before it.
    pub example: &'static str,
    /// The number of arguments.
    pub least: usize,
    pub most: Option<usize>,
    define: fn(&App, &mut Flags),
    pub run: fn(&mut Call) -> Result<(), Failure>,
}

impl Command {
    pub fn flags(&self, app: &App) -> Flags {
        let mut flags = Flags::new(self.name);
        (self.define)(app, &mut flags);
        flags
    }
}

/// The names of all commands.
pub fn command_names() -> Vec<&'static str> {
    COMMANDS.iter().map(|command| command.name).collect()
}

/// The forms of all commands, such as `move <tab-id> <index>`.
pub fn forms() -> Vec<&'static str> {
    COMMANDS.iter().flat_map(|command| command.forms).copied().collect()
}

pub(crate) static COMMANDS: [Command; 15] = [
    Command {
        name: "install",
        forms: &["install [--browser <name>]... [--force] [--dry-run] [--json]"],
        summary: "write the extension to a folder and register this program in the browsers",
        details: "Without --browser it takes every supported browser that was started on this computer.\nRun it once, after each update, and after you move the program.\nIt does not replace the registration of another marshal program without --force.",
        example: "--dry-run",
        least: 0,
        most: Some(0),
        define: setup::install_flags,
        run: setup::install,
    },
    Command {
        name: "uninstall",
        forms: &["uninstall [--dry-run] [--json]"],
        summary: "remove what install wrote; the rules file stays",
        details: "",
        example: "--dry-run",
        least: 0,
        most: Some(0),
        define: setup::uninstall_flags,
        run: setup::uninstall,
    },
    Command {
        name: "doctor",
        forms: &["doctor [--json]"],
        summary: "check the installation and print the next step",
        details: "",
        example: "",
        least: 0,
        most: Some(0),
        define: |_, flags| read::json_flag(flags),
        run: setup::doctor,
    },
    Command {
        name: "profiles",
        forms: &["profiles [--json]"],
        summary: "print the connected browser profiles",
        details: "Columns: name, id, browser, problem. Set the name in the options of the extension.",
        example: "--json",
        least: 0,
        most: Some(0),
        define: |_, flags| read::json_flag(flags),
        run: read::profiles,
    },
    Command {
        name: "tabs",
        forms: &["tabs [--match <mask>] [--json]"],
        summary: "print the tabs",
        details: "Columns: tab id, window id, group title, URL.",
        example: "--match \"docs.example.com/**\"",
        least: 0,
        most: Some(0),
        define: read::tabs_flags,
        run: read::tabs,
    },
    Command {
        name: "groups",
        forms: &["groups [--json]"],
        summary: "print the tab groups with their tabs",
        details: "",
        example: "--json",
        least: 0,
        most: Some(0),
        define: read::groups_flags,
        run: read::groups,
    },
    Command {
        name: "sync",
        forms: &["sync [--dry-run] [--json] [--rules <file>]"],
        summary: "apply the rules file: close duplicates, group and order the tabs",
        details: "Tabs without a group in other windows move to the window with the most tabs.\nPinned tabs and protected groups are never touched. Use --dry-run first.",
        example: "--dry-run",
        least: 0,
        most: Some(0),
        define: change::sync_flags,
        run: change::sync,
    },
    Command {
        name: "open",
        forms: &["open <url>...", "open --group <title> [--color <color>] <url>..."],
        summary: "open URLs in the background in a group, or reload them when they are there",
        details: "Without --group a page goes into the group that the rules file names for it, or stays without a group.\nA tab outside that group is never reloaded.\nColumns: action, tab id, group title, URL.",
        example: "--group News https://news.example.com/today",
        least: 1,
        most: None,
        define: change::open_flags,
        run: change::open,
    },
    Command {
        name: "group",
        forms: &["group [--color <color>] <title> <tab-id>..."],
        summary: "put tabs into a group",
        details: "The group is looked up in the window of the first tab and is created when it does not exist.",
        example: "--color cyan Today 103",
        least: 2,
        most: None,
        define: change::group_flags,
        run: change::group,
    },
    Command {
        name: "move",
        forms: &["move <tab-id> <index>"],
        summary: "move a tab to an index in its window",
        details: "The first index is 0. The index -1 is the end of the window.",
        example: "103 -1",
        least: 2,
        most: Some(2),
        define: change::common_flags,
        run: change::move_tab,
    },
    Command {
        name: "reload",
        forms: &["reload <tab-id>...", "reload --group <title>"],
        summary: "reload tabs, or every tab of a group",
        details: "",
        example: "101 102",
        least: 0,
        most: None,
        define: change::reload_flags,
        run: change::reload,
    },
    Command {
        name: "unpin",
        forms: &["unpin <tab-id>..."],
        summary: "unpin tabs, so that sync and group can take them",
        details: "",
        example: "101",
        least: 1,
        most: None,
        define: change::common_flags,
        run: change::unpin,
    },
    Command {
        name: "close",
        forms: &["close <tab-id>...", "close --match <mask> --dry-run", "close --match <mask> --yes"],
        summary: "close tabs",
        details: "With tab ids it closes at once. --match needs --dry-run, which shows the tabs, or --yes, which closes them.",
        example: "--match \"news.example.com/**\" --dry-run",
        least: 0,
        most: None,
        define: change::close_flags,
        run: change::close,
    },
    Command {
        name: "completion",
        forms: &["completion <shell>"],
        summary: "print the script that completes commands and flags in bash, zsh or fish",
        details: "The first lines of the script say how to load it. It never asks the browser.",
        example: "bash",
        least: 1,
        most: Some(1),
        define: |_, _| {},
        run: setup::completion,
    },
    Command {
        name: "version",
        forms: &["version [--json]"],
        summary: "print the version, the commit and the system",
        details: "",
        example: "",
        least: 0,
        most: Some(0),
        define: |_, flags| read::json_flag(flags),
        run: version::version,
    },
];

/// The help of the program.
pub(crate) fn overview(rules_path: &str) -> String {
    let width = COMMANDS.iter().map(|command| command.name.len()).max().unwrap_or_default() + 3;
    let line = |command: &Command| format!("  {:width$}{}\n", command.name, command.summary);
    let table: String = COMMANDS.iter().map(line).collect();
    let (ok, failed, usage) = (exit::OK, exit::FAILED, exit::USAGE);
    let (protected, profile, not_connected) = (exit::PROTECTED, exit::PROFILE, exit::NOT_CONNECTED);
    format!(
        "marshal controls the tabs and tab groups of a Chrome browser from the terminal.

usage: marshal <command> [flags] [arguments]

commands:
{table}
Flags stand before the arguments. \"marshal <command> --help\" explains one command with an example.
Every command that changes tabs has --dry-run, --json, --profile and --rules.

rules file: {rules_path}

exit codes:
  {ok}   success
  {failed}   failure: an unknown tab, a wrong rules file, another version, a problem found
      by doctor, or the browser refused a step or did not answer in time
  {usage}   wrong command line
  {protected}   the command would touch a protected group; nothing was changed
  {profile}   several profiles are connected, two of them have one id, or none has the
      name of --profile
  {not_connected}   no browser with the extension is connected
"
    )
}

/// The help of one command.
pub(crate) fn of_command(command: &Command, flags: &Flags) -> String {
    let mut out: String = command.forms.iter().map(|form| format!("usage: marshal {form}\n")).collect();
    let (first, rest) = command.summary.split_at(1);
    out += &format!("\n{}{rest}.\n", first.to_uppercase());
    if !command.details.is_empty() {
        out += &format!("{}\n", command.details);
    }
    if !flags.all().is_empty() {
        out += "\nflags:\n";
    }
    for flag in flags.all() {
        let (value, usage) = flag.value_and_usage();
        let value = if value.is_empty() { String::new() } else { format!(" <{value}>") };
        out += &format!("  --{}{value}\n        {usage}", flag.name);
        if !flag.is_switch() && !flag.default.is_empty() {
            out += &format!(" (default {})", flag.default);
        }
        out.push('\n');
    }
    out + &format!("\nexample:\n  {}\n", format!("marshal {} {}", command.name, command.example).trim_end())
}
