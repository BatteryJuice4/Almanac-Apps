//! Addresses: what the user typed made into one, links resolved against the page they
//! are on (RFC 3986, section 5), and Gemini queries encoded.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// The scheme of `u` in lower case ("https"), if it has one.
pub fn scheme(u: &str) -> Option<String> {
    let p = u.find(':')?;
    let s = &u[..p];
    let mut c = s.chars();
    if !c.next()?.is_ascii_alphabetic() || !c.all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)) {
        return None;
    }
    Some(s.to_ascii_lowercase())
}

/// What was typed in the address field, as an address; None if it can't be one.
pub fn from_typed(t: &str) -> Option<String> {
    let t = t.trim();
    if t.is_empty() || t.contains(char::is_whitespace) {
        return None;
    }
    if t.contains("://") || t.starts_with("about:") {
        return Some(t.to_string());
    }
    if !t.contains('.') {
        return None;
    }
    Some(format!("https://{}", t))
}

/// The parts of an absolute address: scheme, authority (with "//"), path, query (with
/// '?'); the fragment dropped.
struct Parts<'a> {
    scheme: &'a str,
    auth: Option<&'a str>,
    path: &'a str,
    query: Option<&'a str>,
}

fn split(u: &str) -> Parts<'_> {
    let u = u.split('#').next().unwrap_or("");
    let (scheme, rest) = match scheme(u) {
        Some(s) => (&u[..s.len()], &u[s.len() + 1..]),
        None => ("", u),
    };
    let (auth, rest) = match rest.strip_prefix("//") {
        Some(r) => {
            let end = r.find(['/', '?']).unwrap_or(r.len());
            (Some(&r[..end]), &r[end..])
        }
        None => (None, rest),
    };
    let (path, query) = match rest.find('?') {
        Some(q) => (&rest[..q], Some(&rest[q..])),
        None => (rest, None),
    };
    Parts { scheme, auth, path, query }
}

fn remove_dots(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let segs: Vec<&str> = path.split('/').collect();
    for (i, s) in segs.iter().enumerate() {
        let last = i + 1 == segs.len();
        match *s {
            "." => {
                if last {
                    out.push("");
                }
            }
            ".." => {
                if out.len() > 1 {
                    out.pop();
                }
                if last {
                    out.push("");
                }
            }
            s => out.push(s),
        }
    }
    let r = out.join("/");
    if path.starts_with('/') && !r.starts_with('/') {
        format!("/{}", r)
    } else {
        r
    }
}

/// `link` against the address `base`, as an absolute address (fragment dropped).
pub fn resolve(base: &str, link: &str) -> String {
    let link = link.trim();
    let b = split(base);
    let r = split(link);
    let (auth, path, query);
    let scheme = if !r.scheme.is_empty() {
        auth = r.auth;
        path = remove_dots(r.path);
        query = r.query;
        r.scheme
    } else {
        if r.auth.is_some() {
            auth = r.auth;
            path = remove_dots(r.path);
            query = r.query;
        } else if r.path.is_empty() {
            auth = b.auth;
            path = b.path.to_string();
            query = r.query.or(b.query);
        } else {
            auth = b.auth;
            let merged = if r.path.starts_with('/') {
                r.path.to_string()
            } else if b.auth.is_some() && b.path.is_empty() {
                format!("/{}", r.path)
            } else {
                let dir = b.path.rfind('/').map_or("", |p| &b.path[..=p]);
                format!("{}{}", dir, r.path)
            };
            path = remove_dots(&merged);
            query = r.query;
        }
        b.scheme
    };
    let mut out = String::new();
    out.push_str(scheme);
    out.push(':');
    if let Some(a) = auth {
        out.push_str("//");
        out.push_str(a);
        if path.is_empty() && matches!(scheme, "http" | "https" | "gemini") {
            out.push('/');
        }
    }
    out.push_str(&path);
    if let Some(q) = query {
        out.push_str(q);
    }
    out
}

/// The host and port of an address (port from the scheme when not given).
pub fn host_port(u: &str) -> Option<(String, u16)> {
    let p = split(u);
    let a = p.auth?;
    let a = a.rsplit('@').next().unwrap_or(a);
    let default = match p.scheme {
        "gemini" => 1965,
        "http" => 80,
        _ => 443,
    };
    let (h, port) = match a.rsplit_once(':') {
        Some((h, n)) if !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()) => (h, n.parse().ok()?),
        _ => (a, default),
    };
    if h.is_empty() {
        return None;
    }
    Some((h.to_ascii_lowercase(), port))
}

/// `u` without its query, then `?` and `q` percent-encoded (Gemini's input).
pub fn with_query(u: &str, q: &str) -> String {
    let base = u.split(['?', '#']).next().unwrap_or(u);
    let mut out = String::from(base);
    out.push('?');
    for b in q.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// A short form for titles: the host and path, no scheme.
pub fn short(u: &str) -> &str {
    u.split_once("://").map_or(u, |p| p.1).trim_end_matches('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolving() {
        // RFC 3986 section 5.4's examples
        let b = "http://a/b/c/d;p?q";
        for (r, want) in [
            ("g", "http://a/b/c/g"),
            ("./g", "http://a/b/c/g"),
            ("g/", "http://a/b/c/g/"),
            ("/g", "http://a/g"),
            ("//g", "http://g/"),
            ("?y", "http://a/b/c/d;p?y"),
            ("g?y", "http://a/b/c/g?y"),
            ("#s", "http://a/b/c/d;p?q"),
            ("", "http://a/b/c/d;p?q"),
            (".", "http://a/b/c/"),
            ("..", "http://a/b/"),
            ("../g", "http://a/b/g"),
            ("../..", "http://a/"),
            ("../../g", "http://a/g"),
            ("../../../g", "http://a/g"),
            ("g;x=1/../y", "http://a/b/c/y"),
            ("gemini://x/y", "gemini://x/y"),
        ] {
            assert_eq!(resolve(b, r), want, "{}", r);
        }
        assert_eq!(resolve("https://www.test", "a.html"), "https://www.test/a.html");
        assert_eq!(from_typed("example.org").as_deref(), Some("https://example.org"));
        assert_eq!(from_typed("two words"), None);
        assert_eq!(host_port("gemini://g.test/x"), Some((String::from("g.test"), 1965)));
        assert_eq!(host_port("https://u@H.test:8443/"), Some((String::from("h.test"), 8443)));
        assert_eq!(with_query("gemini://g/s?old", "a b&"), "gemini://g/s?a%20b%26");
    }
}
