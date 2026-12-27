use crate::mask::{clean_mask, Page, Pattern};
use crate::yaml::{self, Mistakes, Node};
use marshal_protocol::text::{os_error, quote};
use marshal_protocol::Error;
use std::fs;
use std::io;

/// The color of a group whose rule names none.
pub const DEFAULT_COLOR: &str = "grey";
/// The colors that Chrome has for a tab group.
pub const COLORS: [&str; 9] = [DEFAULT_COLOR, "blue", "red", "yellow", "green", "pink", "purple", "cyan", "orange"];

/// How strong the protection of the protected groups is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Protection {
    /// No step touches a protected group.
    #[default]
    Strict,
    /// A sync closes duplicates in a protected group and pushes the group to the right, and every other request goes
    /// through.
    Relaxed,
}

/// The content of a rules file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// Title prefixes of tab groups that belong to a person or to another program.
    pub protected: Vec<String>,
    pub protection: Protection,
    pub groups: Vec<GroupRule>,
}

/// Names a tab group and the masks of the URLs that belong to it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupRule {
    pub name: String,
    pub color: String,
    pub masks: Vec<String>,
}

impl Config {
    /// Reads and checks a rules file. A missing file is [`Error::NoRulesFile`].
    pub fn load(path: &str) -> Result<Self, Error> {
        let content = fs::read(path).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => Error::NoRulesFile(format!(
                "no rules file at {path}: create it or give another path: file does not exist"
            )),
            io::ErrorKind::IsADirectory => Error::Other(os_error("read", path, &error)),
            _ => Error::Other(os_error("open", path, &error)),
        })?;
        Config::parse(&content).map_err(|(line, message)| {
            let line = line.map(|line| format!(":{line}")).unwrap_or_default();
            Error::Other(format!("{path}{line}: {message}"))
        })
    }

    /// The error has the line of the rule when the mistake belongs to one.
    fn parse(content: &[u8]) -> Result<Self, (Option<usize>, String)> {
        let whole = |message: String| (None, message);
        let text = std::str::from_utf8(content).map_err(|_| whole("yaml: the file is not UTF-8".into()))?;
        let node = yaml::parse(text).map_err(|message| whole(format!("yaml: {message}")))?;
        let mut file = File::default();
        let mut mistakes = Mistakes::default();
        if let Some(node) = node {
            node.fields("rules.Config", &mut mistakes, |key, value, mistakes| file.field(key, value, mistakes));
        }
        if !mistakes.0.is_empty() {
            return Err(whole(format!("yaml: unmarshal errors:\n  {}", mistakes.0.join("\n  "))));
        }
        if file.groups.is_empty() && file.protected.is_empty() {
            return Err(whole("no groups are defined".into()));
        }
        let protection = match file.protection.as_str() {
            "" | "strict" => Protection::Strict,
            "relaxed" => Protection::Relaxed,
            other => {
                return Err(whole(format!("unknown protection {}, use strict or relaxed", quote(other))));
            }
        };
        if file.protected.iter().any(String::is_empty) {
            return Err(whole("a protected prefix is empty, it would match every group".into()));
        }
        let mut config = Config { protected: file.protected, protection, groups: Vec::new() };
        for (line, group) in file.groups {
            let group = config.checked(group).map_err(|message| (Some(line), message))?;
            config.groups.push(group);
        }
        Ok(config)
    }

    /// Checks the next rule. The rules before it are in `self`.
    fn checked(&self, mut group: GroupRule) -> Result<GroupRule, String> {
        let name = quote(&group.name);
        if group.name.is_empty() {
            return Err("a group needs a name".into());
        }
        if self.rule_named(&group.name).is_some() {
            return Err(format!("group {name} is defined twice"));
        }
        if group.masks.is_empty() {
            return Err(format!("group {name} has no masks"));
        }
        if group.color.is_empty() {
            group.color = DEFAULT_COLOR.into();
        }
        if !COLORS.contains(&group.color.as_str()) {
            let (color, known) = (quote(&group.color), COLORS.join(", "));
            return Err(format!("group {name}: unknown color {color}, use one of: {known}"));
        }
        for mask in &mut group.masks {
            *mask = clean_mask(mask).map_err(|message| format!("group {name}: {message}"))?;
        }
        if self.is_protected(&group.name) {
            return Err(format!("group {name} has a protected prefix, so no rule can fill it"));
        }
        Ok(group)
    }

    /// Reports whether a group title starts with one of the protected prefixes.
    pub fn is_protected(&self, title: &str) -> bool {
        self.protected.iter().any(|prefix| title.starts_with(prefix.as_str()))
    }

    /// Returns the first rule that matches the URL. A sync puts the tab into the group of this rule.
    pub fn rule(&self, url: &str) -> Option<&GroupRule> {
        self.matching(url).map(|rule| &self.groups[rule])
    }

    pub(crate) fn matching(&self, url: &str) -> Option<usize> {
        self.patterns().matching(url)
    }

    /// Prepares the masks for many URLs.
    pub(crate) fn patterns(&self) -> Patterns {
        let of_group = |group: &GroupRule| group.masks.iter().map(|mask| Pattern::new(mask)).collect();
        Patterns(self.groups.iter().map(of_group).collect())
    }

    /// Returns the position of the rule for the group with this title.
    pub(crate) fn rule_named(&self, title: &str) -> Option<usize> {
        self.groups.iter().position(|group| group.name == title)
    }
}

/// The masks of each rule.
pub(crate) struct Patterns(Vec<Vec<Pattern>>);

impl Patterns {
    /// Returns the position of the first rule that matches the URL.
    pub(crate) fn matching(&self, url: &str) -> Option<usize> {
        let page = Page::parse(url)?;
        self.0.iter().position(|masks| masks.iter().any(|mask| mask.fits(&page)))
    }
}

/// The content of the file before the check. Each group has its line.
#[derive(Default)]
struct File {
    protected: Vec<String>,
    protection: String,
    groups: Vec<(usize, GroupRule)>,
}

impl File {
    fn field(&mut self, key: &str, value: &Node, mistakes: &mut Mistakes) -> bool {
        match key {
            "protected" => self.protected = value.list("[]string", mistakes, Node::text),
            "protection" => self.protection = value.text(mistakes).unwrap_or_default(),
            "groups" => self.groups = value.list("[]rules.GroupRule", mistakes, group_rule),
            _ => return false,
        }
        true
    }
}

fn group_rule(node: &Node, mistakes: &mut Mistakes) -> Option<(usize, GroupRule)> {
    let mut group = GroupRule::default();
    let is_group = node.fields("rules.GroupRule", mistakes, |key, value, mistakes| {
        match key {
            "name" => group.name = value.text(mistakes).unwrap_or_default(),
            "color" => group.color = value.text(mistakes).unwrap_or_default(),
            "match" => group.masks = value.list("[]string", mistakes, Node::text),
            _ => return false,
        }
        true
    });
    is_group.then_some((node.line, group))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r#"groups:
  - name: PR
    color: blue
    match:
      - "code.example.com/*/*/pull/**"
  - name: CI
    match:
      - "/code.example.com/*/*/actions/**/"
      - "ci.example.com/**/jobs/**"
"#;

    fn parse(text: &str) -> Result<Config, String> {
        Config::parse(text.as_bytes()).map_err(|(line, message)| match line {
            Some(line) => format!(":{line}: {message}"),
            None => message,
        })
    }

    #[test]
    fn a_valid_file() {
        let config = parse(VALID).unwrap();
        assert_eq!(config.groups.len(), 2);
        let ci = &config.groups[1];
        assert_eq!((ci.name.as_str(), ci.color.as_str()), ("CI", DEFAULT_COLOR));
        assert_eq!(ci.masks[0], "code.example.com/*/*/actions/**");
        for (url, want) in [
            ("https://code.example.com/a/b/pull/1", Some(0)),
            ("https://code.example.com/a/b/pull/1/checks", Some(0)),
            ("https://code.example.com/a/b/actions/runs/9", Some(1)),
            ("https://ci.example.com/a/b/jobs/9", Some(1)),
            ("https://code.example.com/a/b", None),
        ] {
            assert_eq!(config.matching(url), want, "{url}");
        }
        assert_eq!((config.rule_named("CI"), config.rule_named("")), (Some(1), None));
    }

    #[test]
    fn protection_without_groups() {
        let config = parse("protected: [\"keep:\"]\nprotection: relaxed\n").unwrap();
        assert_eq!(config.protection, Protection::Relaxed);
        assert!(config.is_protected("keep: x"));
    }

    #[test]
    fn an_anchor_and_a_merge() {
        let text = "groups:\n  - &a {name: A, color: red, match: [a.example.com]}\n  - {<<: *a, name: B}\n";
        let config = parse(text).unwrap();
        assert_eq!((config.groups[1].name.as_str(), config.groups[1].color.as_str()), ("B", "red"));
        let mut bomb = String::from("a0: &a0 [x, x]\n");
        for level in 1..30 {
            bomb += &format!("a{level}: &a{level} [*a{0}, *a{0}]\n", level - 1);
        }
        assert!(parse(&bomb).unwrap_err().contains("aliasing"));
    }

    #[test]
    fn mistakes_are_named() {
        let after = |text: &str| format!("{text}{VALID}");
        for (text, want) in [
            (String::new(), "no groups are defined"),
            ("# only a comment\n".into(), "no groups are defined"),
            ("groups: []\n".into(), "no groups are defined"),
            (
                "groups:\n  - name: PR\n    match: [\"example.com/**\"]\n  - name: CI\n    color: rd\n    match: [\"example.com/**\"]\n".into(),
                ":4: group \"CI\": unknown color \"rd\"",
            ),
            ("groups:\n  - match: [\"example.com/**\"]\n".into(), ":2: a group needs a name"),
            ("groups:\n  - name: PR\n".into(), ":2: group \"PR\" has no masks"),
            (
                "groups:\n  - name: PR\n    match: [\"example.com/**\"]\n  - name: PR\n    match: [\"example.org/**\"]\n".into(),
                ":4: group \"PR\" is defined twice",
            ),
            ("groups:\n  - name: PR\n    match: [\"https://example.com/**\"]\n".into(), "must not carry a scheme"),
            (after("protected: [\"\"]\n"), "a protected prefix is empty"),
            (after("protection: soft\n"), "unknown protection \"soft\", use strict or relaxed"),
            (after("protected: [\"P\"]\n"), ":3: group \"PR\" has a protected prefix"),
            ("group:\n  - name: PR\n".into(), "field group not found"),
            (
                "groups:\n  - name: PR\n    colour: red\n    match: [\"example.com/**\"]\n".into(),
                "line 3: field colour not found",
            ),
            ("protected: keep\n".into(), "line 1: cannot unmarshal !!str `keep` into []string"),
            ("groups: {a: [\n".into(), "yaml: line "),
        ] {
            let got = parse(&text).unwrap_err();
            assert!(got.contains(want), "{text}: got {got:?}, want {want:?}");
        }
    }

    #[test]
    fn a_missing_file_has_its_own_error() {
        assert!(matches!(Config::load("/absent/rules.yaml"), Err(Error::NoRulesFile(_))));
    }

    #[test]
    fn the_example_file() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/rules.yaml");
        let config = Config::load(path).unwrap();
        assert!(config.is_protected("keep: reading") && !config.is_protected("reading"));
    }
}
