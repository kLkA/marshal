# Architecture

A browser extension can move and group tabs, but you cannot call an extension from a terminal. marshal joins the two.

![The command marshal plans the steps and sends them through a local socket to the host, which the browser started. The host passes them to the extension, and the extension changes the tabs and groups. The answer goes back the same way.](architecture.svg)

The command and the host are the same program. The browser starts it as the host, with the address of the extension as its first
argument. Every other start is a command. The host only passes messages on, and each browser profile has its own.

## The path of one sync

1. The command reads the rules file. If the file has an error, it stops, because it cannot know which groups are protected.
2. It asks the browser for all tabs and groups. The question goes over the socket, the host and the extension, and the answer comes back the
   same way.
3. The planner turns tabs and rules into a list of steps, such as "close tab 106". It is a function without side effects.
4. The guard plays the steps on a model of the tab strip. If one of them touches a protected group, nothing is sent.
5. The extension carries the steps out in order and stops at the first error.

Steps 2 to 5 run up to three times: close, group, order. A page can refuse to close, so the command looks again each time.

## Three decisions

### All decisions are in the program

The extension holds no rules and never searches for a group: each step names tabs and groups by id. So the
planner can be tested without a browser. The price is a model of the tab strip in the program, which must behave
like the real browser. One table of cases is tested against both.

### A socket, and no token

Command and host meet at a file that only your user can open. There is no port. A token would protect nothing more, because a
program that can open the socket could also read the token. The price is that every program of your user can use marshal.

### No memory between two calls

marshal keeps no list of tabs. Each command starts from what the browser says now, so nothing can go out of date. The price is that a request
that fails in the middle is not undone. The answer says how many steps are done.

## What this does not cover

Between the check of a protected group and the change there is a short moment. A tab that you drag into the group in this moment is
not seen. `--force` skips the guard, so protected groups stop mistakes and no attacker. [SECURITY.md](../SECURITY.md) says more.

[Protocol](protocol.md) has the messages, the profiles and the versions. [Rules file](rules.md#what-sync-does) has the order in
which `sync` works.
