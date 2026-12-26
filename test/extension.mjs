// Runs the scripts of the extension in Node.js.
import { cpSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const FILES = fileURLToPath(new URL("../internal/extension/files", import.meta.url));
const nothing = { addListener() {} };

// importFresh runs a script of the extension from a new copy, as after a start of the browser.
export async function importFresh(name) {
  const dir = mkdtempSync(join(tmpdir(), "marshal-extension-"));
  cpSync(FILES, dir, { recursive: true });
  writeFileSync(join(dir, "package.json"), '{"type":"module"}');
  await import(pathToFileURL(join(dir, name)));
}

// startExtension runs background.js with the tabs, tabGroups and windows of a fake browser. It returns a
// function that sends a request like the host.
export async function startExtension(browser, stored = {}) {
  let port;
  let connections = 0;
  const waiting = new Map();
  const storageListeners = [];
  const alarms = [];
  globalThis.chrome = {
    ...browser,
    runtime: {
      connectNative: () => {
        connections++;
        const made = {
          closed: false,
          onMessage: { addListener: (listener) => (made.request = listener) },
          onDisconnect: { addListener: (listener) => (made.disconnected = listener) },
          postMessage: (answer) => waiting.get(answer.id)(answer),
          disconnect: () => (made.closed = true),
        };
        port = made;
        return made;
      },
      onStartup: nothing,
      onInstalled: nothing,
    },
    alarms: { onAlarm: { addListener: (listener) => alarms.push(listener) }, create() {} },
    storage: {
      local: {
        get: async (key) => (key in stored ? { [key]: stored[key] } : {}),
        set: async (values) => {
          const changes = Object.fromEntries(Object.entries(values).map(([key, newValue]) => [key, { oldValue: stored[key], newValue }]));
          Object.assign(stored, values);
          storageListeners.forEach((listener) => listener(changes));
        },
      },
      onChanged: { addListener: (listener) => storageListeners.push(listener) },
    },
  };
  await importFresh("background.js");
  let id = 0;
  return {
    stored,
    connections: () => connections,
    port: () => port,
    disconnect: () => port.disconnected(),
    alarm: () => alarms.forEach((listener) => listener()),
    send: (op, args) =>
      new Promise((resolve) => {
        const request = { id: String(++id), op, args };
        waiting.set(request.id, (answer) => resolve(JSON.parse(JSON.stringify(answer))));
        port.request(request);
      }),
  };
}
