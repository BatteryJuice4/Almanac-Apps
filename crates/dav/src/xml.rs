//! A small XML reader: elements (local names: the namespace prefix is dropped), their
//! attributes, text (character references and CDATA decoded) and children. Enough for
//! WebDAV's answers; no DTDs, no validation.
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Element>,
    /// The text directly inside it (trimmed).
    pub text: String,
}

impl Element {
    /// The first child named `name`.
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    /// Every child named `name`.
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The first element named `name` at any depth below.
    pub fn find(&self, name: &str) -> Option<&Element> {
        for c in &self.children {
            if c.name == name {
                return Some(c);
            }
            if let Some(f) = c.find(name) {
                return Some(f);
            }
        }
        None
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;` and numeric references.
pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let Some(e) = rest.find(';').filter(|e| *e < 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..e];
        let c = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n if n.starts_with("#x") || n.starts_with("#X") => u32::from_str_radix(&n[2..], 16).ok().and_then(char::from_u32),
            n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Escapes text for an element or attribute.
pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn attrs(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let ns = i;
        while i < b.len() && b[i] != b'=' && !b[i].is_ascii_whitespace() {
            i += 1;
        }
        let name = &s[ns..i];
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'=' {
            if !name.is_empty() {
                out.push((local(name).to_string(), String::new()));
            }
            continue;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            break; // `name=` and nothing after it (a damaged answer)
        }
        let q = b[i];
        if q == b'"' || q == b'\'' {
            i += 1;
            let vs = i;
            while i < b.len() && b[i] != q {
                i += 1;
            }
            out.push((local(name).to_string(), unescape(&s[vs..i.min(b.len())])));
            i += 1;
        }
    }
    out
}

/// The document's root element, or None if there is none.
pub fn parse(doc: &str) -> Option<Element> {
    let mut stack: Vec<Element> = alloc::vec![Element::default()];
    let mut i = 0;
    while i < doc.len() {
        let rest = &doc[i..];
        if !rest.starts_with('<') {
            let end = rest.find('<').unwrap_or(rest.len());
            let t = unescape(&rest[..end]);
            stack.last_mut()?.text.push_str(&t);
            i += end;
            continue;
        }
        if let Some(r) = rest.strip_prefix("<![CDATA[") {
            let end = r.find("]]>").unwrap_or(r.len());
            stack.last_mut()?.text.push_str(&r[..end]);
            i += 9 + end + 3;
            continue;
        }
        if let Some(r) = rest.strip_prefix("<!--") {
            i += 4 + r.find("-->").map_or(r.len(), |e| e + 3);
            continue;
        }
        let end = rest.find('>')?;
        let inner = &rest[1..end];
        i += end + 1;
        if inner.starts_with('?') || inner.starts_with('!') {
            continue;
        }
        if let Some(n) = inner.strip_prefix('/') {
            let n = local(n.trim());
            if stack.len() > 1 && stack.last()?.name == n {
                let mut e = stack.pop()?;
                e.text = e.text.trim().to_string();
                stack.last_mut()?.children.push(e);
            }
            continue;
        }
        let closed = inner.ends_with('/');
        let inner = inner.trim_end_matches('/');
        let ne = inner.find(|c: char| c.is_ascii_whitespace()).unwrap_or(inner.len());
        let e = Element { name: local(&inner[..ne]).to_string(), attrs: attrs(&inner[ne..]), ..Element::default() };
        if closed {
            stack.last_mut()?.children.push(e);
        } else {
            stack.push(e);
        }
    }
    while stack.len() > 1 {
        let e = stack.pop()?;
        stack.last_mut()?.children.push(e);
    }
    stack.pop()?.children.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading() {
        let e = parse(r#"<?xml version="1.0"?><!-- hi --><d:a xmlns:d="DAV:"><d:b x='1'>t &amp; u</d:b><c/><![CDATA[<raw>]]></d:a>"#).unwrap();
        assert_eq!(e.name, "a");
        assert_eq!(e.child("b").unwrap().text, "t & u");
        assert_eq!(e.child("b").unwrap().attr("x"), Some("1"));
        assert!(e.child("c").is_some());
        assert_eq!(e.text, "<raw>");
        assert_eq!(unescape("&#65;&#x42;&bogus;&"), "AB&bogus;&");
        assert!(parse("no xml").is_none());
    }
}
