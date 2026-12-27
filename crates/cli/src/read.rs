//! The commands that read the browser.

use crate::flags::Flags;
use crate::{usage, App, Call, Failure};
use marshal_client::{profiles as running_profiles, Browser, Client, Error, Group, Profile, State, Tab};
use marshal_protocol::json::{list, Members, Value};
use marshal_protocol::text::clean;
use marshal_rules::Mask;
use std::collections::HashMap;

pub const JSON: &str = "json";
pub const PROFILE: &str = "profile";
pub const MATCH: &str = "match";

pub fn json_flag(flags: &mut Flags) {
    flags.switch(JSON, "print JSON");
}

pub fn profile_flag(flags: &mut Flags) {
    flags.text(PROFILE, "", "`name` or id of the browser profile; needed when several are connected");
}

pub fn match_flag(flags: &mut Flags, usage: &str) {
    let usage = format!("{usage} whose URL fits this `mask`, for example \"docs.example.com/**\"");
    flags.text(MATCH, "", usage);
}

pub fn tabs_flags(_: &App, flags: &mut Flags) {
    json_flag(flags);
    profile_flag(flags);
    match_flag(flags, "print only the tabs");
}

pub fn groups_flags(_: &App, flags: &mut Flags) {
    json_flag(flags);
    profile_flag(flags);
}

/// Returns the mask of the flag. Without one every URL fits.
pub fn mask(flags: &Flags) -> Result<Option<Mask>, Failure> {
    match flags.get(MATCH) {
        "" => Ok(None),
        text => Mask::parse(text).map(Some).or_else(usage),
    }
}

/// The titles of the groups by their ids.
pub fn titles_of(state: &State) -> HashMap<i64, String> {
    state.groups.iter().map(|group| (group.id, group.title.clone())).collect()
}

fn state(call: &Call) -> Result<State, Error> {
    Client::connect(call.app.transport, call.flags.get(PROFILE), call.deadline)?.state(call.deadline)
}

fn profile_json(profile: &Profile) -> Value {
    let mut members = Members::new().with("id", &profile.id).with("name", &profile.name);
    members = members.with("browser", &profile.browser);
    if profile.same_id {
        members = members.with("same_id", true);
    }
    members.with_text("problem", &profile.problem).done()
}

pub fn profiles(call: &mut Call) -> Result<(), Failure> {
    let found = running_profiles(call.app.transport, call.deadline)?;
    if found.is_empty() {
        return Err(Error::NotConnected(String::new()).into());
    }
    if call.flags.is_on(JSON) {
        call.out = list(&found, profile_json).to_output();
        return Ok(());
    }
    for Profile { id, name, browser, problem, .. } in &found {
        call.out += &format!("{}\t{}\t{}\t{}\n", clean(name), clean(id), clean(browser), clean(problem));
    }
    Ok(())
}

pub fn tabs(call: &mut Call) -> Result<(), Failure> {
    let mask = mask(&call.flags)?;
    let state = state(call)?;
    let mut tabs = state.sorted_tabs();
    tabs.retain(|tab| mask.as_ref().is_none_or(|mask| mask.matches(&tab.url)));
    if call.flags.is_on(JSON) {
        call.out = list(&tabs, Tab::to_json).to_output();
        return Ok(());
    }
    let titles = titles_of(&state);
    for tab in &tabs {
        let title = titles.get(&tab.group_id).map(String::as_str).unwrap_or_default();
        call.out += &format!("{}\t{}\t{}\t{}\n", tab.id, tab.window_id, clean(title), clean(&tab.url));
    }
    Ok(())
}

pub fn groups(call: &mut Call) -> Result<(), Failure> {
    let state = state(call)?;
    let tabs = state.sorted_tabs();
    let tabs_of = |group: &Group| -> Vec<&Tab> { tabs.iter().filter(|tab| tab.group_id == group.id).collect() };
    if call.flags.is_on(JSON) {
        let view = |group: &Group| group.members().with("tabs", list(&tabs_of(group), |tab| tab.to_json())).done();
        call.out = list(&state.groups, view).to_output();
        return Ok(());
    }
    for group in &state.groups {
        let tabs = tabs_of(group);
        let (title, color) = (clean(&group.title), clean(&group.color));
        call.out += &format!("{title}\t{color}\twindow {}\t{} tabs\n", group.window_id, tabs.len());
        for tab in tabs {
            call.out += &format!("  {}\t{}\n", tab.id, clean(&tab.url));
        }
    }
    Ok(())
}
