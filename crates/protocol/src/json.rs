//! A small JSON reader and writer. The messages have few types, so a tree of values is enough.

use crate::text::is_hidden;
use std::fmt;

/// A JSON value. A number keeps its text, and an object keeps the order of its members.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(String),
    Text(String),
    List(Vec<Value>),
    Object(Vec<(String, Value)>),
    /// Valid JSON that is passed on as it came. Only the white space between the values goes.
    Raw(String),
}

/// Says why a text is not the expected JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError(pub String);

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for JsonError {}

type Result<T> = std::result::Result<T, JsonError>;

fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(JsonError(message.into()))
}

impl From<i64> for Value {
    fn from(number: i64) -> Self {
        Value::Number(number.to_string())
    }
}

impl From<bool> for Value {
    fn from(flag: bool) -> Self {
        Value::Bool(flag)
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Value::Text(text.to_string())
    }
}

impl From<&String> for Value {
    fn from(text: &String) -> Self {
        Value::Text(text.clone())
    }
}

/// Collects the members of an object in the order in which they are written.
#[derive(Default)]
pub struct Members(Vec<(String, Value)>);

impl Members {
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.0.push((key.to_string(), value.into()));
        self
    }

    /// Leaves out an empty text.
    #[must_use]
    pub fn with_text(self, key: &str, text: &str) -> Self {
        if text.is_empty() {
            return self;
        }
        self.with(key, text)
    }

    pub fn done(self) -> Value {
        Value::Object(self.0)
    }
}

/// Makes a list of the items.
pub fn list<T>(items: &[T], one: impl Fn(&T) -> Value) -> Value {
    Value::List(items.iter().map(one).collect())
}

impl Value {
    /// Returns the member of an object. A missing one and `null` are the same.
    pub fn get(&self, key: &str) -> Option<&Value> {
        let Value::Object(members) = self else {
            return None;
        };
        let found = members.iter().rev().find(|(name, _)| name == key);
        found.map(|(_, value)| value).filter(|value| **value != Value::Null)
    }

    /// Fails when the value is neither an object nor `null`.
    pub fn expect_object(&self) -> Result<()> {
        match self {
            Value::Object(_) | Value::Null => Ok(()),
            _ => fail("a JSON object is expected"),
        }
    }

    /// Reads a text member; a missing one is empty.
    pub fn text(&self, key: &str) -> Result<String> {
        match self.get(key) {
            None => Ok(String::new()),
            Some(Value::Text(text)) => Ok(text.clone()),
            Some(_) => fail(format!("the field {key} is not a text")),
        }
    }

    /// Reads a whole number; a missing one is 0.
    pub fn number(&self, key: &str) -> Result<i64> {
        match self.get(key) {
            None => Ok(0),
            Some(value) => match value.as_number() {
                Some(number) => Ok(number),
                None => fail(format!("the field {key} is not a whole number")),
            },
        }
    }

    /// Reads a flag; a missing one is false.
    pub fn flag(&self, key: &str) -> Result<bool> {
        match self.get(key) {
            None => Ok(false),
            Some(Value::Bool(flag)) => Ok(*flag),
            Some(_) => fail(format!("the field {key} is not true or false")),
        }
    }

    /// Reads a list; a missing one is empty.
    pub fn list<T>(&self, key: &str, one: impl Fn(&Value) -> Result<T>) -> Result<Vec<T>> {
        match self.get(key) {
            None => Ok(Vec::new()),
            Some(Value::List(items)) => items.iter().map(one).collect(),
            Some(_) => fail(format!("the field {key} is not a list")),
        }
    }

    pub fn as_number(&self) -> Option<i64> {
        match self {
            Value::Number(text) => text.parse().ok(),
            _ => None,
        }
    }

    /// Writes the form of a message: one line, and `<`, `>` and `&` as codes.
    pub fn to_message(&self) -> String {
        self.written(Form { indent: false, html: true, terminal: false })
    }

    /// Writes the form of a file that people read.
    pub fn to_file(&self) -> String {
        self.written(Form { indent: true, html: true, terminal: false })
    }

    /// Writes the output of a command, with the end of the line. A character that a terminal obeys or
    /// that nobody can see is a code, so the value stays the same.
    pub fn to_output(&self) -> String {
        self.written(Form { indent: true, html: false, terminal: true }) + "\n"
    }

    fn written(&self, form: Form) -> String {
        let mut out = String::new();
        write(&mut out, self, form, 0);
        out
    }
}

#[derive(Clone, Copy)]
struct Form {
    indent: bool,
    html: bool,
    terminal: bool,
}

fn write(out: &mut String, value: &Value, form: Form, depth: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(text) => out.push_str(text),
        Value::Text(text) => write_text(out, text, form),
        Value::Raw(text) => compact(out, text, form),
        Value::List(items) => {
            write_items(out, ('[', ']'), items, form, depth, |out, item| write(out, item, form, depth + 1));
        }
        Value::Object(members) => {
            write_items(out, ('{', '}'), members, form, depth, |out, (key, value)| {
                write_text(out, key, form);
                out.push_str(if form.indent { ": " } else { ":" });
                write(out, value, form, depth + 1);
            });
        }
    }
}

fn write_items<T>(
    out: &mut String,
    ends: (char, char),
    items: &[T],
    form: Form,
    depth: usize,
    one: impl Fn(&mut String, &T),
) {
    out.push(ends.0);
    for (position, item) in items.iter().enumerate() {
        if position > 0 {
            out.push(',');
        }
        new_line(out, form, depth + 1);
        one(out, item);
    }
    if !items.is_empty() {
        new_line(out, form, depth);
    }
    out.push(ends.1);
}

fn new_line(out: &mut String, form: Form, depth: usize) {
    if form.indent {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    }
}

fn write_text(out: &mut String, text: &str, form: Form) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => push(out, c, form),
        }
    }
    out.push('"');
}

fn push(out: &mut String, c: char, form: Form) {
    let as_code = match c {
        '\0'..='\x1f' | '\u{2028}' | '\u{2029}' => true,
        '<' | '>' | '&' => form.html,
        // JSON allows these characters. A terminal obeys some of them, and nobody can see the others.
        '\x7f' => form.terminal,
        _ => form.terminal && is_hidden(c),
    };
    if as_code {
        for unit in c.encode_utf16(&mut [0; 2]) {
            out.push_str(&format!("\\u{unit:04x}"));
        }
    } else {
        out.push(c);
    }
}

/// Copies valid JSON without the white space between the values.
fn compact(out: &mut String, text: &str, form: Form) {
    let (mut inside, mut escaped) = (false, false);
    for c in text.chars() {
        if !inside && matches!(c, ' ' | '\t' | '\n' | '\r') {
            continue;
        }
        if escaped {
            escaped = false;
        } else if c == '"' {
            inside = !inside;
        } else if c == '\\' {
            escaped = true;
        }
        push(out, c, form);
    }
}

/// Reads a whole text as one value.
pub fn parse(text: &str) -> Result<Value> {
    let mut reader = Reader { text, at: 0, depth: 0 };
    let value = reader.value()?;
    reader.end()?;
    Ok(value)
}

/// Reads an object and returns each member as its JSON text.
pub fn parse_members(text: &str) -> Result<Vec<(String, &str)>> {
    let mut reader = Reader { text, at: 0, depth: 0 };
    let mut found = Vec::new();
    reader.space();
    if reader.peek() != Some(b'{') {
        reader.value()?;
        return fail("a JSON object is expected");
    }
    reader.members(|reader, key| {
        reader.space();
        let start = reader.at;
        reader.value()?;
        found.push((key, &reader.text[start..reader.at]));
        Ok(())
    })?;
    reader.end()?;
    Ok(found)
}

/// More levels than any message has. Without a limit a hostile text could use up the stack.
const MAX_DEPTH: usize = 200;

struct Reader<'a> {
    text: &'a str,
    at: usize,
    depth: usize,
}

impl<'a> Reader<'a> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    /// Goes over the byte when it comes next.
    fn skip(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        if found {
            self.at += 1;
        }
        found
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn wrong<T>(&self) -> Result<T> {
        match self.text[self.at..].chars().next() {
            Some(c) => fail(format!("invalid character {} in JSON", crate::text::quote(&c.to_string()))),
            None => fail("unexpected end of JSON input"),
        }
    }

    fn end(&mut self) -> Result<()> {
        self.space();
        if self.at == self.text.len() {
            return Ok(());
        }
        self.wrong()
    }

    fn take(&mut self, byte: u8) -> Result<()> {
        self.space();
        if self.skip(byte) {
            return Ok(());
        }
        self.wrong()
    }

    fn value(&mut self) -> Result<Value> {
        self.space();
        match self.peek() {
            Some(b'{') => {
                let mut members = Vec::new();
                self.members(|reader, key| {
                    members.push((key, reader.value()?));
                    Ok(())
                })?;
                Ok(Value::Object(members))
            }
            Some(b'[') => {
                let mut items = Vec::new();
                self.between((b'[', b']'), |reader| {
                    items.push(reader.value()?);
                    Ok(())
                })?;
                Ok(Value::List(items))
            }
            Some(b'"') => Ok(Value::Text(self.string()?)),
            Some(b't') => self.word("true", Value::Bool(true)),
            Some(b'f') => self.word("false", Value::Bool(false)),
            Some(b'n') => self.word("null", Value::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => self.wrong(),
        }
    }

    fn members(&mut self, mut one: impl FnMut(&mut Reader<'a>, String) -> Result<()>) -> Result<()> {
        self.between((b'{', b'}'), |reader| {
            reader.space();
            if reader.peek() != Some(b'"') {
                return reader.wrong();
            }
            let key = reader.string()?;
            reader.take(b':')?;
            one(reader, key)
        })
    }

    /// Reads items with commas between them.
    fn between(&mut self, ends: (u8, u8), mut one: impl FnMut(&mut Reader<'a>) -> Result<()>) -> Result<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return fail("the JSON has too many levels");
        }
        self.take(ends.0)?;
        self.space();
        if self.peek() != Some(ends.1) {
            loop {
                one(self)?;
                self.space();
                if !self.skip(b',') {
                    break;
                }
            }
        }
        self.depth -= 1;
        self.take(ends.1)
    }

    fn word(&mut self, word: &str, value: Value) -> Result<Value> {
        for byte in word.bytes() {
            if !self.skip(byte) {
                return self.wrong();
            }
        }
        Ok(value)
    }

    fn digits(&mut self) -> Result<()> {
        if !matches!(self.peek(), Some(b'0'..=b'9')) {
            return self.wrong();
        }
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        Ok(())
    }

    fn number(&mut self) -> Result<Value> {
        let start = self.at;
        self.skip(b'-');
        if !self.skip(b'0') {
            self.digits()?;
        }
        if self.skip(b'.') {
            self.digits()?;
        }
        if self.skip(b'e') || self.skip(b'E') {
            let _sign = self.skip(b'+') || self.skip(b'-');
            self.digits()?;
        }
        Ok(Value::Number(self.text[start..self.at].to_string()))
    }

    fn string(&mut self) -> Result<String> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let rest = &self.text[self.at..];
            let special = rest.bytes().position(|b| b == b'"' || b == b'\\' || b < 0x20);
            let plain = special.unwrap_or(rest.len());
            out.push_str(&rest[..plain]);
            self.at += plain;
            if self.skip(b'"') {
                return Ok(out);
            }
            if !self.skip(b'\\') {
                return self.wrong();
            }
            out.push(self.escape()?);
        }
    }

    fn escape(&mut self) -> Result<char> {
        let c = match self.peek() {
            Some(c @ (b'"' | b'\\' | b'/')) => char::from(c),
            Some(b'b') => '\x08',
            Some(b'f') => '\x0c',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            Some(b'u') => {
                self.at += 1;
                return self.code();
            }
            _ => return self.wrong(),
        };
        self.at += 1;
        Ok(c)
    }

    /// Reads the code after `\u`. Half of a pair becomes the character for a broken text.
    fn code(&mut self) -> Result<char> {
        let first = self.four_digits()?;
        if (0xd800..0xdc00).contains(&first) && self.text[self.at..].starts_with("\\u") {
            let back = self.at;
            self.at += 2;
            let second = self.four_digits()?;
            if (0xdc00..0xe000).contains(&second) {
                let joined = 0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00);
                return Ok(char::from_u32(joined).unwrap_or(char::REPLACEMENT_CHARACTER));
            }
            self.at = back;
        }
        Ok(char::from_u32(first).unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    fn four_digits(&mut self) -> Result<u32> {
        let mut code = 0;
        for _ in 0..4 {
            let Some(digit) = self.peek().and_then(|byte| char::from(byte).to_digit(16)) else {
                return self.wrong();
            };
            code = code * 16 + digit;
            self.at += 1;
        }
        Ok(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_come_back() {
        let text = r#"{"a":[1,-2.5e3,true,null,"x\u00e9\ud83d\udc4b\n"],"b":{},"c":[]}"#;
        let value = parse(text).unwrap();
        let want = "{\"a\":[1,-2.5e3,true,null,\"xé👋\\n\"],\"b\":{},\"c\":[]}";
        assert_eq!(value.to_message(), want);
        assert_eq!(parse(&value.to_message()).unwrap(), value);
        assert_eq!(parse(&value.to_output()).unwrap(), value);
    }

    #[test]
    fn wrong_texts_are_refused() {
        for text in [
            "",
            "{",
            "[1,]",
            "{\"a\"}",
            "{\"a\":1,}",
            "01",
            "1.",
            "nul",
            "\"\u{1}\"",
            "\"\\x\"",
            "1 2",
            "\"a",
            "-",
            "\"\\u12g4\"",
            "é",
        ] {
            assert!(parse(text).is_err(), "{text:?}");
        }
        assert!(parse(&"[".repeat(100_000)).is_err());
        assert!(parse_members("[]").is_err());
    }

    #[test]
    fn half_of_a_pair_is_a_broken_character() {
        assert_eq!(parse(r#""\ud800x""#).unwrap(), Value::Text("\u{fffd}x".into()));
        assert_eq!(parse(r#""\ud800\u0041""#).unwrap(), Value::Text("\u{fffd}A".into()));
    }

    #[test]
    fn a_member_is_passed_on_as_it_came() {
        let text = "{ \"id\": \"1\", \"args\" : { \"a\" : [ 1.0, \"b \\\" \\u00e9 <\" ] } }";
        let args = Value::Raw(parse_members(text).unwrap()[1].1.to_string());
        assert_eq!(args.to_message(), "{\"a\":[1.0,\"b \\\" \\u00e9 \\u003c\"]}");
    }

    #[test]
    fn the_output_has_no_control_characters() {
        let output = Value::from("a\x1b]0;x\x07\u{9b}2J\x7f\u{2028}<b>").to_output();
        assert_eq!(output, "\"a\\u001b]0;x\\u0007\\u009b2J\\u007f\\u2028<b>\"\n");
    }

    #[test]
    fn the_output_shows_invisible_characters_as_codes() {
        let value = Value::from("a\u{202e}b\u{2067}\u{200b}👩\u{200d}💻\u{e0041}");
        let output = value.to_output();
        assert_eq!(output, "\"a\\u202eb\\u2067\\u200b👩\\u200d💻\\udb40\\udc41\"\n");
        assert_eq!(parse(&output).unwrap(), value);
    }
}
