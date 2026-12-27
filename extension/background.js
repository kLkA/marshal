import { profileInstance, profileName } from "./identity.js";

const HOST_NAME = "io.github.klka.marshal";
const RECONNECT_ALARM = "reconnect";
const RECONNECT_PERIOD_MINUTES = 0.5;
const NO_GROUP = -1;
// The same number as Version in protocol.go.
const PROTOCOL_VERSION = 2;
// The same words as the codes in protocol.go.
const CODE_UNKNOWN_OP = "unknown_op";
const CODE_STEP_FAILED = "step_failed";
const CODE_FAILED = "failed";

let port = null;

// A Failure carries a code for programs, and for a failed step what was done before it.
class Failure extends Error {
  constructor(code, message, result) {
    super(message);
    this.code = code;
    this.result = result;
  }
}

function connect() {
  if (port) {
    return;
  }
  const connected = chrome.runtime.connectNative(HOST_NAME);
  port = connected;
  connected.onMessage.addListener((request) => onRequest(request, connected));
  connected.onDisconnect.addListener(() => {
    void chrome.runtime.lastError;
    if (port === connected) {
      port = null;
    }
  });
}

// reconnect gives the profile a host that asks for the id again.
function reconnect() {
  port?.disconnect();
  port = null;
  connect();
}

async function onRequest(request, connected) {
  const response = { id: request.id, ok: true };
  try {
    const operation = OPERATIONS[request.op];
    if (!operation) {
      throw new Failure(CODE_UNKNOWN_OP, `unknown op: ${request.op}`);
    }
    response.result = await operation(request.args ?? {});
  } catch (error) {
    response.ok = false;
    response.code = error?.code ?? CODE_FAILED;
    response.error = String(error?.message ?? error);
    response.result = error?.result;
  }
  // The host that asked can be gone by now.
  if (port === connected) {
    connected.postMessage(response);
  }
}

function browserName() {
  const brands = (navigator.userAgentData?.brands ?? []).map(({ brand }) => brand);
  return brands.find((brand) => brand !== "Chromium" && !/not.*brand/i.test(brand)) ?? "Chromium";
}

async function hello() {
  return {
    protocol: PROTOCOL_VERSION,
    instance: await profileInstance(),
    name: await profileName(),
    browser: browserName(),
  };
}

async function readState() {
  const [tabs, groups, last] = await Promise.all([
    chrome.tabs.query({ windowType: "normal" }),
    chrome.tabGroups.query({}),
    // It fails when no window is open.
    chrome.windows.getLastFocused({ windowTypes: ["normal"] }).catch(() => null),
  ]);
  return {
    last_window_id: last?.id ?? 0,
    tabs: tabs.map((tab) => ({
      id: tab.id,
      window_id: tab.windowId,
      index: tab.index,
      group_id: tab.groupId,
      url: tab.url || tab.pendingUrl || "",
      title: tab.title ?? "",
      pinned: tab.pinned,
      active: tab.active,
    })),
    groups: groups.map((group) => ({
      id: group.id,
      window_id: group.windowId,
      title: group.title ?? "",
      color: group.color,
    })),
  };
}

// applySteps makes no decisions. Every step names its tabs, its window and its group by id.
async function applySteps({ steps = [] }) {
  // The group that each step created, by the position of the step.
  const created = new Map();
  // The window that a step opened because its window_id is 0. All steps of the request share it.
  const opening = { windowId: 0 };
  const opened = [];
  for (const [position, step] of steps.entries()) {
    try {
      const run = STEPS[step.kind];
      if (!run) {
        throw new Error("unknown step kind");
      }
      // The browser changes a list of tabs one by one, so an unknown id must stop the step before it starts.
      await Promise.all((step.tab_ids ?? []).map((tabId) => chrome.tabs.get(tabId)));
      const { tabId, groupId } = (await run({ ...step, group_id: realGroup(step.group_id, created) }, opening)) ?? {};
      if (tabId !== undefined) {
        opened.push({ step: position, tab_id: tabId });
      }
      if (groupId !== undefined) {
        created.set(position, groupId);
      }
    } catch (error) {
      throw new Failure(CODE_STEP_FAILED, String(error?.message ?? error), { done: position, opened });
    }
  }
  return { done: steps.length, opened };
}

// realGroup turns the id of GroupOfStep in protocol.go into the id that the browser gave: -2 is the group
// of the step 0, -3 the group of the step 1.
function realGroup(groupId, created) {
  if (groupId >= NO_GROUP) {
    return groupId;
  }
  const position = NO_GROUP - 1 - groupId;
  if (!created.has(position)) {
    throw new Error(`step ${position} created no group`);
  }
  return created.get(position);
}

const STEPS = {
  close: async (step) => void (await chrome.tabs.remove(step.tab_ids)),

  group: async (step) => {
    if (step.group_id !== NO_GROUP) {
      await chrome.tabs.group({ groupId: step.group_id, tabIds: step.tab_ids });
      return;
    }
    const groupId = await chrome.tabs.group({ tabIds: step.tab_ids, createProperties: { windowId: step.window_id } });
    await chrome.tabGroups.update(groupId, { title: step.title, color: step.color });
    return { groupId };
  },

  reload: async (step) => void (await Promise.all(step.tab_ids.map((tabId) => chrome.tabs.reload(tabId)))),

  unpin: async (step) => void (await Promise.all(step.tab_ids.map((tabId) => chrome.tabs.update(tabId, { pinned: false })))),

  move_tab: async (step) => {
    const to = step.window_id ? { windowId: step.window_id, index: step.index } : { index: step.index };
    await chrome.tabs.move(step.tab_ids[0], to);
  },

  move_group: async (step) => void (await chrome.tabGroups.move(step.group_id, { index: step.index })),

  open: async (step, opening) => {
    const isNew = step.group_id === NO_GROUP;
    let windowId = isNew ? step.window_id || opening.windowId : (await chrome.tabGroups.get(step.group_id)).windowId;
    let tabId;
    if (windowId) {
      ({ id: tabId } = await chrome.tabs.create({ url: step.url, active: false, windowId }));
    } else {
      const made = await chrome.windows.create({ url: step.url, focused: false });
      windowId = opening.windowId = made.id;
      tabId = made.tabs[0].id;
    }
    if (isNew && !step.title) {
      return { tabId };
    }
    try {
      if (!isNew) {
        await chrome.tabs.group({ groupId: step.group_id, tabIds: [tabId] });
        return { tabId };
      }
      const groupId = await chrome.tabs.group({ tabIds: [tabId], createProperties: { windowId } });
      await chrome.tabGroups.update(groupId, { title: step.title, color: step.color, collapsed: true });
      return { tabId, groupId };
    } catch (error) {
      // A failed step leaves no tab that nobody knows about.
      await chrome.tabs.remove([tabId]).catch(() => {});
      throw error;
    }
  },
};

const OPERATIONS = {
  hello,
  state: readState,
  apply: applySteps,
};

chrome.runtime.onStartup.addListener(connect);
chrome.runtime.onInstalled.addListener(connect);
chrome.alarms.onAlarm.addListener(connect);
chrome.storage.onChanged.addListener(({ instance }) => {
  // There is no old value when the extension makes its first id.
  if (instance?.oldValue) {
    reconnect();
  }
});
chrome.alarms.create(RECONNECT_ALARM, { periodInMinutes: RECONNECT_PERIOD_MINUTES });
connect();
