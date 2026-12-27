//! The planner, the sync and the guard over tab strips, written ones and random ones.

use marshal_protocol::{group_of_step, kind, Browser, Error, Group, Outcome, State, Step, StepError, Tab, NO_GROUP};
use marshal_rules::{build, sync, Config, GroupRule, Guard, Protection, Summary};
use marshal_testing::{soon, Random};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

const PR: &str = "https://code.example.com/a/b/pull/1";
const CI1: &str = "https://code.example.com/a/b/actions/runs/1";
const CI2: &str = "https://code.example.com/a/b/actions/runs/2";
const OTHER: &str = "https://example.com/page";
const OTHER2: &str = "https://example.com/second";

fn rules() -> Config {
    let rule = |name: &str, color: &str, mask: &str| GroupRule {
        name: name.into(),
        color: color.into(),
        masks: vec![mask.into()],
    };
    let groups =
        vec![rule("PR", "blue", "code.example.com/*/*/pull/**"), rule("CI", "red", "code.example.com/*/*/actions/**")];
    Config { groups, ..Default::default() }
}

fn protecting(protection: Protection) -> Config {
    Config { protected: vec!["task-".into(), "keep:".into()], protection, ..rules() }
}

fn tab(id: i64, url: &str) -> Tab {
    Tab { id, window_id: 1, group_id: NO_GROUP, url: url.into(), ..Default::default() }
}

fn grouped(id: i64, url: &str, group_id: i64) -> Tab {
    Tab { group_id, ..tab(id, url) }
}

fn pinned(id: i64, url: &str) -> Tab {
    Tab { pinned: true, ..tab(id, url) }
}

fn active(id: i64, url: &str) -> Tab {
    Tab { active: true, ..tab(id, url) }
}

fn in_window(window_id: i64, tab: Tab) -> Tab {
    Tab { window_id, ..tab }
}

/// Groups are ids and titles, all in the window 1.
fn state(groups: &[(i64, &str)], tabs: Vec<Tab>) -> State {
    let mut state = State { tabs, ..Default::default() };
    number(&mut state.tabs);
    for (id, title) in groups {
        state.groups.push(Group { id: *id, window_id: 1, title: title.to_string(), color: String::new() });
    }
    state
}

fn number(tabs: &mut [Tab]) {
    let mut next: HashMap<i64, i64> = HashMap::new();
    for tab in tabs {
        let index = next.entry(tab.window_id).or_default();
        tab.index = *index;
        *index += 1;
    }
}

#[test]
fn duplicates_are_closed() {
    let copy = format!("{OTHER}#x");
    for (name, tabs, want) in [
        ("leftmost stays", vec![tab(1, OTHER), tab(2, &copy), tab(3, OTHER2)], &[2][..]),
        ("active stays", vec![tab(1, OTHER), active(2, OTHER)], &[1]),
        ("pinned stays", vec![pinned(1, OTHER), active(2, OTHER)], &[2]),
        ("pinned is never closed", vec![pinned(1, OTHER), pinned(2, OTHER)], &[]),
        ("windows are separate", vec![tab(1, OTHER), in_window(2, tab(2, OTHER))], &[]),
        ("no address", vec![tab(1, ""), tab(2, "")], &[]),
    ] {
        let plan = build(&state(&[], tabs), &Config::default());
        let steps = if want.is_empty() { vec![] } else { vec![Step::close(want)] };
        assert_eq!((plan.steps, plan.summary.closed), (steps, want.len()), "{name}");
    }
}

#[test]
fn tabs_are_grouped_and_ordered() {
    let new_pr = |ids: &[i64]| Step::group(1, NO_GROUP, "PR", "blue", ids);
    let first = group_of_step(0);
    for (name, state, want) in [
        (
            "a new group and an old one",
            state(&[(7, "CI")], vec![grouped(1, CI1, 7), tab(2, OTHER), tab(3, PR), tab(4, CI2)]),
            vec![new_pr(&[3]), Step::group(1, 7, "CI", "red", &[4]), Step::move_group(1, first, 0)],
        ),
        (
            "a joining tab goes to the end of its group",
            state(&[(7, "CI")], vec![tab(1, OTHER), tab(2, CI1), grouped(3, CI2, 7)]),
            vec![Step::group(1, 7, "CI", "red", &[2]), Step::move_group(1, 7, 0), Step::move_tab(3, 0)],
        ),
        ("the order inside a group stays", state(&[(7, "CI")], vec![grouped(1, CI2, 7), grouped(2, CI1, 7)]), vec![]),
        (
            "pinned tabs stay in place",
            state(&[], vec![pinned(1, PR), tab(2, OTHER), tab(3, &format!("{PR}/files"))]),
            vec![new_pr(&[3]), Step::move_group(1, first, 1)],
        ),
        (
            "other groups stand after the groups of the rules",
            state(&[(5, "notes")], vec![grouped(1, OTHER, 5), grouped(2, OTHER2, 5), tab(3, PR)]),
            vec![new_pr(&[3]), Step::move_group(1, first, 0)],
        ),
        (
            "a tab leaves a group that a person made",
            state(&[(5, "notes")], vec![grouped(1, PR, 5), grouped(2, OTHER, 5)]),
            vec![new_pr(&[1]), Step::move_group(1, first, 0)],
        ),
        (
            "two groups with one title become one",
            state(&[(7, "CI"), (8, "CI")], vec![grouped(1, CI1, 7), grouped(2, CI2, 8)]),
            vec![Step::group(1, 7, "CI", "red", &[2])],
        ),
        (
            "a group that loses its last tab is not used",
            state(&[(9, "CI")], vec![grouped(1, PR, 9), tab(2, CI1)]),
            vec![new_pr(&[1]), Step::group(1, NO_GROUP, "CI", "red", &[2])],
        ),
        (
            "a window in order is left alone",
            state(&[(7, "CI")], vec![grouped(1, OTHER, 7), grouped(2, CI1, 7), tab(3, OTHER2)]),
            vec![],
        ),
    ] {
        assert_eq!(build(&state, &rules()).steps, want, "{name}");
    }
    let both = state(&[(7, "CI")], vec![grouped(1, CI1, 7), tab(2, OTHER), tab(3, PR), tab(4, CI2)]);
    assert_eq!(build(&both, &rules()).summary, Summary { closed: 0, grouped: 2, moved: 4 });
}

#[test]
fn loose_tabs_move_to_the_largest_window() {
    let tabs = vec![
        tab(1, OTHER),
        tab(2, OTHER2),
        tab(6, "https://example.com/third"),
        tab(7, "https://example.com/fourth"),
        in_window(2, tab(3, PR)),
        in_window(2, pinned(4, CI1)),
        in_window(2, grouped(5, CI2, 9)),
    ];
    let steps = build(&state(&[], tabs), &rules()).steps;
    let moved: Vec<_> = steps.iter().filter(|step| step.kind == kind::MOVE_TAB && step.window_id == 1).collect();
    assert_eq!(moved, [&Step::move_tab_to_window(3, 1)]);
}

#[test]
fn duplicates_in_another_window() {
    let (note, note2) = (format!("{OTHER}#a"), format!("{OTHER}#b"));
    let other = |tab| in_window(2, tab);
    let two = |first: Tab, more: Vec<Tab>| [vec![first, tab(2, OTHER2)], more].concat();
    let to_first = |id| Step::move_tab_to_window(id, 1);
    for (name, tabs, want) in [
        ("only the fragment differs", two(tab(1, OTHER), vec![other(tab(3, &note))]), vec![Step::close(&[3])]),
        ("the same URL stays", two(tab(1, OTHER), vec![other(tab(3, OTHER))]), vec![]),
        (
            "the active one stays and moves",
            two(tab(1, OTHER), vec![other(active(3, &note))]),
            vec![Step::close(&[1]), to_first(3)],
        ),
        ("a pinned copy wins", two(pinned(1, OTHER), vec![other(active(3, &note))]), vec![Step::close(&[3])]),
        ("a pinned tab is never closed", two(tab(1, OTHER), vec![other(pinned(3, &note))]), vec![]),
        ("a tab in a group is never closed", two(tab(1, OTHER), vec![other(grouped(3, &note, 9))]), vec![]),
        (
            "two copies in other windows",
            two(tab(1, "https://example.com/x"), vec![other(tab(3, &note)), in_window(3, tab(4, &note2))]),
            vec![Step::close(&[4]), to_first(3)],
        ),
        (
            "without the closed tab another window is the largest",
            vec![tab(1, OTHER), tab(2, &note), other(tab(3, OTHER2)), other(tab(4, &note2))],
            vec![Step::close(&[2]), Step::close(&[1])],
        ),
        (
            "a closed copy makes another window the largest, and there is one more copy",
            vec![
                tab(1, OTHER),
                tab(2, OTHER2),
                tab(3, PR),
                other(grouped(5, &format!("{OTHER2}#a"), 9)),
                other(grouped(6, CI1, 9)),
                other(active(4, &note)),
            ],
            vec![Step::close(&[1]), Step::close(&[2]), Step::move_tab_to_window(3, 2)],
        ),
    ] {
        assert_eq!(build(&state(&[], tabs), &Config::default()).steps, want, "{name}");
    }
}

/// With the relaxed protection a protected group goes to the right only where something else changes.
#[test]
fn a_window_without_a_change_is_left_alone() {
    let tabs = vec![
        grouped(1, OTHER, 7),
        tab(2, OTHER2),
        tab(3, "https://example.com/third"),
        in_window(2, tab(4, "https://example.com/fourth")),
    ];
    let state = state(&[(7, "keep: reading")], tabs);
    assert_eq!(build(&state, &protecting(Protection::Relaxed)).steps, [Step::move_tab_to_window(4, 1)]);

    // The first window gets a new group, and the second one stays as it is.
    let second = [in_window(2, grouped(3, OTHER, 7)), in_window(2, grouped(4, "https://example.com/fourth", 9))];
    let tabs = [vec![tab(1, OTHER2), tab(2, PR), tab(5, "https://example.com/fifth")], second.to_vec()].concat();
    let mut state = self::state(&[(7, "keep: reading"), (9, "notes")], tabs);
    state.groups.iter_mut().for_each(|group| group.window_id = 2);
    let want = [Step::group(1, NO_GROUP, "PR", "blue", &[2]), Step::move_group(1, group_of_step(0), 0)];
    assert_eq!(build(&state, &protecting(Protection::Relaxed)).steps, want);
}

#[test]
fn duplicates_and_protected_groups() {
    let keep = [(7, "keep: reading")];
    let strict = protecting(Protection::Strict);
    let relaxed = protecting(Protection::Relaxed);
    let steps = |tabs: Vec<Tab>, config: &Config| build(&state(&keep, tabs), config).steps;

    let both = || vec![grouped(1, PR, 7), grouped(2, PR, 7)];
    assert_eq!(steps(both(), &strict), []);
    assert_eq!(steps(both(), &relaxed), [Step::close(&[2])]);
    // A copy outside the group is closed, the protected tab stays.
    assert_eq!(steps(vec![active(1, PR), grouped(2, PR, 7)], &strict), [Step::close(&[1])]);
    // A pinned copy wins, but it does not close the protected one.
    let with_pinned = || vec![pinned(1, PR), grouped(2, PR, 7)];
    assert_eq!(steps(with_pinned(), &strict), []);
    assert_eq!(steps(with_pinned(), &relaxed), [Step::close(&[2])]);

    // A rule never takes a protected tab.
    let one = || vec![grouped(1, PR, 7)];
    assert_eq!(steps(one(), &strict), []);
    assert_eq!(steps(one(), &relaxed), []);
    assert_eq!(build(&state(&keep, one()), &rules()).summary.grouped, 1);
}

#[test]
fn the_other_tabs_stand_around_a_protected_group() {
    let read = |id, page| grouped(id, page, 7);
    let state = state(
        &[(7, "keep: reading")],
        vec![
            tab(1, OTHER),
            read(2, "https://example.com/r1"),
            read(3, "https://example.com/r2"),
            tab(4, OTHER2),
            tab(5, PR),
        ],
    );
    for (protection, want) in [(Protection::Strict, [5, 2, 3, 1, 4]), (Protection::Relaxed, [5, 1, 4, 2, 3])] {
        let after = simulate(&state, &build(&state, &protecting(protection)).steps);
        assert_eq!(after.sorted_tabs().iter().map(|tab| tab.id).collect::<Vec<_>>(), want);
    }
}

/// Applies steps to a state. It is written apart from the model of the planner, so an error in one of them shows up as a
/// difference: here all windows are one list.
fn simulate(state: &State, steps: &[Step]) -> State {
    let mut tabs = state.sorted_tabs();
    let mut groups = state.groups.clone();
    let mut created: HashMap<i64, i64> = HashMap::new();
    for (position, step) in steps.iter().enumerate() {
        let mut group_id = created.get(&step.group_id).copied().unwrap_or(step.group_id);
        match step.kind.as_str() {
            kind::CLOSE => {
                take_out(&mut tabs, &step.tab_ids);
            }
            kind::GROUP => {
                let is_new = group_id == NO_GROUP;
                if is_new {
                    group_id = 100 + groups.len() as i64;
                    let (title, color) = (step.title.clone(), step.color.clone());
                    groups.push(Group { id: group_id, window_id: step.window_id, title, color });
                    created.insert(group_of_step(position), group_id);
                }
                join(&mut tabs, step, group_id, is_new);
            }
            kind::MOVE_TAB => {
                let moved = take_out(&mut tabs, &step.tab_ids);
                let window = if step.window_id == 0 { moved[0].window_id } else { step.window_id };
                put(&mut tabs, window, step.index, moved);
            }
            kind::MOVE_GROUP => {
                let ids: Vec<i64> = tabs.iter().filter(|tab| tab.group_id == group_id).map(|tab| tab.id).collect();
                let moved = take_out(&mut tabs, &ids);
                put(&mut tabs, step.window_id, step.index, moved);
            }
            other => panic!("the planner made the step {other}"),
        }
    }
    number(&mut tabs);
    State { tabs, groups, ..Default::default() }
}

fn take_out(tabs: &mut Vec<Tab>, ids: &[i64]) -> Vec<Tab> {
    ids.iter().map(|id| tabs.remove(tabs.iter().position(|tab| tab.id == *id).unwrap())).collect()
}

/// Inserts before the tab that stands at the index in the window.
fn put(tabs: &mut Vec<Tab>, window_id: i64, index: i64, mut moved: Vec<Tab>) {
    for tab in &mut moved {
        tab.window_id = window_id;
    }
    let places: Vec<usize> = (0..tabs.len()).filter(|at| tabs[*at].window_id == window_id).collect();
    let after_last = places.last().map_or(tabs.len(), |last| last + 1);
    let at = usize::try_from(index).ok().and_then(|index| places.get(index).copied()).unwrap_or(after_last);
    tabs.splice(at..at, moved);
}

/// The browser takes the tabs from left to right. A tab on the left of the group joins on its left side.
fn join(tabs: &mut Vec<Tab>, step: &Step, group_id: i64, is_new: bool) {
    let window: Vec<Tab> = tabs.iter().filter(|tab| tab.window_id == step.window_id).cloned().collect();
    let joins = |tab: &&Tab| step.tab_ids.contains(&tab.id);
    let start = window.iter().position(|tab| tab.group_id == group_id && !joins(&tab));
    let is_left = |at: usize| !is_new && start.is_some_and(|start| at < start);
    let side = |left: bool| -> Vec<i64> {
        let places = window.iter().enumerate().filter(|(at, tab)| joins(tab) && is_left(*at) == left);
        places.map(|(_, tab)| tab.id).collect()
    };
    let (left, right) = (side(true), side(false));
    let rest_before = |end: usize| window[..end].iter().filter(|tab| !joins(tab)).count() as i64;
    let (from, to) = if is_new {
        // Behind the group that the first tab leaves.
        let first = window.iter().position(|tab| joins(&tab)).unwrap();
        let old = window[first].group_id;
        let more = window[first..].iter().take_while(|tab| old != NO_GROUP && tab.group_id == old).count();
        let place = rest_before(first + more.max(1));
        (place, place)
    } else {
        let start = start.unwrap();
        let members = window.iter().filter(|tab| tab.group_id == group_id && !joins(tab)).count() as i64;
        (rest_before(start), rest_before(start) + members)
    };
    let mut first = take_out(tabs, &left);
    let mut last = take_out(tabs, &right);
    for tab in first.iter_mut().chain(&mut last) {
        tab.group_id = group_id;
    }
    put(tabs, step.window_id, to, last);
    put(tabs, step.window_id, from, first);
}

/// Two windows with rule groups, other groups, protected groups, pinned and equal tabs.
fn random_state(seed: u64) -> State {
    let mut random = Random::new(seed);
    let (files, anchor) = (format!("{PR}/files"), format!("{OTHER}#a"));
    let urls = [PR, &files, CI1, CI2, OTHER, OTHER2, &anchor, ""];
    let titles = ["PR", "CI", "notes", "keep: a", "keep: b", "CI", ""];
    let mut state = State::default();
    for window_id in 1..=2 {
        let mut plan: Vec<(i64, bool)> = vec![(NO_GROUP, true); random.below(3)];
        for _ in 0..random.below(7) {
            if random.below(2) == 0 {
                plan.push((NO_GROUP, false));
                continue;
            }
            let id = 10 * window_id + state.groups.len() as i64;
            let title = titles[random.below(titles.len())].into();
            state.groups.push(Group { id, window_id, title, color: String::new() });
            plan.extend(vec![(id, false); 1 + random.below(3)]);
        }
        for (index, (group_id, pinned)) in plan.into_iter().enumerate() {
            let id = state.tabs.len() as i64 + 1;
            let url = urls[random.below(urls.len())].into();
            let (index, active) = (index as i64, index == 2);
            state.tabs.push(Tab { id, window_id, index, group_id, url, pinned, active, ..Default::default() });
        }
    }
    state
}

/// The tabs of the protected groups in their order.
fn protected_tabs(state: &State, config: &Config) -> BTreeMap<i64, Vec<(i64, i64)>> {
    let mut found: BTreeMap<i64, Vec<(i64, i64)>> = BTreeMap::new();
    for tab in state.sorted_tabs() {
        let group = state.groups.iter().find(|group| group.id == tab.group_id);
        if group.is_some_and(|group| config.is_protected(&group.title)) {
            found.entry(tab.group_id).or_default().push((tab.id, tab.window_id));
        }
    }
    found
}

#[test]
fn plans_for_random_states() {
    for seed in 0..5000 {
        let state = random_state(seed);
        for protection in [Protection::Strict, Protection::Relaxed] {
            let config = protecting(protection);
            let plan = build(&state, &config);
            let after = simulate(&state, &plan.steps);
            assert_eq!(after.tabs.len(), state.tabs.len() - plan.summary.closed, "seed {seed}");
            assert_eq!(build(&after, &config).steps, [], "seed {seed}, {protection:?}: a second plan has work");
            if protection == Protection::Strict {
                assert_eq!(protected_tabs(&state, &config), protected_tabs(&after, &config), "seed {seed}");
                assert_eq!(config.check(&state, &plan.steps), Ok(()), "seed {seed}");
            }
        }
    }
}

/// Records the requests, and fails at one step, counted over all requests.
struct Recorder {
    state: RefCell<State>,
    applied: RefCell<Vec<Vec<Step>>>,
    left: Cell<usize>,
}

impl Recorder {
    fn new(state: &State, left: usize) -> Self {
        Recorder { state: RefCell::new(state.clone()), applied: RefCell::default(), left: Cell::new(left) }
    }
}

impl Browser for Recorder {
    fn state(&self, _: Instant) -> Result<State, Error> {
        Ok(self.state.borrow().clone())
    }

    fn apply(&self, steps: &[Step], _: Instant) -> Result<Outcome, Error> {
        let count = steps.len().min(self.left.get());
        self.left.set(self.left.get() - count);
        let after = simulate(&self.state.borrow(), &steps[..count]);
        self.state.replace(after);
        self.applied.borrow_mut().push(steps[..count].to_vec());
        let outcome = Outcome { done: count as i64, ..Default::default() };
        match steps.get(count) {
            None => Ok(outcome),
            Some(step) => {
                Err(Error::Step(StepError { step: count, kind: step.kind.clone(), message: String::new(), outcome }))
            }
        }
    }
}

#[test]
fn sync_reports_what_was_done_before_a_failure() {
    // The first request closes 2, the second one moves 9 from the other window and makes two groups, the third one orders
    // the strip.
    let nine = in_window(2, tab(9, "https://example.com/9"));
    let tabs = vec![tab(1, OTHER), tab(2, OTHER), tab(3, OTHER2), tab(4, CI1), tab(5, PR), nine];
    let state = state(&[], tabs);
    let (whole, result) = sync(&Recorder::new(&state, usize::MAX), &rules(), soon());
    assert_eq!((result, whole.steps.len()), (Ok(()), 6));
    assert_eq!(whole.summary.moved, build(&state, &rules()).summary.moved);

    // Tab 9 is moved by step 1. Step 4 puts tab 5 before the three others.
    for (fail_at, kind, moved) in [
        (0, kind::CLOSE, 0),
        (1, kind::MOVE_TAB, 0),
        (2, kind::GROUP, 1),
        (3, kind::GROUP, 1),
        (4, kind::MOVE_GROUP, 1),
        (5, kind::MOVE_GROUP, 5),
    ] {
        let (plan, result) = sync(&Recorder::new(&state, fail_at), &rules(), soon());
        let Err(Error::Step(failed)) = result else { panic!("fail at {fail_at}: {result:?}") };
        assert_eq!((failed.step, failed.kind.as_str(), failed.outcome.done), (fail_at, kind, fail_at as i64));
        assert_eq!(plan.steps, whole.steps[..fail_at]);
        let want = Summary { closed: fail_at.min(1), grouped: fail_at.saturating_sub(2).min(2), moved };
        assert_eq!(plan.summary, want, "fail at {fail_at}");
    }
}

#[test]
fn a_second_sync_has_nothing_to_do() {
    for seed in 0..500 {
        let state = random_state(seed);
        for protection in [Protection::Strict, Protection::Relaxed] {
            let config = protecting(protection);
            let browser = Recorder::new(&state, usize::MAX);
            let (plan, result) = sync(&Guard::new(&browser, &config), &config, soon());
            assert_eq!(result, Ok(()), "seed {seed}");
            let after = browser.state.borrow();
            assert_eq!(plan.summary.closed, state.tabs.len() - after.tabs.len(), "seed {seed}");
            assert_eq!(build(&after, &config).steps, [], "seed {seed}");
        }
    }
}

/// The strip 1 | keep(2 3) | 4 | notes(5), and a second window with 6.
fn guarded_state() -> State {
    let tabs = vec![
        tab(1, OTHER),
        grouped(2, OTHER2, 7),
        grouped(3, PR, 7),
        tab(4, CI1),
        grouped(5, CI2, 9),
        in_window(2, tab(6, OTHER)),
    ];
    state(&[(9, "notes"), (7, "keep: reading")], tabs)
}

#[test]
fn the_guard_refuses_a_step_that_touches_a_protected_group() {
    for (name, step, refused) in [
        ("close inside", Step::close(&[1, 2]), true),
        ("close outside", Step::close(&[1, 4]), false),
        ("reload inside", Step::reload(&[3]), true),
        ("reload outside", Step::reload(&[4]), false),
        ("take a tab out", Step::group(1, 9, "notes", "", &[2]), true),
        ("put a tab in", Step::group(1, 7, "keep: reading", "", &[1]), true),
        ("group outside", Step::group(1, 9, "notes", "", &[1]), false),
        ("a new group with a protected title", Step::group(1, NO_GROUP, "keep: new", "", &[1]), false),
        ("open inside", Step::open(1, 7, "", "", OTHER), true),
        ("open a new protected group", Step::open(1, NO_GROUP, "keep: new", "", OTHER), false),
        ("open outside", Step::open(1, 9, "", "", OTHER), false),
        ("move inside", Step::move_tab(2, 2), true),
        ("move out", Step::move_tab(2, 0), true),
        ("move between the protected tabs", Step::move_tab(4, 2), true),
        ("move between them from the left", Step::move_tab(1, 1), true),
        ("move over the group", Step::move_tab(4, 0), false),
        ("move next to the group", Step::move_tab(4, 1), false),
        ("move the group", Step::move_group(1, 7, 0), true),
        ("move another group", Step::move_group(1, 9, 0), false),
        ("unknown tab", Step::close(&[99]), false),
    ] {
        let error = Error::Protected { step: step.kind.clone(), group: "keep: reading".into() };
        let want = if refused { Err(error) } else { Ok(()) };
        let steps = [step];
        assert_eq!(protecting(Protection::Strict).check(&guarded_state(), &steps), want, "{name}");
        assert_eq!(protecting(Protection::Relaxed).check(&guarded_state(), &steps), Ok(()), "{name}");
    }
    // Without tab 1 the index 1 is inside the protected group.
    let steps = [Step::close(&[1]), Step::move_tab(4, 1)];
    assert!(protecting(Protection::Strict).check(&guarded_state(), &steps).is_err());
}

/// Two groups can have one title. A step names its group by id, so the check and the browser cannot mean different groups.
#[test]
fn the_guard_with_two_groups_of_one_title() {
    let config = Config { protected: vec!["Work".into()], ..Default::default() };
    let mut state = state(&[(7, "Work")], vec![tab(1, OTHER), in_window(2, grouped(2, OTHER2, 7))]);
    state.groups[0].window_id = 2;
    let into = |group| [Step::group(1, NO_GROUP, "Work", "blue", &[1]), Step::open(1, group, "Work", "", PR)];
    assert_eq!(config.check(&state, &into(group_of_step(0))), Ok(()));
    assert!(matches!(config.check(&state, &into(7)), Err(Error::Protected { .. })));
}

#[test]
fn the_guard_sends_nothing_when_one_step_is_refused() {
    let browser = Recorder::new(&guarded_state(), usize::MAX);
    let config = protecting(Protection::Strict);
    let guard = Guard::new(&browser, &config);
    let refused = guard.apply(&[Step::close(&[1]), Step::close(&[2])], soon());
    assert!(matches!(refused, Err(Error::Protected { .. })) && browser.applied.borrow().is_empty());
    guard.apply(&[Step::close(&[1])], soon()).unwrap();
    assert_eq!(browser.applied.borrow().len(), 1);
}

/// The addresses of the pages and the masks are both foreign text. The worst case must not hold up a command.
#[test]
fn many_tabs_and_many_stars_are_fast() {
    const TABS: i64 = 10_000;
    const RULES: usize = 200;
    // Only the last segment decides, so no mask can stop early.
    let stars = "**/a*a*a*a*b/".repeat(4);
    let rule = |number: usize| GroupRule {
        name: format!("rule {number}"),
        color: "blue".into(),
        masks: vec![format!("example.com/{stars}**/*a*a*{number:03}")],
    };
    let config =
        Config { protected: vec!["keep:".into()], groups: (0..RULES).map(rule).collect(), ..Default::default() };
    let long = "aaaaaaaaaaaaaaab/".repeat(8);
    let url = |id: i64| format!("https://example.com/{long}{id}/aa{:03}", id * 7919 % (RULES as i64 + 50));
    let mut tabs: Vec<Tab> = (1..=TABS).map(|id| tab(id, &url(id))).collect();
    tabs[5000].group_id = 7;
    for (index, tab) in tabs.iter_mut().enumerate() {
        // Every second tab stands in another window, so the plan has thousands of moves.
        (tab.window_id, tab.index) = (1 + index as i64 % 2, index as i64);
    }
    let groups = vec![Group { id: 7, window_id: 1, title: "keep: x".into(), color: "grey".into() }];
    let state = State { tabs, groups, last_window_id: 1 };

    let start = Instant::now();
    let plan = build(&state, &config);
    let planned = start.elapsed();
    config.check(&state, &plan.steps).unwrap();
    println!("{} steps, planned in {planned:?}, checked in {:?}", plan.steps.len(), start.elapsed() - planned);
    assert!(plan.summary.grouped > 4000, "{}", plan.summary);
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
}
