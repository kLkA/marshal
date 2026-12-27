# Design

## The parts

All decisions are made in the program. The browser extension is input and output only: it returns the state of the
browser and executes a list of steps. It holds no rules.

```text
crates/protocol/          messages, errors, Browser, Transport, the unix sockets and their lock
crates/client/            finds the profiles, talks to one of them         public
crates/rules/             rules file, planner, guard, model of the strip   public
crates/host/              native messaging frames, the way from the socket to the extension
crates/setup/             table of browsers, install, uninstall, doctor
crates/cli/               the commands, their output and exit codes
crates/marshal/           the program: command mode and host mode, and the files that it carries
crates/testing/           a fake browser for the tests
extension/                the files of the extension
examples/, skills/        rules file, library program, instructions for AI agents
```

The crates are small so that they build side by side, and a change builds only the crates above it. The dependencies go one way:
`protocol` is below `client`, `rules` and `host`, these are below `setup` and `cli`, and `marshal` puts all together. A
`dyn` trait stands at each border that can have another implementation. There is no async code: a host has one thread for the
extension and one for each connection.

One binary works in two modes. The browser starts it with the origin of the extension
(`chrome-extension://<id>/`) as the first argument: this is the host mode, which passes messages between the standard
input and output and a unix socket. Every other call is a command.

## What can be replaced

- **`Transport`** finds the running profiles and carries one request to one of them. `Sockets` is the
  implementation for the host. The tests of the commands use another one, which holds a fake browser in memory.
- **`Browser`** has `state` and `apply`. The planner and the guard need only this. `Client` implements it
  over a transport. A browser that needs no extension can implement it directly.
- **The rules file** is data. A program can also fill `Config` itself.

### What a Firefox version would need

Not built and not tried. From the documentation of Firefox:

- A second manifest of the extension: `background.scripts` in place of `service_worker`, an add-on id in
  `browser_specific_settings.gecko.id`, and no `key`. Firefox has `tabs.group` since version 138 and the `tabGroups`
  interface since 139. The steps then need a test, above all where a moved tab joins a group.
- A signature from Mozilla, because the release version of Firefox loads an unsigned add-on only until it is closed.
- Another host manifest: `allowed_extensions` with the add-on id in place of `allowed_origins`, in
  `~/Library/Application Support/Mozilla/NativeMessagingHosts` or `~/.mozilla/native-messaging-hosts`.
- Another test for the host mode: Firefox gives the path of the manifest and the add-on id as arguments.

The frames, the socket, the protocol, the planner and the commands would stay as they are.

## Protocol

The command writes one line of JSON to a socket and reads one line. A request is
`{"id": <string>, "op": <string>, "args": <object>}`. An answer is
`{"id": <string>, "ok": <bool>, "result": <object>, "code": <string>, "error": <string>}`. The host gives each request an id of
its own on the way to the extension, because two programs can use the same one. On the side of the browser each message has four bytes with its length
before it. That is the format of native messaging.

| Operation | Does | Returns |
|---|---|---|
| `hello` | asks who answers | the protocol version of the extension, the id, the name and the browser of the profile; the host adds its own protocol version and whether another running profile has the same id |
| `state` | reads the browser | the normal window that had the focus last, tabs of normal windows (id, window, index, group, URL, title, pinned, active), groups (id, window, title, color) |
| `apply` | executes a list of steps in order, stops at the first error | the number of steps, and the tab id for each `open` step |

| Step | Does |
|---|---|
| `close` | closes the tabs |
| `group` | puts the tabs into the group with the id, or with the id -1 into a new group with the title and color in the window |
| `move_group` | moves a group so that its first tab stands at the index; -1 is the end |
| `move_tab` | moves one tab to the index; with a window, into that window |
| `reload` | reloads the tabs |
| `unpin` | unpins the tabs |
| `open` | opens a URL in a background tab in the group with the id, or with the id -1 in a new collapsed group with the title and color at the end of the window; without a title the tab has no group |

An `open` step with the window 0 opens a window when it makes a group or a tab without a group. The next steps of the request with
the window 0 use the same one. The program sends 0 when the profile has no normal window. An extension from before 0.0.5 refuses this
step. Everything else works with it, so the protocol version stays the same.

A step names its window, tabs and group by id, and the extension never searches. Otherwise the program and the extension
could mean different groups, because two groups can have one title. The program decides from the state which group or
window it wants. A group that an earlier step of the request makes has no id yet: the id `-2 - n` means the group of
step `n`, counted from 0.

`apply` is not one transaction. When a step fails, the steps before it are done and the ones after it are not started. The
answer has the code `step_failed` and in `result` the number of steps that are done and the opened tabs. A step with an
unknown tab id fails before it changes a tab.

| Code | Meaning |
|---|---|
| `unknown_op` | the operation does not exist |
| `bad_request` | the request is not valid JSON |
| `step_failed` | a step of `apply` failed |
| `too_large` | the request is over 1 MB |
| `timed_out` | the extension did not answer the host |
| `failed` | every other error |

`error` is a text for people. No part decides by it.

A request to the browser is limited to 1 MB by native messaging. A larger one is refused before it is sent.

## Profiles

On its first run the extension makes a random id and keeps it in its storage. The person can add a name in the options
page. The host asks for the id with `hello` and serves the socket `run/<id>.sock` in the configuration folder of
`marshal`. So each profile has its own host process and socket, and no file has to list them.

A command asks every socket with `hello`. A socket that refuses the connection was left by a crash and is ignored. A
profile that does not answer in 5 seconds stays in the list with its problem: if it were left out, another profile could
look like the only one. With more than one profile and no name the command stops.

A host takes a lock on `<id>.sock.lock` before it listens (`flock`: one process at a time can hold it, and the system
frees it when that process ends, also after a crash). A host closes its socket before it frees the lock, so it never
deletes the socket of the next one. `uninstall` takes the same lock, so it leaves the files of running hosts alone.

When the lock is held, there are two cases:

- **The extension was reloaded**, and the old host needs a moment to end. The new host tries again every second.
- **A profile folder was copied**, and both profiles run with one id. The new host then serves the socket
  `<id>-copy1.sock` and says in `hello` that the id exists twice, so that `profiles` and `doctor` can name it. It
  still tries to get the lock, and the report ends when the other profile is closed.

The host tells them apart by a question to the other host. After a reload the old extension is gone, so the old host cannot
get an answer from it. An answer proves that two extensions are alive. No time limit is used: on a slow computer, or
after sleep, it would take the first case for the second. The host does not change the id by itself, because it cannot know
which of the two profiles is the original. For the same reason no command prefers the one that connected first: after the
next start this can be the other one, and `sync` would change the wrong tabs. The person makes a new id in the options page of the copy, and the
extension then connects again.

If the connection closes, the extension connects again within 30 seconds. While it is open, the browser keeps the
service worker of the extension running.

## Versions of the three parts

The command, the host and the extension can come from different versions: the browser keeps the old extension until it
is reloaded, and the old host process with it. The answer to `hello` has the protocol version of both, and the command
accepts only its own. An extension that does not know `hello` answers without a code. The host
reports it as version 0.

## Protected groups

`Guard` wraps a `Browser`. Before each `apply` it reads the state, runs the steps on the model of the tab strip,
and refuses the whole request when one of them names a tab of a protected group, moves such a group, or changes its
list of tabs. The last check finds a tab that would be opened or dropped into the group. A new group can get a protected
title, because nothing exists yet that could be touched.

The guard is only as right as the model. `test/strip_cases.json` has tab strips, steps and results that were taken from a real
browser. The model, the extension over a fake browser, and the extension in a real browser are tested with this one table.

All commands send their steps through one function, which uses this guard. Only `--force` leaves it out. The
planner does not touch protected groups by itself, and `sync` goes through the guard as well.

The rules file is read before the browser is asked. When it has an error, a command cannot know what is protected, so
it stops.

## Sync

`build` is a pure function: state and rules in, list of steps out. After step 2, each window is planned on its own.

1. **Close duplicates.** Two tabs of a window are duplicates when their URLs are equal after the fragment is removed.
   A fragment that starts with `/` or `!` is a route of the page and stays in the comparison. One tab stays: a pinned
   one first, then a protected one, then the active one, then the leftmost. Pinned tabs are never closed, and protected ones
   only with the relaxed protection. After that the window with the most tabs is compared together with the tabs that step 2 would
   move there. A closed tab can make another window the largest one, so this is repeated until nothing is closed.
2. **Gather.** A tab without a group that is not pinned moves to the window with the most tabs. With an equal number the
   lower window id wins. A tab stays when the target window already has its URL.
3. **Group.** A tab that fits a rule goes into the group with the name of the rule in its window. The group is found by its title
   and created when it does not exist.
4. **Order.** Pinned tabs, the groups of the rules in the order of the file, other groups, tabs without a group. Inside a group
   the tabs keep their order, and a tab that joins goes to the end. A protected group is placed at the first
   border between two groups where at least as many tabs stand on its left as before the grouping. No step moves it: the tabs
   that stand in its way are moved to the end and get their place from there.

`sync` executes this in up to three requests: close, then gather and group, then order. It reads the state
before each one, because a page can refuse to close, and the browser decides where a new group stands. When a step fails, the
plan that it returns has the steps of all requests that were done, and the position in the error counts them in the same way.

These statements hold and are tested with random tab strips:

- The plan for the result of a plan is empty.
- A tab in a protected group keeps its group, its window and its neighbours in the group.
- The guard accepts every plan.

Other rules: a tab in the group of a rule that fits no mask stays there. A tab in another group that is not protected and fits
a rule moves to the group of the rule. Two groups with the title of one rule in a window end in the left one.

## Tests

- The planner, the masks, the rules file and the guard have table tests and random tests. The random tests use a second
  model of the tab strip, written apart from the one of the program.
- The host runs in the tests over a temporary socket with a fake extension.
- `test/compare` runs two builds of the program, with the real `background.js` over a fake browser interface, and compares everything that can be seen.
- The commands run against a fake browser, which is the model of the tab strip behind the messages. The commands of the README and the guide run in the same way, and their output is compared.
- `docs/use-cases.md` runs in a shell with the real program, a real host and a fake browser behind it.
- The extension runs in Node.js with a fake `chrome` object.
- Two tests start a real browser with its own home folder. One goes the whole way: install, connect, change tabs, sync, a
  second profile, uninstall. The other one runs `test/strip_cases.json`. They run only when a binary is named, see [CONTRIBUTING](../CONTRIBUTING.md).
