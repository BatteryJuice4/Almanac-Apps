//! JSON read in place: a `J` is a piece of the answer's text, and looking into it makes no
//! tree, so a page of posts (100 KB and more) costs no memory beyond the answer itself.
//! Damaged JSON gives nulls and short lists, never a panic.
use alloc::string::String;
use core::str;

#[derive(Clone, Copy, Debug)]
pub struct J<'a>(&'a [u8]);

/// Deeper nesting than any answer has is taken as damage.
const DEPTH: u32 = 64;

fn space(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r') {
        i += 1;
    }
    i
}

/// Past the string that starts at `i` (a quote).
fn skip_string(b: &[u8], mut i: usize) -> Option<usize> {
    i += 1;
    while i < b.len() {
        match b[i] {
            b'"' => return Some(i + 1),
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
    None
}

/// Past the value that starts at `i`.
fn skip(b: &[u8], mut i: usize) -> Option<usize> {
    match b.get(i)? {
        b'"' => skip_string(b, i),
        b'{' | b'[' => {
            let mut depth = 0u32;
            while i < b.len() {
                match b[i] {
                    b'"' => {
                        i = skip_string(b, i)?;
                        continue;
                    }
                    b'{' | b'[' => {
                        depth += 1;
                        if depth > DEPTH {
                            return None;
                        }
                    }
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(i + 1);
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            None
        }
        b',' | b':' | b'}' | b']' => None,
        _ => {
            while i < b.len() && !matches!(b[i], b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r') {
                i += 1;
            }
            Some(i)
        }
    }
}

fn hex4(b: &[u8], i: usize) -> Option<u32> {
    u32::from_str_radix(str::from_utf8(b.get(i..i + 4)?).ok()?, 16).ok()
}

impl<'a> J<'a> {
    pub const NULL: J<'static> = J(b"null");

    pub fn new(body: &'a [u8]) -> J<'a> {
        let i = space(body, 0);
        match skip(body, i) {
            Some(e) => J(&body[i..e]),
            None => J::NULL,
        }
    }

    /// Its own text, as it is in the answer.
    pub fn bytes(&self) -> &'a [u8] {
        self.0
    }

    pub fn is_null(&self) -> bool {
        self.0 == b"null" || self.0.is_empty()
    }
    pub fn is_object(&self) -> bool {
        self.0.first() == Some(&b'{')
    }
    pub fn is_array(&self) -> bool {
        self.0.first() == Some(&b'[')
    }
    pub fn is_string(&self) -> bool {
        self.0.first() == Some(&b'"')
    }
    pub fn truth(&self) -> bool {
        self.0 == b"true"
    }

    /// A member's value, null if there is none.
    pub fn get(&self, key: &str) -> J<'a> {
        self.find(key).unwrap_or(J::NULL)
    }

    fn find(&self, key: &str) -> Option<J<'a>> {
        let b = self.0;
        if !self.is_object() {
            return None;
        }
        let mut i = space(b, 1);
        while b.get(i) == Some(&b'"') {
            let e = skip_string(b, i)?;
            let name = &b[i + 1..e - 1];
            i = space(b, e);
            if b.get(i) != Some(&b':') {
                return None;
            }
            i = space(b, i + 1);
            let e = skip(b, i)?;
            if name == key.as_bytes() {
                return Some(J(&b[i..e]));
            }
            i = space(b, e);
            if b.get(i) != Some(&b',') {
                return None;
            }
            i = space(b, i + 1);
        }
        None
    }

    /// An object's members as (name, value), in order (none for anything else).
    pub fn members(&self) -> Members<'a> {
        let b = if self.is_object() { self.0 } else { &[] };
        Members { b, i: 1 }
    }

    /// A list's values (none for anything else).
    pub fn items(&self) -> Items<'a> {
        let b = if self.is_array() { self.0 } else { &[] };
        Items { b, i: 1 }
    }

    /// A string's text, "" for anything else.
    pub fn text(&self) -> String {
        let b = self.0;
        let mut out = String::new();
        if b.first() != Some(&b'"') || b.len() < 2 {
            return out;
        }
        let b = &b[1..b.len() - 1];
        let mut i = 0;
        while i < b.len() {
            let e = b[i..].iter().position(|&c| c == b'\\').map_or(b.len(), |p| i + p);
            out.push_str(&String::from_utf8_lossy(&b[i..e]));
            i = e;
            if i >= b.len() {
                break;
            }
            let c = b.get(i + 1).copied().unwrap_or(b'\\');
            i += 2;
            match c {
                b'n' => out.push('\n'),
                b't' => out.push('\t'),
                b'r' | b'b' | b'f' => {}
                b'u' => {
                    let mut u = hex4(b, i).unwrap_or(0xFFFD);
                    i = (i + 4).min(b.len());
                    if (0xD800..0xDC00).contains(&u) && b.get(i) == Some(&b'\\') && b.get(i + 1) == Some(&b'u') {
                        if let Some(lo) = hex4(b, i + 2).filter(|l| (0xDC00..0xE000).contains(l)) {
                            u = 0x10000 + ((u - 0xD800) << 10) + (lo - 0xDC00);
                            i += 6;
                        }
                    }
                    out.push(char::from_u32(u).unwrap_or('\u{FFFD}'));
                }
                c => out.push(c as char),
            }
        }
        out
    }

    /// An id: a string, or a number as it is written (other servers' ids may be either).
    pub fn id(&self) -> String {
        if self.0.first() == Some(&b'"') {
            self.text()
        } else if self.0.first().is_some_and(|c| c.is_ascii_digit()) {
            String::from_utf8_lossy(self.0).into_owned()
        } else {
            String::new()
        }
    }

    /// A number, or anything else, as it is written ("21.5", "true"); "" for a string or
    /// null, whose text is [`J::text`].
    pub fn literal(&self) -> &'a str {
        match self.0.first() {
            Some(b'"') | Some(b'{') | Some(b'[') | None => "",
            _ if self.is_null() => "",
            _ => str::from_utf8(self.0).unwrap_or(""),
        }
    }

    pub fn number(&self) -> u32 {
        str::from_utf8(self.0).ok().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0)
    }
}

pub struct Items<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Iterator for Items<'a> {
    type Item = J<'a>;
    fn next(&mut self) -> Option<J<'a>> {
        let i = space(self.b, self.i);
        let e = skip(self.b, i)?;
        let mut n = space(self.b, e);
        if self.b.get(n) == Some(&b',') {
            n += 1;
        }
        self.i = n;
        Some(J(&self.b[i..e]))
    }
}

pub struct Members<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Iterator for Members<'a> {
    type Item = (String, J<'a>);
    fn next(&mut self) -> Option<(String, J<'a>)> {
        let b = self.b;
        let i = space(b, self.i);
        if b.get(i) != Some(&b'"') {
            return None;
        }
        let e = skip_string(b, i)?;
        let name = J(&b[i..e]).text();
        let mut k = space(b, e);
        if b.get(k) != Some(&b':') {
            return None;
        }
        k = space(b, k + 1);
        let v = skip(b, k)?;
        let mut n = space(b, v);
        if b.get(n) == Some(&b',') {
            n += 1;
        }
        self.i = n;
        Some((name, J(&b[k..v])))
    }
}
