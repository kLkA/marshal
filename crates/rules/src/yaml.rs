//! Reads the YAML of a rules file into nodes that know their line, and reads the nodes as texts, lists and fields.

use marshal_protocol::text::quote;
use std::collections::HashMap;
use yaml_rust2::parser::{Event, Parser, Tag};
use yaml_rust2::scanner::{Marker, TScalarStyle};

/// An alias copies its anchor, so a small file could make a tree that fills the memory.
const MAX_NODES: usize = 100_000;

#[derive(Clone, Debug)]
pub struct Node {
    pub line: usize,
    tag: Option<String>,
    content: Content,
}

#[derive(Clone, Debug)]
enum Content {
    /// The flag says that the text has no quotes, so it can be a number and so on.
    Scalar(String, bool),
    List(Vec<Node>),
    Map(Vec<(Node, Node)>),
}

/// Reads the first document. An empty one is `None`.
pub fn parse(text: &str) -> Result<Option<Node>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.chars().any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\u{85}')) {
        return Err("control characters are not allowed".into());
    }
    let mut reader = Reader { parser: Parser::new_from_str(text), anchors: HashMap::new(), nodes: 0 };
    loop {
        match reader.next()? {
            (Event::StreamEnd, _) => return Ok(None),
            (Event::Nothing | Event::StreamStart | Event::DocumentStart, _) => {}
            (event, mark) => return reader.node(event, mark).map(Some),
        }
    }
}

struct Reader<'a> {
    parser: Parser<std::str::Chars<'a>>,
    anchors: HashMap<usize, Node>,
    nodes: usize,
}

impl Reader<'_> {
    fn next(&mut self) -> Result<(Event, Marker), String> {
        self.parser.next_token().map_err(|error| format!("line {}: {}", error.marker().line(), error.info()))
    }

    fn node(&mut self, event: Event, mark: Marker) -> Result<Node, String> {
        self.nodes += 1;
        let mut line = mark.line();
        let (content, anchor, tag) = match event {
            Event::Scalar(text, style, anchor, tag) => {
                (Content::Scalar(text, style == TScalarStyle::Plain), anchor, tag)
            }
            Event::SequenceStart(anchor, tag) => {
                let mut items = Vec::new();
                loop {
                    match self.next()? {
                        (Event::SequenceEnd, _) => break,
                        (event, mark) => items.push(self.node(event, mark)?),
                    }
                }
                (Content::List(items), anchor, tag)
            }
            Event::MappingStart(anchor, tag) => {
                let mut pairs: Vec<(Node, Node)> = Vec::new();
                loop {
                    let key = match self.next()? {
                        (Event::MappingEnd, _) => break,
                        (event, mark) => self.node(event, mark)?,
                    };
                    let (event, mark) = self.next()?;
                    pairs.push((key, self.node(event, mark)?));
                }
                if let Some((first, _)) = pairs.first() {
                    line = line.min(first.line);
                }
                (Content::Map(pairs), anchor, tag)
            }
            Event::Alias(anchor) => {
                let found = self.anchors.get(&anchor).cloned();
                let found = found.ok_or_else(|| format!("line {line}: an anchor contains itself"))?;
                self.nodes += found.size();
                if self.nodes > MAX_NODES {
                    return Err("document contains excessive aliasing".into());
                }
                return Ok(found);
            }
            _ => return Err(format!("line {line}: a value is expected")),
        };
        let node = Node { line, tag: tag.map(|tag| short_tag(&tag)), content };
        if anchor > 0 {
            self.anchors.insert(anchor, node.clone());
        }
        Ok(node)
    }
}

fn short_tag(tag: &Tag) -> String {
    match tag.handle.as_str() {
        "tag:yaml.org,2002:" => format!("!!{}", tag.suffix),
        handle => format!("{handle}{}", tag.suffix),
    }
}

/// The type of a text without quotes and without a tag.
fn plain_tag(text: &str) -> &'static str {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return "!!null",
        "true" | "True" | "TRUE" | "false" | "False" | "FALSE" => return "!!bool",
        ".nan" | ".NaN" | ".NAN" => return "!!float",
        "<<" => return "!!merge",
        _ => {}
    }
    let digits = text.trim_start_matches(['+', '-']).replace('_', "");
    if matches!(digits.as_str(), ".inf" | ".Inf" | ".INF") {
        return "!!float";
    }
    let based = [("0x", 16), ("0o", 8), ("0b", 2)]
        .iter()
        .any(|(prefix, base)| digits.strip_prefix(prefix).is_some_and(|rest| u64::from_str_radix(rest, *base).is_ok()));
    if based || digits.parse::<u64>().is_ok() {
        return "!!int";
    }
    if digits.starts_with(|c: char| c.is_ascii_digit() || c == '.') && digits.parse::<f64>().is_ok() {
        return "!!float";
    }
    let date: Vec<&str> = text.get(..10).unwrap_or_default().split('-').collect();
    let is_date = matches!(date[..], [year, month, day]
        if year.len() == 4 && month.len() == 2 && [year, month, day].iter().all(|part| part.parse::<u16>().is_ok()));
    if is_date {
        "!!timestamp"
    } else {
        "!!str"
    }
}

/// Collects the mistakes, so that one message names all of them.
#[derive(Default)]
pub struct Mistakes(pub Vec<String>);

impl Mistakes {
    fn wrong_type(&mut self, node: &Node, wanted: &str) {
        let value = match &node.content {
            Content::Scalar(text, _) if text.len() > 10 => {
                format!(" `{}...`", String::from_utf8_lossy(&text.as_bytes()[..7]))
            }
            Content::Scalar(text, _) => format!(" `{text}`"),
            _ => String::new(),
        };
        self.0.push(format!("line {}: cannot unmarshal {}{value} into {wanted}", node.line, node.tag()));
    }
}

impl Node {
    fn size(&self) -> usize {
        match &self.content {
            Content::Scalar(..) => 1,
            Content::List(items) => 1 + items.iter().map(Node::size).sum::<usize>(),
            Content::Map(pairs) => 1 + pairs.iter().map(|(key, value)| key.size() + value.size()).sum::<usize>(),
        }
    }

    fn tag(&self) -> &str {
        match (&self.tag, &self.content) {
            (Some(tag), _) => tag,
            (None, Content::Scalar(text, true)) => plain_tag(text),
            (None, Content::Scalar(_, false)) => "!!str",
            (None, Content::List(_)) => "!!seq",
            (None, Content::Map(_)) => "!!map",
        }
    }

    fn is_null(&self) -> bool {
        self.tag() == "!!null"
    }

    /// Reads a text. A number is a text too.
    pub fn text(&self, mistakes: &mut Mistakes) -> Option<String> {
        if self.is_null() {
            return None;
        }
        if let Content::Scalar(text, _) = &self.content {
            return Some(text.clone());
        }
        mistakes.wrong_type(self, "string");
        None
    }

    /// Reads a list and leaves out what `one` does not take.
    pub fn list<T>(
        &self,
        wanted: &str,
        mistakes: &mut Mistakes,
        one: impl Fn(&Node, &mut Mistakes) -> Option<T>,
    ) -> Vec<T> {
        if self.is_null() {
            return Vec::new();
        }
        if let Content::List(items) = &self.content {
            return items.iter().filter_map(|item| one(item, mistakes)).collect();
        }
        mistakes.wrong_type(self, wanted);
        Vec::new()
    }

    /// Calls `field` with each key and value. It returns false for a key that it does not know, and with `strict` such a
    /// key is a mistake. The result is false when the node is no mapping.
    pub fn fields(
        &self,
        wanted: &str,
        strict: bool,
        mistakes: &mut Mistakes,
        mut field: impl FnMut(&str, &Node, &mut Mistakes) -> bool,
    ) -> bool {
        if self.is_null() {
            return false;
        }
        let Content::Map(pairs) = &self.content else {
            mistakes.wrong_type(self, wanted);
            return false;
        };
        let before = mistakes.0.len();
        for (at, (first, _)) in pairs.iter().enumerate() {
            for (second, _) in &pairs[at + 1..] {
                if let (Content::Scalar(a, _), Content::Scalar(b, _)) = (&first.content, &second.content) {
                    if a == b {
                        let (line, earlier) = (second.line, first.line);
                        let message =
                            format!("line {line}: mapping key {} already defined at line {earlier}", quote(b));
                        mistakes.0.push(message);
                    }
                }
            }
        }
        if mistakes.0.len() > before {
            return false;
        }
        let mut seen = Vec::new();
        for (key, value) in self.merged_pairs() {
            let Some(name) = key.text(mistakes) else { continue };
            if seen.contains(&name) {
                continue;
            }
            if !field(&name, value, mistakes) && strict {
                mistakes.0.push(format!("line {}: field {name} not found in type {wanted}", key.line));
            }
            seen.push(name);
        }
        true
    }

    /// The pairs of a mapping, and after them the ones that `<<` brings in.
    fn merged_pairs(&self) -> Vec<(&Node, &Node)> {
        let Content::Map(pairs) = &self.content else {
            return Vec::new();
        };
        let (merges, own): (Vec<_>, Vec<_>) =
            pairs.iter().map(|(key, value)| (key, value)).partition(|(key, _)| key.tag() == "!!merge");
        let mut all = own;
        for (_, value) in merges {
            match &value.content {
                Content::List(items) => all.extend(items.iter().flat_map(Node::merged_pairs)),
                _ => all.extend(value.merged_pairs()),
            }
        }
        all
    }
}
