//! WebDAV multistatus answers (RFC 4918 section 13): each resource's href and the
//! properties that came with status 200, and the PROPFIND bodies the sync app sends.
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::xml::{self, Element};

/// Discovery: who am I, and where are my calendars and address books?
pub const PROPFIND_PRINCIPAL: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:card="urn:ietf:params:xml:ns:carddav">
<d:prop><d:current-user-principal/><c:calendar-home-set/><card:addressbook-home-set/></d:prop>
</d:propfind>"#;

/// A home's collections (Depth 1).
pub const PROPFIND_COLLECTIONS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
<d:prop><d:resourcetype/><d:displayname/><c:supported-calendar-component-set/></d:prop>
</d:propfind>"#;

/// A collection's members and their ETags (Depth 1).
pub const PROPFIND_ETAGS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:getetag/><d:resourcetype/></d:prop></d:propfind>"#;

#[derive(Clone, Debug, Default)]
pub struct Resource {
    pub href: String,
    /// The `prop` elements of its 200 propstats, children merged.
    pub props: Element,
}

impl Resource {
    pub fn prop(&self, name: &str) -> Option<&Element> {
        self.props.child(name)
    }

    /// A property holding an href (current-user-principal, calendar-home-set...).
    pub fn href_prop(&self, name: &str) -> Option<String> {
        self.prop(name)?.child("href").map(|h| h.text.clone()).filter(|h| !h.is_empty())
    }

    pub fn etag(&self) -> Option<String> {
        self.prop("getetag").map(|e| e.text.clone()).filter(|e| !e.is_empty())
    }

    fn is(&self, kind: &str) -> bool {
        self.prop("resourcetype").is_some_and(|r| r.child(kind).is_some())
    }

    pub fn is_collection(&self) -> bool {
        self.is("collection")
    }

    pub fn is_calendar(&self) -> bool {
        self.is("calendar")
    }

    pub fn is_addressbook(&self) -> bool {
        self.is("addressbook")
    }

    pub fn name(&self) -> String {
        self.prop("displayname").map(|d| d.text.clone()).unwrap_or_default()
    }

    /// The components a calendar takes ("VEVENT", "VTODO"); none listed means any.
    pub fn components(&self) -> Vec<String> {
        self.prop("supported-calendar-component-set")
            .map(|s| s.all("comp").filter_map(|c| c.attr("name")).map(|n| n.to_string()).collect())
            .unwrap_or_default()
    }
}

/// %XX in an href decoded, so the same resource always compares equal.
pub fn decode_href(h: &str) -> String {
    let b = h.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        // (two hex digits, checked as bytes: a letter of several bytes, or a sign that
        // from_str_radix would take, stays as it is)
        if b[i] == b'%' && i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() {
            let hex = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
            out.push(hex(b[i + 1]) << 4 | hex(b[i + 2]));
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The path part of an href that may be a whole URL.
pub fn path_of(href: &str) -> String {
    let h = match href.find("://") {
        Some(p) => href[p + 3..].find('/').map_or("/", |s| &href[p + 3 + s..]),
        None => href,
    };
    decode_href(h)
}

/// The resources of a multistatus answer, or None if it is not one.
pub fn parse(body: &str) -> Option<Vec<Resource>> {
    let root = xml::parse(body)?;
    if root.name != "multistatus" {
        return None;
    }
    let mut out = Vec::new();
    for r in root.all("response") {
        let Some(href) = r.child("href") else { continue };
        let mut res = Resource { href: path_of(&href.text), ..Resource::default() };
        for ps in r.all("propstat") {
            let ok = ps.child("status").is_none_or(|s| s.text.contains(" 200"));
            if let (true, Some(p)) = (ok, ps.child("prop")) {
                res.props.children.extend(p.children.iter().cloned());
            }
        }
        out.push(res);
    }
    Some(out)
}

/// Percent-encodes the characters of an ID that can't go into a path as they are.
pub fn encode_segment(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&alloc::format!("%{:02X}", b));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multistatus() {
        let body = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
<d:response><d:href>https://dav.test/dav/cal/sam/home/</d:href>
<d:propstat><d:prop><d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
<d:displayname>Home</d:displayname><c:supported-calendar-component-set><c:comp name="VEVENT"/>
</c:supported-calendar-component-set></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
<d:propstat><d:prop><d:getetag/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
</d:response>
<d:response><d:href>/dav/cal/sam/home/a%201.ics</d:href><d:propstat><d:prop>
<d:getetag>"e1"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
</d:multistatus>"#;
        let r = parse(body).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].href, "/dav/cal/sam/home/");
        assert!(r[0].is_collection() && r[0].is_calendar() && !r[0].is_addressbook());
        assert_eq!(r[0].name(), "Home");
        assert_eq!(r[0].components(), ["VEVENT"]);
        assert_eq!(r[0].etag(), None);
        assert_eq!(r[1].href, "/dav/cal/sam/home/a 1.ics");
        assert_eq!(r[1].etag().as_deref(), Some("\"e1\""));
        assert!(parse("<html/>").is_none());
        assert_eq!(encode_segment("ab c/1"), "ab%20c%2F1");
    }
}
