use crate::json::{self, JsonError, Members, Value};
use crate::Error;
use std::time::Instant;

/// The version of the messages between the program, the host and the extension. Raise it here and in the extension
/// when parts from before and after a change do not work together.
pub const VERSION: i64 = 2;

/// The largest request in bytes that a browser takes from a native messaging host.
pub const MAX_REQUEST: usize = 1 << 20;

/// The operations of the extension.
pub mod op {
    pub const HELLO: &str = "hello";
    pub const STATE: &str = "state";
    pub const APPLY: &str = "apply";
}

/// The kinds of steps.
pub mod kind {
    pub const CLOSE: &str = "close";
    pub const GROUP: &str = "group";
    pub const MOVE_TAB: &str = "move_tab";
    pub const MOVE_GROUP: &str = "move_group";
    pub const RELOAD: &str = "reload";
    pub const UNPIN: &str = "unpin";
    pub const OPEN: &str = "open";
}

/// The codes of a failed request.
pub mod code {
    /// The extension or the host does not have the operation.
    pub const UNKNOWN_OP: &str = "unknown_op";
    /// The request is not valid JSON.
    pub const BAD_REQUEST: &str = "bad_request";
    /// A step of `apply` failed. The result of the response is an [`Outcome`](crate::Outcome).
    pub const STEP_FAILED: &str = "step_failed";
    /// The request is over [`MAX_REQUEST`](crate::MAX_REQUEST).
    pub const TOO_LARGE: &str = "too_large";
    /// The extension did not answer the host.
    pub const TIMED_OUT: &str = "timed_out";
    /// Every other error.
    pub const FAILED: &str = "failed";
}

/// The group id that Chrome gives to a tab without a group.
pub const NO_GROUP: i64 = -1;

/// The id for the group that an earlier step of the same request creates. The step is named by its position in the
/// request. The browser gives the real id only when the step runs.
pub fn group_of_step(position: usize) -> i64 {
    NO_GROUP - 1 - position as i64
}

/// A browser profile that can be read and changed. The client of the crate `marshal-client` is one. Another kind of
/// browser can be added as another implementation.
pub trait Browser {
    /// Reads the tabs and the groups.
    fn state(&self, deadline: Instant) -> Result<State, Error>;

    /// Executes the steps in order and stops at the first one that fails. The error should then be
    /// [`Error::Step`], so that the caller knows what was done.
    fn apply(&self, steps: &[Step], deadline: Instant) -> Result<Outcome, Error>;
}

/// A message to the extension.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub id: String,
    pub op: String,
    /// The arguments as JSON.
    pub args: Option<String>,
}

impl Request {
    pub fn to_message(&self) -> String {
        let mut members = Members::new().with("id", &self.id).with("op", &self.op);
        if let Some(args) = &self.args {
            members = members.with("args", Value::Raw(args.clone()));
        }
        members.done().to_message()
    }

    pub fn from_message(text: &str) -> Result<Self, JsonError> {
        let mut request = Request::default();
        for (key, value) in json::parse_members(text)? {
            match key.as_str() {
                "id" => request.id = alone(&key, value)?.text(&key)?,
                "op" => request.op = alone(&key, value)?.text(&key)?,
                "args" => request.args = Some(value.to_string()),
                _ => {}
            }
        }
        Ok(request)
    }
}

/// The answer to the request with the same id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Response {
    pub id: String,
    pub ok: bool,
    /// The result as JSON.
    pub result: Option<String>,
    /// Describes a failure for programs, see [`code`].
    pub code: String,
    /// Describes a failure for people.
    pub error: String,
}

impl Response {
    /// An answer to a request that worked.
    pub fn success(id: &str, result: &Value) -> Self {
        Response { id: id.into(), ok: true, result: Some(result.to_message()), ..Default::default() }
    }

    /// An answer to a request that failed.
    pub fn failure(id: &str, code: &str, error: impl Into<String>) -> Self {
        Response { id: id.into(), code: code.into(), error: error.into(), ..Default::default() }
    }

    pub fn to_message(&self) -> String {
        let mut members = Members::new().with("id", &self.id).with("ok", self.ok);
        if let Some(result) = &self.result {
            members = members.with("result", Value::Raw(result.clone()));
        }
        members.with_text("code", &self.code).with_text("error", &self.error).done().to_message()
    }

    pub fn from_message(text: &str) -> Result<Self, JsonError> {
        let mut response = Response::default();
        for (key, value) in json::parse_members(text)? {
            match key.as_str() {
                "id" => response.id = alone(&key, value)?.text(&key)?,
                "ok" => response.ok = alone(&key, value)?.flag(&key)?,
                "result" => response.result = Some(value.to_string()),
                "code" => response.code = alone(&key, value)?.text(&key)?,
                "error" => response.error = alone(&key, value)?.text(&key)?,
                _ => {}
            }
        }
        Ok(response)
    }

    /// Reads the result.
    pub fn value(&self) -> Result<Value, JsonError> {
        json::parse(self.result.as_deref().unwrap_or_default())
    }
}

/// Makes an object with one member.
fn alone(key: &str, value: &str) -> Result<Value, JsonError> {
    Ok(Members::new().with(key, json::parse(value)?).done())
}

/// The answer to `hello`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hello {
    /// It is 0 when the extension does not know `hello`.
    pub protocol: i64,
    /// Added by the host.
    pub host_protocol: i64,
    /// Set by the host when another running profile has the same id.
    pub same_id: bool,
    /// The id of the profile, which the extension makes on its first run.
    pub instance: String,
    /// What the person wrote in the options page of the extension. It can be empty.
    pub name: String,
    pub browser: String,
}

impl Hello {
    pub fn to_json(&self) -> Value {
        let mut members = Members::new().with("protocol", self.protocol).with("host_protocol", self.host_protocol);
        if self.same_id {
            members = members.with("same_id", true);
        }
        let members = members.with("instance", &self.instance).with("name", &self.name);
        members.with("browser", &self.browser).done()
    }

    pub fn from_json(value: &Value) -> Result<Self, JsonError> {
        value.expect_object()?;
        Ok(Hello {
            protocol: value.number("protocol")?,
            host_protocol: value.number("host_protocol")?,
            same_id: value.flag("same_id")?,
            instance: value.text("instance")?,
            name: value.text("name")?,
            browser: value.text("browser")?,
        })
    }
}

/// One tab of a normal window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tab {
    pub id: i64,
    pub window_id: i64,
    pub index: i64,
    pub group_id: i64,
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub active: bool,
}

impl Tab {
    pub fn to_json(&self) -> Value {
        Members::new()
            .with("id", self.id)
            .with("window_id", self.window_id)
            .with("index", self.index)
            .with("group_id", self.group_id)
            .with("url", &self.url)
            .with("title", &self.title)
            .with("pinned", self.pinned)
            .with("active", self.active)
            .done()
    }

    pub fn from_json(value: &Value) -> Result<Self, JsonError> {
        value.expect_object()?;
        Ok(Tab {
            id: value.number("id")?,
            window_id: value.number("window_id")?,
            index: value.number("index")?,
            group_id: value.number("group_id")?,
            url: value.text("url")?,
            title: value.text("title")?,
            pinned: value.flag("pinned")?,
            active: value.flag("active")?,
        })
    }
}

/// A tab group.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    pub id: i64,
    pub window_id: i64,
    pub title: String,
    pub color: String,
}

impl Group {
    /// The members of the JSON object, so that a caller can add more.
    pub fn members(&self) -> Members {
        let members = Members::new().with("id", self.id).with("window_id", self.window_id);
        members.with("title", &self.title).with("color", &self.color)
    }

    pub fn from_json(value: &Value) -> Result<Self, JsonError> {
        value.expect_object()?;
        Ok(Group {
            id: value.number("id")?,
            window_id: value.number("window_id")?,
            title: value.text("title")?,
            color: value.text("color")?,
        })
    }
}

/// What the extension reads from the browser.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub tabs: Vec<Tab>,
    pub groups: Vec<Group>,
    /// The normal window that had the focus last. It is 0 when no window is open.
    pub last_window_id: i64,
}

impl State {
    /// Returns the tabs by window and index.
    pub fn sorted_tabs(&self) -> Vec<Tab> {
        let mut tabs = self.tabs.clone();
        tabs.sort_by_key(|tab| (tab.window_id, tab.index));
        tabs
    }

    pub fn to_json(&self) -> Value {
        Members::new()
            .with("tabs", json::list(&self.tabs, Tab::to_json))
            .with("groups", json::list(&self.groups, |group| group.members().done()))
            .with("last_window_id", self.last_window_id)
            .done()
    }

    pub fn from_json(value: &Value) -> Result<Self, JsonError> {
        value.expect_object()?;
        Ok(State {
            tabs: value.list("tabs", Tab::from_json)?,
            groups: value.list("groups", Group::from_json)?,
            last_window_id: value.number("last_window_id")?,
        })
    }
}

/// One change. The functions of this type make the valid ones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub kind: String,
    pub window_id: i64,
    pub group_id: i64,
    pub title: String,
    pub color: String,
    pub tab_ids: Vec<i64>,
    pub index: i64,
    pub url: String,
}

impl Step {
    fn new(kind: &str, tab_ids: &[i64]) -> Self {
        Step { kind: kind.into(), group_id: NO_GROUP, tab_ids: tab_ids.into(), ..Default::default() }
    }

    /// Closes tabs.
    pub fn close(tab_ids: &[i64]) -> Self {
        Step::new(kind::CLOSE, tab_ids)
    }

    /// Puts tabs into the group with this id, or with [`NO_GROUP`] into a new group of the window. The title and the
    /// color are for a new group.
    pub fn group(window_id: i64, group_id: i64, title: &str, color: &str, tab_ids: &[i64]) -> Self {
        let (title, color) = (title.into(), color.into());
        Step { window_id, group_id, title, color, ..Step::new(kind::GROUP, tab_ids) }
    }

    /// Moves a tab in its window; the index -1 is the end.
    pub fn move_tab(tab_id: i64, index: i64) -> Self {
        Step { index, ..Step::new(kind::MOVE_TAB, &[tab_id]) }
    }

    /// Moves a tab to the end of another window.
    pub fn move_tab_to_window(tab_id: i64, window_id: i64) -> Self {
        Step { window_id, index: -1, ..Step::new(kind::MOVE_TAB, &[tab_id]) }
    }

    /// Moves a group so that its first tab stands at the index; the index -1 is the end. The id can come from
    /// [`group_of_step`].
    pub fn move_group(window_id: i64, group_id: i64, index: i64) -> Self {
        Step { window_id, group_id, index, ..Step::new(kind::MOVE_GROUP, &[]) }
    }

    /// Reloads tabs.
    pub fn reload(tab_ids: &[i64]) -> Self {
        Step::new(kind::RELOAD, tab_ids)
    }

    /// Unpins tabs.
    pub fn unpin(tab_ids: &[i64]) -> Self {
        Step::new(kind::UNPIN, tab_ids)
    }

    /// Opens the URL in a background tab at the end of the group with this id, which can come from
    /// [`group_of_step`], or with [`NO_GROUP`] in a new collapsed group at the end of the window. The title and the
    /// color are for a new group. With [`NO_GROUP`] and an empty title the tab stands at the end of the window
    /// without a group. With the window 0 the first such step of a request opens a window, and the next ones use it. The browser never looks for a group by its title: two groups can have the same one.
    pub fn open(window_id: i64, group_id: i64, title: &str, color: &str, url: &str) -> Self {
        let (title, color, url) = (title.into(), color.into(), url.into());
        Step { window_id, group_id, title, color, url, ..Step::new(kind::OPEN, &[]) }
    }

    pub fn to_json(&self) -> Value {
        let mut members = Members::new()
            .with("kind", &self.kind)
            .with("window_id", self.window_id)
            .with("group_id", self.group_id)
            .with_text("title", &self.title)
            .with_text("color", &self.color);
        if !self.tab_ids.is_empty() {
            members = members.with("tab_ids", json::list(&self.tab_ids, |id| (*id).into()));
        }
        members.with("index", self.index).with_text("url", &self.url).done()
    }

    pub fn from_json(value: &Value) -> Result<Self, JsonError> {
        value.expect_object()?;
        let tab_id = |id: &Value| id.as_number().ok_or_else(|| JsonError("a tab id is not a whole number".into()));
        Ok(Step {
            kind: value.text("kind")?,
            window_id: value.number("window_id")?,
            group_id: value.number("group_id")?,
            title: value.text("title")?,
            color: value.text("color")?,
            tab_ids: value.list("tab_ids", tab_id)?,
            index: value.number("index")?,
            url: value.text("url")?,
        })
    }
}

/// The arguments of `apply` as JSON.
pub fn apply_args(steps: &[Step]) -> String {
    Members::new().with("steps", json::list(steps, Step::to_json)).done().to_message()
}

/// Says what a list of steps did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The number of steps that the browser executed.
    pub done: i64,
    /// The tabs that the open steps created, in the order of the steps.
    pub opened: Vec<OpenedTab>,
}

/// A tab that an open step created.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenedTab {
    /// The position of the open step in the request.
    pub step: i64,
    pub tab_id: i64,
}

impl Outcome {
    pub fn to_json(&self) -> Value {
        let mut members = Members::new().with("done", self.done);
        if !self.opened.is_empty() {
            let one = |tab: &OpenedTab| Members::new().with("step", tab.step).with("tab_id", tab.tab_id).done();
            members = members.with("opened", json::list(&self.opened, one));
        }
        members.done()
    }

    pub fn from_json(value: &Value) -> Result<Self, JsonError> {
        value.expect_object()?;
        let opened = value.list("opened", |tab| {
            tab.expect_object()?;
            Ok(OpenedTab { step: tab.number("step")?, tab_id: tab.number("tab_id")? })
        })?;
        Ok(Outcome { done: value.number("done")?, opened })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_form_of_a_step() {
        let open = Step::open(1, group_of_step(0), "PR", "blue", "https://example.com");
        for (step, want) in [
            (Step::close(&[4, 5]), r#"{"kind":"close","window_id":0,"group_id":-1,"tab_ids":[4,5],"index":0}"#),
            (
                Step::group(1, NO_GROUP, "PR", "blue", &[7]),
                r#"{"kind":"group","window_id":1,"group_id":-1,"title":"PR","color":"blue","tab_ids":[7],"index":0}"#,
            ),
            (Step::move_tab(7, 3), r#"{"kind":"move_tab","window_id":0,"group_id":-1,"tab_ids":[7],"index":3}"#),
            (Step::reload(&[4]), r#"{"kind":"reload","window_id":0,"group_id":-1,"tab_ids":[4],"index":0}"#),
            (Step::unpin(&[4]), r#"{"kind":"unpin","window_id":0,"group_id":-1,"tab_ids":[4],"index":0}"#),
            (Step::move_group(1, 9, 2), r#"{"kind":"move_group","window_id":1,"group_id":9,"index":2}"#),
            (
                open,
                r#"{"kind":"open","window_id":1,"group_id":-2,"title":"PR","color":"blue","index":0,"url":"https://example.com"}"#,
            ),
        ] {
            assert_eq!(step.to_json().to_message(), want);
            assert_eq!(Step::from_json(&json::parse(want).unwrap()).unwrap(), step);
        }
    }

    #[test]
    fn sorted_tabs_leaves_the_state_alone() {
        let tab = |id, window_id, index| Tab { id, window_id, index, ..Default::default() };
        let state = State { tabs: vec![tab(1, 2, 0), tab(2, 1, 1), tab(3, 1, 0)], ..Default::default() };
        assert_eq!(state.sorted_tabs().iter().map(|tab| tab.id).collect::<Vec<_>>(), [3, 2, 1]);
        assert_eq!(state.tabs[0].id, 1);
    }

    #[test]
    fn a_message_with_a_wrong_type_is_refused() {
        assert!(Response::from_message(r#"{"id":1}"#).is_err());
        assert!(Request::from_message(r#"{"id":"1","op":5}"#).is_err());
        let state = |text| State::from_json(&json::parse(text).unwrap());
        assert!(state(r#"{"tabs":[{"id":1.5}]}"#).is_err());
        assert_eq!(state(r#"{"tabs":null}"#).unwrap(), State::default());
    }
}
