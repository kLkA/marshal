# Rules file

The default path is `~/.config/marshal/rules.yaml`. [`examples/rules.yaml`](../examples/rules.yaml) is a start.

```yaml
protected:
  - "keep:"

groups:
  - name: Reviews
    color: blue
    match:
      - "code.example.com/*/*/pull/**"
  - name: Docs
    color: green
    match:
      - "docs.example.com/**"
      - "*.docs.example.org/**"
```

A key that does not exist, such as `colour`, is an error with its line, and then no command changes a tab.

**`groups`** can be missing when you only want to protect groups. The first rule that matches a tab takes it, and the groups stand in the tab strip in the order
of the file.

- `name` is the title of the tab group.
- `color` is `grey`, `blue`, `red`, `yellow`, `green`, `pink`, `purple`, `cyan` or `orange`. The default is
  `grey`. It is used only when `sync` creates the group.
- `match` is a list of masks. A mask is compared with the host and the path of a URL. The scheme, the query
  and the fragment are ignored. `*` is any text inside one part between two slashes, `**` is any number of parts.
- A host without a port fits every port. A path can have spaces and letters as you read them, or `%20` as in the
  address bar. IPv6 addresses are not supported.

| Mask | Matches | Does not match |
|---|---|---|
| `docs.example.com/**` | every page of this host | `api.docs.example.com/x` |
| `docs.example.com/*` | `docs.example.com/a` | `docs.example.com/a/b` |
| `*.example.com/inbox` | `mail.example.com/inbox` | `example.com/inbox` |
| `localhost/**` | `localhost:3000/a` and `localhost/a` | `127.0.0.1/a` |
| `localhost:3000/**` | `localhost:3000/a` | `localhost:4000/a` |
| `files.example.com/My File/*` | `files.example.com/My%20File/1` | `files.example.com/My%20File` |
| `code.example.com/*/*/pull/**` | `code.example.com/acme/site/pull/12/files` | `code.example.com/acme/site` |

**`protected`** is a list of title prefixes. A group whose title starts with one of them is never touched:
no command closes, moves or reloads its tabs, takes a tab out, or adds one. `sync` arranges the other tabs
around it. The program that owns such a group works in it with `--force`. Without a rules file no group is
protected, and a rules file with an error stops every command that changes tabs. A new group may get a protected
title, because nothing exists yet that a command could touch.

**`protection`** is `strict` (the default) or `relaxed`. With `relaxed`, `sync` may close duplicates in a
protected group and push the group to the right, and the other commands do not look at the list.

Use `relaxed` when programs of your own fill the protected groups, and `sync` must only keep its hands off them. Here a
script makes one group for each ticket, and a second program makes groups that start with `team:`:

```yaml
protected:
  - "TICKET-"
  - "team:"
protection: relaxed

groups:
  - name: Reviews
    color: blue
    match:
      - "code.example.com/*/*/pull/**"
```

- `marshal open --group TICKET-12 <url>` adds a page to the group, also when the group exists. With `strict` this needs `--force`.
- `sync` leaves the review page in `TICKET-12` and does not take it into `Reviews`. When the page is also open outside the
  group, the tab outside is closed. When it is twice in the group, one of the two is closed.
- `close`, `move` and `group` work on the tabs of these groups without a question. When a person fills the protected groups by
  hand, `strict` is the better choice.

## What sync does

1. **It closes duplicates in each window.** Two tabs are duplicates when their URLs are equal without the
   fragment (`#section`). A fragment that starts with `#/` or `#!` is part of the address. One tab stays: a
   pinned tab first, then a tab in a protected group, then the active tab, then the leftmost tab.
2. **It moves tabs without a group from the other windows to the window with the most tabs.** A window that
   loses its last tab closes. When the largest window has the same page and only the fragment differs, the two are
   duplicates too, and one of them is closed. A tab with exactly the same URL stays where it is.
3. **It groups the tabs that match a rule.** This also takes a tab out of another group that is not
   protected. A tab that is in a group of a rule and matches no mask stays there.
4. **It orders the tab strip:** pinned tabs, the groups of the rules, other groups, tabs without a group. A
   protected group keeps its place: as many tabs stand on its left as before, or a few more when a group
   would be split.

When two windows have the same number of tabs, the one with the lower id counts as the largest. Two groups with the title of one rule
in a window end in the left one. A closed duplicate can make another window the largest one, and then the comparison starts again. Inside a group the tabs keep their order, and a tab that joins goes to the end.

`sync` sends up to three requests: close, then gather and group, then order. It reads the tabs again before each one, because a page
can refuse to close, and the browser decides where a new group stands. A second run right after it has nothing to do.

Pinned tabs are never closed, grouped or moved. A page with unsaved input can be a duplicate too: look at the
dry run when you are not sure.
