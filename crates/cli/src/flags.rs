//! The flags of a command. One hyphen and two mean the same, and a flag stands before the arguments.

use marshal_protocol::text::quote;

/// A word that asks for the help.
pub const HELP_WORDS: [&str; 3] = ["--help", "-help", "-h"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Switch,
    Text,
}

/// One flag with the values that the command line gave.
#[derive(Clone, Debug)]
pub struct Flag {
    pub name: &'static str,
    kind: Kind,
    usage: String,
    pub default: String,
    given: Vec<String>,
}

impl Flag {
    pub fn is_switch(&self) -> bool {
        self.kind == Kind::Switch
    }

    /// Returns the name of the value, which stands in back quotes in the usage, and the usage without the quotes.
    pub fn value_and_usage(&self) -> (&str, String) {
        let mut parts = self.usage.splitn(3, '`');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(before), Some(name), Some(after)) => (name, format!("{before}{name}{after}")),
            _ => (if self.is_switch() { "" } else { "string" }, self.usage.clone()),
        }
    }
}

/// Why the command line was not taken.
#[derive(Debug, PartialEq, Eq)]
pub enum ParseError {
    Help,
    Usage(String),
}

#[derive(Clone, Debug, Default)]
pub struct Flags {
    command: &'static str,
    defined: Vec<Flag>,
    args: Vec<String>,
}

impl Flags {
    pub fn new(command: &'static str) -> Self {
        Flags { command, ..Default::default() }
    }

    fn define(&mut self, name: &'static str, kind: Kind, default: &str, usage: String) {
        self.defined.push(Flag { name, kind, usage, default: default.into(), given: Vec::new() });
        self.defined.sort_by_key(|flag| flag.name);
    }

    pub fn switch(&mut self, name: &'static str, usage: &str) {
        self.define(name, Kind::Switch, "false", usage.into());
    }

    pub fn text(&mut self, name: &'static str, default: &str, usage: impl Into<String>) {
        self.define(name, Kind::Text, default, usage.into());
    }

    /// The flags in the order of their names.
    pub fn all(&self) -> &[Flag] {
        &self.defined
    }

    pub fn has(&self, name: &str) -> bool {
        self.defined.iter().any(|flag| flag.name == name)
    }

    /// Returns every value that was given for a flag.
    pub fn given(&self, name: &str) -> &[String] {
        self.defined.iter().find(|flag| flag.name == name).map(|flag| flag.given.as_slice()).unwrap_or_default()
    }

    /// Returns the last value of a flag, or its default.
    pub fn get(&self, name: &str) -> &str {
        let flag = self.defined.iter().find(|flag| flag.name == name);
        flag.map(|flag| flag.given.last().unwrap_or(&flag.default).as_str()).unwrap_or_default()
    }

    pub fn is_on(&self, name: &str) -> bool {
        self.get(name) == "true"
    }

    pub fn args(&self) -> &[String] {
        &self.args
    }

    /// Accepts between `least` and `most` arguments after the flags; without `most` there is no limit. A word that asks for
    /// the help counts in every place before `--`, so it is never a title or a URL.
    pub fn parse(&mut self, line: &[String], least: usize, most: Option<usize>) -> Result<(), ParseError> {
        if line.iter().take_while(|word| *word != "--").any(|word| HELP_WORDS.contains(&word.as_str())) {
            return Err(ParseError::Help);
        }
        let mut words = line.iter();
        while let Some(word) = words.as_slice().first() {
            if !word.starts_with('-') || word == "-" {
                break;
            }
            words.next();
            if word == "--" {
                break;
            }
            self.take(word, &mut words)?;
        }
        self.args = words.cloned().collect();
        let (name, count) = (self.command, self.args.len());
        let message = match most {
            Some(0) if count > 0 => format!("{name} takes no arguments, got {}", quote(&self.args[0])),
            _ if count < least => format!("{name} needs more arguments"),
            Some(most) if count > most => format!("{name} got too many arguments"),
            _ => return Ok(()),
        };
        Err(ParseError::Usage(message))
    }

    fn take(&mut self, word: &str, words: &mut std::slice::Iter<'_, String>) -> Result<(), ParseError> {
        let wrong = |message: String| Err(ParseError::Usage(message));
        let body = word.strip_prefix("--").or_else(|| word.strip_prefix('-')).unwrap_or(word);
        if body.is_empty() || body.starts_with(['-', '=']) {
            return wrong(format!("bad flag syntax: {word}"));
        }
        let (name, value) = match body.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (body, None),
        };
        let Some(flag) = self.defined.iter_mut().find(|flag| flag.name == name) else {
            if name == "help" || name == "h" {
                return Err(ParseError::Help);
            }
            return wrong(format!("flag provided but not defined: -{name}"));
        };
        let value = match (flag.kind, value) {
            (Kind::Switch, None) => "true".to_string(),
            (Kind::Switch, Some(value)) => match value.as_str() {
                "1" | "t" | "T" | "true" | "TRUE" | "True" => "true".to_string(),
                "0" | "f" | "F" | "false" | "FALSE" | "False" => "false".to_string(),
                _ => return wrong(format!("invalid boolean value {} for -{name}: parse error", quote(&value))),
            },
            (Kind::Text, Some(value)) => value,
            (Kind::Text, None) => match words.next() {
                Some(value) => value.clone(),
                None => return wrong(format!("flag needs an argument: -{name}")),
            },
        };
        flag.given.push(value);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &[&str]) -> Result<Flags, ParseError> {
        let mut flags = Flags::new("test");
        flags.switch("json", "print JSON");
        flags.text("group", "", "the `title` of a group");
        let line: Vec<String> = line.iter().map(|word| word.to_string()).collect();
        flags.parse(&line, 0, Some(2)).map(|()| flags)
    }

    #[test]
    fn the_forms_of_a_flag() {
        for line in [
            &["--json", "--group", "A", "x"][..],
            &["-json=true", "-group=A", "x"],
            &["--group=B", "--group=A", "--json=1", "x"],
        ] {
            let flags = parse(line).unwrap();
            assert!(flags.is_on("json"), "{line:?}");
            assert_eq!((flags.get("group"), flags.args()), ("A", &["x".to_string()][..]), "{line:?}");
        }
        assert_eq!(parse(&["x", "--json"]).unwrap().args().len(), 2);
        assert_eq!(parse(&["--", "--help"]).unwrap().args(), ["--help"]);
        assert_eq!(parse(&["-", "-1"]).unwrap().args(), ["-", "-1"]);
        assert!(parse(&[]).unwrap().given("group").is_empty());
    }

    #[test]
    fn mistakes_are_named() {
        assert_eq!(parse(&["x", "-h"]).unwrap_err(), ParseError::Help);
        for (line, want) in [
            (&["--nope"][..], "flag provided but not defined: -nope"),
            (&["--group"], "flag needs an argument: -group"),
            (&["--json=maybe"], "invalid boolean value \"maybe\" for -json: parse error"),
            (&["---json"], "bad flag syntax: ---json"),
            (&["1", "2", "3"], "test got too many arguments"),
        ] {
            assert_eq!(parse(line).unwrap_err(), ParseError::Usage(want.into()), "{line:?}");
        }
    }
}
