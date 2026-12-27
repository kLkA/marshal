// Compares two builds of marshal, for example the last release and a new one.
//
//   node test/compare/compare.mjs <old program> <new program> [part of a name]
//
// Every scenario has a home folder of its own and a fake browser. It runs four times: old command with old host, new with new,
// old with new and new with old. The output, the exit codes, the files with their modes and the frames to the browser must be
// equal. A wanted difference stands in DIFFERENCES with its reason, and it must be there.
import { spawn, spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { availableParallelism, platform } from "node:os";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

import { scenarios } from "./scenarios.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const CONFIG = platform() === "darwin" ? "Library/Application Support" : ".config";

// clean does what the program does with a control character in a text.
const NAMES = { "\x07": "\\a", "\b": "\\b", "\f": "\\f", "\n": "\\n", "\r": "\\r", "\t": "\\t", "\v": "\\v" };
const code = (c) => c.charCodeAt(0);
const clean = (c) => NAMES[c] ?? (code(c) < 0x80 ? `\\x${code(c).toString(16).padStart(2, "0")}` : `\\u${code(c).toString(16).padStart(4, "0")}`);

// Each one changes the old result so that it must be equal to the new one.
export const DIFFERENCES = {
  "control characters": {
    reason: "a title or an address from a page must not control the terminal, so the text shows them as \\x1b",
    // A tab and a line end are also the form of the output, so these scenarios have none in their texts.
    change: (text) => text.replace(/[\x00-\x08\x0b-\x1f\x7f-\x9f]/g, clean),
  },
  "control characters in JSON": {
    reason: "JSON allows U+007F to U+009F as they are, and a terminal obeys them, so they are written as codes; the value is equal",
    change: (text) => text.replace(/[\x7f-\x9f]/g, (c) => `\\u${code(c).toString(16).padStart(4, "0")}`),
  },
  "text of a YAML error": {
    reason: "the text comes from another YAML library; the file, the word yaml and the exit code are equal",
    both: (text) => text.replace(/(: yaml: ).*/g, "$1<text>"),
  },
  "text of a JSON error": {
    reason: "the text comes from another JSON reader; the code and the exit code are equal",
    both: (text) => text.replace(/("code":"bad_request","error":").*(")/g, "$1<text>$2").replace(/(is not valid: ).*/g, "$1<text>"),
  },
  "path of the home folder": {
    reason: "one message of doctor showed HOME with its double slashes, and now every message shows the clean path",
    change: (text) => text.replaceAll("//./x/..//", "/"),
  },
  compiler: {
    reason: "the program is made by another compiler, so version names Rust and not Go",
    both: (text) => text.replace(/"(go|rust)": ".*"/, '"<compiler>": ""').replace(/, (go|rust )[\d.]+,/, ", <compiler>,"),
  },
};

const copies = realpathSync(mkdtempSync("/tmp/mc-"));

function buildOf(program) {
  const home = mkdtempSync("/tmp/mc-");
  const { stdout } = spawnSync(program, ["version", "--json"], { env: { HOME: home }, encoding: "utf8" });
  rmSync(home, { recursive: true });
  const { version, commit, time } = JSON.parse(stdout);
  // The command and the host have paths of their own. All scenarios share them: macOS checks each new file before its first
  // start, which takes long.
  const build = { version: version.slice(1), commit, time };
  for (const name of ["command", "host"]) {
    build[name] = join(copies, `${readdirSync(copies).length}`, "marshal");
    mkdirSync(dirname(build[name]));
    copyFileSync(program, build[name]);
    chmodSync(build[name], 0o755);
  }
  return build;
}

// tree lists every file below a folder with its mode and its content.
function tree(root) {
  const found = {};
  const walk = (dir) => {
    for (const name of readdirSync(dir).sort()) {
      const path = join(dir, name);
      const info = lstatSync(path);
      const kind = info.isSocket() ? "socket" : info.isDirectory() ? "folder" : info.isSymbolicLink() ? "link" : "file";
      found[relative(root, path)] = `${kind} ${(info.mode & 0o7777).toString(8)} ${kind === "file" ? readFileSync(path) : ""}`;
      if (kind === "folder" && info.mode & 0o500) {
        walk(path);
      }
    }
  };
  walk(root);
  return found;
}

const wait = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));

// execute runs a program to its end.
function execute(program, args, { env, input }) {
  return new Promise((resolve, reject) => {
    const child = spawn(program, args, { env, cwd: env.PWD });
    const result = { stdout: "", stderr: "" };
    child.stdout.setEncoding("utf8").on("data", (part) => (result.stdout += part));
    child.stderr.setEncoding("utf8").on("data", (part) => (result.stderr += part));
    child.stdin.on("error", () => {});
    child.on("error", reject);
    child.on("close", (exit, signal) => resolve({ ...result, exit, signal }));
    child.stdin.end(input);
  });
}

// ask writes a line to a socket and returns the answer.
function ask(path, line) {
  return new Promise((resolve) => {
    let answer = "";
    const socket = connect(path, () => socket.write(line));
    socket.on("data", (part) => (answer += part));
    socket.on("error", () => {});
    socket.on("close", () => resolve({ answer }));
  });
}

// play runs a scenario with these two programs and returns everything that can be seen.
async function play(scenario, command, host) {
  const root = realpathSync(mkdtempSync("/tmp/mc-"));
  try {
    const home = join(root, scenario.home ?? "h");
    const config = join(home, CONFIG);
    const programs = { command: command.command, host: host.host };
    for (const folder of [home, join(root, "logs")]) {
      mkdirSync(folder, { recursive: true });
    }
    const env = { PATH: process.env.PATH, PWD: home, HOME: home };
    for (const [name, value] of Object.entries(scenario.env ?? {})) {
      value === null ? delete env[name] : (env[name] = value.replaceAll("<HOME>", home));
    }
    const place = (path) => join(home, path.replace("<CONFIG>", CONFIG));
    const filled = (text) => text.replaceAll("<HOME>", home).replaceAll("<CONFIG>", CONFIG).replaceAll("<PROGRAM>", programs.command);
    for (const [path, content] of Object.entries(scenario.files ?? {})) {
      mkdirSync(dirname(place(path)), { recursive: true });
      typeof content === "string" ? writeFileSync(place(path), filled(content)) : symlinkSync(place(content.link), place(path));
    }
    for (const [path, mode] of Object.entries(scenario.modes ?? {})) {
      mkdirSync(place(path), { recursive: true });
      chmodSync(place(path), mode);
    }
    const run = join(config, "marshal", "run");
    const sockets = () => (existsSync(run) ? readdirSync(run).filter((name) => name.endsWith(".sock")) : []);

    const browsers = [];
    for (const [index, scene] of (scenario.profiles ?? []).entries()) {
      const [sceneFile, logFile] = ["scene", "log"].map((name) => join(root, "logs", `${name}-${index}.json`));
      writeFileSync(sceneFile, JSON.stringify(scene));
      const child = spawn(process.execPath, [join(HERE, "browser.mjs"), programs.host, sceneFile, logFile], { env, stdio: ["pipe", "inherit", "inherit"] });
      const ended = new Promise((resolve) => child.on("close", resolve));
      browsers.push({ child, ended, logFile });
      for (let tries = 0; sockets().length <= index && child.exitCode === null; tries++) {
        if (tries > 1000) {
          throw new Error(`the profile ${index} did not connect`);
        }
        await wait(10);
      }
      // The socket gets its mode right after it is made.
      await wait(20);
    }

    const seen = { steps: [] };
    for (const step of scenario.steps) {
      if (Array.isArray(step)) {
        seen.steps.push({ step, ...(await execute(programs.command, step.map(filled), { env })) });
      } else if (step.ask) {
        seen.steps.push(await ask(join(run, step.socket), step.ask));
      } else if ("host" in step) {
        const { stderr, exit } = await execute(programs.host, ["chrome-extension://x/"], { env, input: Buffer.from(step.host, "latin1") });
        // Its first question is out or not when the input ends at once, so the output says nothing.
        seen.steps.push({ stderr, exit });
      }
    }
    seen.files = tree(home);
    for (const { child } of browsers) {
      child.stdin.end();
    }
    seen.browsers = [];
    for (const { ended, logFile } of browsers) {
      await ended;
      seen.browsers.push(JSON.parse(readFileSync(logFile)));
    }
    seen.filesAfter = tree(home);

    // The parts that differ in every run or in every build get names.
    const names = [[programs.command, "<PROGRAM>"], [programs.host, "<PROGRAM>"], [home, "<HOME>"], [root, "<ROOT>"]];
    for (const { version, commit, time } of [command, host]) {
      names.push([`v${version}`, "v<VERSION>"], [`"version": "${version}"`, '"version": "<VERSION>"']);
      names.push([commit, "<COMMIT>"], [commit.slice(0, 7), "<COMMIT>"], [time, "<TIME>"]);
    }
    // A path stands in JSON with codes too.
    const asCode = (text) => text.replace(/[<>&]/g, (c) => `\\u00${code(c).toString(16)}`);
    return eachText(seen, (text) => {
      for (const [from, to] of names) {
        text = text.replaceAll(from, to).replaceAll(asCode(from), to);
      }
      return text.replace(/, modified\n$/, "\n").replace('"modified": true', '"modified": false');
    });
  } finally {
    for (const path of Object.keys(scenario.modes ?? {})) {
      const place = join(root, scenario.home ?? "h", path.replace("<CONFIG>", CONFIG));
      existsSync(place) && chmodSync(place, 0o700);
    }
    rmSync(root, { recursive: true, force: true });
  }
}

const eachText = (value, change) =>
  typeof value === "string" ? change(value)
  : Array.isArray(value) ? value.map((item) => eachText(item, change))
  : value && typeof value === "object" ? Object.fromEntries(Object.entries(value).map(([key, item]) => [key, eachText(item, change)]))
  : value;

// differences lists the places where two results are not equal.
function differences(a, b, path = "") {
  if (a && b && typeof a === "object" && typeof b === "object") {
    return [...new Set([...Object.keys(a), ...Object.keys(b)])].flatMap((key) => differences(a[key], b[key], `${path}/${key}`));
  }
  return a === b ? [] : [`${path}\n      old ${JSON.stringify(a)}\n      new ${JSON.stringify(b)}`];
}

const [oldProgram, newProgram, filter = ""] = process.argv.slice(2);
if (!newProgram) {
  console.error("usage: node compare.mjs <old program> <new program> [part of a name]");
  process.exit(2);
}
const [old, fresh] = [buildOf(oldProgram), buildOf(newProgram)];
const PAIRS = { "new command, new host": [fresh, fresh], "old command, new host": [old, fresh], "new command, old host": [fresh, old] };
const chosen = scenarios().filter(({ name }) => name.includes(filter));
const count = { runs: 0, steps: 0, frames: 0, failed: 0 };
const wanted = {};

async function check(scenario) {
  const base = await play(scenario, old, old);
  count.steps += base.steps.length;
  count.frames += base.browsers.reduce((sum, { frames }) => sum + frames.length, 0);
  for (const [pair, [command, host]] of Object.entries(PAIRS)) {
    const result = await play(scenario, command, host);
    count.runs++;
    let [before, after] = [base, result];
    // With the old command its output is the old one too.
    const names = scenario.differs ?? [];
    const applies = names.filter((name) => pair === "new command, new host" || (scenario.side ?? "command") === (command === fresh ? "command" : "host"));
    for (const name of applies) {
      if (differences(before, after).length === 0) {
        count.failed++;
        console.log(`FAILED ${scenario.name} (${pair}): the wanted difference "${name}" is not there`);
      }
      const { change, both } = DIFFERENCES[name];
      before = eachText(before, change ?? both);
      after = both ? eachText(after, both) : after;
      wanted[name] = (wanted[name] ?? 0) + 1;
    }
    const found = differences(before, after);
    if (found.length > 0) {
      count.failed++;
      console.log(`FAILED ${scenario.name} (${pair})\n    ${found.slice(0, 6).join("\n    ")}`);
    }
  }
}

const queue = [...chosen];
await Promise.all(
  Array.from({ length: Math.min(6, availableParallelism()) }, async () => {
    for (let scenario; (scenario = queue.shift()); ) {
      await check(scenario).catch((error) => {
        count.failed++;
        console.log(`FAILED ${scenario.name}: ${error.stack}`);
      });
    }
  }),
);
console.log(`${chosen.length} scenarios, ${count.steps} steps and ${count.frames} frames of the old build, ${count.runs} runs compared, ${count.failed} failed`);
for (const [name, times] of Object.entries(wanted)) {
  console.log(`wanted difference in ${times} runs: ${name}: ${DIFFERENCES[name].reason}`);
}
rmSync(copies, { recursive: true });
process.exit(count.failed > 0 ? 1 : 0);
