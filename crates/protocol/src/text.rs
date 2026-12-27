//! Text for a terminal. Titles, names and addresses come from web pages, so they are foreign text.

use crate::tables;
use std::io;

/// Replaces every control character and every invisible one by a readable form such as `\x1b` or `\u202e`. A terminal
/// obeys control characters, and with invisible ones a page can make its line look like the line of another tab.
///
/// The joiner and the picture sign of an emoji stay only inside an emoji.
pub fn clean(text: &str) -> String {
    clean_except(text, |_| false)
}

/// Does the same and keeps the ends of the lines, for a message of several lines.
pub fn clean_lines(text: &str) -> String {
    clean_except(text, |c| c == '\n')
}

fn clean_except(text: &str, keep: impl Fn(char) -> bool) -> String {
    replace(text, |c, hidden| ((hidden || c.is_control()) && !keep(c)).then(|| escaped(c)))
}

/// Puts a text into double quotes and replaces everything that cannot be printed.
pub fn quote(text: &str) -> String {
    let inside = replace(text, |c, hidden| match c {
        '"' | '\\' => Some(format!("\\{c}")),
        _ if hidden || !is_hidden(c) && !is_printable(c) => Some(escaped(c)),
        _ => None,
    });
    format!("\"{inside}\"")
}

/// Asks for the new form of each character. The flag says whether nobody can see it; a part of an emoji can be seen.
fn replace(text: &str, new_form: impl Fn(char, bool) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = '\0';
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let hidden = is_hidden(c) && !is_in_emoji(last, c, chars.peek().copied());
        if let Some(form) = new_form(c, hidden) {
            out.push_str(&form);
            last = '\0';
        } else {
            out.push(c);
            last = c;
        }
    }
    out
}

/// Reports whether a character from U+0080 on has no width, changes the direction of the text or is a control.
pub(crate) fn is_hidden(c: char) -> bool {
    is_in(tables::HIDDEN, c)
}

fn is_in(table: &[(u32, u32)], c: char) -> bool {
    let code = u32::from(c);
    let next = table.partition_point(|(_, end)| *end < code);
    table.get(next).is_some_and(|(start, _)| *start <= code)
}

const JOINER: char = '\u{200d}';
const PICTURE: char = '\u{fe0f}';
const KEYCAP: char = '\u{20e3}';

fn is_in_emoji(last: char, c: char, next: Option<char>) -> bool {
    match c {
        PICTURE => is_picture(last) || matches!(last, '0'..='9' | '#' | '*') && next == Some(KEYCAP),
        JOINER => (is_picture(last) || last == PICTURE) && next.is_some_and(is_picture),
        _ => false,
    }
}

/// The few characters are emojis that Unicode does not count as symbols of this kind.
fn is_picture(c: char) -> bool {
    matches!(c, '©' | '®' | '™' | '‼' | '⁉' | 'ℹ' | '↔' | '⤴' | '⤵' | '〰' | '〽' | '\u{25fb}'..='\u{25fe}')
        || is_in(tables::SYMBOL, c)
}

/// The standard library knows which characters can be printed, and tells it only by the way it escapes a text.
fn is_printable(c: char) -> bool {
    let pair: String = ['a', c].iter().collect();
    matches!(c, ' '..='~') || pair.escape_debug().nth(1) == Some(c)
}

fn escaped(c: char) -> String {
    let code = u32::from(c);
    match c {
        '\x07' => "\\a".into(),
        '\x08' => "\\b".into(),
        '\x0c' => "\\f".into(),
        '\n' => "\\n".into(),
        '\r' => "\\r".into(),
        '\t' => "\\t".into(),
        '\x0b' => "\\v".into(),
        '\0'..='\x7f' => format!("\\x{code:02x}"),
        '\u{80}'..='\u{ffff}' => format!("\\u{code:04x}"),
        _ => format!("\\U{code:08x}"),
    }
}

/// Says what the system answered, such as "open /a/b: permission denied".
pub fn os_error(action: &str, path: &str, error: &io::Error) -> String {
    format!("{action} {path}: {}", reason(error))
}

/// The text of a system error without its number.
pub fn reason(error: &io::Error) -> String {
    let text = error.to_string();
    let mut chars = text.split(" (os error ").next().unwrap_or_default().chars();
    let first = chars.next().map(|c| c.to_lowercase().to_string()).unwrap_or_default();
    first + chars.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_characters_become_readable() {
        assert_eq!(clean("a\x1b[2Jb\tc\u{9b}d\x7f"), "a\\x1b[2Jb\\tc\\u009bd\\x7f");
        assert_eq!(clean("Zoë \u{301} 日本 👋"), "Zoë \u{301} 日本 👋");
        assert_eq!(clean_lines("a\nb\rc"), "a\nb\\rc");
    }

    #[test]
    fn invisible_characters_become_readable() {
        for (text, want) in [
            ("a\u{202e}b", "a\\u202eb"),
            ("a\u{2067}b\u{2069}", "a\\u2067b\\u2069"),
            ("\u{200e}\u{200f}\u{61c}\u{feff}\u{ad}", "\\u200e\\u200f\\u061c\\ufeff\\u00ad"),
            ("example\u{200b}.com", "example\\u200b.com"),
            ("a\u{200d}b", "a\\u200db"),
            ("👍\u{200d}a", "👍\\u200da"),
            ("example.\u{fe0f}com/1\u{fe0f}", "example.\\ufe0fcom/1\\ufe0f"),
            ("👍\u{fe0f}\u{fe0f}", "👍\u{fe0f}\\ufe0f"),
            ("\u{2028}\u{3164}\u{e0041}", "\\u2028\\u3164\\U000e0041"),
        ] {
            assert_eq!(clean(text), want, "{text:?}");
            assert_eq!(clean_lines(text), want, "{text:?}");
            assert_eq!(quote(text), format!("\"{want}\""), "{text:?}");
        }
    }

    #[test]
    fn an_emoji_stays() {
        let joined =
            "👩\u{200d}💻 👩🏽\u{200d}💻 🏳\u{fe0f}\u{200d}🌈 🙂\u{200d}↔\u{fe0f} ❤\u{fe0f} 1\u{fe0f}\u{20e3} ©\u{fe0f}";
        assert_eq!(clean(joined), joined);
        assert_eq!(quote(joined), format!("\"{joined}\""));
    }

    #[test]
    fn a_quoted_text_has_no_open_end() {
        assert_eq!(quote("a\"b\\c"), r#""a\"b\\c""#);
        assert_eq!(quote("\u{1}\u{a0}\u{200b}\u{e000}\u{10ffff}"), r#""\x01\u00a0\u200b\ue000\U0010ffff""#);
        assert_eq!(quote("e\u{301} é 👋 日本"), "\"e\u{301} é 👋 日本\"");
    }
}
