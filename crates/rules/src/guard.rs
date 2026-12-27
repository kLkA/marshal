use crate::strip::Strip;
use crate::{Config, Protection};
use marshal_protocol::{kind, Browser, Error, Outcome, State, Step};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

impl Config {
    /// Returns [`Error::Protected`] when one of the steps would touch a protected group of the state: close, move or
    /// reload one of its tabs, take a tab out, add a tab, or move the group. With the relaxed protection it allows
    /// every step.
    pub fn check(&self, state: &State, steps: &[Step]) -> Result<(), Error> {
        let protected: BTreeSet<i64> =
            state.groups.iter().filter(|group| self.is_protected(&group.title)).map(|group| group.id).collect();
        if self.protection == Protection::Relaxed || protected.is_empty() {
            return Ok(());
        }
        let mut model = Strip::new(state);
        let before = members(&model, &protected);
        for step in steps {
            let refused = |model: &Strip, id: i64| {
                Err(Error::Protected { step: step.kind.clone(), group: model.title(id).into() })
            };
            if step.kind == kind::MOVE_GROUP && protected.contains(&step.group_id) {
                return refused(&model, step.group_id);
            }
            for tab in step.tab_ids.iter().filter_map(|id| model.tab(*id)) {
                if protected.contains(&tab.group_id) {
                    return refused(&model, tab.group_id);
                }
            }
            model.apply(step);
            let after = members(&model, &protected);
            if let Some(id) = protected.iter().find(|id| before.get(id) != after.get(id)) {
                return refused(&model, *id);
            }
        }
        Ok(())
    }
}

/// The tabs of each group from left to right.
fn members(model: &Strip, groups: &BTreeSet<i64>) -> BTreeMap<i64, Vec<i64>> {
    let mut found: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    for tab in model.windows.values().flatten().filter(|tab| groups.contains(&tab.group_id)) {
        found.entry(tab.group_id).or_default().push(tab.id);
    }
    found
}

/// A browser that refuses, with [`Error::Protected`], a request that would touch a protected group. It reads the state
/// again before each request.
pub struct Guard<'a> {
    browser: &'a dyn Browser,
    config: &'a Config,
}

impl<'a> Guard<'a> {
    pub fn new(browser: &'a dyn Browser, config: &'a Config) -> Self {
        Guard { browser, config }
    }
}

impl Browser for Guard<'_> {
    fn state(&self, deadline: Instant) -> Result<State, Error> {
        self.browser.state(deadline)
    }

    fn apply(&self, steps: &[Step], deadline: Instant) -> Result<Outcome, Error> {
        self.config.check(&self.browser.state(deadline)?, steps)?;
        self.browser.apply(steps, deadline)
    }
}
