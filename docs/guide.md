# User guide

This guide has the installation step by step, the use of `marshal`, and what the extension may do in your browser. The
[README](../README.md) is the short form.

- [Installing](#installing)
- [Building with Rust](#building-with-rust)
- [Using the commands](#using-the-commands)
- [Rules](#rules)
- [Scripts](#scripts)
- [Plugin for AI agents](#plugin-for-ai-agents)
- [How it works](#how-it-works)
- [What the extension can and cannot do](#what-the-extension-can-and-cannot-do)
- [Limits](#limits)
- [Updating](#updating)
- [Removing](#removing)
- [When something does not work](#when-something-does-not-work)
- [Versions](#versions)

## Installing

`marshal` works on macOS and Linux with Chrome, Chrome Beta, Chromium, Brave, Edge and Vivaldi, based on Chromium 120 or later. The full
way is tested with Chrome for Testing on macOS. The other browsers use the same extension interface, and only the folders of the
installation are tested for them. The ready programs are for arm64 and x86_64 processors. On another one,
[build the program with Rust](#building-with-rust).

An AI coding agent can lead you through these steps, see [Plugin for AI agents](#plugin-for-ai-agents).

1. Install the program. The line downloads the newest release for your computer, compares its SHA-256 with the
   checksums of the release, and puts the program into `~/.local/bin`. It needs no `sudo` and changes no other file.

   ```sh
   curl -fsSL https://raw.githubusercontent.com/kLkA/marshal/main/install.sh | sh
   ```

   To read the script before you run it:

   ```sh
   curl -fsSL https://raw.githubusercontent.com/kLkA/marshal/main/install.sh -o install-marshal.sh
   less install-marshal.sh
   sh install-marshal.sh
   ```

   When `~/.local/bin` is not in your `PATH`, the script prints the line to add. `MARSHAL_VERSION=0.0.5` before `sh` takes this
   version, and `MARSHAL_INSTALL_DIR=/full/path` takes another folder. The browser remembers the path of the program, so
   take a folder that stays. You can also [build the program with Rust](#building-with-rust).

2. Start your browser at least once, so that it has a profile. Then write the extension to a folder and register the
   program in your browsers.

   ```console
   $ marshal install
   write	/home/ada/.config/marshal/extension
   write	/home/ada/.config/google-chrome/NativeMessagingHosts/io.github.klka.marshal.json

   next, in each browser profile:
     first time: open chrome://extensions, turn on Developer mode, click "Load unpacked" and choose
                 /home/ada/.config/marshal/extension
     update:     open chrome://extensions and click the reload button of marshal
   then: marshal doctor
   ```

3. Load the extension, as the output says, in each profile that you want to control. The other profiles stay untouched. On
   macOS the folder is in `~/Library`, which the file dialog hides: press Command+Shift+G and paste the path. Leave
   Developer mode on: without it Chrome turns off an extension that does not come from its store.

4. Check the way from the program to the browser. `doctor` names what is missing and the next step.

   ```console
   $ marshal doctor
   marshal v0.0.5, protocol 2, /home/ada/.local/bin/marshal
   ok       extension files: /home/ada/.config/marshal/extension
   ok       registered in chrome: /home/ada/.config/google-chrome/NativeMessagingHosts/io.github.klka.marshal.json
   ok       connected profile: 5f0c2d9a71b3e846 (Google Chrome, id 5f0c2d9a71b3e846)
   ok       rules file: none at /home/ada/.config/marshal/rules.yaml; only sync needs it, and without it no group is protected
   ```

5. Get the example rules. The `test` keeps a rules file that you already have.

   ```sh
   mkdir -p ~/.config/marshal
   test -e ~/.config/marshal/rules.yaml || curl -fsSL https://raw.githubusercontent.com/kLkA/marshal/main/examples/rules.yaml -o ~/.config/marshal/rules.yaml
   ```

6. See what the rules would do. A dry run changes nothing. The columns are action, tab id, group title and URL. This is
   the output for the tabs under [Use](#using-the-commands); yours names your own tabs.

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

   The example rules name only `example.com` pages, so for your tabs the first dry run shows duplicates at most. Open
   `~/.config/marshal/rules.yaml`, write your own pages under `match`, and run it again. [Rules file](rules.md) explains the masks.

`install` takes every supported browser that was started on this computer. `install --browser brave` takes
only the named one. When a browser already starts another `marshal` program that exists, `install` names it, writes
nothing and exits with 1. `install --force` replaces it. The folders are in `~/Library/Application Support` on macOS and in `~/.config` on Linux.

[Browsers](browsers.md) has the names and the folders.

## Building with Rust

You need Git, a C compiler for the linker, and Rust 1.86 or later. This replaces step 1 of the installation.

```sh
cargo install --git https://github.com/kLkA/marshal marshal
marshal version
```

It puts the program into `~/.cargo/bin`, which must be in your `PATH`. `--tag v0.0.5` takes this version, and without it you get the
newest state of the code. The browser remembers the path of the program: after a change from another folder, run
`marshal install --force`.

## Using the commands

All blocks that start with `$` are run by a test, one after the other. These are the tabs at the start, with the columns
tab id, window id, group title and URL:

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

Step 6 of the installation shows what the example rules would do with them. Apply it. A second run has nothing to do.

```console
$ marshal sync
closed 1, grouped 5, moved 5
$ marshal sync
closed 0, grouped 0, moved 0
```

Find tabs by a mask, open pages in a group, close tabs:

```console
$ marshal tabs --match "docs.example.com/**"
101	1	Docs	https://docs.example.com/guide/install
108	1	Docs	https://docs.example.com/api/tabs
$ marshal open --group News https://news.example.com/today https://news.example.com/week
open	1000	News	https://news.example.com/today
open	1001	News	https://news.example.com/week
opened 2, reloaded 0
$ marshal open --group News https://news.example.com/week
reload	1001	News	https://news.example.com/week
opened 0, reloaded 1
$ marshal group --color cyan Today 103
grouped 1
$ marshal move 103 -1
moved 1
$ marshal reload --group Docs
reloaded 2
$ marshal close 103
closed 1
$ marshal close --match "news.example.com/**" --dry-run
close	1000	News	https://news.example.com/today
close	1001	News	https://news.example.com/week
closed 2 (dry run)
$ marshal close --match "news.example.com/**" --yes
closed 2
```

A protected group belongs to a person or to another program. No command touches it:

```console
$ marshal close 104
the step "close" would touch the protected group "keep: reading", nothing was changed
the group belongs to a person or to another program; use --force to do it anyway
```

The [command reference](commands.md) has all commands, the exit codes, and the use with
[several browser profiles](commands.md#several-profiles). `marshal <command> --help` explains one command with an example.

## Rules

`sync` follows the rules in `~/.config/marshal/rules.yaml`: the groups with the masks of their pages, and the titles that no command may
touch. [Rules file](rules.md) explains each key and what `sync` does. Start with [examples/rules.yaml](../examples/rules.yaml), and look
at the result of `marshal sync --dry-run` first.

## Scripts

Every command has `--json`, and the exit code says what to do. [Commands](commands.md#scripts-and-agents) shows the JSON.
[`skills/marshal/SKILL.md`](../skills/marshal/SKILL.md) is an optional instruction file for AI agents.

The JSON also connects `marshal` with other tools. This line opens a task in a tab group, with [docket](https://github.com/kLkA/docket):

```sh
docket show DEMO-1 --json | jq -r .link | xargs marshal open --group Tasks
```

## Plugin for AI agents

The plugin gives the agent a [skill](../skills/marshal/SKILL.md): how to use `marshal`, and how to set it up. Then say "set up marshal". The
agent asks at most three questions, writes your rules and shows a dry run. The plugin does not contain the program: when it
is missing or too old, the agent names the commands of [Installing](#installing) and runs none of them without your yes.

**Claude Code**, in a terminal:

```sh
claude plugin marketplace add kLkA/marshal
claude plugin install marshal@marshal
```

Inside a session the same commands start with `/plugin`. The plugin is loaded in the next session, or after `/reload-plugins`.
Updates do not come by themselves until you turn them on: `/plugin`, **Marketplaces**, `marshal`, auto-update. By hand:

```sh
claude plugin marketplace update marshal
claude plugin update marshal@marshal
```

**The Claude desktop app** uses the same plugin in a local session of the **Code** tab: click **+** next to the prompt box, then
**Add plugins**. A cloud session does not have it, and could not reach the browser on your computer.

**Codex:** `codex plugin marketplace add kLkA/marshal`, then install `marshal` from the plugins in the ChatGPT desktop app. The files
follow the published format; they were not tried in Codex yet.

## How it works

```text
terminal            marshal close 101
   |
unix socket         ~/.config/marshal/run/<profile id>.sock
   |                (macOS: ~/Library/Application Support/marshal/run)
native host         the same program, started by the browser
   |
extension           background.js, running in the browser
   |
browser             chrome.tabs.remove([101])
```

Native messaging is a function of Chromium: an extension asks the browser to start a program on the computer,
and the two exchange JSON messages over the standard input and output of that program. All decisions are made
in the program. The extension only reads the tabs and executes steps.
[Architecture](design.md) follows one `sync` through the parts, and [Protocol](protocol.md) has the messages.

## What the extension can and cannot do

The browser shows these permissions under `chrome://extensions`, **Details**: "Read your browsing history", "View and manage your tab
groups" and "Communicate with cooperating native applications". An unpacked extension is loaded without a question, so read them here first.

| Permission | Why it is needed |
|---|---|
| `tabs` | read the address and the title of each tab; the browser calls it "Read your browsing history", but the extension does not ask for the history |
| `tabGroups` | read, create, name and move tab groups |
| `nativeMessaging` | talk to the program |
| `alarms` | connect again every 30 seconds when the connection is lost |
| `storage` | keep the id and the name of the profile |

- **It cannot read or change pages**, cookies, passwords or forms: it has no access to any site and no script in a page.
- **It cannot use the network.** Its manifest forbids every connection, and the browser enforces that. The program opens none
  either. The pages that you open or reload do, as always.
- **Only the registered program gives it commands.** The browser starts the program that `marshal install` registered. No web page and
  no other extension can send it a message, and the browser starts the program for no other extension.
- **It has no access to incognito windows.** Their tabs are neither listed nor changed.
- **Every program that runs under your user can use the program**, and so read the addresses and titles of all your tabs, and open,
  close or reload tabs. An address can contain a secret, for example a login link. Do not install `marshal` when you do not accept
  this. Other users of the computer have no access. [SECURITY.md](../SECURITY.md) explains what is protected and what is not.
- The output of `tabs`, `groups` and every dry run contains your addresses. Check it before you share it.

## Limits

- `marshal` cannot read a page, click or fill a form. For that you need a browser automation tool such as Playwright. For a few tabs, the tab
  search and the groups of the browser are enough.
- `sync` runs when you call it, not in the background.
- One request to the browser can have at most 1 MB. A command waits at most 30 seconds.
- Between the check of a protected group and the change there is a short moment. A tab that a person drags into
  the group in this moment is not seen.
- `marshal` sees normal windows only: no apps, popups and developer tools.
- The path of a unix socket is limited to 103 bytes on macOS and 107 on Linux. With a very long path of the home folder
  the program stops with a message that says so.

## Updating

1. Run the line of the [installation](#installing) again. It replaces the program in one step. With Rust: the same
   `cargo install` again.
2. `marshal install`
3. Open `chrome://extensions` and click the reload button of `marshal`, in each profile.

The browser does not load a changed extension by itself, and it keeps the old program running until the
extension is reloaded. So the command, the program behind the extension and the extension each have a
protocol version. The command compares them before every use. When they differ, it changes nothing and
prints the step to do.

## Removing

1. Remove `marshal` in `chrome://extensions` of each profile. The connection of a running browser ends with it.
2. `marshal uninstall --dry-run` shows the files, `marshal uninstall` removes them. The rules file stays.
3. Delete the program with `rm ~/.local/bin/marshal`, or with `cargo uninstall marshal` when you built it, and `~/.config/marshal` with your rules when you do not
   need them any more.
4. The plugin: `claude plugin uninstall marshal@marshal`, then `claude plugin marketplace remove marshal`.

## When something does not work

1. Run `marshal doctor`. It checks each part and prints the next step.
2. [Open an issue](https://github.com/kLkA/marshal/issues/new/choose) with the output of `marshal version` and `marshal doctor`. Remove private data first: addresses, titles, paths.

## Versions

The project has the version 0.0.x: every version can change commands, flags, exit codes, JSON and the Rust library, and
[CHANGELOG.md](../CHANGELOG.md) names each change with the step to do.

- **JSON:** a new field can come with any version. When a field is removed or changes its meaning, the
  changelog says so.
- **Rules file:** an unknown key is an error, so no rule is silently ignored.
- **Protocol:** one number for the messages. It is raised when parts from before and after a change do not work
  together, and then the extension must be reloaded.
