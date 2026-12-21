//! Read Later, for wallabag servers: no device calls, so it is tested on the PC (`cargo test`
//! here). Our own client from wallabag's documented REST API (v2, `/api/doc` on a server):
//!
//! - `POST /oauth/v2/token`: the password grant gives an access token (an hour) and a refresh
//!   token; the refresh grant renews them. The password is never kept, only the refresh token,
//!   sealed by the app.
//! - `GET /api/entries.json?archive=0|1&starred=1&detail=full|metadata&page=N&perPage=N`
//! - `PATCH /api/entries/<id>.json` with `archive` / `starred`, `DELETE /api/entries/<id>.json`,
//!   `POST /api/entries.json` with `url` to save a page
//!
//! The library lives on the card so articles are read without a network: `library.txt` (the
//! list, `Library`), an article's text in `a<id>.html`, and the changes made while away from a
//! network queued in it (`Change`), sent at the next sync, oldest first.
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

#[cfg(test)]
mod tests;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use mastoapi::json::J;

/// What a sealed secret starts with in the file.
pub const MARK: &str = "sealed1:";
pub const FILE_MARK: &str = "almanac-later 1";
/// Articles a page asks for with their text (a page must fit the network's 1 MB).
pub const PER_PAGE_FULL: u32 = 8;
/// Pages of unread articles a sync reads (so at most 40 are kept to read offline).
pub const UNREAD_PAGES: u32 = 5;
/// Archived articles listed (without their text).
pub const ARCHIVE_KEEP: u32 = 30;

/// Form-encodes a value (application/x-www-form-urlencoded).
pub fn form(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// "wallabag.example.org" or "https://x/y/" as "https://x/y": None if it can't be an address.
pub fn tidy_address(s: &str) -> Option<String> {
    let s = s.trim().trim_end_matches('/');
    if s.is_empty() || s.contains(char::is_whitespace) {
        return None;
    }
    let full = if s.starts_with("https://") || s.starts_with("http://") { s.to_string() } else { format!("https://{}", s) };
    let host = full.split("://").nth(1)?.split('/').next()?;
    (!host.is_empty() && !host.ends_with(':')).then_some(full)
}

pub fn password_body(client_id: &str, secret: &str, user: &str, password: &str) -> String {
    format!(
        "grant_type=password&client_id={}&client_secret={}&username={}&password={}",
        form(client_id),
        form(secret),
        form(user),
        form(password)
    )
}

pub fn refresh_body(client_id: &str, secret: &str, refresh: &str) -> String {
    format!("grant_type=refresh_token&client_id={}&client_secret={}&refresh_token={}", form(client_id), form(secret), form(refresh))
}

/// A token answer: (access token, refresh token, seconds it lasts).
pub fn parse_token(body: &[u8]) -> Option<(String, String, u32)> {
    let j = J::new(body);
    let a = j.get("access_token").text();
    (!a.is_empty()).then(|| (a, j.get("refresh_token").text(), j.get("expires_in").number().max(60)))
}

/// The server's words for a refusal (OAuth's `error_description`, or the API's `error`).
pub fn refusal(body: &[u8]) -> String {
    let j = J::new(body);
    let d = j.get("error_description").text();
    if !d.is_empty() {
        return d;
    }
    let e = j.get("error");
    if e.is_object() {
        return e.get("message").text();
    }
    e.text()
}

/// The lists the app shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shelf {
    Unread,
    Starred,
    Archive,
}

impl Shelf {
    pub const ALL: [Shelf; 3] = [Shelf::Unread, Shelf::Starred, Shelf::Archive];
    pub fn name(self) -> &'static str {
        match self {
            Shelf::Unread => "Unread",
            Shelf::Starred => "Starred",
            Shelf::Archive => "Archive",
        }
    }
    /// The page of the list a sync asks for.
    pub fn path(self, page: u32) -> String {
        let (q, detail, per) = match self {
            Shelf::Unread => ("archive=0", "full", PER_PAGE_FULL),
            Shelf::Starred => ("starred=1", "full", PER_PAGE_FULL),
            Shelf::Archive => ("archive=1", "metadata", ARCHIVE_KEEP),
        };
        format!("/api/entries.json?{}&sort=created&order=desc&detail={}&perPage={}&page={}", q, detail, per, page)
    }
    pub fn has(self, e: &Entry) -> bool {
        match self {
            Shelf::Unread => !e.archived,
            Shelf::Starred => e.starred,
            Shelf::Archive => e.archived,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub domain: String,
    /// Minutes, as the server reckons them.
    pub minutes: u32,
    pub archived: bool,
    pub starred: bool,
    /// "2026-12-19", the day it was saved.
    pub day: String,
    /// Its text is on the card.
    pub kept: bool,
    /// Where the reader left off (the text view's place), 0 if not opened.
    pub place: i32,
}

/// 1, true or "1".
fn yes(j: &J) -> bool {
    j.truth() || j.literal() == "1" || j.text() == "1"
}

/// An entry from the API, and its HTML when the answer carried it.
pub fn parse_entry(j: &J) -> Option<(Entry, Option<String>)> {
    let id = j.get("id").literal().parse::<u64>().ok()?;
    let mut domain = j.get("domain_name").text();
    let url = j.get("url").text();
    if domain.is_empty() {
        domain = url.split("://").nth(1).unwrap_or("").split('/').next().unwrap_or("").to_string();
    }
    let domain = domain.trim_start_matches("www.").to_string();
    let created = j.get("created_at").text();
    let content = j.get("content");
    let html = content.is_string().then(|| content.text());
    let e = Entry {
        id,
        title: j.get("title").text().trim().to_string(),
        url,
        domain,
        minutes: j.get("reading_time").number(),
        archived: yes(&j.get("is_archived")),
        starred: yes(&j.get("is_starred")),
        day: created.get(..10).unwrap_or("").to_string(),
        kept: false,
        place: 0,
    };
    Some((e, html))
}

/// A page of entries: the entries with their HTML, and how many pages there are.
pub fn parse_page(body: &[u8]) -> Option<(Vec<(Entry, Option<String>)>, u32)> {
    let j = J::new(body);
    let items = j.get("_embedded").get("items");
    if !items.is_array() {
        return None;
    }
    let v = items.items().filter_map(|i| parse_entry(&i)).collect();
    Some((v, j.get("pages").number().max(1)))
}

pub fn entry_path(id: u64) -> String {
    format!("/api/entries/{}.json", id)
}

/// A change made on the device, kept until the server has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Archive(u64, bool),
    Star(u64, bool),
    Delete(u64),
    Add(String),
}

impl Change {
    /// (method, path, form body).
    pub fn request(&self) -> (&'static str, String, String) {
        match self {
            Change::Archive(id, on) => ("PATCH", entry_path(*id), format!("archive={}", *on as u8)),
            Change::Star(id, on) => ("PATCH", entry_path(*id), format!("starred={}", *on as u8)),
            Change::Delete(id) => ("DELETE", entry_path(*id), String::new()),
            Change::Add(url) => ("POST", "/api/entries.json".to_string(), format!("url={}", form(url))),
        }
    }
    fn line(&self) -> String {
        match self {
            Change::Archive(id, on) => format!("change\tarchive\t{}\t{}", id, *on as u8),
            Change::Star(id, on) => format!("change\tstar\t{}\t{}", id, *on as u8),
            Change::Delete(id) => format!("change\tdelete\t{}", id),
            Change::Add(url) => format!("change\tadd\t{}", clean(url)),
        }
    }
    fn parse(f: &[&str]) -> Option<Change> {
        let id = || f.get(2).and_then(|s| s.parse::<u64>().ok());
        let on = || f.get(3) == Some(&"1");
        Some(match *f.get(1)? {
            "archive" => Change::Archive(id()?, on()),
            "star" => Change::Star(id()?, on()),
            "delete" => Change::Delete(id()?),
            "add" => Change::Add(f.get(2)?.to_string()),
            _ => return None,
        })
    }
}

/// The settings and the articles kept: `library.txt`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Library {
    pub server: String,
    pub client_id: String,
    /// Sealed (`MARK` and hex), as are the refresh token's.
    pub secret: String,
    pub user: String,
    pub refresh: String,
    pub shelf: String,
    /// Last sync, as the device's minutes since 1970 (0: never).
    pub synced: i64,
    pub entries: Vec<Entry>,
    pub changes: Vec<Change>,
    /// Lines from a later version, kept.
    pub other: Vec<String>,
}

/// A text field: no tabs or line breaks.
fn clean(s: &str) -> String {
    s.chars().map(|c| if c == '\t' || c == '\n' || c == '\r' { ' ' } else { c }).collect()
}

impl Library {
    pub fn parse(text: &str) -> Library {
        let mut l = Library::default();
        for line in text.lines() {
            if line.is_empty() || line == FILE_MARK || line.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            let v = || f.get(1).unwrap_or(&"").to_string();
            match f[0] {
                "server" => l.server = v(),
                "client" => l.client_id = v(),
                "secret" => l.secret = v(),
                "user" => l.user = v(),
                "refresh" => l.refresh = v(),
                "shelf" => l.shelf = v(),
                "synced" => l.synced = v().parse().unwrap_or(0),
                "entry" if f.len() >= 11 => {
                    if let Ok(id) = f[1].parse() {
                        l.entries.push(Entry {
                            id,
                            archived: f[2].contains('a'),
                            starred: f[2].contains('s'),
                            kept: f[2].contains('k'),
                            minutes: f[3].parse().unwrap_or(0),
                            place: f[4].parse().unwrap_or(0),
                            day: f[5].to_string(),
                            domain: f[6].to_string(),
                            url: f[7].to_string(),
                            title: f[10..].join(" "),
                        });
                    }
                }
                "change" => match Change::parse(&f) {
                    Some(c) => l.changes.push(c),
                    None => l.other.push(line.to_string()),
                },
                _ => l.other.push(line.to_string()),
            }
        }
        l
    }

    pub fn to_text(&self) -> String {
        let mut s = String::from(FILE_MARK);
        s.push('\n');
        for (k, v) in [
            ("server", &self.server),
            ("client", &self.client_id),
            ("secret", &self.secret),
            ("user", &self.user),
            ("refresh", &self.refresh),
            ("shelf", &self.shelf),
        ] {
            if !v.is_empty() {
                s.push_str(&format!("{}\t{}\n", k, clean(v)));
            }
        }
        if self.synced != 0 {
            s.push_str(&format!("synced\t{}\n", self.synced));
        }
        for e in &self.entries {
            let mut marks = String::new();
            if e.archived {
                marks.push('a');
            }
            if e.starred {
                marks.push('s');
            }
            if e.kept {
                marks.push('k');
            }
            if marks.is_empty() {
                marks.push('-');
            }
            // two empty fields left for later versions, before the title
            s.push_str(&format!(
                "entry\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t\t\t{}\n",
                e.id,
                marks,
                e.minutes,
                e.place,
                clean(&e.day),
                clean(&e.domain),
                clean(&e.url),
                clean(&e.title)
            ));
        }
        for c in &self.changes {
            s.push_str(&c.line());
            s.push('\n');
        }
        for o in &self.other {
            s.push_str(o);
            s.push('\n');
        }
        s
    }

    /// What the seals are bound to: the server and the user.
    pub fn aad(&self) -> String {
        format!("almanac-later {} {}", self.server, self.user)
    }

    pub fn entry(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn entry_mut(&mut self, id: u64) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    /// A shelf's entries, newest saved first (the server's order is kept otherwise).
    pub fn shelf_entries(&self, shelf: Shelf) -> Vec<usize> {
        (0..self.entries.len()).filter(|&i| shelf.has(&self.entries[i])).collect()
    }

    /// A change made here: applied to the list at once, and queued for the server. A change
    /// that undoes one still queued takes it away instead.
    pub fn change(&mut self, c: Change) {
        match &c {
            Change::Archive(id, on) => {
                if let Some(e) = self.entry_mut(*id) {
                    e.archived = *on;
                }
            }
            Change::Star(id, on) => {
                if let Some(e) = self.entry_mut(*id) {
                    e.starred = *on;
                }
            }
            Change::Delete(id) => {
                self.entries.retain(|e| e.id != *id);
                self.changes.retain(|x| !matches!(x, Change::Archive(i, _) | Change::Star(i, _) if i == id));
            }
            Change::Add(_) => {}
        }
        let undoes = |x: &Change| match (x, &c) {
            (Change::Archive(a, p), Change::Archive(b, q)) | (Change::Star(a, p), Change::Star(b, q)) => a == b && p != q,
            _ => false,
        };
        if let Some(k) = self.changes.iter().position(undoes) {
            self.changes.remove(k);
        } else {
            self.changes.push(c);
        }
    }

    /// A sync's lists taken in: `fresh` is every entry the server gave (all shelves), in the
    /// order given, `kept` set on those whose text was just saved. Places read are kept; entries the server no longer lists go, unless a
    /// change for them is still queued. Returns the ids whose text is no longer wanted (to
    /// delete from the card).
    pub fn merge(&mut self, fresh: Vec<Entry>) -> Vec<u64> {
        let mut out: Vec<Entry> = Vec::new();
        for mut e in fresh {
            if out.iter().any(|x| x.id == e.id) {
                continue;
            }
            if let Some(old) = self.entry(e.id) {
                e.place = old.place;
                e.kept = e.kept || old.kept;
            }
            // changes still queued win over what the server said
            for c in &self.changes {
                match c {
                    Change::Archive(id, on) if *id == e.id => e.archived = *on,
                    Change::Star(id, on) if *id == e.id => e.starred = *on,
                    _ => {}
                }
            }
            if self.changes.contains(&Change::Delete(e.id)) {
                continue;
            }
            out.push(e);
        }
        let mut gone = Vec::new();
        for old in &self.entries {
            if out.iter().any(|e| e.id == old.id) {
                continue;
            }
            let queued = self.changes.iter().any(|c| matches!(c, Change::Archive(i, _) | Change::Star(i, _) if *i == old.id));
            if queued {
                out.push(old.clone());
            } else if old.kept {
                gone.push(old.id);
            }
        }
        // archived and not starred: its text is not kept
        for e in out.iter_mut() {
            if e.kept && e.archived && !e.starred {
                gone.push(e.id);
                e.kept = false;
            }
        }
        self.entries = out;
        gone
    }
}

/// The file an article's text is kept in.
pub fn article_file(id: u64) -> String {
    format!("a{}.html", id)
}

/// The words under an article's title: "example.org, 6 min, saved 2026-12-19".
pub fn byline(e: &Entry) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !e.domain.is_empty() {
        parts.push(e.domain.clone());
    }
    if e.minutes > 0 {
        parts.push(format!("{} min", e.minutes));
    }
    if !e.day.is_empty() {
        parts.push(format!("saved {}", e.day));
    }
    parts.join(", ")
}

/// A list row: the title, then the minutes (a star for starred, a mark for one not yet kept).
pub fn row(e: &Entry) -> String {
    let title = if e.title.is_empty() { e.url.as_str() } else { e.title.as_str() };
    let mut right = String::new();
    if e.starred {
        right.push('*');
    }
    if e.minutes > 0 {
        if !right.is_empty() {
            right.push(' ');
        }
        right.push_str(&format!("{} min", e.minutes));
    }
    format!("{}\t{}", clean(title), right)
}
