import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { startExtension } from "./extension.mjs";
import { FakeBrowser } from "./fake_browser.mjs";

const NO_GROUP = -1;

function browserOf(before) {
  const tabs = [];
  const groups = [];
  for (const [windowName, items] of Object.entries(before)) {
    const windowId = Number(windowName);
    for (const item of items) {
      if (item.group) {
        groups.push({ id: item.group, windowId, title: item.title, color: "grey" });
      }
      for (const id of item.tabs ?? [item.pinned ?? item]) {
        tabs.push({ id, windowId, groupId: item.group ?? NO_GROUP, url: "", pinned: item.pinned !== undefined });
      }
    }
  }
  return new FakeBrowser(tabs, groups);
}

function layoutOf({ tabs, groups }) {
  const layout = {};
  for (const tab of tabs) {
    const items = (layout[tab.window_id] ??= []);
    if (tab.group_id === NO_GROUP) {
      items.push(tab.pinned ? { pinned: tab.id } : tab.id);
    } else if (items.at(-1)?.group === tab.group_id) {
      items.at(-1).tabs.push(tab.id);
    } else {
      items.push({ group: tab.group_id, title: groups.find((group) => group.id === tab.group_id).title, tabs: [tab.id] });
    }
  }
  return layout;
}

for (const { name, before, steps, after, error } of JSON.parse(readFileSync(new URL("strip_cases.json", import.meta.url)))) {
  test(name, async () => {
    const { send } = await startExtension(browserOf(before));

    const answer = await send("apply", { steps });

    assert.deepEqual(layoutOf((await send("state")).result), after);
    assert.equal(answer.ok, error === undefined, answer.error);
    if (error) {
      assert.equal(answer.code, "step_failed");
      assert.deepEqual(answer.result, error);
    }
  });
}
