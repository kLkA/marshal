// A fake of chrome.tabs, chrome.tabGroups and chrome.windows. It is written from the behaviour of a real
// browser, apart from the model in crates/rules/src/strip.rs. strip_cases.json is the common test of both.
const NO_GROUP = -1;

export class FakeBrowser {
  // tabs is one list: the order of the tabs of a window is their order in the list.
  constructor(tabs, groups, lastWindow = 1) {
    this.list = tabs;
    this.groupList = groups;
    this.lastWindow = lastWindow;
    this.nextTab = 1000;
    this.nextGroup = 2000;
    this.nextWindow = 3000;
    const bind = (names) => Object.fromEntries(Object.entries(names).map(([name, run]) => [name, async (...args) => run.apply(this, args)]));
    this.tabs = bind({ get: this.tab, query: this.queryTabs, create: this.create, group: this.join, remove: this.remove, move: this.move, update: this.updateTab, reload: this.tab });
    this.tabGroups = bind({ get: this.group, query: () => this.groupList, update: this.updateGroup, move: this.moveGroup });
    this.windows = bind({ getLastFocused: () => ({ id: this.lastWindow }), create: this.createWindow });
  }

  tab(id) {
    const tab = this.list.find((tab) => tab.id === id);
    if (!tab) {
      throw new Error(`No tab with id: ${id}.`);
    }
    return tab;
  }

  group(id) {
    const group = this.groupList.find((group) => group.id === id);
    if (!group) {
      throw new Error(`No group with id: ${id}.`);
    }
    return group;
  }

  inWindow(windowId) {
    return this.list.filter((tab) => tab.windowId === windowId);
  }

  queryTabs() {
    return this.list.map((tab) => ({ title: "", active: false, ...tab, index: this.inWindow(tab.windowId).indexOf(tab) }));
  }

  // settle rebuilds the list with new contents of one window, and drops empty groups.
  settle(windowId, tabs) {
    tabs.forEach((tab) => (tab.windowId = windowId));
    this.list = [...this.list.filter((tab) => tab.windowId !== windowId), ...tabs];
    this.groupList = this.groupList.filter((group) => this.list.some((tab) => tab.groupId === group.id));
  }

  create({ url, windowId }) {
    const tab = { id: this.nextTab++, windowId, groupId: NO_GROUP, url, pinned: false };
    this.list.push(tab);
    return tab;
  }

  createWindow({ url }) {
    const id = this.nextWindow++;
    return { id, tabs: [this.create({ url, windowId: id })] };
  }

  remove(ids) {
    // One by one: an unknown id does not bring the tabs before it back.
    for (const id of ids) {
      const gone = this.tab(id);
      this.list = this.list.filter((tab) => tab !== gone);
    }
  }

  join({ groupId, tabIds, createProperties }) {
    const joining = this.list.filter((tab) => tabIds.includes(tab.id));
    let id = groupId;
    if (id === undefined) {
      id = this.nextGroup++;
      this.groupList.push({ id, windowId: createProperties.windowId, title: "", color: "grey" });
    }
    const { windowId } = this.group(id);
    const own = this.inWindow(windowId);
    const home = joining.filter((tab) => tab.windowId === windowId);
    const guests = joining.filter((tab) => tab.windowId !== windowId);
    const rest = own.filter((tab) => !joining.includes(tab));
    let before;
    let members = [];
    if (groupId !== undefined) {
      const start = own.findIndex((tab) => tab.groupId === id);
      members = own.filter((tab) => tab.groupId === id && !joining.includes(tab));
      before = rest.slice(0, rest.findIndex((tab) => tab.groupId === id));
      members = [...home.filter((tab) => own.indexOf(tab) < start), ...members, ...home.filter((tab) => own.indexOf(tab) >= start)];
    } else if (home.length > 0) {
      const left = home[0].groupId;
      let end = own.indexOf(home[0]) + 1;
      while (left !== NO_GROUP && own[end]?.groupId === left) {
        end++;
      }
      before = own.slice(0, end).filter((tab) => rest.includes(tab));
      members = home;
    } else {
      before = rest;
    }
    members = [...members, ...guests];
    const after = rest.filter((tab) => !before.includes(tab) && !members.includes(tab));
    joining.forEach((tab) => (tab.groupId = id));
    this.settle(windowId, [...before, ...members, ...after]);
    return id;
  }

  updateGroup(id, properties) {
    return Object.assign(this.group(id), properties);
  }

  updateTab(id, { pinned }) {
    const tab = this.tab(id);
    const others = this.inWindow(tab.windowId).filter((other) => other !== tab);
    const count = others.filter((other) => other.pinned).length;
    tab.pinned = pinned;
    this.settle(tab.windowId, others.toSpliced(count, 0, tab));
  }

  move(id, { windowId, index }) {
    const tab = this.tab(id);
    const target = windowId ?? tab.windowId;
    const others = this.inWindow(target).filter((other) => other !== tab);
    const pinned = others.filter((other) => other.pinned).length;
    let at = index === -1 ? others.length : Math.min(index, others.length);
    at = tab.pinned ? Math.min(at, pinned) : Math.max(at, pinned);
    const left = others[at - 1]?.groupId ?? NO_GROUP;
    const right = others[at]?.groupId ?? NO_GROUP;
    const alone = target === tab.windowId && !others.some((other) => other.groupId === tab.groupId);
    if (left !== NO_GROUP && left === right) {
      tab.groupId = left;
    } else if (left !== tab.groupId && right !== tab.groupId && !alone) {
      tab.groupId = NO_GROUP;
    }
    this.list = this.list.filter((other) => other !== tab);
    this.settle(target, others.toSpliced(at, 0, tab));
  }

  moveGroup(id, { index }) {
    const { windowId } = this.group(id);
    const members = this.inWindow(windowId).filter((tab) => tab.groupId === id);
    const others = this.inWindow(windowId).filter((tab) => tab.groupId !== id);
    this.settle(windowId, others.toSpliced(index === -1 ? others.length : index, 0, ...members));
  }
}
