# Changelog

## Unreleased

- **Changed exit code.** `marshal` without a command prints the help on the standard output and ends with 0. Before, it printed the help on the
  standard error and ended with 2. A script that calls `marshal` with an empty variable no longer gets an error.

## 0.0.5 - 2026-12-27

- **`sync` closes a duplicate in another window.** When a tab without a group and a tab of the window with the most tabs show the same page
  and only the fragment (`#section`) differs, one of them is closed. Up to 0.0.4 both stayed open. The active tab stays before the other one,
  and pinned tabs are never closed. Tabs with exactly the same URL in two windows stay, as before.
- **`open` works in a profile without a window.** It opens one in the background and puts all pages of the call into it. This needs the
  new extension: with an old one, `open` still fails in such a profile.
- **An unknown key inside a group of the rules file is an error with its line.** Up to 0.0.4 `colour: red` was ignored and the group became
  grey. When the error names a key now, correct it or delete it. Until then every command that changes tabs stops.
- With `protection: relaxed`, `sync` moves a protected group to the right only in a window where it changes something else too.
- [Rules file](docs/rules.md) has an example for `relaxed`.
- To update: run the line of the [installation](README.md#installation), then `marshal install`, and click the reload button of `marshal` in
  `chrome://extensions`.

## 0.0.4 - 2026-12-27

A security fix. Please update.

- **A page could hide behind invisible characters.** Up to 0.0.3 only control characters were shown as codes. Direction marks such as
  U+202E, zero-width characters and other invisible ones in the name of a group, an address or the name of a profile went to the terminal
  as they were. So a tab could look like another one, also in the list of `close --match --dry-run` that you read before `--yes`. Now each
  of them is shown as `\u202e` and so on. The joiner and the picture sign stay inside an emoji. Some languages use such characters inside
  words, and there the text shows the code too.
- `--json` writes these characters as codes. The value stays exactly the same.
- `doctor` indents the second and later lines of a message, so the name of a profile cannot add a check to the report.
- `sync` with many tabs and many rules is much faster: each address is compared with each mask only once.
- To update: run the line of the [installation](README.md#installation), then `marshal install`, and click the reload button of `marshal` in
  `chrome://extensions`.

## 0.0.3 - 2026-12-27

The program is written in Rust now. The commands, flags, exit codes, the rules file, the folders and the protocol stay the same,
and a command and a host of older versions and of 0.0.3 work together.

- **The Go library is gone.** The packages `github.com/klka/marshal` and `github.com/klka/marshal/rules` stay available in the version
  v0.0.2 and get no more changes. The Rust crates `marshal-client` and `marshal-rules` replace them, see
  [Rust library](docs/library.md). From another language, call the commands with `--json`.
- To build the program you need Rust 1.86 in place of Go: `cargo install --git https://github.com/kLkA/marshal marshal`.
  `go install` works only up to v0.0.2. The line with `install.sh` stays the same.
- `marshal version --json` has `rust` with the version of the compiler in place of `go`.
- A control character in a title, an address or a name is shown as `\x1b` and so on, and with `--json` always as a code. A page cannot
  control your terminal with its title any more.
- The text of an error in the YAML or JSON syntax is another one. The line in the file and the exit code are the same.
- `install` replaces each file in one step, so the browser never reads half of a file.
- To update: run the line of the [installation](README.md#installation), then `marshal install`, and click the reload button of `marshal` in
  `chrome://extensions`.

## 0.0.2 - 2026-12-27

- One line installs the program, and later updates it, without Git and Go:
  `curl -fsSL https://raw.githubusercontent.com/kLkA/marshal/main/install.sh | sh`. It checks the SHA-256 of the download.
- A release has programs for macOS and Linux, on arm64 and x86_64, and their checksums.
- To update from 0.0.1: run the line, then `marshal install`, and click the reload button of `marshal` in `chrome://extensions`.

## 0.0.1 - 2026-12-26

The first version.

- `sync` applies a rules file: it closes duplicates, puts tabs into groups by URL masks and orders the tab strip.
- `tabs`, `groups`, `open`, `group`, `move`, `reload`, `unpin` and `close` do one thing each. `tabs` and `close` take a mask.
- `open` without `--group` puts a page into the group that the rules file names for it. A page that fits no rule gets no group.
- Groups with a protected title are not touched without `--force`.
- Every command that changes tabs has `--dry-run` and `--json`.
- Several browser profiles, each with an id and a name.
- `install`, `uninstall` and `doctor` for Chrome, Chrome Beta, Chromium, Brave, Edge and Vivaldi on macOS and Linux.
- `marshal version` and `marshal --version`: the version, the commit, the Go version and the system, also as JSON.
- `marshal <command> --help` explains one command with its flags and an example.
- Exit code 0 is a success, 1 a failure, 2 a wrong command line. A protected group is 3, a question of profiles 4, and 5 means
  that no browser is connected.
- `marshal completion bash`, `zsh` or `fish`: a script that completes commands and flags with the Tab key.
- The Go packages `marshal` (messages and client) and `marshal/rules` (planner and guard).
- A plugin for Claude Code and Codex with a skill for AI agents. It also leads through the setup.
- The extension can use no network, and no other extension or web page can send it a message.
