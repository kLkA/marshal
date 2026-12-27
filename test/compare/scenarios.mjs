// The scenarios of compare.mjs. <HOME> is the home folder, <CONFIG> the folder for the settings of programs in it.
const RULES = ".config/marshal/rules.yaml";
const PR = 'groups:\n  - name: PR\n    color: blue\n    match: ["code.example.com/*/*/pull/**"]\n';
const KEEP = `protected: ["keep:"]\n${PR}`;
const DOCS = `${KEEP}  - name: Docs\n    match: ["docs.example.com/**", "*.docs.example.org/My File/*"]\n`;
const REFUSED = "https://refused.example.com/";
const NEWS = "https://news.example.com/";
const NO_GROUP = -1;

const tab = (id, windowId, groupId, url, more) => ({ id, windowId, groupId, url, title: `Title ${id}`, pinned: false, active: false, ...more });
const profile = (more) => ({ stored: { instance: "aaaa" }, refused: REFUSED, ...more });
const demo = (more) =>
  profile({
    tabs: [
      tab(1, 1, NO_GROUP, "https://example.com/x"),
      tab(2, 1, NO_GROUP, "https://example.com/x#top", { active: true }),
      tab(3, 1, 10, "https://code.example.com/a/b/pull/1"),
      tab(4, 1, 11, "https://example.org/read?a=1&b=<2>"),
      tab(5, 1, 11, "https://example.org/read?a=1&b=<2>"),
      tab(6, 2, NO_GROUP, "https://example.net/pinned", { pinned: true }),
      tab(7, 2, NO_GROUP, "https://example.net/loose"),
      tab(8, 1, NO_GROUP, "https://docs.example.com/My%20File/%C3%A9", { title: "Zoë \"q\" \\ 日本 👋 \u2028" }),
    ],
    groups: [
      { id: 10, windowId: 1, title: "PR", color: "blue" },
      { id: 11, windowId: 1, title: "keep: reading", color: "red" },
    ],
    lastWindow: 2,
    ...more,
  });

const CHANGES = [
  ["close", "1", "3"],
  ["close", "--match", "example.com/**", "--yes"],
  ["close", "--match", "absent.example.com/**", "--yes"],
  ["close", "--match", "docs.example.com/My File/*", "--yes"],
  ["close", "99"],
  ["close", "1", "1"],
  ["move", "3", "0"],
  ["move", "3", "-1"],
  ["move", "1", "99999"],
  ["move", "+1", "2"],
  ["unpin", "6"],
  ["reload", "1", "2"],
  ["reload", "--group", "PR"],
  ["reload", "--group", "ABSENT"],
  ["group", "PR", "1"],
  ["group", "--color", "red", "NEW <&>", "7", "1"],
  ["open", "--group", "PR", "https://code.example.com/a/b/pull/1#note", "https://example.com/new"],
  ["open", "--group", "New", "https://example.com/1", "https://example.com/2", "https://example.com/1#again"],
  ["open", "https://docs.example.com/1", "https://code.example.com/a/b/pull/2", NEWS, "https://docs.example.com/2"],
  ["open", "--group", "PR", "https://example.com/1", REFUSED, "https://example.com/3"],
  ["open", REFUSED],
  ["open", "about:blank", "mailto:ada@example.com"],
  ["sync"],
];
const PROTECTED = [
  ["close", "1", "4"],
  ["close", "--match", "example.org/**", "--yes"],
  ["move", "4", "0"],
  ["move", "1", "3"],
  ["reload", "5"],
  ["reload", "--group", "keep: reading"],
  ["group", "PR", "4"],
  ["group", "keep: reading", "1"],
  ["open", "--group", "keep: reading", "https://example.com/new"],
  ["open", "--group", "keep: reading", "https://example.org/read?a=1&b=<2>"],
];
const WRONG = [
  [], ["unknown"], ["Ünknown\u00a0\u0001\"x"], ["tabs", "x"], ["tabs", "--nope"], ["tabs", "---json"], ["tabs", "--=x"], ["tabs", "--json=maybe"], ["tabs", "--match"],
  ["tabs", "--match", "https://example.com"], ["tabs", "--match", "["], ["tabs", "--match", "/"], ["tabs", "--match", "[::1]/**"], ["tabs", "--match", "a/[]a]"],
  ["close"], ["close", "abc"], ["close", "1.5"], ["close", "99999999999999999999"], ["close", "--yes", "1"], ["close", "--match", "example.com/**", "1"], ["close", "--match", "example.com/**"],
  ["move", "1"], ["move", "1", "2", "3"], ["move", "1", "-2"], ["sync", "foo", "--dry-run"], ["sync", "--force"],
  ["group", "PR"], ["group", "", "3"], ["group", "--color", "magenta", "X", "3"], ["reload"], ["reload", "--group", "PR", "3"], ["unpin"], ["unpin", "x"],
  ["open"], ["open", "--group", "", NEWS], ["open", "--color", "red", NEWS], ["open", "--group", "X"], ["open", "--group", "X", "example.com"],
  ["open", "--group", "X", "--color", "magenta", NEWS], ["open", "https://example.com/%zz"], ["open", "https://exa mple.com"], ["open", ":x"], ["open", "https://[::1"],
  ["open", "https://a:b:c/"], ["open", "//example.com"], ["open", "https://example.com/\u0001"], ["open", ""],
  ["install", "x"], ["install", "--browser", "safari"], ["install", "--browser"], ["uninstall", "x"], ["doctor", "x"], ["profiles", "x"], ["version", "x"],
  ["completion"], ["completion", "tcsh"], ["completion", "bash", "zsh"], ["help", "unknown"], ["unknown", "--help"],
];
const COMMANDS = ["install", "uninstall", "doctor", "profiles", "tabs", "groups", "sync", "open", "group", "move", "reload", "unpin", "close", "completion", "version"];
const READS = [
  ["tabs"], ["tabs", "--json"], ["tabs", "-json=true"], ["tabs", "--json=0"], ["tabs", "--match", "example.org/**", "--json"], ["tabs", "--match", "*.example.com/**"],
  ["tabs", "--match", "docs.example.com/My File/é"], ["tabs", "--match", "docs.example.com/My%20File/%c3%A9"], ["tabs", "--match", "[c-d]o??.example.com/**"], ["tabs", "--match", "absent/**", "--json"],
  ["groups"], ["groups", "--json"], ["profiles"], ["profiles", "--json"], ["tabs", "--profile", "aaaa"], ["tabs", "--profile", "absent"],
];
const YAML = {
  empty: "", comment: "# only a comment\n", "no groups": "groups: []\n", null: "~\n", "a list": "- a\n", "a text": "some long text here\n", "a number": "17\n",
  "unknown color": "groups:\n  - name: PR\n    match: [\"example.com/**\"]\n  - name: CI\n    color: rd\n    match: [\"example.com/**\"]\n",
  "no name": "groups:\n  - match: [\"example.com/**\"]\n", "no masks": "groups:\n  - name: PR\n",
  twice: "groups:\n  - name: PR\n    match: [\"example.com/**\"]\n  - name: PR\n    match: [\"example.org/**\"]\n",
  scheme: "groups:\n  - name: PR\n    match: [\"https://example.com/**\"]\n", "bad mask": "groups:\n  - name: PR\n    match: [\"example.com/[a\"]\n",
  "empty prefix": `protected: [""]\n${PR}`, "unknown protection": `protection: soft\n${PR}`, "protected rule": `protected: ["P"]\n${PR}`,
  "unknown key": "group:\n  - name: PR\n", "unknown key in a group": "groups:\n  - name: PR\n    colour: red\n    match: [example.com]\n", "a text for a list": "protected: keep\n", "a number for a list": "protected: 5\ngroups: true\n",
  "a long text for a list": "protected: \"a very long prefix\"\n", "a list for a text": "protection: [a]\n", "a map in a list": "protected: [{a: b}, 1.5, 2026-01-02, ~, x]\n",
  "a null in a list": "protected: [~, \"keep:\", null, 12, true]\n", "a key twice": `protected: [a]\nprotected: [b]\n${PR}`, "a key twice in a group": "groups:\n  - name: PR\n    name: CI\n    match: [a]\n",
  "an anchor": "groups:\n  - &a {name: A, color: red, match: [a.example.com]}\n  - {<<: *a, name: B}\n", "a group on its own lines": "groups:\n  -\n    # text\n    name: PR\n",
  "two documents": `${KEEP}---\n[broken\n`, "a document start": `---\n${KEEP}...\n`, relaxed: `protection: relaxed\n${KEEP}`, "numbers as names": "groups:\n  - {name: 12, match: [1.example.com]}\n",
  folded: "groups:\n  - name: >-\n      My\n      Group\n    match:\n      - 'example.com/**'\n", "windows line ends": KEEP.replaceAll("\n", "\r\n"), "byte order mark": `\ufeff${KEEP}`,
};
const BROKEN_YAML = { "an open list": "groups: [\n", "a tab": "groups:\n\t- name: x\n", "a wrong indentation": "groups:\n  - name: a\n color: b\n", "an unknown anchor": "groups: *a\n" };

// A state and rules from a number. The numbers of two runs are equal.
function random(seed) {
  let state = seed + 1;
  const below = (limit) => {
    state = (Math.imul(state, 1103515245) + 12345) >>> 0;
    return (state >>> 16) % limit;
  };
  const urls = ["https://code.example.com/a/b/pull/1", "https://code.example.com/a/b/pull/1/files", "https://ci.example.com/a/1", "https://ci.example.com/a/2", "https://example.com/page", "https://example.com/second", "https://example.com/page#a", "https://example.com/page#/route", ""];
  const titles = ["PR", "CI", "notes", "keep: a", "keep: b", "CI", ""];
  const [tabs, groups] = [[], []];
  for (let windowId = 1; windowId <= 2; windowId++) {
    const add = (groupId, pinned) => tabs.push(tab(tabs.length + 1, windowId, groupId, urls[below(urls.length)], { pinned, active: below(4) === 0 }));
    for (let n = below(3); n > 0; n--) add(NO_GROUP, true);
    for (let n = below(8); n > 0; n--) {
      if (below(2) === 0) {
        add(NO_GROUP, false);
        continue;
      }
      const id = 10 * windowId + groups.length;
      groups.push({ id, windowId, title: titles[below(titles.length)], color: "grey" });
      for (let m = 1 + below(3); m > 0; m--) add(id, false);
    }
  }
  const rules = `protected: ["keep:"]\nprotection: ${below(3) === 0 ? "relaxed" : "strict"}\n${PR.replace("protected", "")}  - name: CI\n    match: ["ci.example.com/**"]\n`;
  return { rules, scene: profile({ tabs, groups }) };
}

// The random strips that sync plans in another way than the release before.
const OTHER_PLANS = [10, 33, 40, 45];
const SIGN = "\x1b]0;x\x07\x9b2J\x7f";
const MANIFEST = (folder) => `<CONFIG>/${folder}/NativeMessagingHosts/io.github.klka.marshal.json`;
const [CHROME, CHROMIUM] = process.platform === "darwin" ? ["Google/Chrome", "Chromium"] : ["google-chrome", "chromium"];
const STARTED = { [`<CONFIG>/${CHROME}/Local State`]: "{}", [`<CONFIG>/${CHROMIUM}/Local State`]: "{}" };

export function scenarios() {
  const withRules = (text) => ({ [RULES]: text });
  const insert = ([name, ...args], ...words) => [name, ...words, ...args];
  const list = [
    { name: "a wrong command line", files: withRules(KEEP), profiles: [demo()], steps: WRONG },
    { name: "the help", steps: [["--help"], ["help"], ["-h"], ["help", "-x"], ...COMMANDS.flatMap((name) => [[name, "--help"], ["help", name], [name, "1", "-h"]])] },
    { name: "the completion", steps: [["completion", "bash"], ["completion", "zsh"], ["completion", "fish"]] },
    { name: "the version", steps: [["version"], ["--version"], ["-version", "--json"]] },
    { name: "no browser", steps: [["tabs"], ["profiles", "--json"], ["close", "1"], ["open", NEWS], ["sync"], ["doctor"], ["doctor", "--json"]] },
    { name: "reading", files: withRules(KEEP), profiles: [demo()], steps: READS },
    { name: "an empty browser", differs: ["open without a window"], profiles: [profile({ lastWindow: 0 })], steps: [["tabs"], ["tabs", "--json"], ["groups", "--json"], ["open", NEWS], ["sync", "--rules", "/absent.yaml"]] },
    { name: "changes one after the other", files: withRules(DOCS), profiles: [demo()], steps: CHANGES.flatMap((args) => [insert(args, "--dry-run"), insert(args, "--json"), ["tabs"]]) },
    { name: "protected groups", files: withRules(KEEP), profiles: [demo()], steps: PROTECTED.flatMap((args) => [args, insert(args, "--dry-run"), insert(args, "--dry-run", "--force"), insert(args, "--json")]) },
    { name: "a relaxed protection", files: withRules(`protection: relaxed\n${KEEP}`), profiles: [demo()], steps: [...PROTECTED.map((args) => insert(args, "--dry-run", "--json")), ["sync", "--dry-run"], ["sync"], ["groups"]] },
    { name: "without a rules file", profiles: [demo()], steps: [...PROTECTED.map((args) => insert(args, "--dry-run")), ["close", "4"], ["sync"], ["close", "--rules", "/absent.yaml", "1"], ["close", "--rules", "<HOME>", "1"]] },
    { name: "a failed sync", files: withRules(`${KEEP}  - name: New\n    match: ["example.net/**"]\n`), profiles: [demo()], steps: [["sync", "--json"], ["sync"], ["tabs"]] },
    { name: "a name from the options", files: withRules(KEEP), profiles: [demo({ stored: { instance: "aaaa", name: "Zoë \"work\"" } })], steps: [["profiles"], ["profiles", "--json"], ["tabs", "--profile", "Zoë \"work\""], ["close", "--json", "1"], ["doctor"]] },
    {
      name: "two profiles", files: withRules(KEEP), profiles: [demo({ stored: { instance: "bbbb", name: "work" } }), demo()],
      steps: [["profiles"], ["profiles", "--json"], ["tabs"], ["sync"], ["close", "--profile", "work", "1"], ["tabs", "--profile", "aaaa"], ["tabs", "--profile", "x\n\"y\""], ["doctor"], ["uninstall", "--dry-run"], ["uninstall"], ["tabs", "--profile", "work"]],
    },
    { name: "two profiles with one id", profiles: [demo({ stored: { instance: "aaaa", name: "a" } }), demo({ stored: { instance: "aaaa", name: "b" } })], steps: [["profiles"], ["profiles", "--json"], ["tabs"], ["tabs", "--profile", "a"], ["tabs", "--profile", "b"], ["doctor"]] },
    { name: "an old extension", profiles: [demo({ hello: { result: { protocol: 1 } } })], steps: [["tabs"], ["profiles"], ["doctor"]] },
    { name: "a new extension", profiles: [demo({ hello: { result: { protocol: 3 } } })], steps: [["tabs"], ["profiles", "--json"], ["doctor", "--json"]] },
    { name: "an extension without hello", profiles: [demo({ hello: { response: { ok: false, code: undefined, error: "x", result: undefined } } })], steps: [["tabs"], ["profiles"]] },
    { name: "an extension that fails", profiles: [demo({ hello: { response: { ok: false, code: "failed", error: "no \"storage\"" } } })], steps: [["tabs"]] },
    ...["../../evil", "", "ABC", "a".repeat(33)].map((instance) => ({ name: `the wrong id ${instance}`, profiles: [demo({ hello: { result: { instance } } })], steps: [["tabs"]] })),
    { name: "a silent browser", profiles: [demo({ silent: ["state"] })], steps: [["tabs"]] },
    { name: "odd frames", profiles: [demo({ odd: ["", "not json", "[]", '{"id":5}', '{"id":"77","ok":true}', '{"id":"1"'] })], steps: [["tabs", "--json"]] },
    { name: "control characters", profiles: [demo({ stored: { instance: "aaaa", name: `n${SIGN}` }, groups: [{ id: 10, windowId: 1, title: `t${SIGN}`, color: "blue" }, { id: 11, windowId: 1, title: "x", color: "red" }] })], steps: [["tabs"], ["groups"], ["profiles"], ["close", "3"]] },
    { name: "control characters in JSON", profiles: [demo({ tabs: [tab(1, 1, NO_GROUP, "https://example.com", { title: `t${SIGN}\t\n\b\f` })], groups: [] })], steps: [["tabs", "--json"]] },
    { name: "other controls in JSON", profiles: [demo({ tabs: [tab(1, 1, NO_GROUP, "https://example.com", { title: "\x01\x1b\t\n\b\f\u2028\u2029\ufeff\u00a0" })], groups: [] })], steps: [["tabs", "--json"]] },
    {
      name: "lines from another program", profiles: [demo()],
      steps: [
        '{"id":"1","op":"new_id"}', '{"id":"ü<","op":"x\\u0001"}', "{}", '{"id":"7","op":"hello"}', '{"id":"8","op":"hello","args":{"a":[1.0,  "b\\u00e9<"]}}', ' {"op" : "state", "id":"9", "more": 1} ',
        '{"id":"10","op":"apply","args":{"steps":[{"kind":"nothing","group_id":-1}]}}', '{"id":"11","op":"apply","args":null}', '{"id":"12","op":"apply","args": { "steps" : [ ] } }',
        `{"id":"${"x".repeat(1 << 20)}"}`, `{"id":"13","op":"apply","args":{"a":"${"<".repeat(300_000)}"}}`,
      ].map((line) => ({ socket: "aaaa.sock", ask: `${line}\n` })),
    },
    { name: "wrong lines from another program", profiles: [demo()], steps: ["not json", "", '{"id":1}', "[1]", '{"id":"1"'].map((line) => ({ socket: "aaaa.sock", ask: `${line}\n` })) },
    { name: "a host without a browser", steps: ["", "\x01", "\xff\xff\xff\xff", "\x05\x00\x00\x00{}", "\x05\x00\x00\x00", "\x00\x00\x00\x00"].map((host) => ({ host })) },
    { name: "a host with a link for its folder", files: { "<CONFIG>/marshal/run": { link: "other" }, "other/x": "" }, steps: [{ host: "" }, ["tabs"], ["doctor"]] },
    { name: "a folder that others can open", modes: { "<CONFIG>/marshal/run": 0o755 }, steps: [["tabs"], ["doctor"], { host: "" }, ["tabs"]] },
    { name: "files that a crash left", modes: { "<CONFIG>/marshal/run": 0o700 }, files: { "<CONFIG>/marshal/run/dead.sock": "", "<CONFIG>/marshal/run/dead.sock.lock": "", "<CONFIG>/marshal/run/notes.txt": "" }, steps: [["tabs"], ["uninstall", "--dry-run"], ["uninstall"]] },
    { name: "install without a browser", steps: [["install"], ["install", "--json"], ["install", "--browser", "brave", "--browser=edge", "--dry-run"], ["uninstall"]] },
    {
      name: "install and uninstall", files: { ...STARTED, ...withRules(KEEP) }, profiles: [demo()],
      steps: [["doctor"], ["install", "--dry-run"], ["install", "--dry-run", "--json"], ["install"], ["install", "--json"], ["install", "--browser", "brave", "--browser", "vivaldi"], ["doctor"], ["doctor", "--json"], ["uninstall", "--dry-run", "--json"], ["uninstall"], ["uninstall", "--json"]],
    },
    { name: "the files of an installation", differs: ["the extension"], files: STARTED, steps: [["install"]] },
    { name: "the files after uninstall", files: { ...STARTED, "<CONFIG>/marshal/extension/notes.txt": "mine" }, steps: [["install"], ["uninstall"]] },
    {
      name: "another program is registered", differs: ["the extension"], files: { ...STARTED, "other/marshal": "", [MANIFEST(CHROME)]: '{"path": "<HOME>/other/marshal"}', [MANIFEST(CHROMIUM)]: '{"path": "/gone/marshal"}' },
      steps: [["doctor"], ["install"], ["uninstall"], ["install", "--force", "--dry-run"], ["install", "--force"], ["doctor"]],
    },
    { name: "a broken registration", differs: ["the extension"], files: { ...STARTED, [MANIFEST(CHROME)]: "{broken", [MANIFEST(CHROMIUM)]: '{"path": 5}' }, steps: [["doctor"], ["install"], ["doctor"]] },
    { name: "an old extension on the disk", differs: ["the extension"], files: { ...STARTED, "<CONFIG>/marshal/extension/background.js": "old" }, steps: [["doctor"], ["install"], ["doctor"]] },
    { name: "no home", env: { HOME: null }, steps: [["tabs"], ["version"], { host: "" }] },
    { name: "a home with odd slashes", differs: ["the extension"], env: { HOME: "<HOME>//./x/../" }, profiles: [demo()], steps: [["tabs", "--help"], ["doctor"], ["install", "--browser", "chrome"]] },
    { name: "a home with a long path", home: "h".repeat(90), steps: [["tabs"], ["doctor"], { host: "" }] },
    { name: "a home with a space and <&>", differs: ["the extension"], home: "a b<&>", files: STARTED, profiles: [demo()], steps: [["install"], ["doctor"], ["tabs"]] },
    { name: "a config folder of its own", differs: ["the extension"], env: { XDG_CONFIG_HOME: "<HOME>/own" }, steps: [["doctor"], ["install", "--browser", "chrome"]] },
    { name: "a rules file without access", files: withRules(KEEP), modes: { ".config/marshal": 0o000 }, profiles: [demo()], steps: [["close", "1"], ["sync"], ["doctor"]] },
  ];
  for (const [name, text] of Object.entries(YAML)) {
    list.push({ name: `rules: ${name}`, files: withRules(text), profiles: [demo()], steps: [["sync", "--dry-run"], ["close", "--dry-run", "4"], ["doctor"], ["sync"]] , differs: name === "unknown key in a group" ? ["an unknown key in a group"] : [] });
  }
  for (const [name, text] of Object.entries(BROKEN_YAML)) {
    list.push({ name: `broken rules: ${name}`, files: withRules(text), steps: [["sync"], ["close", "1"], ["doctor"]] });
  }
  for (let seed = 0; seed < 60; seed++) {
    const { rules, scene } = random(seed);
    list.push({ name: `random strip ${seed}`, files: withRules(rules), profiles: [scene], steps: [["sync", "--dry-run", "--json"], ["sync", "--json"], ["sync"], ["groups", "--json"], ["tabs"], ["close", "--dry-run", "--json", "1", "2"]] , differs: OTHER_PLANS.includes(seed) ? ["another plan of sync"] : [] });
  }
  return list;
}
