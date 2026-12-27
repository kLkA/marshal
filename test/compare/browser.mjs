// A browser with one profile for compare.mjs: it starts a program as the native messaging host, like a browser does, and
// runs the real background.js over a fake browser interface behind it.
//
//   node browser.mjs <program> <scene.json> <log.json>
//
// It ends when its input is closed. Then the log has the frames that came from the host, its error output and its exit code.
import { spawn } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { endianness } from "node:os";

import { startExtension } from "../extension.mjs";
import { FakeBrowser } from "../fake_browser.mjs";

const ORIGIN = "chrome-extension://nlnpomfbfilnajimlcfmnleanckhfnfc/";
const [program, sceneFile, logFile] = process.argv.slice(2);
// refused: an address that the browser does not open. hello: changes the answer of the extension. silent: operations without
// an answer. odd: frames that the browser sends first.
const { tabs = [], groups = [], lastWindow = 1, stored = {}, refused, hello, silent = [], odd = [] } = JSON.parse(readFileSync(sceneFile));

const browser = new FakeBrowser(tabs, groups, lastWindow);
const create = browser.tabs.create;
browser.tabs.create = async (tab) => {
  if (tab.url === refused) {
    throw new Error("the browser refused the address");
  }
  return create(tab);
};
const extension = await startExtension(browser, stored);

const host = spawn(program, [ORIGIN], { stdio: ["pipe", "pipe", "pipe"] });
const log = { frames: [], stderr: "" };
host.stderr.on("data", (part) => (log.stderr += part));
host.stdin.on("error", () => {});

function write(text) {
  const payload = Buffer.from(text);
  const header = Buffer.alloc(4);
  endianness() === "LE" ? header.writeUInt32LE(payload.length) : header.writeUInt32BE(payload.length);
  host.stdin.write(Buffer.concat([header, payload]));
}
odd.forEach(write);

let received = Buffer.alloc(0);
host.stdout.on("data", (part) => {
  received = Buffer.concat([received, part]);
  while (received.length >= 4) {
    const size = endianness() === "LE" ? received.readUInt32LE() : received.readUInt32BE();
    if (received.length < 4 + size) {
      return;
    }
    const text = received.subarray(4, 4 + size).toString();
    received = received.subarray(4 + size);
    log.frames.push(text);
    void answer(JSON.parse(text));
  }
});

async function answer({ id, op, args }) {
  if (silent.includes(op)) {
    return;
  }
  const response = { ...(await extension.send(op, args)), id };
  if (op === "hello" && hello) {
    Object.assign(response, hello.response);
    Object.assign(response.result ?? {}, hello.result);
  }
  write(JSON.stringify(response));
}

host.on("exit", (code, signal) => {
  writeFileSync(logFile, JSON.stringify({ ...log, left: received.length, code, signal }));
  process.exit();
});
process.stdin.on("end", () => host.stdin.end()).resume();
