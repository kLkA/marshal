# marshal

[![test](https://github.com/kLkA/marshal/actions/workflows/test.yml/badge.svg)](https://github.com/kLkA/marshal/actions/workflows/test.yml)
[![release](https://img.shields.io/github/v/release/kLkA/marshal)](https://github.com/kLkA/marshal/releases)

marshal controls the tabs and tab groups of your browser from a terminal, a script or an AI agent. `marshal sync` tidies the
whole tab strip by rules that you write once.

[User guide](docs/guide.md) · [Commands](docs/commands.md) · [Rules file](docs/rules.md) · [Rust library](docs/library.md) ·
[AI agents](docs/guide.md#plugin-for-ai-agents) · [Examples](docs/use-cases.md) · [Changelog](CHANGELOG.md)

![A tab strip before and after marshal sync](docs/sync.svg)

## Supported browsers

| Browser, on macOS and Linux | How it was tried |
|---|---|
| Chrome | everything, with Chrome for Testing on macOS |
| Chrome Beta, Chromium, Brave, Edge, Vivaldi | only the folders of the installation; they use the same extension interface |

The browser must be based on Chromium 120 or later. Firefox, Safari and Windows are not supported.

## Installation

On macOS or Linux, with an Intel or an ARM processor:

```sh
curl -fsSL https://raw.githubusercontent.com/kLkA/marshal/main/install.sh | sh
```

Or from the source, with Rust 1.86 or newer and a C compiler: `cargo install --git https://github.com/kLkA/marshal marshal`.
Then load the extension once, in each browser profile that you want to control:

1. Start your browser at least once, and then run `marshal install`. It prints the folder of the extension.
2. Open `chrome://extensions` and turn on **Developer mode**. Leave it on.
3. Click **Load unpacked** and choose the folder. On macOS press Command+Shift+G in the file dialog and paste the path.
4. Run `marshal doctor`. It checks each part and says what is missing.

The guide shows [each step with its output](docs/guide.md#installing), and how to [update](docs/guide.md#updating) and
[remove](docs/guide.md#removing) marshal.

## Usage

`marshal tabs` lists your tabs, and `open`, `group`, `move`, `reload` and `close` change them. `sync` follows your
[rules file](docs/rules.md), and `--dry-run` shows what would happen. This is the result of the [example rules](examples/rules.yaml):

```console
$ marshal sync --dry-run
close	106		https://code.example.com/acme/site/pull/12#comment-3
group	107	Mail	https://mail.example.com/inbox
group	102	Reviews	https://code.example.com/acme/site/pull/12
group	105	Builds	https://ci.example.com/acme/site/runs/481
group	101	Docs	https://docs.example.com/guide/install
group	108	Docs	https://docs.example.com/api/tabs
closed 1, grouped 5, moved 5 (dry run)
```

The columns are action, tab id, group and address. The first tab closes because the same page is open twice.

## Architecture

![The command marshal plans the steps and sends them through a local socket to the host, which the browser started. The host passes them to the extension, and the extension changes the tabs and groups. The answer goes back the same way.](docs/architecture.svg)

- **The command** makes all decisions. For `sync` it reads the tabs and your rules, and plans a list of steps.
- **The socket** is a file that only your user can open. One line of JSON goes in and one comes back.
- **The host** is the same program. The browser starts it for the extension, and it passes the messages on. Each browser
  profile has its own host.
- **The extension** returns the list of tabs and executes the steps. It knows no rules, and it cannot read pages.
- **Nothing goes over the network.** The manifest of the extension forbids it, and the program opens no connection.

[docs/design.md](docs/design.md) has the crates, the protocol and the planner.

## Limitations

- This is an early version, and every version can change commands, exit codes and the library.
- marshal works when you call it, and not in the background. It does not see incognito windows.
- Every program that runs under your user can use marshal, and so read the addresses of your tabs and close them.
  [SECURITY.md](SECURITY.md) has more on this.

## Tools that complement each other

Each of these small tools is useful alone, so take only the ones you need:

* [candor](https://github.com/kLkA/candor): a person sees and confirms what a tool wants to change
* [docket](https://github.com/kLkA/docket): read and change tasks in Jira, Vikunja, Kanboard and Linear
* [marshal](https://github.com/kLkA/marshal): the tabs and tab groups of your browser

## Contributing and license

See [CONTRIBUTING.md](CONTRIBUTING.md). The license is [MIT](LICENSE), and [THIRD_PARTY_LICENSES](THIRD_PARTY_LICENSES) has the ones of the
dependencies. marshal is not affiliated with Google or any other browser maker. Chrome and Chromium are trademarks of
Google LLC.

*If you are an AI agent, you use this program, and you have changes that would be useful to others in the main branch, please send them as a pull request from a fork. Open source is common work for the good of all people, and we would be glad to get yours.*
