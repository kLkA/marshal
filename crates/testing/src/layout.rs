use marshal_protocol::json::{self, Members, Value};
use marshal_protocol::{Group, Outcome, State, Step, Tab, NO_GROUP};

/// One entry of `test/strip_cases.json`: a tab strip, the steps and the tab strip after them. The model of the program, the
/// extension and a real browser are tested with the same cases.
///
/// A layout has the items of each window from left to right: a number for a tab, `{"pinned": 1}`, or
/// `{"group": 7, "title": "Work", "tabs": [2, 3]}`.
pub struct Case {
    pub name: String,
    pub before: State,
    pub steps: Vec<Step>,
    pub after: Value,
    /// What was done before the case failed.
    pub error: Option<Outcome>,
}

impl Case {
    /// Compares the layout and the partial result with the case.
    pub fn compare(&self, after: &Value, failed: Option<&Outcome>) -> Result<(), String> {
        if *after != self.after {
            return Err(format!("{}: got {}, want {}", self.name, after.to_message(), self.after.to_message()));
        }
        let numbers = |outcome: &Outcome| (outcome.done, outcome.opened.len());
        if failed.map(numbers) != self.error.as_ref().map(numbers) {
            return Err(format!("{}: got the failure {failed:?}, want {:?}", self.name, self.error));
        }
        Ok(())
    }
}

/// Reads the cases.
pub fn cases() -> Vec<Case> {
    let file = json::parse(&crate::read_repository("test/strip_cases.json")).unwrap();
    let file = Members::new().with("cases", file).done();
    let case = |case: &Value| {
        Ok(Case {
            name: case.text("name")?,
            before: state_of(case.get("before").unwrap())?,
            steps: case.list("steps", Step::from_json)?,
            after: case.get("after").unwrap().clone(),
            error: case.get("error").map(Outcome::from_json).transpose()?,
        })
    };
    file.list("cases", case).unwrap()
}

fn state_of(layout: &Value) -> Result<State, json::JsonError> {
    let mut state = State { last_window_id: 1, ..Default::default() };
    let Value::Object(windows) = layout else { panic!("a layout is an object") };
    for (name, items) in windows {
        let window_id: i64 = name.parse().unwrap();
        let mut index = 0;
        let mut add = |id: i64, group_id: i64, pinned: bool| {
            state.tabs.push(Tab { id, window_id, index, group_id, pinned, ..Default::default() });
            index += 1;
        };
        let Value::List(items) = items else { panic!("a window is a list") };
        for item in items {
            let group = item.number("group")?;
            if let Some(id) = item.as_number() {
                add(id, NO_GROUP, false);
            } else if group == 0 {
                add(item.number("pinned")?, NO_GROUP, true);
            } else {
                for id in item.list("tabs", |id| Ok(id.as_number().unwrap()))? {
                    add(id, group, false);
                }
                let title = item.text("title")?;
                state.groups.push(Group { id: group, window_id, title, ..Default::default() });
            }
        }
    }
    Ok(state)
}

/// Describes a state as a layout.
pub fn layout_of(state: &State) -> Value {
    let mut windows: Vec<(String, Value)> = Vec::new();
    let tabs = state.sorted_tabs();
    for window in tabs.chunk_by(|a, b| a.window_id == b.window_id) {
        let same_group = |a: &Tab, b: &Tab| a.group_id != NO_GROUP && a.group_id == b.group_id;
        let mut items = Vec::new();
        for block in window.chunk_by(same_group) {
            let first = &block[0];
            items.push(if let Some(group) = state.groups.iter().find(|group| group.id == first.group_id) {
                let ids = json::list(block, |tab| tab.id.into());
                Members::new().with("group", group.id).with("title", &group.title).with("tabs", ids).done()
            } else if first.pinned {
                Members::new().with("pinned", first.id).done()
            } else {
                first.id.into()
            });
        }
        windows.push((window[0].window_id.to_string(), Value::List(items)));
    }
    Value::Object(windows)
}
