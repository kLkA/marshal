//! A model of the tab strips of a browser. It applies steps the way the browser does.

use marshal_protocol::{group_of_step, kind, Group, State, Step, Tab, NO_GROUP};
use std::collections::BTreeMap;

/// Holds the windows of one browser profile.
#[derive(Clone, Debug, Default)]
pub struct Strip {
    /// The tabs of each window from left to right.
    pub windows: BTreeMap<i64, Vec<Tab>>,
    pub groups: BTreeMap<i64, Group>,
    /// The window that had the focus last.
    pub last_window_id: i64,
    /// The id of the next opened tab. With 0 every opened tab has the id 0.
    pub next_tab: i64,
    /// The id of the next group that a step creates. With 0 the group keeps the id of `group_of_step`.
    pub next_group: i64,
    /// The id of the window that a step opens. With 0 the window has the id 0.
    pub next_window: i64,
    /// The number of steps of this request.
    position: usize,
    /// The group of each step that made one.
    created: BTreeMap<i64, i64>,
    /// The window that a step of this request opened.
    opened_window: Option<i64>,
}

impl Strip {
    /// Makes a model of the state.
    pub fn new(state: &State) -> Self {
        let mut strip = Strip { last_window_id: state.last_window_id, ..Default::default() };
        for tab in state.sorted_tabs() {
            strip.windows.entry(tab.window_id).or_default().push(tab);
        }
        strip.groups = state.groups.iter().map(|group| (group.id, group.clone())).collect();
        strip
    }

    pub fn window(&self, id: i64) -> &[Tab] {
        self.windows.get(&id).map(Vec::as_slice).unwrap_or_default()
    }

    /// Finds a tab.
    pub fn tab(&self, id: i64) -> Option<&Tab> {
        self.windows.values().flatten().find(|tab| tab.id == id)
    }

    /// The title of a group; it is empty for an unknown id.
    pub fn title(&self, group_id: i64) -> &str {
        self.groups.get(&group_id).map(|group| group.title.as_str()).unwrap_or_default()
    }

    /// Starts to count the steps again.
    pub fn new_request(&mut self) {
        self.position = 0;
        self.created.clear();
        self.opened_window = None;
    }

    /// Reports whether a step can name this group: it exists, or an earlier step of the request made it.
    pub fn has_group(&self, id: i64) -> bool {
        self.created.contains_key(&id) || self.groups.contains_key(&id) && id > NO_GROUP
    }

    /// Executes the next step of the request. It ignores tabs that do not exist.
    pub fn apply(&mut self, step: &Step) {
        let group_id = self.created.get(&step.group_id).copied().unwrap_or(step.group_id);
        match step.kind.as_str() {
            kind::CLOSE => {
                self.take(&step.tab_ids);
            }
            kind::GROUP => self.group(step, group_id),
            kind::MOVE_TAB => self.move_tab(step),
            kind::MOVE_GROUP => self.move_group(step, group_id),
            kind::OPEN => self.open(step, group_id),
            kind::UNPIN => self.unpin(step),
            _ => {}
        }
        self.position += 1;
    }

    fn unpin(&mut self, step: &Step) {
        for mut tab in self.take(&step.tab_ids) {
            tab.pinned = false;
            let window = tab.window_id;
            let index = self.window(window).iter().filter(|other| other.pinned).count();
            self.insert(window, index, vec![tab]);
        }
    }

    /// Removes tabs and returns them in the order of the ids.
    fn take(&mut self, ids: &[i64]) -> Vec<Tab> {
        let mut taken = Vec::new();
        for id in ids {
            for tabs in self.windows.values_mut() {
                if let Some(at) = tabs.iter().position(|tab| tab.id == *id) {
                    taken.push(tabs.remove(at));
                    break;
                }
            }
        }
        taken
    }

    /// Puts tabs at an index of a window; an index behind the last tab is the end.
    fn insert(&mut self, window_id: i64, index: usize, mut tabs: Vec<Tab>) {
        for tab in &mut tabs {
            tab.window_id = window_id;
        }
        let window = self.windows.entry(window_id).or_default();
        let index = index.min(window.len());
        window.splice(index..index, tabs);
    }

    /// Puts tabs into a group. The browser keeps the order of the strip and not the order of the ids: the tabs that stand
    /// on the left of the group join on its left side, all others on its right side. A new group stands where its
    /// leftmost tab stands, or behind the group that this tab leaves.
    fn group(&mut self, step: &Step, group_id: i64) {
        let is_new = group_id == NO_GROUP;
        let window_id = if is_new { step.window_id } else { self.window_of(group_id) };
        let (mut left, mut right) = (Vec::new(), Vec::new());
        let mut passed = is_new;
        for tab in self.window(window_id) {
            passed = passed || tab.group_id == group_id;
            if step.tab_ids.contains(&tab.id) {
                if passed { &mut right } else { &mut left }.push(tab.id);
            }
        }
        let mut index = self.window(window_id).len();
        if is_new {
            index = self.place_of_new_group(window_id, &right);
        }
        let is_guest = |id: &&i64| self.tab(**id).is_some_and(|tab| tab.window_id != window_id);
        let guests: Vec<i64> = step.tab_ids.iter().filter(is_guest).copied().collect();
        right.extend(guests);
        let group_id = if is_new { self.new_group(window_id, step) } else { group_id };
        let (mut first, mut last) = (self.take(&left), self.take(&right));
        for tab in first.iter_mut().chain(&mut last) {
            tab.group_id = group_id;
        }
        let tabs = self.window(window_id);
        let (mut start, mut end) = (index, index);
        if let Some(at) = tabs.iter().position(|tab| tab.group_id == group_id) {
            start = at;
            end = at + tabs[at..].iter().take_while(|tab| tab.group_id == group_id).count();
        }
        self.insert(window_id, end, last);
        self.insert(window_id, start, first);
    }

    fn window_of(&self, group_id: i64) -> i64 {
        self.groups.get(&group_id).map_or(0, |group| group.window_id)
    }

    /// The index after the ids, which are in the order of the strip, are taken out.
    fn place_of_new_group(&self, window_id: i64, ids: &[i64]) -> usize {
        let tabs = self.window(window_id);
        let Some(first) = ids.first().and_then(|id| tabs.iter().position(|tab| tab.id == *id)) else {
            return tabs.len();
        };
        let left = tabs[first].group_id;
        let mut end = first + 1;
        while left != NO_GROUP && tabs.get(end).is_some_and(|tab| tab.group_id == left) {
            end += 1;
        }
        tabs[..end].iter().filter(|tab| !ids.contains(&tab.id)).count()
    }

    fn new_group(&mut self, window_id: i64, step: &Step) -> i64 {
        let name = group_of_step(self.position);
        let mut id = name;
        if self.next_group > 0 {
            id = self.next_group;
            self.next_group += 1;
        }
        self.created.insert(name, id);
        let (title, color) = (step.title.clone(), step.color.clone());
        self.groups.insert(id, Group { id, window_id, title, color });
        id
    }

    fn move_tab(&mut self, step: &Step) {
        let Some(mut tab) = self.take(&step.tab_ids).into_iter().next() else {
            return;
        };
        let window_id = if step.window_id == 0 { tab.window_id } else { step.window_id };
        let tabs = self.window(window_id);
        let index = usize::try_from(step.index).unwrap_or(tabs.len()).min(tabs.len());
        // The pinned tabs stand together on the left, and the browser corrects an index that breaks this.
        let pinned = tabs.iter().take_while(|tab| tab.pinned).count();
        let index = if tab.pinned { index.min(pinned) } else { index.max(pinned) };
        let left = if index > 0 { tabs[index - 1].group_id } else { NO_GROUP };
        let right = tabs.get(index).map_or(NO_GROUP, |tab| tab.group_id);
        let alone = window_id == tab.window_id && !tabs.iter().any(|other| other.group_id == tab.group_id);
        if left == right && left != NO_GROUP {
            tab.group_id = left;
        } else if tab.group_id != left && tab.group_id != right && !alone {
            tab.group_id = NO_GROUP;
        }
        self.insert(window_id, index, vec![tab]);
    }

    fn move_group(&mut self, step: &Step, group_id: i64) {
        let window_id = self.window_of(group_id);
        let members = self.window(window_id).iter().filter(|tab| tab.group_id == group_id);
        let ids: Vec<i64> = members.map(|tab| tab.id).collect();
        let tabs = self.take(&ids);
        self.insert(window_id, usize::try_from(step.index).unwrap_or(usize::MAX), tabs);
    }

    /// The window of the open steps that name none: the first one opens it.
    fn new_window(&mut self) -> i64 {
        if let Some(id) = self.opened_window {
            return id;
        }
        let id = self.next_window;
        if id > 0 {
            self.next_window += 1;
        }
        self.opened_window = Some(id);
        id
    }

    /// Adds a tab at the end of its group, or at the end of the window, in a new group when it has a title.
    fn open(&mut self, step: &Step, group_id: i64) {
        let mut tab = Tab { id: self.next_tab, url: step.url.clone(), group_id, ..Default::default() };
        if self.next_tab > 0 {
            self.next_tab += 1;
        }
        let (mut window_id, mut index) = (step.window_id, usize::MAX);
        if group_id != NO_GROUP {
            window_id = self.window_of(group_id);
            let last = self.window(window_id).iter().rposition(|other| other.group_id == group_id);
            index = last.map_or(usize::MAX, |last| last + 1);
        } else {
            if window_id == 0 {
                window_id = self.new_window();
            }
            if !step.title.is_empty() {
                tab.group_id = self.new_group(window_id, step);
            }
        }
        self.insert(window_id, index, vec![tab]);
    }

    /// Returns the model as the state of a browser.
    pub fn state(&self) -> State {
        let mut state = State { last_window_id: self.last_window_id, ..Default::default() };
        for tabs in self.windows.values() {
            for (index, tab) in tabs.iter().enumerate() {
                state.tabs.push(Tab { index: index as i64, ..tab.clone() });
                if tab.group_id != NO_GROUP && !state.groups.iter().any(|group| group.id == tab.group_id) {
                    state.groups.push(self.groups.get(&tab.group_id).cloned().unwrap_or_default());
                }
            }
        }
        state
    }
}
