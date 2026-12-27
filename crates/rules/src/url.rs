//! Splits a URL into the parts that a mask needs. It is strict: an address that it does not understand fits no mask.

use std::net::Ipv6Addr;

/// The host and the path of a URL, both without a change of the encoding of the path.
pub struct Url {
    pub scheme: String,
    /// The host in decoded form, with the port. It can be bytes that are not UTF-8.
    pub host: Vec<u8>,
    /// The path in encoded form.
    pub path: Vec<u8>,
}

/// Reports whether the text is a URL with a scheme, such as `https://example.com`.
pub fn has_scheme(text: &str) -> bool {
    parse(text).is_some_and(|url| !url.scheme.is_empty())
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Path,
    Host,
    Zone,
    Other,
}

pub fn parse(text: &str) -> Option<Url> {
    let (text, fragment) = text.split_once('#').unwrap_or((text, ""));
    decode(fragment.as_bytes(), Place::Other)?;
    if text.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return None;
    }
    let (scheme, rest) = split_scheme(text)?;
    let mut url = Url { scheme: scheme.to_string(), host: Vec::new(), path: Vec::new() };
    let mut rest = rest.split_once('?').map_or(rest, |(before, _)| before);
    if !rest.starts_with('/') {
        if !scheme.is_empty() {
            return Some(url);
        }
        if rest.split('/').next().is_some_and(|first| first.contains(':')) {
            return None;
        }
    }
    let authority = rest.strip_prefix("//").filter(|_| !scheme.is_empty() || !rest.starts_with("///"));
    if let Some(authority) = authority {
        let end = authority.find('/').unwrap_or(authority.len());
        url.host = host_of(scheme, &authority[..end])?;
        rest = &authority[end..];
    }
    let decoded = decode(rest.as_bytes(), Place::Path)?;
    let valid = rest.bytes().all(|b| b == b'%' || b"!'()*[]".contains(&b) || stays(b, Place::Path));
    url.path = if valid { rest.into() } else { encode_path(&decoded) };
    Some(url)
}

/// Returns the scheme, which can be empty, and the rest. A colon at the start is an error.
fn split_scheme(text: &str) -> Option<(&str, &str)> {
    for (at, b) in text.bytes().enumerate() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' => {}
            b'0'..=b'9' | b'+' | b'-' | b'.' if at > 0 => {}
            b':' if at == 0 => return None,
            b':' => return Some((&text[..at], &text[at + 1..])),
            _ => break,
        }
    }
    Some(("", text))
}

fn host_of(scheme: &str, authority: &str) -> Option<Vec<u8>> {
    let Some((user, host)) = authority.rsplit_once('@') else {
        return decode_host(scheme, authority);
    };
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"-._:~!$&'()*+,;=%@".contains(&b);
    if !user.bytes().all(allowed) {
        return None;
    }
    // A code can stand on both sides of the colon only as a whole.
    for part in user.splitn(2, ':') {
        decode(part.as_bytes(), Place::Other)?;
    }
    decode_host(scheme, host)
}

fn decode_host(scheme: &str, host: &str) -> Option<Vec<u8>> {
    match host.rfind('[') {
        Some(0) => {
            let end = host.rfind(']')?;
            let port = &host[end + 1..];
            if !is_port(port) {
                return None;
            }
            let name = &host[1..end];
            let zone = name.find("%25").unwrap_or(name.len());
            let mut inside = decode(&name.as_bytes()[..zone], Place::Host)?;
            let address = std::str::from_utf8(&inside).ok()?;
            address.parse::<Ipv6Addr>().ok()?;
            if zone < name.len() {
                let zone = decode(&name.as_bytes()[zone..], Place::Zone)?;
                if zone.len() < 2 {
                    return None;
                }
                inside.extend(zone);
            }
            Some([b"[", inside.as_slice(), b"]", port.as_bytes()].concat())
        }
        Some(_) => None,
        None => {
            // Only http and https are strict about a second colon.
            let web = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
            let colon = if web { host.find(':') } else { host.rfind(':') };
            if colon.is_some_and(|at| !is_port(&host[at..])) {
                return None;
            }
            decode(host.as_bytes(), Place::Host)
        }
    }
}

fn is_port(text: &str) -> bool {
    text.is_empty() || text.strip_prefix(':').is_some_and(|digits| digits.bytes().all(|b| b.is_ascii_digit()))
}

/// Reports whether a byte stands in this place without a code.
fn stays(b: u8, place: Place) -> bool {
    b.is_ascii_alphanumeric()
        || b"-_.~$&+,/:;=@".contains(&b) && !(place != Place::Path && b"/@".contains(&b))
        || place != Place::Path && b"!'()*[]<>\"".contains(&b)
}

fn hex(b: Option<&u8>) -> Option<u8> {
    char::from(*b?).to_digit(16).map(|digit| digit as u8)
}

/// Decodes every code such as `%20`. A code that is cut off is an error.
pub fn decode_segment(text: &[u8]) -> Option<Vec<u8>> {
    decode(text, Place::Other)
}

fn decode(text: &[u8], place: Place) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while let Some(&b) = text.get(at) {
        if b != b'%' {
            if matches!(place, Place::Host | Place::Zone) && b < 0x80 && !stays(b, place) {
                return None;
            }
            out.push(b);
            at += 1;
            continue;
        }
        let value = hex(text.get(at + 1))? << 4 | hex(text.get(at + 2))?;
        let allowed = match place {
            // In a host only a byte outside ASCII can have a code.
            Place::Host => value >= 0x80 || value == b'%',
            Place::Zone => value == b'%' || value == b' ' || stays(value, Place::Host),
            _ => true,
        };
        if !allowed {
            return None;
        }
        out.push(value);
        at += 3;
    }
    Some(out)
}

fn encode_path(path: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(path.len());
    for &b in path {
        if stays(b, Place::Path) {
            out.push(b);
        } else {
            out.extend(format!("%{b:02X}").bytes());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_url_with_a_scheme() {
        for (text, want) in [
            ("https://example.com/a", true),
            ("about:blank", true),
            ("mailto:ada@example.com", true),
            ("javascript:void(0)", true),
            ("example.com", false),
            ("example.com/a:b", false),
            ("localhost:3000", true),
            ("//example.com", false),
            (":x", false),
            ("https://example.com/%zz", false),
            ("https://example.com/#%zz", false),
            ("https://example.com/\n", false),
            ("https://exa mple.com/", false),
            ("https://a:b:c/", false),
            ("https://example.com:80x/", false),
            ("https://[::1]:80/", true),
            ("https://[1.2.3.4]/", false),
            ("https://a b@example.com/", false),
            ("", false),
        ] {
            assert_eq!(has_scheme(text), want, "{text:?}");
        }
    }

    #[test]
    fn the_path_keeps_its_codes() {
        for (text, host, path) in [
            ("https://ada:x@Example.com:8080/a%2Fb?q#f", "Example.com:8080", "/a%2Fb"),
            ("https://example.com/a b", "example.com", "/a%20b"),
            ("https://example.com", "example.com", ""),
            ("https://example.com/é", "example.com", "/%C3%A9"),
        ] {
            let url = parse(text).unwrap();
            assert_eq!((url.host.as_slice(), url.path.as_slice()), (host.as_bytes(), path.as_bytes()));
        }
    }
}
