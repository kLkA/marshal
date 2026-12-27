# Changelog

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
