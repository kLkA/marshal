use crate::config::Patterns;
use crate::strip::Strip;
use crate::{Config, Protection};
use marshal_protocol::{kind, Browser, Error, State, Step, Tab, NO_GROUP};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt;
use std::time::Instant;

const AT_THE_END: i64 = -1;

/// Counts the tabs that a plan closes, groups and moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub closed: usize,
    pub grouped: usize,
    pub moved: usize,
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "closed {}, grouped {}, moved {}", self.closed, self.grouped, self.moved)
    }
}

/// The list of steps that brings the browser in line with the rules.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
    pub summary: Summary,
}

/// Plans a full sync of the state. It changes nothing.
pub fn build(state: &State, config: &Config) -> Plan {
    let mut planner = Planner::new(state, config);
    planner.close_duplicates();
    planner.gather();
    planner.arrange();
    planner.plan
}

/// Brings the browser in line with the rules and returns the steps that it sent. It works in three requests and reads
/// the state before each one, because a page can refuse to close and the browser decides where a new group stands: close
/// duplicates, make the groups, order the tab strip. After an error the plan holds the steps that were done and counts
/// their tabs. The position in a [`StepError`](marshal_protocol::StepError) counts the steps of all requests, so it is
/// the number of steps in the plan.
pub fn sync(browser: &dyn Browser, config: &Config, deadline: Instant) -> (Plan, Result<(), Error>) {
    let mut done = Plan::default();
    let result = sync_into(&mut done, browser, config, deadline);
    (done, result)
}

fn sync_into(done: &mut Plan, browser: &dyn Browser, config: &Config, deadline: Instant) -> Result<(), Error> {
    let mut state = browser.state(deadline)?;
    let mut closes = build(&state, config).steps;
    closes.retain(|step| step.kind == kind::CLOSE);
    if !closes.is_empty() {
        done.send(browser, &closes, deadline).1?;
        state = browser.state(deadline)?;
    }

    let mut second = Planner::new(&state, config);
    second.gather();
    second.arrange();
    if second.before_order > 0 {
        done.send(browser, &second.plan.steps[..second.before_order], deadline).1?;
        state = browser.state(deadline)?;
    }

    let changed = second.changed;
    let mut third = Planner::new(&state, config);
    (third.joined, third.starts) = (second.joined, second.starts);
    third.order(&changed);
    let (count, result) = done.send(browser, &third.plan.steps, deadline);
    let mut reached = Planner::new(&state, config);
    for step in &third.plan.steps[..count] {
        reached.strip.apply(step);
    }
    done.summary.moved += reached.count_moved(&second.before);
    result
}

impl Plan {
    /// Sends steps, adds the ones that were done, and returns their number.
    fn send(&mut self, browser: &dyn Browser, steps: &[Step], deadline: Instant) -> (usize, Result<(), Error>) {
        if steps.is_empty() {
            return (0, Ok(()));
        }
        let (count, result) = match browser.apply(steps, deadline) {
            Ok(_) => (steps.len(), Ok(())),
            Err(Error::Step(mut failed)) => {
                // The number comes from outside, so it is not trusted as an index.
                let count = usize::try_from(failed.outcome.done).unwrap_or(0).min(steps.len());
                failed.step = self.steps.len() + count;
                failed.outcome.done = failed.step as i64;
                (count, Err(Error::Step(failed)))
            }
            Err(error) => (0, Err(error)),
        };
        self.add(&steps[..count]);
        (count, result)
    }

    /// Adds steps that were done and counts the tabs that they closed, grouped and moved to another window.
    fn add(&mut self, steps: &[Step]) {
        self.steps.extend_from_slice(steps);
        for step in steps {
            match step.kind.as_str() {
                kind::CLOSE => self.summary.closed += step.tab_ids.len(),
                kind::GROUP => self.summary.grouped += step.tab_ids.len(),
                // Only the moves of `gather` name a window. The others are counted when the order is known.
                kind::MOVE_TAB if step.window_id != 0 => self.summary.moved += step.tab_ids.len(),
                _ => {}
            }
        }
    }
}

struct Planner<'a> {
    strip: Strip,
    config: &'a Config,
    plan: Plan,
    /// The tabs that the plan puts into a group. They stand at the end of it.
    joined: Vec<i64>,
    /// The index of each protected group before the tabs are grouped.
    starts: HashMap<i64, usize>,
    /// The tabs of each window that a sync may move, in their order before they are grouped.
    before: BTreeMap<i64, Vec<i64>>,
    /// The windows in which a tab is grouped or gets another place.
    changed: BTreeSet<i64>,
    /// The number of steps before the ordering starts.
    before_order: usize,
}

/// A group with its tabs in the wanted order, or one tab without a group.
struct Block {
    group_id: i64,
    tabs: Vec<i64>,
}

/// The parts of a window.
struct Blocks {
    pinned: usize,
    /// What a sync may move.
    free: Vec<Block>,
    protected: VecDeque<Block>,
}

impl<'a> Planner<'a> {
    fn new(state: &State, config: &'a Config) -> Self {
        Planner {
            strip: Strip::new(state),
            config,
            plan: Plan::default(),
            joined: Vec::new(),
            starts: HashMap::new(),
            before: BTreeMap::new(),
            changed: BTreeSet::new(),
            before_order: 0,
        }
    }

    /// Adds a step to the plan and applies it to the model.
    fn step(&mut self, step: Step) {
        self.strip.apply(&step);
        self.plan.steps.push(step);
    }

    fn window_ids(&self) -> Vec<i64> {
        self.strip.windows.keys().copied().collect()
    }

    /// The window with the most tabs. Of two equal ones the lower id wins.
    fn largest_window(&self) -> i64 {
        let (mut target, mut largest) = (0, 0);
        for (id, tabs) in &self.strip.windows {
            if tabs.len() > largest {
                (target, largest) = (*id, tabs.len());
            }
        }
        target
    }

    /// The tabs without a group of the other windows that belong into the target window. A tab whose URL is already open
    /// there stays where it is.
    fn guests(&self, target: i64) -> Vec<Tab> {
        let mut open: HashSet<&str> = self.strip.window(target).iter().map(|tab| tab.url.as_str()).collect();
        let others = self.strip.windows.iter().filter(|(id, _)| **id != target).flat_map(|(_, tabs)| tabs);
        let loose = others.filter(|tab| !tab.pinned && tab.group_id == NO_GROUP);
        loose.filter(|tab| open.insert(&tab.url)).cloned().collect()
    }

    /// Moves the tabs without a group from the other windows to the window with the most tabs.
    fn gather(&mut self) {
        let target = self.largest_window();
        for tab in self.guests(target) {
            self.step(Step::move_tab_to_window(tab.id, target));
            self.plan.summary.moved += 1;
        }
    }

    /// Closes the duplicates in each window, and the ones that `gather` would make.
    fn close_duplicates(&mut self) {
        for id in self.window_ids() {
            let closed = self.duplicates(self.strip.window(id));
            self.close(&closed);
        }
        // Without the closed tabs another window can be the largest one, so look again until nothing is left.
        loop {
            let target = self.largest_window();
            let together = [self.strip.window(target), &self.guests(target)].concat();
            let closed = self.duplicates(&together);
            if closed.is_empty() {
                return;
            }
            self.close(&closed);
        }
    }

    fn close(&mut self, ids: &[i64]) {
        if !ids.is_empty() {
            self.plan.summary.closed += ids.len();
            self.step(Step::close(ids));
        }
    }

    fn duplicates(&self, tabs: &[Tab]) -> Vec<i64> {
        let mut keepers: HashMap<&str, &Tab> = HashMap::new();
        for tab in tabs {
            let keeper = keepers.entry(page_of(&tab.url)).or_insert(tab);
            if self.keep_rank(tab) > self.keep_rank(keeper) {
                *keeper = tab;
            }
        }
        let is_closed = |tab: &&Tab| {
            let page = page_of(&tab.url);
            let guarded = self.config.protection != Protection::Relaxed && self.is_protected(tab);
            !page.is_empty() && !tab.pinned && keepers[page].id != tab.id && !guarded
        };
        tabs.iter().filter(is_closed).map(|tab| tab.id).collect()
    }

    /// Of two tabs with one page the one with the higher number stays.
    fn keep_rank(&self, tab: &Tab) -> i32 {
        if tab.pinned {
            3
        } else if self.is_protected(tab) {
            2
        } else {
            i32::from(tab.active)
        }
    }

    fn is_protected(&self, tab: &Tab) -> bool {
        tab.group_id != NO_GROUP && self.config.is_protected(self.strip.title(tab.group_id))
    }

    /// Groups the tabs, orders the tab strips and counts the tabs that get another place.
    fn arrange(&mut self) {
        for id in self.window_ids() {
            self.before.insert(id, self.free(id));
            for (index, tab) in self.strip.window(id).to_vec().iter().enumerate() {
                if self.is_protected(tab) {
                    self.starts.entry(tab.group_id).or_insert(index);
                }
            }
        }
        let patterns = self.config.patterns();
        for id in self.window_ids() {
            self.group_window(id, &patterns);
        }
        self.before_order = self.plan.steps.len();

        // The target order does not depend on where the protected groups stand, so it can be counted first.
        for (id, tabs) in &self.before {
            let target: Vec<i64> = self.free_blocks(*id).into_iter().flat_map(|block| block.tabs).collect();
            let moved = count_different(tabs, &target);
            self.plan.summary.moved += moved;
            if moved > 0 {
                self.changed.insert(*id);
            }
        }
        self.order(&self.changed.clone());
    }

    /// Counts the tabs that stand at another place than in `before`.
    fn count_moved(&self, before: &BTreeMap<i64, Vec<i64>>) -> usize {
        before.iter().map(|(id, tabs)| count_different(tabs, &self.free(*id))).sum()
    }

    /// Lists the tabs of a window that a sync may move.
    fn free(&self, window_id: i64) -> Vec<i64> {
        let is_free = |tab: &&Tab| !tab.pinned && !self.is_protected(tab);
        self.strip.window(window_id).iter().filter(is_free).map(|tab| tab.id).collect()
    }

    fn group_window(&mut self, window_id: i64, patterns: &Patterns) {
        // A step for one rule never changes the rule of a tab, so each tab is compared with the masks only once.
        let free = self.strip.window(window_id).iter().filter(|tab| !tab.pinned && !self.is_protected(tab));
        let rules: HashMap<i64, usize> = free.filter_map(|tab| Some((tab.id, self.rule_for(tab, patterns)?))).collect();
        for (rule, group) in self.config.groups.iter().enumerate() {
            let is_member = |tab: &&Tab| rules.get(&tab.id) == Some(&rule);
            let members: Vec<(i64, i64)> =
                self.strip.window(window_id).iter().filter(is_member).map(|tab| (tab.id, tab.group_id)).collect();
            let has_name = |group_id: i64| group_id != NO_GROUP && self.strip.title(group_id) == group.name;
            let existing = members.iter().map(|(_, group_id)| *group_id).find(|id| has_name(*id));
            let existing = existing.unwrap_or(NO_GROUP);
            let joining: Vec<i64> = members
                .iter()
                .filter(|(_, group_id)| existing == NO_GROUP || *group_id != existing)
                .map(|(id, _)| *id)
                .collect();
            if joining.is_empty() {
                continue;
            }
            self.step(Step::group(window_id, existing, &group.name, &group.color, &joining));
            self.plan.summary.grouped += joining.len();
            self.changed.insert(window_id);
            self.joined.extend(joining);
        }
    }

    fn rule_for(&self, tab: &Tab, patterns: &Patterns) -> Option<usize> {
        patterns.matching(&tab.url).or_else(|| self.config.rule_named(self.strip.title(tab.group_id)))
    }

    fn blocks(&self, window_id: i64) -> Blocks {
        let mut blocks = Blocks { pinned: 0, free: Vec::new(), protected: VecDeque::new() };
        for tab in self.strip.window(window_id) {
            if tab.pinned {
                blocks.pinned += 1;
                continue;
            }
            let is_protected = self.is_protected(tab);
            let same = |block: &&mut Block| tab.group_id != NO_GROUP && block.group_id == tab.group_id;
            let known =
                if is_protected { blocks.protected.iter_mut().find(same) } else { blocks.free.iter_mut().find(same) };
            if let Some(block) = known {
                block.tabs.push(tab.id);
                continue;
            }
            let block = Block { group_id: tab.group_id, tabs: vec![tab.id] };
            if is_protected {
                blocks.protected.push_back(block);
            } else {
                blocks.free.push(block);
            }
        }
        blocks
    }

    /// Returns the blocks in the wanted order: the groups of the rules, other groups, single tabs.
    fn free_blocks(&self, window_id: i64) -> Vec<Block> {
        let mut free = self.blocks(window_id).free;
        let joined: HashMap<i64, usize> = self.joined.iter().enumerate().map(|(place, id)| (*id, place)).collect();
        for block in &mut free {
            // `None` comes first: a tab that joins goes to the end.
            block.tabs.sort_by_key(|id| joined.get(id).copied());
        }
        let others = self.config.groups.len();
        free.sort_by_key(|block| match block.group_id {
            NO_GROUP => others + 1,
            id => self.config.rule_named(self.strip.title(id)).unwrap_or(others),
        });
        free
    }

    /// Plans the moves. A protected group is never moved by a step: with the strict protection the other tabs are placed
    /// around it, so that as many tabs stand on its left as before, or a few more when the next block does not end there.
    /// With the relaxed protection it ends up on the right in a window where something changes.
    fn order(&mut self, changed: &BTreeSet<i64>) {
        let relaxed = self.config.protection == Protection::Relaxed;
        for window_id in self.window_ids() {
            if relaxed && !changed.contains(&window_id) {
                continue;
            }
            let Blocks { pinned: mut position, mut protected, .. } = self.blocks(window_id);
            for block in self.free_blocks(window_id) {
                while let Some(next) = protected.front() {
                    if relaxed || position < self.starts.get(&next.group_id).copied().unwrap_or(0) {
                        break;
                    }
                    position = self.make_room_for(window_id, position, next);
                    protected.pop_front();
                }
                self.place(window_id, position, &block);
                position += block.tabs.len();
            }
            for block in &protected {
                position = self.make_room_for(window_id, position, block);
            }
        }
    }

    /// Moves the tabs that stand between the position and the protected block to the end, and returns the position behind
    /// the block.
    fn make_room_for(&mut self, window_id: i64, position: usize, protected: &Block) -> usize {
        loop {
            let tab = &self.strip.window(window_id)[position];
            let step = match tab.group_id {
                id if id == protected.group_id => return position + protected.tabs.len(),
                NO_GROUP => Step::move_tab(tab.id, AT_THE_END),
                id => Step::move_group(window_id, id, AT_THE_END),
            };
            self.step(step);
        }
    }

    /// Puts a block at the position. Everything on the left is already in place, so a move goes to the left.
    fn place(&mut self, window_id: i64, position: usize, block: &Block) {
        if block.group_id != NO_GROUP && self.strip.window(window_id)[position].group_id != block.group_id {
            self.step(Step::move_group(window_id, block.group_id, position as i64));
        }
        for (index, id) in (position..).zip(&block.tabs) {
            if self.strip.window(window_id)[index].id != *id {
                self.step(Step::move_tab(*id, index as i64));
            }
        }
    }
}

fn count_different(before: &[i64], after: &[i64]) -> usize {
    before.iter().zip(after).filter(|(a, b)| a != b).count()
}

/// Reports whether two URLs are equal without the fragment. A fragment that is a route of the page (`#/` or `#!`)
/// counts. This is what a sync takes for a duplicate.
pub fn same_page(a: &str, b: &str) -> bool {
    page_of(a) == page_of(b)
}

/// The URL without its fragment. A fragment that is a route of the page stays.
fn page_of(url: &str) -> &str {
    match url.split_once('#') {
        Some((base, fragment)) if !fragment.starts_with(['/', '!']) => base,
        _ => url,
    }
}

#[cfg(test)]
mod tests {
    use super::page_of;

    #[test]
    fn the_page_of_a_url() {
        for (url, want) in [
            ("https://example.com/x#discussion_1", "https://example.com/x"),
            ("https://example.com/x", "https://example.com/x"),
            ("https://example.net/app#/discover", "https://example.net/app#/discover"),
            ("https://example.net/app#!/discover", "https://example.net/app#!/discover"),
            ("", ""),
        ] {
            assert_eq!(page_of(url), want);
        }
    }
}
