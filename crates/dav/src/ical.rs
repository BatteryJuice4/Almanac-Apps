//! iCalendar (RFC 5545) and vCard lines, and the device's to-dos (a JSON object as in
//! todo.json) as VTODOs and back, for CalDAV task lists.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// The content lines, folded lines joined.
pub fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let l = raw.strip_suffix('\r').unwrap_or(raw);
        if (l.starts_with(' ') || l.starts_with('\t')) && !out.is_empty() {
            out.last_mut().unwrap().push_str(&l[1..]);
        } else if !l.is_empty() {
            out.push(l.to_string());
        }
    }
    out
}

/// A line's name (without parameters, upper case) and value.
pub fn split(line: &str) -> (String, &str) {
    // the first colon outside quotes: CONTACT;X="urn:uuid:1":Ada
    let mut quoted = false;
    let colon = line
        .bytes()
        .position(|c| {
            quoted ^= c == b'"';
            c == b':' && !quoted
        })
        .unwrap_or(line.len());
    let head = &line[..colon];
    let name = head.split(';').next().unwrap_or("").to_ascii_uppercase();
    (name, line.get(colon + 1..).unwrap_or(""))
}

/// The value of the first `name` inside component `comp` (VEVENT, VTODO, VCARD).
pub fn value(text: &str, comp: &str, name: &str) -> Option<String> {
    let mut inside = false;
    for l in unfold(text) {
        let (n, v) = split(&l);
        if n == "BEGIN" && v.eq_ignore_ascii_case(comp) {
            inside = true;
        } else if n == "END" && v.eq_ignore_ascii_case(comp) {
            inside = false;
        } else if inside && n == name {
            return Some(v.to_string());
        }
    }
    None
}

/// The text with every line of `name` inside `comp` taken out (a copy made with a new ID).
pub fn without(text: &str, comp: &str, name: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for l in unfold(text) {
        let (n, v) = split(&l);
        if n == "BEGIN" && v.eq_ignore_ascii_case(comp) {
            inside = true;
        } else if n == "END" && v.eq_ignore_ascii_case(comp) {
            inside = false;
        } else if inside && n == name {
            continue;
        }
        out.push_str(&l);
        out.push_str("\r\n");
    }
    out
}

pub fn unescape_text(v: &str) -> String {
    let mut out = String::new();
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn escape_text(v: &str) -> String {
    let mut out = String::new();
    for c in v.chars() {
        match c {
            '\\' | ';' | ',' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(c),
        }
    }
    out
}

// ---- The device's to-dos --------------------------------------------------------------

/// The fields of a to-do object (todo.json's keys).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Todo {
    pub id: String,
    pub text: String,
    pub done: bool,
    /// 1 (highest) to 5.
    pub priority: u8,
    /// "2026-12-24".
    pub due: Option<String>,
    /// An iCalendar rule as it is, "FREQ=WEEKLY;INTERVAL=2".
    pub repeat: Option<String>,
    /// The item it is a sub-item of (its id), sent as RELATED-TO (Desktop's dav.cpp too).
    pub parent: Option<String>,
    pub private: bool,
    /// "2026-12-09T09:00:00Z".
    pub changed: Option<String>,
    /// Who it is with: the contact's UID ("" = only the name is known) and name.
    pub contact: Option<(String, String)>,
}

fn json_string(s: &str, i: &mut usize) -> Option<String> {
    let b = s.as_bytes();
    if b.get(*i) != Some(&b'"') {
        return None;
    }
    *i += 1;
    let mut out = String::new();
    while *i < b.len() {
        let c = s[*i..].chars().next()?;
        *i += c.len_utf8();
        match c {
            '"' => return Some(out),
            '\\' => {
                let e = s[*i..].chars().next()?;
                *i += 1;
                match e {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    'b' | 'f' => {}
                    'u' => {
                        let v = u32::from_str_radix(s.get(*i..*i + 4)?, 16).ok()?;
                        *i += 4;
                        out.push(char::from_u32(v).unwrap_or('?'));
                    }
                    o => out.push(o),
                }
            }
            c => out.push(c),
        }
    }
    None
}

fn skip_ws(s: &str, i: &mut usize) {
    while s.as_bytes().get(*i).is_some_and(|c| c.is_ascii_whitespace()) {
        *i += 1;
    }
}

/// Past an object or array, whatever is in it.
fn skip_nested(s: &str, i: &mut usize) -> Option<()> {
    let mut depth = 0;
    loop {
        match s.as_bytes().get(*i)? {
            b'"' => {
                json_string(s, i)?;
                continue;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth -= 1,
            _ => {}
        }
        *i += 1;
        if depth == 0 {
            return Some(());
        }
    }
}

/// Reads one to-do object; None if it is not one.
pub fn todo_from_json(s: &str) -> Option<Todo> {
    let mut t = Todo { priority: 3, ..Todo::default() };
    let b = s.as_bytes();
    let mut i = 0;
    skip_ws(s, &mut i);
    if b.get(i) != Some(&b'{') {
        return None;
    }
    i += 1;
    loop {
        skip_ws(s, &mut i);
        match b.get(i) {
            Some(b'}') => return Some(t),
            Some(b',') => {
                i += 1;
                continue;
            }
            _ => {}
        }
        let key = json_string(s, &mut i)?;
        skip_ws(s, &mut i);
        if b.get(i) != Some(&b':') {
            return None;
        }
        i += 1;
        skip_ws(s, &mut i);
        match b.get(i)? {
            b'"' => {
                let v = json_string(s, &mut i)?;
                match key.as_str() {
                    "id" => t.id = v,
                    "text" => t.text = v,
                    "due" => t.due = Some(v),
                    "repeat" if !v.is_empty() => t.repeat = Some(v),
                    "parent" if !v.is_empty() => t.parent = Some(v),
                    "changed" => t.changed = Some(v),
                    _ => {}
                }
            }
            b't' | b'f' => {
                let v = s[i..].starts_with("true");
                i += if v { 4 } else { 5 };
                match key.as_str() {
                    "done" => t.done = v,
                    "private" => t.private = v,
                    _ => {}
                }
            }
            b'{' | b'[' => {
                let from = i;
                skip_nested(s, &mut i)?;
                if key == "contact" {
                    // {"id": "...", "name": "..."}: the same reader, for two other keys
                    let (mut k, mut id, mut name) = (0, String::new(), String::new());
                    let o = &s[from..i];
                    while let Some(q) = o[k..].find('"') {
                        k += q;
                        let Some(what) = json_string(o, &mut k) else { break };
                        skip_ws(o, &mut k);
                        if o.as_bytes().get(k) != Some(&b':') {
                            continue;
                        }
                        k += 1;
                        skip_ws(o, &mut k);
                        if let Some(v) = json_string(o, &mut k) {
                            match what.as_str() {
                                "id" => id = v,
                                "name" => name = v,
                                _ => {}
                            }
                        }
                    }
                    if !name.is_empty() {
                        t.contact = Some((id, name));
                    }
                }
            }
            _ => {
                let e = s[i..].find([',', '}']).map_or(s.len(), |e| i + e);
                if key == "priority" {
                    t.priority = s[i..e].trim().parse::<u8>().unwrap_or(3).clamp(1, 5);
                }
                i = e;
            }
        }
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

/// A to-do as the device's JSON object.
pub fn todo_to_json(t: &Todo) -> String {
    // no "id" when empty: the device gives the to-do a new one
    let mut s = String::from("{");
    if !t.id.is_empty() {
        s.push_str(&format!("\"id\": \"{}\", ", json_escape(&t.id)));
    }
    s.push_str(&format!("\"text\": \"{}\", \"done\": {}, \"priority\": {}", json_escape(&t.text), t.done, t.priority));
    if let Some(d) = &t.due {
        s.push_str(&format!(", \"due\": \"{}\"", json_escape(d)));
    }
    if let Some(r) = &t.repeat {
        s.push_str(&format!(", \"repeat\": \"{}\"", json_escape(r)));
    }
    if let Some(p) = &t.parent {
        s.push_str(&format!(", \"parent\": \"{}\"", json_escape(p)));
    }
    if t.private {
        s.push_str(", \"private\": true");
    }
    if let Some((id, name)) = &t.contact {
        s.push_str(&format!(", \"contact\": {{\"id\": \"{}\", \"name\": \"{}\"}}", json_escape(id), json_escape(name)));
    }
    s.push('}');
    s
}

/// Days since 1970-01-01 of a date (proleptic Gregorian; H. Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// An iCalendar or vCard time ("20261209T090000Z", "2026-12-09T09:00:00Z", a date) as
/// seconds since 1970 (UTC; a time without Z taken as UTC too).
pub fn time_to_unix(v: &str) -> Option<i64> {
    let d: String = v.chars().filter(|c| c.is_ascii_digit() || *c == 'T').collect();
    let n = |a: usize, b: usize| d.get(a..b).and_then(|x| x.parse::<i64>().ok());
    let days = days_from_civil(n(0, 4)?, n(4, 6)?, n(6, 8)?);
    let secs = if d.as_bytes().get(8) == Some(&b'T') { n(9, 11)? * 3600 + n(11, 13)? * 60 + n(13, 15).unwrap_or(0) } else { 0 };
    Some(days * 86400 + secs)
}

/// "2026-12-09T09:00:00Z" as "20261209T090000Z".
fn basic_time(iso: &str) -> Option<String> {
    let d: String = iso.chars().filter(|c| c.is_ascii_digit() || *c == 'T' || *c == 'Z').collect();
    (d.len() == 16).then_some(d)
}

/// A to-do as an iCalendar object with one VTODO. `now` is the current UTC time in basic
/// form ("20261209T090000Z"), for DTSTAMP.
pub fn todo_to_vtodo(t: &Todo, now: &str) -> String {
    let mut s = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Almanac//DAV Sync 1.0//EN\r\nBEGIN:VTODO\r\n");
    s.push_str(&format!("UID:{}\r\nDTSTAMP:{}\r\n", t.id, now));
    s.push_str(&format!("SUMMARY:{}\r\n", escape_text(&t.text)));
    // the device's 1-5 as iCalendar's 1 (highest), 3, 5 (medium), 7, 9
    s.push_str(&format!("PRIORITY:{}\r\n", t.priority.clamp(1, 5) * 2 - 1));
    s.push_str(if t.done { "STATUS:COMPLETED\r\n" } else { "STATUS:NEEDS-ACTION\r\n" });
    if let Some(d) = &t.due {
        let digits: String = d.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() == 8 {
            if t.repeat.is_some() {
                // a rule counts from DTSTART (RFC 5545 3.8.2.4)
                s.push_str(&format!("DTSTART;VALUE=DATE:{}\r\n", digits));
            }
            s.push_str(&format!("DUE;VALUE=DATE:{}\r\n", digits));
        }
    }
    if let Some(r) = &t.repeat {
        let r: String = r.chars().filter(|c| !c.is_control()).collect();
        s.push_str(&format!("RRULE:{}\r\n", r));
    }
    if let Some(p) = &t.parent {
        let p: String = p.chars().filter(|c| !c.is_control()).collect();
        s.push_str(&format!("RELATED-TO;RELTYPE=PARENT:{}\r\n", p));
    }
    if t.private {
        s.push_str("CLASS:PRIVATE\r\n");
    }
    if let Some((id, name)) = &t.contact {
        // as the device writes an event's
        let id: String = id.chars().filter(|c| *c != '"' && !c.is_control()).collect();
        let uid = if id.is_empty() { String::new() } else { format!(";X-ALMANAC-UID=\"{}\"", id) };
        s.push_str(&format!("CONTACT{}:{}\r\n", uid, escape_text(name)));
    }
    if let Some(c) = t.changed.as_deref().and_then(basic_time) {
        s.push_str(&format!("LAST-MODIFIED:{}\r\n", c));
    }
    s.push_str("END:VTODO\r\nEND:VCALENDAR\r\n");
    s
}

/// The VTODO in an iCalendar object as a to-do; None if it has none.
pub fn vtodo_to_todo(ics: &str) -> Option<Todo> {
    let mut t = Todo { priority: 3, ..Todo::default() };
    let mut inside = false;
    let mut found = false;
    for l in unfold(ics) {
        let (n, v) = split(&l);
        match n.as_str() {
            "BEGIN" if v.eq_ignore_ascii_case("VTODO") => {
                inside = true;
                found = true;
            }
            "END" if v.eq_ignore_ascii_case("VTODO") => break,
            _ if !inside => {}
            "UID" => t.id = v.to_string(),
            "SUMMARY" => t.text = unescape_text(v),
            "STATUS" => t.done = v.eq_ignore_ascii_case("COMPLETED"),
            "COMPLETED" => t.done = true,
            "PRIORITY" => {
                let p: u8 = v.trim().parse().unwrap_or(0);
                t.priority = match p {
                    1..=2 => 1,
                    3..=4 => 2,
                    6..=7 => 4,
                    8..=9 => 5,
                    _ => 3,
                };
            }
            "DUE" => {
                let d: String = v.chars().take_while(|c| c.is_ascii_digit()).collect();
                if d.len() >= 8 {
                    t.due = Some(format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..8]));
                }
            }
            "RRULE" if !v.trim().is_empty() => t.repeat = Some(v.trim().to_string()),
            "CLASS" => t.private = !v.eq_ignore_ascii_case("PUBLIC"),
            // a sub-item: RELATED-TO's RELTYPE is PARENT when not given (RFC 5545 3.2.15)
            "RELATED-TO" if t.parent.is_none() && !v.trim().is_empty() => {
                let up = l.to_ascii_uppercase();
                let head = up.split(':').next().unwrap_or("");
                if !head.contains("RELTYPE=CHILD") && !head.contains("RELTYPE=SIBLING") {
                    t.parent = Some(v.trim().to_string());
                }
            }
            "CONTACT" if t.contact.is_none() && !v.trim().is_empty() => {
                let uid = l.split_once("X-ALMANAC-UID=\"").and_then(|(_, r)| r.split_once('"'));
                t.contact = Some((uid.map_or(String::new(), |(u, _)| u.to_string()), unescape_text(v)));
            }
            _ => {}
        }
    }
    (found && !t.text.is_empty()).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        let t = "BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Long\r\n  line\r\nEND:VEVENT\r\n";
        assert_eq!(value(t, "VEVENT", "SUMMARY").as_deref(), Some("Long line"));
        assert_eq!(value(t, "VEVENT", "UID").as_deref(), Some("a"));
        assert!(!without(t, "VEVENT", "UID").contains("UID"));
        assert_eq!(escape_text("a,b;c\\d\ne"), r"a\,b\;c\\d\ne");
        assert_eq!(unescape_text(r"a\,b\;c\\d\ne"), "a,b;c\\d\ne");
    }

    #[test]
    fn todos() {
        let j = r#"{"id": "t1", "text": "Buy \"stamps\"", "done": false, "priority": 2, "due": "2026-12-11", "private": true, "changed": "2026-12-09T09:00:00Z"}"#;
        let t = todo_from_json(j).unwrap();
        assert_eq!(t.id, "t1");
        assert_eq!(t.text, "Buy \"stamps\"");
        assert_eq!((t.done, t.priority, t.private), (false, 2, true));
        let v = todo_to_vtodo(&t, "20261209T100000Z");
        assert!(v.contains("UID:t1\r\n") && v.contains("PRIORITY:3\r\n") && v.contains("DUE;VALUE=DATE:20261211\r\n"));
        assert!(v.contains("LAST-MODIFIED:20261209T090000Z\r\n") && v.contains("CLASS:PRIVATE"));
        let back = vtodo_to_todo(&v).unwrap();
        assert_eq!(back.id, "t1");
        assert_eq!(back.text, t.text);
        assert_eq!((back.done, back.priority, back.private, back.due.clone()), (false, 2, true, t.due.clone()));
        let j2 = todo_to_json(&back);
        assert_eq!(j2, r#"{"id": "t1", "text": "Buy \"stamps\"", "done": false, "priority": 2, "due": "2026-12-11", "private": true}"#);
        let j = r#"{"id": "t2", "text": "Water the plants", "done": false, "priority": 3, "due": "2026-12-14", "repeat": "FREQ=WEEKLY;INTERVAL=2"}"#;
        let v = todo_to_vtodo(&todo_from_json(j).unwrap(), "20261209T100000Z");
        assert!(v.contains("DTSTART;VALUE=DATE:20261214\r\nDUE;VALUE=DATE:20261214\r\nRRULE:FREQ=WEEKLY;INTERVAL=2\r\n"));
        assert_eq!(todo_to_json(&vtodo_to_todo(&v).unwrap()), j);
        let j = r#"{"id": "t3", "text": "Ring", "done": false, "priority": 3, "private": true, "contact": {"id": "ada:1", "name": "Ada, \"O\""}}"#;
        let v = todo_to_vtodo(&todo_from_json(j).unwrap(), "20261209T100000Z");
        assert!(v.contains("CONTACT;X-ALMANAC-UID=\"ada:1\":Ada\\, \"O\"\r\n"), "{v}");
        assert_eq!(todo_to_json(&vtodo_to_todo(&v).unwrap()), j);
        // a sub-item's parent, both ways; a child or sibling link is not one
        let j = r#"{"id": "t4", "text": "Stamps", "done": false, "priority": 3, "parent": "t1"}"#;
        let v = todo_to_vtodo(&todo_from_json(j).unwrap(), "20261209T100000Z");
        assert!(v.contains("RELATED-TO;RELTYPE=PARENT:t1\r\n"), "{v}");
        assert_eq!(todo_to_json(&vtodo_to_todo(&v).unwrap()), j);
        let plain = v.replace("RELATED-TO;RELTYPE=PARENT:", "RELATED-TO:");
        assert_eq!(vtodo_to_todo(&plain).unwrap().parent.as_deref(), Some("t1"));
        let child = v.replace("RELTYPE=PARENT", "RELTYPE=CHILD");
        assert_eq!(vtodo_to_todo(&child).unwrap().parent, None);
        let odd = r#"{"contact": {"x": [1, {"a": "}"}], "name": "Bo"}, "text": "Ring", "private": true}"#;
        let t = todo_from_json(odd).unwrap();
        assert_eq!((t.contact, t.private, t.text.as_str()), (Some((String::new(), "Bo".to_string())), true, "Ring"));
        let other = "BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nUID:x\r\nSUMMARY:Done\r\nCOMPLETED:20261201T000000Z\r\nPRIORITY:0\r\nDUE:20261205T170000Z\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
        let o = vtodo_to_todo(other).unwrap();
        assert_eq!((o.done, o.priority, o.due.as_deref()), (true, 3, Some("2026-12-05")));
        assert!(vtodo_to_todo("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nEND:VEVENT\r\n").is_none());
        assert!(todo_from_json("[1]").is_none());
        let mut anon = back.clone();
        anon.id.clear();
        assert!(todo_to_json(&anon).starts_with("{\"text\""));
        assert_eq!(time_to_unix("20261209T090000Z"), Some(1796806800));
        assert_eq!(time_to_unix("2026-12-09T09:00:00Z"), Some(1796806800));
        assert_eq!(time_to_unix("19700102"), Some(86400));
    }
}
