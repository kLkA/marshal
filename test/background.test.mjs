import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import test from "node:test";

import { importFresh, startExtension } from "./extension.mjs";
import { FakeBrowser } from "./fake_browser.mjs";

const oneTab = () => new FakeBrowser([{ id: 3, windowId: 1, groupId: -1, url: "https://example.com", pinned: false }], []);

test("hello makes one id and keeps it", async () => {
  const first = await startExtension(oneTab());
  const [a, b] = await Promise.all([first.send("hello"), first.send("hello")]);
  assert.match(a.result.instance, /^[0-9a-f]{16}$/);
  assert.equal(a.result.instance, b.result.instance);
  assert.equal(a.result.name, "");
  assert.equal(a.result.browser, "Chromium");
  assert.equal(typeof a.result.protocol, "number");

  const second = await startExtension(oneTab(), { ...first.stored, name: "work" });
  const later = await second.send("hello");
  assert.equal(later.result.instance, a.result.instance);
  assert.equal(later.result.name, "work");
});

test("state returns the tabs and the last window", async () => {
  const { result } = await (await startExtension(oneTab())).send("state");
  assert.equal(result.tabs[0].window_id, 1);
  assert.equal(result.last_window_id, 1);
});

test("state works without a window", async () => {
  const browser = new FakeBrowser([], []);
  browser.windows.getLastFocused = async () => {
    throw new Error("No last-focused window");
  };
  const { result } = await (await startExtension(browser)).send("state");
  assert.equal(result.last_window_id, 0);
});

test("a new group from open is collapsed", async () => {
  const browser = oneTab();
  const { send } = await startExtension(browser);
  await send("apply", { steps: [{ kind: "open", window_id: 1, group_id: -1, title: "News", color: "red", url: "https://example.com/1" }] });
  assert.deepEqual(browser.groupList, [{ id: 2000, windowId: 1, title: "News", color: "red", collapsed: true }]);
});

test("an open step that fails leaves no tab", async () => {
  const browser = oneTab();
  browser.tabGroups.update = async () => {
    throw new Error("refused");
  };
  const { send } = await startExtension(browser);
  const answer = await send("apply", { steps: [{ kind: "open", window_id: 1, group_id: -1, title: "News", url: "https://example.com/1" }] });
  assert.deepEqual(answer.result, { done: 0, opened: [] });
  assert.equal(browser.list.length, 1);
});

test("a failure has a code", async () => {
  const { send } = await startExtension(oneTab());
  assert.equal((await send("nothing")).code, "unknown_op");
  assert.equal((await send("apply", { steps: [{ kind: "nothing", group_id: -1 }] })).code, "step_failed");
});

test("the alarm connects again after a lost connection", async () => {
  const { connections, disconnect, alarm } = await startExtension(oneTab());
  alarm();
  assert.equal(connections(), 1);
  disconnect();
  alarm();
  assert.equal(connections(), 2);
});

async function openOptions() {
  const elements = Object.fromEntries(["form", "name", "instance", "saved", "new-instance"].map((id) => [id, {}]));
  for (const element of Object.values(elements)) {
    element.addEventListener = (_, listener) => (element.act = listener);
  }
  globalThis.document = { getElementById: (id) => elements[id] };
  await importFresh("options.js");
  return elements;
}

test("the options page shows the id and saves the name for the next hello", async () => {
  const { send, stored } = await startExtension(oneTab());
  const { instance } = (await send("hello")).result;
  const elements = await openOptions();
  assert.equal(elements.instance.textContent, instance);

  elements.name.value = " work ";
  await elements.form.act({ preventDefault() {} });

  assert.equal(stored.name, "work");
  assert.equal((await send("hello")).result.name, "work");
});

test("a new id from the options page connects to a new host", async () => {
  const { send, port, connections } = await startExtension(oneTab(), { instance: "aaaa", name: "work" });
  const old = port();
  const elements = await openOptions();

  await elements["new-instance"].act();

  const { result } = await send("hello");
  assert.match(result.instance, /^[0-9a-f]{16}$/);
  assert.equal(result.instance, elements.instance.textContent);
  assert.equal(result.name, "work");
  assert.equal(old.closed, true);
  assert.equal(connections(), 2);
});

test("the first id does not cut the connection", async () => {
  const { send, connections } = await startExtension(oneTab());
  await send("hello");
  assert.equal(connections(), 1);
});

// The browser makes the id from the public key in the manifest, and starts the program only for this id.
test("the key in the manifest gives the id that the program registers", () => {
  const { key } = JSON.parse(readFileSync(new URL("../extension/manifest.json", import.meta.url)));
  const digest = createHash("sha256").update(Buffer.from(key, "base64")).digest("hex").slice(0, 32);
  const id = [...digest].map((digit) => "abcdefghijklmnop"[parseInt(digit, 16)]).join("");
  assert.equal(id, "nlnpomfbfilnajimlcfmnleanckhfnfc");
});
