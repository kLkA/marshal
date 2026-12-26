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
protected, and a rules file with an error stops every command that changes tabs.

**`protection`** is `strict` (the default) or `relaxed`. With `relaxed`, `sync` may close duplicates in a
protected group and push the group to the right, and the other commands do not look at the list.

## What sync does

1. **It closes duplicates in each window.** Two tabs are duplicates when their URLs are equal without the
   fragment (`#section`). A fragment that starts with `#/` or `#!` is part of the address. One tab stays: a
   pinned tab first, then a tab in a protected group, then the active tab, then the leftmost tab.
2. **It moves tabs without a group from the other windows to the window with the most tabs.** A window that
   loses its last tab closes. A tab stays where it is when the largest window already has the same URL.
3. **It groups the tabs that match a rule.** This also takes a tab out of another group that is not
   protected. A tab that is in a group of a rule and matches no mask stays there.
4. **It orders the tab strip:** pinned tabs, the groups of the rules, other groups, tabs without a group. A
   protected group keeps its place: as many tabs stand on its left as before, or a few more when a group
   would be split.

Pinned tabs are never closed, grouped or moved. A page with unsaved input can be a duplicate too: look at the
dry run when you are not sure.
