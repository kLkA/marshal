// This page runs inside a real browser, in a copy of the extension. It builds the tab strip of each case of
// strip_cases.json, sends the steps to the unchanged background.js, and posts what the browser made of them.
const report = new URL(location.href).searchParams.get("report");
const NO_GROUP = -1;
const FIRST_NEW_TAB = 1000;
const FIRST_NEW_GROUP = 2000;
const FIRST_NEW_WINDOW = 3000;

let onRequest;
let onAnswer;
chrome.runtime.connectNative = () => ({
  onMessage: { addListener: (listener) => (onRequest = listener) },
  onDisconnect: { addListener() {} },
  postMessage: (answer) => onAnswer(answer),
  disconnect() {},
});
await import("./background.js");
const send = (op, args) =>
  new Promise((resolve) => {
    onAnswer = resolve;
    onRequest({ id: "1", op, args });
  });

class Names {
  real = new Map();
  own = new Map();
  add(own, real) {
    this.real.set(own, real);
    this.own.set(real, own);
  }
}

async function build(before) {
  const names = { windows: new Names(), tabs: new Names(), groups: new Names() };
  for (const [windowId, items] of Object.entries(before)) {
    const ids = items.flatMap((item) => item.tabs ?? [item.pinned ?? item]);
    const made = await chrome.windows.create({ url: ids.map((id) => `about:blank#${id}`), focused: false });
    const tabs = await chrome.tabs.query({ windowId: made.id });
    names.windows.add(Number(windowId), made.id);
    ids.forEach((id, index) => names.tabs.add(id, tabs[index].id));
    for (const item of items) {
      if (item.pinned) {
        await chrome.tabs.update(names.tabs.real.get(item.pinned), { pinned: true });
      }
      if (item.group) {
        const tabIds = item.tabs.map((id) => names.tabs.real.get(id));
        const groupId = await chrome.tabs.group({ tabIds, createProperties: { windowId: made.id } });
        await chrome.tabGroups.update(groupId, { title: item.title });
        names.groups.add(item.group, groupId);
      }
    }
  }
  return names;
}

function translate(step, names) {
  return {
    ...step,
    url: step.url && "about:blank#new",
    window_id: names.windows.real.get(step.window_id) ?? 0,
    group_id: names.groups.real.get(step.group_id) ?? step.group_id,
    // An unknown tab stays unknown.
    tab_ids: step.tab_ids?.map((id) => names.tabs.real.get(id) ?? 2147483000),
  };
}

function describe(state, names, steps) {
  const titles = new Map(state.groups.map((group) => [group.id, group.title]));
  let next = FIRST_NEW_GROUP;
  for (const step of steps.filter((step) => step.title)) {
    const created = state.groups.find((group) => group.title === step.title && !names.groups.own.has(group.id));
    names.groups.add(next++, created?.id);
  }
  const after = {};
  for (const [real, own] of names.windows.own) {
    const items = [];
    for (const tab of state.tabs.filter((tab) => tab.window_id === real).sort((a, b) => a.index - b.index)) {
      const id = names.tabs.own.get(tab.id);
      if (tab.group_id === NO_GROUP) {
        items.push(tab.pinned ? { pinned: id } : id);
        continue;
      }
      const group = names.groups.own.get(tab.group_id);
      if (items.at(-1)?.group === group) {
        items.at(-1).tabs.push(id);
      } else {
        items.push({ group, title: titles.get(tab.group_id), tabs: [id] });
      }
    }
    if (items.length > 0) {
      after[own] = items;
    }
  }
  return after;
}

async function run({ name, before, steps }) {
  const names = await build(before);
  const known = new Set((await chrome.windows.getAll()).map(({ id }) => id));
  const answer = await send("apply", { steps: steps.map((step) => translate(step, names)) });
  (answer.result?.opened ?? []).forEach(({ tab_id }, index) => names.tabs.add(FIRST_NEW_TAB + index, tab_id));
  const added = (await chrome.windows.getAll()).filter(({ id }) => !known.has(id));
  added.forEach(({ id }, index) => names.windows.add(FIRST_NEW_WINDOW + index, id));
  const after = describe((await send("state")).result, names, steps);
  for (const windowId of names.windows.own.keys()) {
    await chrome.windows.remove(windowId).catch(() => {});
  }
  if (answer.ok) {
    return { name, after };
  }
  const opened = answer.result.opened.map(({ step, tab_id }) => ({ step, tab_id: names.tabs.own.get(tab_id) }));
  return { name, after, error: { done: answer.result.done, opened }, message: answer.error };
}

const results = [];
for (const example of await (await fetch("strip_cases.json")).json()) {
  try {
    results.push(await run(example));
  } catch (error) {
    results.push({ name: example.name, message: String(error?.stack ?? error) });
  }
}
await fetch(report, { method: "POST", body: JSON.stringify(results) });
