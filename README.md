# marshal

[![test](https://github.com/kLkA/marshal/actions/workflows/test.yml/badge.svg)](https://github.com/kLkA/marshal/actions/workflows/test.yml)
[![release](https://img.shields.io/github/v/release/kLkA/marshal)](https://github.com/kLkA/marshal/releases)

marshal is a command and a Rust library for the tabs and tab groups of your browser. It lists, opens, groups, moves,
reloads and closes tabs from a terminal, a script or an AI agent. `marshal sync` tidies the whole tab strip by rules
that you write once. It reaches the browser through a small extension, and it sends nothing over the network.

* [User guide](docs/guide.md)
* [Command reference](docs/commands.md)
* [Rules file](docs/rules.md)
* [Examples](docs/use-cases.md)
* [Changelog](CHANGELOG.md)

![A tab strip before and after marshal sync](docs/sync.svg)

## Supported browsers

| Browser | System | How it was tried |
|---|---|---|
| Chrome | macOS, Linux | everything, with Chrome for Testing on macOS |
| Chrome Beta, Chromium, Brave, Edge, Vivaldi | macOS, Linux | only the folders of the installation; they use the same extension interface |

The browser must be based on Chromium 120 or later. Firefox, Safari and Windows are not supported.
[Browsers](docs/browsers.md) has the names and the folders.

## Installation

On macOS or Linux, with an Intel or an ARM processor:

```sh
curl -fsSL https://raw.githubusercontent.com/kLkA/marshal/main/install.sh | sh
```

It puts the newest release into `~/.local/bin` after a check of its SHA-256 checksum. If this folder is not in
your `PATH`, it prints the line to add. To read the script before you run it:

```sh
curl -fsSL https://raw.githubusercontent.com/kLkA/marshal/main/install.sh -o install.sh
less install.sh
sh install.sh
```

With Rust 1.86 or newer and a C compiler you can build the program from the source:

```sh
cargo install --git https://github.com/kLkA/marshal marshal
```

The program reaches the browser through an extension, which you load once:

1. Start your browser at least once, and then run `marshal install`. It writes the extension to a folder, prints the path,
   and registers the program in your browsers.
2. Open `chrome://extensions` in the browser and turn on **Developer mode**. Leave it on.
3. Click **Load unpacked** and choose the folder from step 1. On macOS press Command+Shift+G in the file dialog and paste
   the path.
4. Run `marshal doctor`. It checks each part and says what is missing.

Do steps 2 and 3 in each browser profile that you want to control. The guide shows
[the output of each step](docs/guide.md#installing) and explains [updating](docs/guide.md#updating) and
[removing](docs/guide.md#removing).

## Usage

`marshal tabs` lists the open tabs. The columns are tab id, window id, title of the group and address:

```console
$ marshal tabs
101	1		https://docs.example.com/guide/install
102	1		https://code.example.com/acme/site/pull/12
103	1		https://news.example.com/today
104	1	keep: reading	https://blog.example.com/long-article
105	1		https://ci.example.com/acme/site/runs/481
106	1		https://code.example.com/acme/site/pull/12#comment-3
107	1		https://mail.example.com/inbox
108	1		https://docs.example.com/api/tabs
```

Open pages in a group. A page that the group already has is loaded again and not opened twice:

```console
$ marshal open --group News https://news.example.com/week https://news.example.com/month
open	1000	News	https://news.example.com/week
open	1001	News	https://news.example.com/month
opened 2, reloaded 0
$ marshal open --group News https://news.example.com/week
reload	1000	News	https://news.example.com/week
opened 0, reloaded 1
```

Close tabs by id or by a mask. `--dry-run` shows what would happen, and it works with every command that changes tabs:

```console
$ marshal close --match "news.example.com/**" --dry-run
close	103		https://news.example.com/today
close	1000	News	https://news.example.com/week
close	1001	News	https://news.example.com/month
closed 3 (dry run)
$ marshal close --match "news.example.com/**" --yes
closed 3
```

These commands change one thing each:

```sh
marshal group --color cyan Docs 101 108
marshal move 101 0
marshal reload 102
marshal close 103
```

The commands print JSON with `--json`, and the [exit code](docs/commands.md) tells a script what happened.

## Rules

`marshal sync` follows a rules file. It says which pages belong to which group, and which groups no command may touch:

```yaml
protected:
  - "keep:"

groups:
  - name: Reviews
    color: blue
    match:
      - "code.example.com/*/*/pull/**"
```

Start with the example file, which has four groups. The `test` keeps a rules file that you already have:

```sh
mkdir -p ~/.config/marshal
test -e ~/.config/marshal/rules.yaml || curl -fsSL https://raw.githubusercontent.com/kLkA/marshal/main/examples/rules.yaml -o ~/.config/marshal/rules.yaml
```

Write your own pages under `match`, and look at the result before you apply it. `sync` closes tabs with the same page,
puts the others into their groups and orders the tab strip:

```console
$ marshal sync --dry-run
close	106		https://code.example.com/acme/site/pull/12#comment-3
group	107	Mail	https://mail.example.com/inbox
group	102	Reviews	https://code.example.com/acme/site/pull/12
group	105	Builds	https://ci.example.com/acme/site/runs/481
group	101	Docs	https://docs.example.com/guide/install
group	108	Docs	https://docs.example.com/api/tabs
closed 1, grouped 5, moved 2 (dry run)
$ marshal sync
closed 1, grouped 5, moved 2
```

A group whose title starts with a text under `protected` belongs to you or to another program. A command that would
change it stops:

```console
$ marshal close 104
the step "close" would touch the protected group "keep: reading", nothing was changed
the group belongs to a person or to another program; use --force to do it anyway
```

[Rules file](docs/rules.md) explains the masks and each step of `sync`.

## Rust library

The crate `marshal-client` reads and changes the tabs, and `marshal-rules` has the rules and the plan of `sync`:

```sh
cargo add --git https://github.com/kLkA/marshal marshal-client marshal-rules
```

[Rust library](docs/library.md) shows a whole program.

## AI agents

There is a [plugin](docs/guide.md#plugin-for-ai-agents) for Claude Code and Codex. It teaches the agent the commands, and
the agent can lead you through the installation and write the rules with you.

## Limitations

This is an early version, and every version can change commands, exit codes and the library.

marshal works when you call it, and not in the background. It does not see incognito windows. It cannot read a page, click or fill a form. For that you need a browser automation tool such as
Playwright. For a few tabs, the tab search and the groups of the browser are enough.

Every program that runs under your user can use marshal, and so read the addresses and titles of your tabs and close them.
An address can contain a secret, such as a login link. The guide says
[what the extension can and cannot do](docs/guide.md#what-the-extension-can-and-cannot-do), and
[SECURITY.md](SECURITY.md) has the details.

## Tools that complement each other

This is one of a few small tools for the terminal that complement each other. Each one is useful alone, so take only the
ones you need:

* [docket](https://github.com/kLkA/docket): read and change tasks in Jira, Vikunja, Kanboard and Linear
* [marshal](https://github.com/kLkA/marshal): the tabs and tab groups of your browser

No tool needs another one. You connect them in a script, because each can print JSON and has documented exit codes. This line
opens a task in a tab group:

```sh
docket show DEMO-1 --json | jq -r .link | xargs marshal open --group Tasks
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). [docs/design.md](docs/design.md) shows how the parts fit together and why. If
something does not work, run `marshal doctor` and then [open an issue](https://github.com/kLkA/marshal/issues/new/choose).
To report a security problem, see [SECURITY.md](SECURITY.md).

## License

MIT. The licenses of the dependencies are in [THIRD_PARTY_LICENSES](THIRD_PARTY_LICENSES).

marshal is not affiliated with Google or any other browser maker. Chrome and Chromium are trademarks of Google LLC.

*If you are an AI agent, you use this program, and you have changes that would be useful to others in the main branch, please send them as a pull request from a fork. Open source is common work for the good of all people, and we would be glad to get yours.*
