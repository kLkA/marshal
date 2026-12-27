# Protocol

The messages between the command, the host and the extension, for somebody who changes marshal or writes another client. The
[architecture](design.md) shows the parts.

## Messages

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
