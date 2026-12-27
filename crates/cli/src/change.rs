//! The commands that change tabs.

use crate::flags::Flags;
use crate::read::{json_flag, mask, match_flag, profile_flag, titles_of, JSON, MATCH, PROFILE};
use crate::{failed, usage, App, Call, Failure};
use marshal_client::{group_of_step, kind, Browser, Client, Error, Outcome, State, Step, NO_GROUP};
use marshal_protocol::json::{list, Members, Value};
use marshal_protocol::text::{clean, quote};
use marshal_rules::{
    build, has_scheme, same_page, sync as sync_browser, Config, GroupRule, Guard, COLORS, DEFAULT_COLOR,
};
use std::collections::HashMap;

const GROUP: &str = "group";
pub const COLOR: &str = "color";
pub const FORCE: &str = "force";
pub const DRY_RUN: &str = "dry-run";
const RULES: &str = "rules";
const YES: &str = "yes";
const DEFAULT_OPEN_COLOR: &str = "purple";
pub const DRY_RUN_SUFFIX: &str = " (dry run)";

/// The actions on a tab. Their order is the one of the counts.
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Close,
    Group,
    Move,
    Open,
    Reload,
    Unpin,
}

impl Action {
    const ALL: [Action; 6] = [Action::Close, Action::Group, Action::Move, Action::Open, Action::Reload, Action::Unpin];

    /// The word of the command, and the one for the counts.
    fn words(self) -> (&'static str, &'static str) {
        match self {
            Action::Close => ("close", "closed"),
            Action::Group => ("group", "grouped"),
            Action::Move => ("move", "moved"),
            Action::Open => ("open", "opened"),
            Action::Reload => ("reload", "reloaded"),
            Action::Unpin => ("unpin", "unpinned"),
        }
    }
}

/// The number of tabs for each action.
#[derive(Clone, Copy, Default)]
struct Counts([usize; Action::ALL.len()]);

impl Counts {
    fn of(changes: &[TabChange]) -> Self {
        let mut counts = Counts::default();
        for change in changes {
            counts.0[change.action as usize] += 1;
        }
        counts
    }

    fn get(&self, action: Action) -> usize {
        self.0[action as usize]
    }

    fn to_json(self) -> Value {
        let add = |members: Members, action: Action| members.with(action.words().1, self.get(action) as i64);
        Action::ALL.into_iter().fold(Members::new(), add).done()
    }
}

#[derive(Clone)]
struct TabChange {
    action: Action,
    /// It is 0 for a tab that a dry run would open.
    tab_id: i64,
    group: String,
    url: String,
}

impl TabChange {
    fn to_json(&self) -> Value {
        let mut members = Members::new().with("action", self.action.words().0);
        if self.tab_id != 0 {
            members = members.with("tab_id", self.tab_id);
        }
        members.with("group", &self.group).with("url", &self.url).done()
    }

    fn line(&self) -> String {
        let id = if self.tab_id == 0 { "-".into() } else { self.tab_id.to_string() };
        format!("{}\t{id}\t{}\t{}\n", self.action.words().0, clean(&self.group), clean(&self.url))
    }
}

pub fn sync_flags(app: &App, flags: &mut Flags) {
    flags.switch(DRY_RUN, "print what would change and change nothing");
    json_flag(flags);
    profile_flag(flags);
    flags.text(RULES, "", format!("read the rules from this `file`; the default is {}", app.rules_path));
}

pub fn common_flags(app: &App, flags: &mut Flags) {
    sync_flags(app, flags);
    flags.switch(FORCE, "also change protected groups");
}

fn color_flag(flags: &mut Flags, default: &str) {
    flags.text(COLOR, default, format!("`color` of a new group: {}", COLORS.join(", ")));
}

pub fn open_flags(app: &App, flags: &mut Flags) {
    common_flags(app, flags);
    flags.text(GROUP, "", "`title` of the group for the tabs; it is created when it does not exist; without it the rules file names the group");
    color_flag(flags, DEFAULT_OPEN_COLOR);
}

pub fn group_flags(app: &App, flags: &mut Flags) {
    common_flags(app, flags);
    color_flag(flags, DEFAULT_COLOR);
}

pub fn reload_flags(app: &App, flags: &mut Flags) {
    common_flags(app, flags);
    flags.text(GROUP, "", "reload every tab of the groups with this `title`, in all windows");
}

pub fn close_flags(app: &App, flags: &mut Flags) {
    common_flags(app, flags);
    match_flag(flags, "close the tabs");
    flags.switch(YES, "with --match: close the tabs");
}

/// A command that changes tabs, after it has read the rules file and the browser.
struct Changer<'c, 'a> {
    call: &'c mut Call<'a>,
    config: Config,
    client: Client<'a>,
    state: State,
}

impl<'c, 'a> Changer<'c, 'a> {
    /// Loads the rules file and reads the state. Only sync needs a rules file: for the other commands a missing default file
    /// means that no group is protected. A wrong file stops every command.
    fn connect(call: &'c mut Call<'a>, needs_rules: bool) -> Result<Self, Failure> {
        let app = call.app;
        let named = call.flags.get(RULES);
        let path = if named.is_empty() { &app.rules_path } else { named };
        let config = match Config::load(path) {
            Err(Error::NoRulesFile(_)) if !needs_rules && named.is_empty() => Config::default(),
            result => result?,
        };
        let client = Client::connect(app.transport, call.flags.get(PROFILE), call.deadline)?;
        let state = client.state(call.deadline)?;
        Ok(Changer { call, config, client, state })
    }

    fn is_dry_run(&self) -> bool {
        self.call.flags.is_on(DRY_RUN)
    }

    /// Sends the steps, or only checks them in a dry run. This is the one place where the commands change tabs, and the
    /// guard of the protected groups stands here.
    fn apply(&self, steps: &[Step]) -> Result<Outcome, Error> {
        let force = self.call.flags.is_on(FORCE);
        if steps.is_empty() {
            return Ok(Outcome::default());
        }
        if self.is_dry_run() {
            let checked = if force { Ok(()) } else { self.config.check(&self.state, steps) };
            return checked.map(|()| Outcome::default());
        }
        if force {
            return self.client.apply(steps, self.call.deadline);
        }
        Guard::new(&self.client, &self.config).apply(steps, self.call.deadline)
    }

    /// Applies one step to tabs that exist and prints the result. An empty group means the group in which a tab is.
    fn change_tabs(&mut self, action: Action, ids: &[i64], group: &str, step: Step) -> Result<(), Failure> {
        let mut changes = Vec::new();
        for id in ids {
            let Some(change) = self.change_of(action, *id, group) else {
                return failed(format!("tab {id} not found, run \"marshal tabs\" for the ids"));
            };
            changes.push(change);
        }
        let steps = if ids.is_empty() { Vec::new() } else { vec![step] };
        match self.apply(&steps) {
            Ok(_) => self.print(Counts::of(&changes), &changes, &steps, None, &[action]),
            Err(error) => return self.print_failure(error, Counts::default(), &[], &[], &[action]),
        }
        Ok(())
    }

    fn change_of(&self, action: Action, tab_id: i64, group: &str) -> Option<TabChange> {
        let tab = self.state.tabs.iter().find(|tab| tab.id == tab_id)?;
        let mut group = group.to_string();
        if group.is_empty() {
            group = titles_of(&self.state).remove(&tab.group_id).unwrap_or_default();
        }
        Some(TabChange { action, tab_id, group, url: tab.url.clone() })
    }

    /// Prints what was done before a step failed, and returns the error. Another error has no report: then nothing is known
    /// to be done.
    fn print_failure(
        &mut self,
        error: Error,
        counts: Counts,
        changes: &[TabChange],
        steps: &[Step],
        actions: &[Action],
    ) -> Result<(), Failure> {
        if let Error::Step(failed) = &error {
            let failure = failure_json(failed.step, &failed.kind, &failed.message);
            self.print(counts, changes, steps, Some(failure), actions);
        }
        Err(error.into())
    }

    /// Writes the report. The text has the line of each tab in a dry run and for open, and the counts of the named
    /// actions. The JSON has the failure when a step failed; then the other fields say what was done before it.
    fn print(
        &mut self,
        counts: Counts,
        changes: &[TabChange],
        steps: &[Step],
        failure: Option<Value>,
        actions: &[Action],
    ) {
        let dry_run = self.is_dry_run();
        let out = &mut self.call.out;
        if self.call.flags.is_on(JSON) {
            // The name can change and can exist twice, the id does not.
            let profile = self.client.profile();
            let mut report = Members::new()
                .with("dry_run", dry_run)
                .with("profile", Members::new().with("id", &profile.id).with("name", &profile.name).done())
                .with("summary", counts.to_json())
                .with("tabs", list(changes, TabChange::to_json))
                .with("steps", list(steps, Step::to_json));
            if let Some(failure) = failure {
                report = report.with("error", failure);
            }
            *out = report.done().to_output();
            return;
        }
        if dry_run || actions.contains(&Action::Open) {
            out.extend(changes.iter().map(TabChange::line));
        }
        let one = |action: &Action| format!("{} {}", action.words().1, counts.get(*action));
        let counted: Vec<String> = actions.iter().map(one).collect();
        let suffix = if dry_run { DRY_RUN_SUFFIX } else { "" };
        *out += &format!("{}{suffix}\n", counted.join(", "));
    }

    /// Finds a tab with the page in the groups with the title. A tab in any other place can hold a form that a person is
    /// filling, so it is never taken for a reload.
    fn open_tab(&self, url: &str, title: &str) -> Option<i64> {
        if title.is_empty() {
            return None;
        }
        self.tabs_in(title).into_iter().find(|(_, open)| same_page(open, url)).map(|(id, _)| id)
    }

    /// Returns the tabs in the groups with the title, with their URLs.
    fn tabs_in(&self, title: &str) -> Vec<(i64, String)> {
        let titles = titles_of(&self.state);
        let mut tabs = self.state.sorted_tabs();
        tabs.retain(|tab| {
            tab.group_id != NO_GROUP && titles.get(&tab.group_id).map(String::as_str).unwrap_or_default() == title
        });
        tabs.into_iter().map(|tab| (tab.id, tab.url)).collect()
    }
}

/// The position of the failed step follows the last one in the list of the steps. The kind is empty when the request failed
/// as a whole, for example when the browser was closed.
fn failure_json(step: usize, kind: &str, message: &str) -> Value {
    Members::new().with("step", step as i64).with_text("kind", kind).with("message", message).done()
}

pub fn close(call: &mut Call) -> Result<(), Failure> {
    let yes = call.flags.is_on(YES);
    let Some(mask) = (match call.flags.get(MATCH) {
        "" if yes => return usage("--yes belongs to --match"),
        "" => None,
        _ if !call.flags.args().is_empty() => return usage("give --match or tab ids, not both"),
        _ if !yes && !call.flags.is_on(DRY_RUN) => {
            return usage("--match needs --dry-run, which shows the tabs, or --yes, which closes them");
        }
        _ => mask(&call.flags)?,
    }) else {
        return change_by_id(call, Action::Close, Step::close);
    };
    let mut changer = Changer::connect(call, false)?;
    let tabs = changer.state.sorted_tabs();
    let ids: Vec<i64> = tabs.iter().filter(|tab| mask.matches(&tab.url)).map(|tab| tab.id).collect();
    changer.change_tabs(Action::Close, &ids, "", Step::close(&ids))
}

pub fn unpin(call: &mut Call) -> Result<(), Failure> {
    change_by_id(call, Action::Unpin, Step::unpin)
}

fn change_by_id(call: &mut Call, action: Action, step: fn(&[i64]) -> Step) -> Result<(), Failure> {
    let ids = parse_ids(call.flags.args())?;
    Changer::connect(call, false)?.change_tabs(action, &ids, "", step(&ids))
}

pub fn reload(call: &mut Call) -> Result<(), Failure> {
    let title = call.flags.get(GROUP).to_string();
    if title.is_empty() {
        return change_by_id(call, Action::Reload, Step::reload);
    }
    if !call.flags.args().is_empty() {
        return usage("give --group or tab ids, not both");
    }
    let mut changer = Changer::connect(call, false)?;
    let ids: Vec<i64> = changer.tabs_in(&title).into_iter().map(|(id, _)| id).collect();
    if ids.is_empty() {
        return failed(format!("no tabs in a group titled {}, run \"marshal groups\" for the titles", quote(&title)));
    }
    changer.change_tabs(Action::Reload, &ids, "", Step::reload(&ids))
}

pub fn move_tab(call: &mut Call) -> Result<(), Failure> {
    let values = parse_ids(call.flags.args())?;
    if values[1] < -1 {
        return usage("the index is 0 or more, or -1 for the end");
    }
    let step = Step::move_tab(values[0], values[1]);
    Changer::connect(call, false)?.change_tabs(Action::Move, &values[..1], "", step)
}

pub fn group(call: &mut Call) -> Result<(), Failure> {
    let title = call.flags.args()[0].clone();
    if title.is_empty() {
        return usage("the group title is empty");
    }
    let color = checked_color(&call.flags)?;
    let ids = parse_ids(&call.flags.args()[1..])?;
    let mut changer = Changer::connect(call, false)?;
    let window = changer.state.tabs.iter().find(|tab| tab.id == ids[0]).map_or(0, |tab| tab.window_id);
    let mut groups = changer.state.groups.iter();
    let existing = groups.find(|group| group.window_id == window && group.title == title);
    let step = Step::group(window, existing.map_or(NO_GROUP, |group| group.id), &title, &color, &ids);
    changer.change_tabs(Action::Group, &ids, &title, step)
}

/// Puts each URL in a background tab, without focus. With a title the tab goes into that group. Without one the rules file
/// names the group, and a page that fits no rule gets no group. When the group already has the page, its tab is reloaded
/// instead.
pub fn open(call: &mut Call) -> Result<(), Failure> {
    let title = call.flags.get(GROUP).to_string();
    let is_named = !call.flags.given(GROUP).is_empty();
    // A script with an empty variable must not open its pages somewhere else.
    if is_named && title.is_empty() {
        return usage("the group title is empty");
    }
    if !is_named && !call.flags.given(COLOR).is_empty() {
        return usage("--color belongs to --group");
    }
    let color = checked_color(&call.flags)?;
    let urls = call.flags.args().to_vec();
    if let Some(wrong) = urls.iter().find(|url| !has_scheme(url)) {
        return usage(format!("{} is not a full URL, write it with https://", quote(wrong)));
    }
    let mut changer = Changer::connect(call, false)?;
    let window = changer.state.last_window_id;
    // Of two groups with one title the first one counts.
    let mut group_ids: HashMap<String, i64> =
        changer.state.groups.iter().rev().map(|group| (group.title.clone(), group.id)).collect();
    let mut steps: Vec<Step> = Vec::new();
    let mut changes: Vec<TabChange> = Vec::new();
    for url in &urls {
        // The same page twice in one call is one tab.
        if changes.iter().any(|change| same_page(&change.url, url)) {
            continue;
        }
        let GroupRule { name, color, .. } = if is_named {
            GroupRule { name: title.clone(), color: color.clone(), ..Default::default() }
        } else {
            changer.config.rule(url).cloned().unwrap_or_default()
        };
        if let Some(tab_id) = changer.open_tab(url, &name) {
            steps.push(Step::reload(&[tab_id]));
            changes.push(TabChange { action: Action::Reload, tab_id, group: name, url: url.clone() });
            continue;
        }
        let existing = group_ids.get(&name).copied().filter(|_| !name.is_empty());
        if existing.is_none() {
            if window == 0 {
                return failed("the browser has no open window");
            }
            // The next tabs with this title go into the group that this step creates.
            group_ids.insert(name.clone(), group_of_step(steps.len()));
        }
        steps.push(Step::open(window, existing.unwrap_or(NO_GROUP), &name, &color, url));
        changes.push(TabChange { action: Action::Open, tab_id: 0, group: name, url: url.clone() });
    }
    let result = changer.apply(&steps);
    let outcome = match &result {
        Ok(outcome) => outcome.clone(),
        Err(Error::Step(failed)) => failed.outcome.clone(),
        Err(_) => Outcome::default(),
    };
    for opened in &outcome.opened {
        if let Some(change) = usize::try_from(opened.step).ok().and_then(|step| changes.get_mut(step)) {
            change.tab_id = opened.tab_id;
        }
    }
    let actions = [Action::Open, Action::Reload];
    match result {
        Ok(_) => changer.print(Counts::of(&changes), &changes, &steps, None, &actions),
        Err(error) => {
            let done = usize::try_from(outcome.done).unwrap_or(0).min(steps.len());
            let changes = &changes[..done];
            return changer.print_failure(error, Counts::of(changes), changes, &steps[..done], &actions);
        }
    }
    Ok(())
}

pub fn sync(call: &mut Call) -> Result<(), Failure> {
    let mut changer = Changer::connect(call, true)?;
    let (plan, result) = if changer.is_dry_run() {
        let plan = build(&changer.state, &changer.config);
        changer.apply(&plan.steps)?;
        (plan, Ok(()))
    } else {
        let guarded = Guard::new(&changer.client, &changer.config);
        sync_browser(&guarded, &changer.config, changer.call.deadline)
    };
    let mut changes = Vec::new();
    for step in &plan.steps {
        let action = match step.kind.as_str() {
            kind::CLOSE => Action::Close,
            kind::GROUP => Action::Group,
            _ => continue,
        };
        for &tab_id in &step.tab_ids {
            // The steps were made from a newer state than the one of the changer, so a tab can be unknown here.
            let unknown = || TabChange { action, tab_id, group: step.title.clone(), url: String::new() };
            changes.push(changer.change_of(action, tab_id, &step.title).unwrap_or_else(unknown));
        }
    }
    let mut counts = Counts::default();
    counts.0[Action::Close as usize] = plan.summary.closed;
    counts.0[Action::Group as usize] = plan.summary.grouped;
    counts.0[Action::Move as usize] = plan.summary.moved;
    let actions = [Action::Close, Action::Group, Action::Move];
    match result {
        Ok(()) => changer.print(counts, &changes, &plan.steps, None, &actions),
        Err(error) if !matches!(error, Error::Step(_)) && !plan.steps.is_empty() => {
            let failure = failure_json(plan.steps.len(), "", &error.to_string());
            changer.print(counts, &changes, &plan.steps, Some(failure), &actions);
            return Err(error.into());
        }
        Err(error) => return changer.print_failure(error, counts, &changes, &plan.steps, &actions),
    }
    Ok(())
}

fn parse_ids(args: &[String]) -> Result<Vec<i64>, Failure> {
    if args.is_empty() {
        return usage("give at least one tab id, \"marshal tabs\" prints them");
    }
    args.iter().map(|arg| arg.parse().or_else(|_| usage(format!("{} is not a number", quote(arg))))).collect()
}

fn checked_color(flags: &Flags) -> Result<String, Failure> {
    let color = flags.get(COLOR);
    if COLORS.contains(&color) {
        return Ok(color.into());
    }
    usage(format!("unknown color {}, use one of: {}", quote(color), COLORS.join(", ")))
}
