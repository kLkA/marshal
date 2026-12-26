# What people use marshal for

Six tasks of different people. All names and addresses are invented. The commands on this page are run by a test with
the real program and a fake browser, and their output is compared.

The columns of `marshal tabs` are tab id, window id, group title and address. The columns of `open` and of a dry run are
action, tab id, group title and address.

- [A developer tidies the tabs of the day](#a-developer-tidies-the-tabs-of-the-day)
- [An on-call engineer opens the pages for an incident](#an-on-call-engineer-opens-the-pages-for-an-incident)
- [A team lead prepares the same meeting every week](#a-team-lead-prepares-the-same-meeting-every-week)
- [A researcher turns tabs into a reading list](#a-researcher-turns-tabs-into-a-reading-list)
- [A traveller closes the tabs of a finished search](#a-traveller-closes-the-tabs-of-a-finished-search)
- [An AI agent works in the browser of a person](#an-ai-agent-works-in-the-browser-of-a-person)

## A developer tidies the tabs of the day

**Who and when.** A developer reviews code and watches builds. Links come from the chat and from mails, and each one opens a
new tab. In the afternoon the same review is open twice, and builds stand between reviews and documentation.

The tabs:

```console
$ marshal tabs
11	1		https://code.example.com/acme/shop/pull/41
12	1		https://docs.example.com/api/orders
13	1		https://ci.example.com/acme/shop/runs/902
14	1		https://code.example.com/acme/shop/pull/41#comment-7
15	1		https://chat.example.com/team
16	1		https://code.example.com/acme/site/pull/8
```

The rules, once, in `~/.config/marshal/rules.yaml`:

```yaml
groups:
  - name: Reviews
    color: blue
    match: ["code.example.com/*/*/pull/**"]
  - name: Builds
    color: yellow
    match: ["ci.example.com/**"]
```

Look first, then do it:

```console
$ marshal sync --dry-run
close	14		https://code.example.com/acme/shop/pull/41#comment-7
group	11	Reviews	https://code.example.com/acme/shop/pull/41
group	16	Reviews	https://code.example.com/acme/site/pull/8
group	13	Builds	https://ci.example.com/acme/shop/runs/902
closed 1, grouped 3, moved 3 (dry run)
$ marshal sync
closed 1, grouped 3, moved 3
$ marshal groups
Reviews	blue	window 1	2 tabs
  11	https://code.example.com/acme/shop/pull/41
  16	https://code.example.com/acme/site/pull/8
Builds	yellow	window 1	1 tabs
  13	https://ci.example.com/acme/shop/runs/902
```

A link that comes from a script or from another program goes to its group at once, by the same rules:

```console
$ marshal open https://code.example.com/acme/shop/pull/52
open	1000	Reviews	https://code.example.com/acme/shop/pull/52
opened 1, reloaded 0
```

**Without it.** The developer drags tabs by hand, and tomorrow the strip looks the same again. A double review tab can
hold a comment that is written but not sent, so closing by hand needs a look at both.

**The limit.** `sync` runs only when it is called. It also cannot see a comment that is not sent: it keeps the active tab or
the left one, so look at the dry run.

## An on-call engineer opens the pages for an incident

**Who and when.** An engineer is called at night because orders fail. The first minutes go into finding the same pages as
last time: the dashboard, the logs, the instructions. The team keeps their addresses in a file.

```console
$ cat orders-incident.txt
https://dashboards.example.com/d/orders
https://logs.example.com/search?service=orders&level=error
https://wiki.example.com/instructions/orders
$ xargs marshal open --group "Incident: orders" < orders-incident.txt
open	1000	Incident: orders	https://dashboards.example.com/d/orders
open	1001	Incident: orders	https://logs.example.com/search?service=orders&level=error
open	1002	Incident: orders	https://wiki.example.com/instructions/orders
opened 3, reloaded 0
```

During the work one command loads all of them again. At the end the ids from the first answer close them:

```console
$ marshal reload --group "Incident: orders"
reloaded 3
$ marshal close 1000 1001 1002
closed 3
```

**Without it.** The pages are searched in the history or in old chat messages. Afterwards they stay open between the other
tabs, and an old dashboard is taken for a new one.

**The limit.** `marshal` opens and reloads pages, but it does not read them. It does not know that a page asks for a login
or shows an error.

## A team lead prepares the same meeting every week

**Who and when.** A team lead shows the same four pages every Monday. Two browser profiles are open on the laptop, one for
work and one for private things, and the private one must stay out of it.

```console
$ marshal profiles
private	2222bbbb2222bbbb	Google Chrome	
work	1111aaaa1111aaaa	Google Chrome	
$ cat monday.txt
https://board.example.com/team/open
https://calendar.example.com/team
https://numbers.example.com/weekly
https://notes.example.com/monday
```

Without a profile the command does nothing and says why. With it, the pages open in one group, in the order of the file:

```console
$ xargs marshal open --group Monday < monday.txt
several browser profiles are connected, choose one: "private" (id 2222bbbb2222bbbb), "work" (id 1111aaaa1111aaaa)
use --profile <name>; the name is set in the options of the extension
$ xargs marshal open --profile work --group Monday < monday.txt
open	1000	Monday	https://board.example.com/team/open
open	1001	Monday	https://calendar.example.com/team
open	1002	Monday	https://numbers.example.com/weekly
open	1003	Monday	https://notes.example.com/monday
opened 4, reloaded 0
```

Next week the group is still there. The same command loads the pages again and opens no second copy:

```console
$ xargs marshal open --profile work --group Monday < monday.txt
reload	1000	Monday	https://board.example.com/team/open
reload	1001	Monday	https://calendar.example.com/team
reload	1002	Monday	https://numbers.example.com/weekly
reload	1003	Monday	https://notes.example.com/monday
opened 0, reloaded 4
```

**Without it.** A bookmark folder opens all pages too, but every week it opens them again next to the old ones, in the
window that is in front.

**The limit.** A page is found again by its address. When a page sends the browser to another address, for example with a date
in it, the next call opens it again.

## A researcher turns tabs into a reading list

**Who and when.** A researcher follows references from paper to paper. After an hour there are many tabs, and the browser gets
slow. Closing them would lose the trail.

```console
$ marshal tabs
21	1		https://papers.example.org/2019/sleep-and-memory
22	1		https://mail.example.com/inbox
23	1		https://papers.example.org/2021/naps?lang=en
24	1		https://papers.example.org/2023/dreams
```

Write the addresses to a file, look at the file, then close these tabs:

```console
$ marshal tabs --match "papers.example.org/**" | cut -f4 > reading-list.txt
$ cat reading-list.txt
https://papers.example.org/2019/sleep-and-memory
https://papers.example.org/2021/naps?lang=en
https://papers.example.org/2023/dreams
$ marshal close --match "papers.example.org/**" --yes
closed 3
```

Another day, open the list again:

```console
$ xargs marshal open --group Reading < reading-list.txt
open	1000	Reading	https://papers.example.org/2019/sleep-and-memory
open	1001	Reading	https://papers.example.org/2021/naps?lang=en
open	1002	Reading	https://papers.example.org/2023/dreams
opened 3, reloaded 0
```

**Without it.** The tabs stay open for weeks because nobody dares to close them, or the addresses are copied one by one.

**The limit.** The file has the addresses only. The place in the text, a filled form and the history of the tab are lost.

## A traveller closes the tabs of a finished search

**Who and when.** Somebody compares rooms for a holiday and opens one tab for each. The room is booked, and the tabs are
spread between mail, maps and the booking.

```console
$ marshal tabs
31	1		https://www.rooms.example/lake/12
32	1		https://mail.example.com/inbox
33	1		https://www.rooms.example/lake/15
34	1		https://maps.example.com/lake
36	1		https://booking.example.com/confirmed
35	2		https://m.rooms.example/lake/15
```

A mask finds them in all windows. The first command shows them, the second one closes them:

```console
$ marshal close --match "*.rooms.example/**" --dry-run
close	31		https://www.rooms.example/lake/12
close	33		https://www.rooms.example/lake/15
close	35		https://m.rooms.example/lake/15
closed 3 (dry run)
$ marshal close --match "*.rooms.example/**" --yes
closed 3
```

**Without it.** Each tab is closed by hand, and the confirmation is easily closed with them.

**The limit.** A mask looks at the address and not at the content. It also takes pinned tabs. A closed tab comes back only through
the history of the browser.

## An AI agent works in the browser of a person

**Who and when.** A person asks an AI agent to collect the pages about a release. The browser is the one the person works in.
The agent must find its own tabs again and leave the others alone.

The person protects the groups that nobody may touch:

```yaml
protected: ["keep:"]
```

```console
$ marshal tabs
41	1	keep: tax	https://forms.example.com/tax/2026
42	1		https://news.example.com/today
```

The agent opens a page in a group of its own. The answer has the id of the new tab:

```console
$ marshal open --json --group "Agent: release" https://code.example.com/acme/shop/releases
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
      "group": "Agent: release",
      "url": "https://code.example.com/acme/shop/releases"
    }
  ],
  "steps": [
    {
      "kind": "open",
      "window_id": 1,
      "group_id": -1,
      "title": "Agent: release",
      "color": "purple",
      "index": 0,
      "url": "https://code.example.com/acme/shop/releases"
    }
  ]
}
```

A wrong step is refused, and the exit code tells the agent why. Then it closes only its own tab:

```console
$ marshal close 41 42; echo "exit code $?"
the step "close" would touch the protected group "keep: tax", nothing was changed
the group belongs to a person or to another program; use --force to do it anyway
exit code 3
$ marshal close 1000
closed 1
```

**Without it.** An agent that controls the browser by screen and mouse takes the focus from the person, and nothing stops it
from closing the half-filled form.

**The limit.** The protection stops mistakes. It is not a security border: an agent can add `--force`, and it can read the
addresses of all tabs. [SECURITY.md](../SECURITY.md) says more. The agent cannot read the content of a page this way.
