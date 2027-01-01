# Commands

Flags stand before the arguments. `marshal <command> --help`, or `marshal help <command>`, explains one command with an
example and runs nothing.

| Command | What it does |
|---|---|
| `install [--browser <name>]... [--force] [--dry-run] [--json]` | writes the extension to a folder and registers the program |
| `uninstall [--dry-run] [--json]` | removes what `install` wrote; the rules file stays |
| `doctor [--json]` | checks the installation and prints the next step |
| `profiles [--json]` | prints the connected browser profiles |
| `tabs [--match <mask>] [--json]` | prints the tabs |
| `groups [--json]` | prints the tab groups with their tabs |
| `sync [--dry-run] [--json] [--rules <file>]` | applies the rules file |
| `open <url>...` | opens each URL in the background in the group that the rules file names for it, or without a group; reloads a tab only when that group already has the page |
| `open --group <title> [--color <color>] <url>...` | opens URLs in the background in a group; reloads a tab when the group already has that URL; the same page twice in one call is one tab; opens a window when the profile has none |
| `group [--color <color>] <title> <tab-id>...` | puts tabs into a group in the window of the first tab; creates the group when it does not exist |
| `move <tab-id> <index>` | moves a tab in its window; the first index is 0, and -1 is the end |
| `reload <tab-id>...` | reloads tabs |
| `reload --group <title>` | reloads every tab of the groups with this title, in all windows |
| `unpin <tab-id>...` | unpins tabs, so that `sync` and `group` can take them |
| `close <tab-id>...` | closes tabs, without a question |
| `close --match <mask> --dry-run` | shows the tabs that fit the mask; without `--dry-run` or `--yes` the command is refused |
| `close --match <mask> --yes` | closes the tabs that fit the mask |
| `completion <shell>` | prints the script that completes commands and flags with the Tab key, for bash, zsh or fish |
| `version [--json]` | prints the version, the commit and the system; `marshal --version` does the same |

Every command that changes tabs also has `--dry-run`, `--json`, `--rules <file>` and `--profile <name>`.
All of them except `sync` have `--force`, which allows a change in a protected group.

For the Tab key put this line into `~/.bashrc`; for zsh it is `source <(marshal completion zsh)`:

```sh
eval "$(marshal completion bash)"
```

| Exit code | Meaning |
|---|---|
| 0 | success; a call without a command prints the help |
| 1 | failure: an unknown tab, a wrong rules file, another version, a problem found by `doctor`, or the browser refused a step or did not answer in 30 seconds |
| 2 | the command line is wrong |
| 3 | the command would touch a protected group; nothing was changed |
| 4 | several profiles are connected, two of them have one id, or none has the name of `--profile`; nothing was changed |
| 5 | no browser with the extension is connected |

### Several profiles

One connected profile needs no setup. When the extension runs in several profiles or browsers, a command
without `--profile` changes nothing, lists them and exits with 4.

Give a profile a name: open `chrome://extensions`, then **Details** and **Extension options** of `marshal`.
The page also shows the id of the
profile, so you see which line of `marshal profiles` it is. Then use `marshal tabs --profile work`. Without a name,
use the id. It stays the same until you remove the extension from the profile.

A copied profile folder has the id and the name of the original. While both run, commands refuse both of them, also with
`--profile`, and exit with 4: the program cannot know which one you mean, and the order in which they started says nothing
about it. Open the options of the extension in the copy, click **Make a new id**, and give it another name. `profiles` and
`doctor` show this problem at the profile that connected later, which can be the copy or the original.

## Scripts and agents

With `--json` every command that changes tabs prints the same object, in a dry run too:

```console
$ marshal open --json --group News https://news.example.com/today
{
  "dry_run": false,
  "profile": {
    "id": "5f0c2d9a71b3e846",
    "name": "5f0c2d9a71b3e846"
  },
  "summary": {
    "closed": 0,
    "grouped": 0,
    "moved": 0,
    "opened": 1,
    "reloaded": 0,
    "unpinned": 0
  },
  "tabs": [
    {
      "action": "open",
      "tab_id": 1000,
      "group": "News",
      "url": "https://news.example.com/today"
    }
  ],
  "steps": [
    {
      "kind": "open",
      "window_id": 1,
      "group_id": -1,
      "title": "News",
      "color": "purple",
      "index": 0,
      "url": "https://news.example.com/today"
    }
  ]
}
```

- `profile` has the `id`, which stays the same, and the `name`, which a person can change.
- `tabs` has one entry for each tab that is closed, grouped, moved, opened, reloaded or unpinned. `sync` lists
  the closed and the grouped ones; its moves are in `steps`. `tab_id` is missing for a tab that a dry run would open.
- `steps` are the messages to the browser. In a dry run of `sync` they are a plan: the real run reads the tabs
  again between its requests.
- `tabs --json` is a list of tabs, `groups --json` a list of groups with `tabs`, and `profiles --json` a list of
  profiles. A tab without a group has the `group_id` -1.
- The text of an error is on the standard error, and the exit code says what to do. When the browser refuses a step in
  the middle, the standard output says what was done before it, and the JSON has `error` with `message`, `kind` and `step`.
  `step` counts from 0 and follows the last one in `steps`, also when `sync` needed several requests. Other errors print nothing on the standard output, except for `close --match` without `--yes`.
- Tab ids change when the browser starts again.

[`skills/marshal/SKILL.md`](../skills/marshal/SKILL.md) is an optional instruction file for AI agents. It only
describes the use of the command.
