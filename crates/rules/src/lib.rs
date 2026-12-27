//! Loads a rules file, plans the steps that bring the tab strip in line with it, and guards the protected groups.
//! [`build`] and [`Config::check`] only read their arguments.
//!
//! ```
//! use marshal_protocol::{State, Tab, NO_GROUP};
//! use marshal_rules::{build, Config, GroupRule};
//!
//! let docs = GroupRule { name: "Docs".into(), color: "green".into(), masks: vec!["docs.example.com/**".into()] };
//! let rules = Config { groups: vec![docs], ..Default::default() };
//! let tab = |id, index, url: &str| Tab { id, index, window_id: 1, group_id: NO_GROUP, url: url.into(), ..Default::default() };
//! let tabs = vec![tab(1, 0, "https://news.example.com/"), tab(2, 1, "https://docs.example.com/guide")];
//!
//! let plan = build(&State { tabs, ..Default::default() }, &rules);
//! assert_eq!(plan.summary.to_string(), "closed 0, grouped 1, moved 2");
//! ```

mod config;
mod guard;
mod mask;
mod planner;
#[doc(hidden)]
pub mod strip;
mod url;
mod yaml;

pub use config::{Config, GroupRule, Protection, COLORS, DEFAULT_COLOR};
pub use guard::Guard;
pub use mask::Mask;
pub use planner::{build, same_page, sync, Plan, Summary};
pub use url::has_scheme;
