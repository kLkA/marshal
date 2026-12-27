use crate::url;
use marshal_protocol::text::quote;

const ANY_SEGMENTS: &[u8] = b"**";
const BAD_PATTERN: &str = "syntax error in pattern";

/// A checked URL mask: host and path, with `*` for one segment and `**` for any number of segments. A host without a
/// port fits every port. The path is compared decoded: a space fits `%20`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mask(String);

impl Mask {
    /// Checks a mask.
    pub fn parse(text: &str) -> Result<Self, String> {
        clean_mask(text).map(Mask)
    }

    /// Reports whether the host and the path of the URL fit the mask.
    pub fn matches(&self, url: &str) -> bool {
        match_mask(&self.0, url)
    }
}

pub fn match_mask(mask: &str, url: &str) -> bool {
    Page::parse(url).is_some_and(|page| Pattern::new(mask).fits(&page))
}

/// A checked mask, split and decoded once for many pages.
pub struct Pattern {
    has_port: bool,
    segments: Vec<Vec<u8>>,
}

impl Pattern {
    pub fn new(mask: &str) -> Self {
        let mut parts = mask.split('/');
        let host = parts.next().unwrap_or_default();
        let mut segments = vec![host.as_bytes().to_vec()];
        segments.extend(parts.map(decode_mask));
        Pattern { has_port: host.contains(':'), segments }
    }

    pub fn fits(&self, page: &Page) -> bool {
        match_segments(&self.segments, if self.has_port { &page.with_port } else { &page.without_port })
    }
}

/// The host and the decoded segments of the path of a URL, split once for many masks.
pub struct Page {
    with_port: Vec<Vec<u8>>,
    without_port: Vec<Vec<u8>>,
}

impl Page {
    /// An address without a host fits no mask.
    pub fn parse(url: &str) -> Option<Self> {
        let with_port = url_segments(url)?;
        let mut without_port = with_port.clone();
        let end = with_port[0].iter().position(|b| *b == b':').unwrap_or(with_port[0].len());
        without_port[0].truncate(end);
        Some(Page { with_port, without_port })
    }
}

fn url_segments(text: &str) -> Option<Vec<Vec<u8>>> {
    let url = url::parse(text).filter(|url| !url.host.is_empty())?;
    let mut segments = vec![lower(&String::from_utf8_lossy(&url.host)).into_bytes()];
    let path = trim_slashes(&url.path);
    if !path.is_empty() {
        segments.extend(path.split(|b| *b == b'/').map(decode_segment));
    }
    Some(segments)
}

/// Makes small letters, one for one.
fn lower(text: &str) -> String {
    text.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect()
}

fn trim_slashes(mut path: &[u8]) -> &[u8] {
    while let Some(rest) = path.strip_prefix(b"/") {
        path = rest;
    }
    while let Some(rest) = path.strip_suffix(b"/") {
        path = rest;
    }
    path
}

/// Turns `%20` into a space and so on. A decoded slash stays `%2F`, because it does not split the path.
fn decode_segment(segment: &[u8]) -> Vec<u8> {
    let Some(decoded) = url::decode_segment(segment) else {
        return segment.to_vec();
    };
    let mut out = Vec::with_capacity(decoded.len());
    for b in decoded {
        match b {
            b'/' => out.extend(b"%2F"),
            _ => out.push(b),
        }
    }
    out
}

/// Decodes a segment of a mask, so that a path can be copied from the browser. A decoded character that has a meaning
/// in a mask is taken as it is.
fn decode_mask(segment: &str) -> Vec<u8> {
    let bytes = segment.as_bytes();
    let is_code = |at: usize| {
        let digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_hexdigit);
        bytes[at] == b'%' && digit(at + 1) && digit(at + 2)
    };
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if !is_code(at) {
            out.push(bytes[at]);
            at += 1;
            continue;
        }
        for b in decode_segment(&bytes[at..at + 3]) {
            if b"*?[]\\".contains(&b) {
                out.push(b'\\');
            }
            out.push(b);
        }
        at += 3;
    }
    out
}

/// Goes back only to the last `**` when a segment does not fit. An earlier one can take no segment that the last one
/// cannot take.
fn match_segments(pattern: &[Vec<u8>], target: &[Vec<u8>]) -> bool {
    let (mut p, mut t) = (0, 0);
    // The place after the last "**", and the first segment after what it took.
    let mut stars: Option<(usize, usize)> = None;
    while t < target.len() {
        if pattern.get(p).is_some_and(|segment| segment == ANY_SEGMENTS) {
            p += 1;
            stars = Some((p, t));
            continue;
        }
        if pattern.get(p).is_some_and(|segment| match_segment(segment, &target[t]) == Ok(true)) {
            (p, t) = (p + 1, t + 1);
            continue;
        }
        let Some((after, taken)) = stars else {
            return false;
        };
        stars = Some((after, taken + 1));
        (p, t) = (after, taken + 1);
    }
    pattern[p..].iter().all(|segment| segment == ANY_SEGMENTS)
}

pub fn clean_mask(mask: &str) -> Result<String, String> {
    if mask.contains("://") {
        return Err(format!("mask {} must not carry a scheme, remove everything up to \"://\"", quote(mask)));
    }
    let cleaned = mask.trim_matches('/');
    if cleaned.is_empty() {
        return Err("a mask is empty".into());
    }
    let (host, path) = cleaned.split_at(cleaned.find('/').unwrap_or(cleaned.len()));
    let cleaned = lower(host) + path;
    if host.contains("::") {
        return Err(format!("mask {}: an IPv6 address is not supported", quote(mask)));
    }
    for segment in cleaned.split('/') {
        match_segment(segment.as_bytes(), b"").map_err(|error| format!("mask {}: {error}", quote(mask)))?;
    }
    Ok(cleaned)
}

/// Compares one segment with a pattern: `*` is any text, `?` one character, `[a-z]` one of a range, and `\` takes the
/// next character as it is.
fn match_segment(mut pattern: &[u8], mut name: &[u8]) -> Result<bool, &'static str> {
    'pattern: while !pattern.is_empty() {
        let (star, chunk, rest) = next_chunk(pattern);
        pattern = rest;
        if star && chunk.is_empty() {
            return Ok(!name.contains(&b'/'));
        }
        // The last chunk must reach the end of the name.
        let fits = |left: Option<&[u8]>| left.is_some_and(|left| left.is_empty() || !rest.is_empty());
        let left = match_chunk(chunk, name)?;
        if fits(left) {
            name = left.unwrap_or_default();
            continue;
        }
        if star {
            for skipped in 1..=name.len() {
                if name[skipped - 1] == b'/' {
                    break;
                }
                let left = match_chunk(chunk, &name[skipped..])?;
                if fits(left) {
                    name = left.unwrap_or_default();
                    continue 'pattern;
                }
            }
        }
        // The rest must still be a valid pattern.
        while !pattern.is_empty() {
            let (_, chunk, rest) = next_chunk(pattern);
            match_chunk(chunk, b"")?;
            pattern = rest;
        }
        return Ok(false);
    }
    Ok(name.is_empty())
}

/// Returns whether stars stand before the next chunk, the chunk up to the next star, and the rest.
fn next_chunk(pattern: &[u8]) -> (bool, &[u8], &[u8]) {
    let stars = pattern.iter().take_while(|b| **b == b'*').count();
    let pattern = &pattern[stars..];
    let mut in_range = false;
    let mut at = 0;
    while at < pattern.len() {
        match pattern[at] {
            b'\\' => at += 1,
            b'[' => in_range = true,
            b']' => in_range = false,
            b'*' if !in_range => break,
            _ => {}
        }
        at += 1;
    }
    let (chunk, rest) = pattern.split_at(at.min(pattern.len()));
    (stars > 0, chunk, rest)
}

/// Returns what is left of the text after the chunk, or `None` when the chunk does not fit. The chunk is read to its
/// end in any case, because it can be wrong.
fn match_chunk<'a>(mut chunk: &[u8], text: &'a [u8]) -> Result<Option<&'a [u8]>, &'static str> {
    let mut left = Some(text);
    while let Some(&first) = chunk.first() {
        left = left.filter(|text| !text.is_empty());
        chunk = &chunk[1..];
        match first {
            b'[' => {
                let found = left.map(first_char);
                let negated = chunk.first() == Some(&b'^');
                chunk = &chunk[usize::from(negated)..];
                let mut inside = false;
                let mut ranges = 0;
                while ranges == 0 || chunk.first() != Some(&b']') {
                    let low;
                    (low, chunk) = range_end(chunk)?;
                    let mut high = low;
                    if chunk[0] == b'-' {
                        (high, chunk) = range_end(&chunk[1..])?;
                    }
                    inside |= found.is_some_and(|(c, _)| (low..=high).contains(&c));
                    ranges += 1;
                }
                chunk = &chunk[1..];
                left = found.filter(|_| inside != negated).map(|(_, rest)| rest);
            }
            b'?' => left = left.filter(|text| text[0] != b'/').map(|text| first_char(text).1),
            _ => {
                let mut wanted = first;
                if first == b'\\' {
                    wanted = *chunk.first().ok_or(BAD_PATTERN)?;
                    chunk = &chunk[1..];
                }
                left = left.and_then(|text| text.strip_prefix(&[wanted]));
            }
        }
    }
    Ok(left)
}

/// Reads one end of a range. Something must follow it, at least the closing bracket.
fn range_end(chunk: &[u8]) -> Result<(char, &[u8]), &'static str> {
    let chunk = match chunk.first() {
        None | Some(b'-' | b']') => return Err(BAD_PATTERN),
        Some(b'\\') => &chunk[1..],
        Some(_) => chunk,
    };
    if chunk.is_empty() {
        return Err(BAD_PATTERN);
    }
    let (c, rest) = first_char(chunk);
    if rest.is_empty() || c == char::REPLACEMENT_CHARACTER && chunk.len() - rest.len() == 1 {
        return Err(BAD_PATTERN);
    }
    Ok((c, rest))
}

/// Splits off the first character. A byte that is not UTF-8 is a broken character.
fn first_char(text: &[u8]) -> (char, &[u8]) {
    let most = &text[..text.len().min(4)];
    let valid = match std::str::from_utf8(most) {
        Ok(valid) => valid,
        Err(error) => std::str::from_utf8(&most[..error.valid_up_to()]).unwrap_or_default(),
    };
    match valid.chars().next() {
        Some(c) => (c, &text[c.len_utf8()..]),
        None => (char::REPLACEMENT_CHARACTER, &text[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn masks_and_urls() {
        let reference = "docs.example.com/**/api/reference/**";
        for (mask, url, want) in [
            (reference, "https://docs.example.com/v2/en/api/reference/375", true),
            (reference, "https://docs.example.com/v2/en/api/reference/375/diffs?tab=x#discussion_1", true),
            (reference, "https://docs.example.com/v2/en/api/reference", true),
            (reference, "https://docs.example.com/v2/en/guides/1", false),
            (reference, "https://example.org/v2/api/reference/1", false),
            ("*.example.com/browse/*", "https://tracker.example.com/browse/BUG-1", true),
            ("*.example.com/browse/*", "https://tracker.example.com/browse/BUG-1/x", false),
            ("code.example.com/*", "https://code.example.com/a/b", false),
            ("code.example.com/*", "https://Code.Example.com/a/", true),
            ("code.example.com/**", "https://code.example.com", true),
            ("code.example.com/**", "about:blank", false),
            ("code.example.com/**", "", false),
            // A mask without a port fits every port.
            ("localhost/**", "http://localhost:3000/a", true),
            ("localhost/**", "http://localhost/a", true),
            ("localhost:3000/**", "http://localhost:3000/a", true),
            ("localhost:3000/**", "http://localhost:4000/a", false),
            ("localhost:3000/**", "http://localhost/a", false),
            ("localhost:*/**", "http://localhost:4000/a", true),
            ("*.example.com/**", "https://dev.example.com:8443/a", true),
            // The path is compared decoded, and a mask can be written both ways.
            ("example.com/My File/*", "https://example.com/My%20File/1", true),
            ("example.com/My%20File/*", "https://example.com/My%20File/1", true),
            ("example.com/caf\u{e9}", "https://example.com/caf%C3%A9", true),
            ("example.com/caf%c3%a9", "https://example.com/caf%C3%A9", true),
            ("example.com/a", "https://example.com/%61", true),
            ("example.com/*", "https://example.com/a%2Fb", true),
            ("example.com/a%2Fb", "https://example.com/a%2Fb", true),
            ("example.com/a/b", "https://example.com/a%2Fb", false),
            ("example.com/100%", "https://example.com/100%25", true),
            ("example.com/%2A%C3%A9", "https://example.com/x%C3%A9", false),
            ("example.com/%5Bx%5D", "https://example.com/%5Bx%5D", true),
            ("example.com/[a-c]?[^x]", "https://example.com/bzy", true),
            ("example.com/[a-c]?[^x]", "https://example.com/bzx", false),
            ("example.com/a*b*c", "https://example.com/a1b2b3c", true),
        ] {
            assert_eq!(match_mask(mask, url), want, "{mask} {url}");
        }
    }

    #[test]
    fn a_mask_is_cleaned_and_checked() {
        assert_eq!(clean_mask("/code.example.com/**/").unwrap(), "code.example.com/**");
        assert_eq!(clean_mask("Code.Example.com/Group/**").unwrap(), "code.example.com/Group/**");
        let wrong = ["", "/", "https://code.example.com/**", "code.example.com/[a", "[::1]:3000/**", "a/x\\", "a/[]a]"];
        for mask in wrong {
            assert!(clean_mask(mask).is_err(), "{mask}");
        }
    }

    /// The time must not grow with a power of the number of stars.
    #[test]
    fn many_stars_are_fast() {
        let mask = Mask::parse(&format!("example.com/{}end", "**/a/".repeat(12))).unwrap();
        let page = format!("https://example.com/{}", "a/".repeat(40));
        let start = Instant::now();
        assert!(!mask.matches(&page));
        assert!(mask.matches(&(page + "end")));
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    /// The mask of a person and the URL of a page are both foreign text.
    #[test]
    fn no_text_stops_the_program() {
        let parts = [
            "a", "*", "**", "[", "]", "^", "-", "\\", "?", "%", "%2F", "%C3", "é", "/", "//", ":", "@", "#", "::1",
            "\u{0}",
        ];
        let mut seed = 1_u64;
        let mut text = |scheme: &str| {
            let mut out = String::from(scheme);
            for _ in 0..8 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                out.push_str(parts[(seed >> 33) as usize % parts.len()]);
            }
            out
        };
        let all = Mask::parse("**").unwrap();
        for _ in 0..50_000 {
            let (mask, page) = (text(""), text("https://a"));
            if Mask::parse(&mask).is_ok_and(|mask| mask.matches(&page)) {
                assert!(all.matches(&page), "{mask:?} fits {page:?}, and ** does not");
            }
        }
    }
}
