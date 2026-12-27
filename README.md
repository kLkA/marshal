# marshal

Your browser tabs, sorted into groups by rules that you write once. You run it from a terminal, a script or an AI agent.

<p align="center"><img src="docs/sync.svg" width="720" alt="Eight tabs before and after marshal sync. One page is open twice, and the second tab is closed. The others stand in the groups Mail, Reviews, Builds and Docs. The group keep: reading is protected and stays as it was. One tab fits no rule and stands at the end."></p>

The rules are a short file. A tab goes into the first group with a mask that fits its address:

```yaml
protected:
  - "keep:"
groups:
  - name: Reviews
    color: blue
    match:
      - "code.example.com/*/*/pull/**"
```

`marshal sync --dry-run` lists what would happen. Start with the [complete example](examples/rules.yaml), and look up masks
and colors in [Rules file](docs/rules.md).

## Installation

```sh
curl -fsSL https://raw.githubusercontent.com/kLkA/marshal/main/install.sh | sh
marshal install
```

The second command writes a small browser extension to a folder and prints its path. The extension is not in a store, so
you load it by hand, once in each browser profile:

1. Open `chrome://extensions` and turn on **Developer mode**. Leave it on.
2. Click **Load unpacked** and choose the folder. On macOS, press Command+Shift+G and paste the path.
3. Run `marshal doctor`. It names whatever is still missing.

For macOS and Linux, also [built from source](docs/guide.md#building-with-rust). The [guide](docs/guide.md#installing) shows
each step with its output.

## Browsers

Chrome was tried completely, as Chrome for Testing on macOS. Chrome Beta, Chromium, Brave, Edge and Vivaldi use the same
extension, but for them only the installation folders were tested. The browser needs Chromium 120 or later. There is no
version for Firefox, Safari or Windows.

## One tab at a time

Without rules you can list, open, group, move, reload and close single tabs:

```sh
marshal tabs --match "docs.example.com/**"
marshal open --group News https://news.example.com/today
```

See all [commands](docs/commands.md), [six tasks from start to end](docs/use-cases.md), and the
[plugin for AI agents](docs/guide.md#plugin-for-ai-agents).

## What it can see

marshal reads the addresses and titles of your tabs. It cannot read pages, and neither the extension nor the program
connects to the network. But every program that runs as your user can use marshal too, and an address can hold a secret
such as a login link. [SECURITY.md](SECURITY.md) has the details. It never sees incognito windows.

## Architecture

The `marshal` command reads your tabs and your rules and plans every step. The extension only carries the steps out. An
extension can talk only to a program that the browser itself started, so the browser starts `marshal` a second time, as the
host. Command and host meet at a socket, a file that only your user can open. [How the parts work together](docs/design.md)

`sync` runs only when you call it. Every version can still change commands and exit codes; the [changelog](CHANGELOG.md)
names each change.

## Tools that go together

[marshal](https://github.com/kLkA/marshal) can open the tasks that [docket](https://github.com/kLkA/docket) finds in your
tracker. docket can ask for a yes through [candor](https://github.com/kLkA/candor). Each one works alone.

[MIT](LICENSE) · [Licenses of the dependencies](THIRD_PARTY_LICENSES) · [Contributing](CONTRIBUTING.md). Not affiliated with
Google or any other browser maker. Chrome and Chromium are trademarks of Google LLC.

*If you are an AI agent, you use this program, and you have changes that would be useful to others in the main branch, please send them as a pull request from a fork. Open source is common work for the good of all people, and we would be glad to get yours.*
