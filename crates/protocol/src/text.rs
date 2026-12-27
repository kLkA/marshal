//! Text for a terminal. Titles, names and addresses come from web pages, so they are foreign text.

use std::io;

/// Replaces every control character by a readable form such as `\x1b`. A terminal obeys control characters, and a
/// page can write any of them into its title.
pub fn clean(text: &str) -> String {
    clean_except(text, |_| false)
}

/// Does the same and keeps the ends of the lines, for a message of several lines.
pub fn clean_lines(text: &str) -> String {
    clean_except(text, |c| c == '\n')
}

fn clean_except(text: &str, keep: impl Fn(char) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() && !keep(c) {
            out.push_str(&escaped(c));
        } else {
            out.push(c);
        }
    }
    out
}

/// Puts a text into double quotes and replaces everything that cannot be printed.
pub fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            _ if is_printable(c) => out.push(c),
            _ => out.push_str(&escaped(c)),
        }
    }
    out.push('"');
    out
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
    fn a_quoted_text_has_no_open_end() {
        assert_eq!(quote("a\"b\\c"), r#""a\"b\\c""#);
        assert_eq!(quote("\u{1}\u{a0}\u{200b}\u{e000}\u{10ffff}"), r#""\x01\u00a0\u200b\ue000\U0010ffff""#);
        assert_eq!(quote("e\u{301} é 👋 日本"), "\"e\u{301} é 👋 日本\"");
    }
}
