//! Mastodon for Almanac card apps (Chat): what its API answers (posts, notices, private talks,
//! profiles, threads), read from JSON in place (`json`), posts' HTML as pieces of text
//! (`content`), and the screens as the text view's markup (`show`). Also the accounts' file and
//! the requests' paths and bodies. No device calls: the app sends and draws.
//!
//! The API is documented at docs.joinmastodon.org; other servers that answer it (Pleroma,
//! GoToSocial...) leave things out, so everything missing has a default.
#![no_std]
extern crate alloc;

pub mod account;
pub mod content;
pub mod json;
pub mod show;
#[cfg(test)]
mod tests;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use content::Piece;
use json::J;

/// Somebody, as posts carry them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub id: String,
    /// "ray", or "ray@other.example" from another server.
    pub acct: String,
    pub name: String,
}

impl Person {
    pub fn read(j: J) -> Person {
        let acct = j.get("acct").text();
        let name = content::plain(&j.get("display_name").text());
        let name = name.trim();
        Person { id: j.get("id").id(), name: if name.trim_matches(['?', ' ']).is_empty() { acct.clone() } else { name.to_string() }, acct }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Media {
    /// "image", "gifv", "video", "audio" or "unknown".
    pub kind: String,
    pub description: String,
    /// A small version, for showing here ("" if none), and the whole thing.
    pub preview: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Poll {
    pub id: String,
    /// Each choice and its votes (none while the server keeps them hidden).
    pub options: Vec<(String, Option<u32>)>,
    pub votes: u32,
    pub expired: bool,
    pub multiple: bool,
    pub voted: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Post {
    pub id: String,
    /// The place in a timeline: a boost's own id, where the post's is another.
    pub place: String,
    pub by: Person,
    pub boosted_by: Option<String>,
    /// UTC seconds.
    pub created: i64,
    pub edited: bool,
    /// "public", "unlisted", "private" or "direct".
    pub visibility: String,
    pub reply_to: Option<String>,
    pub warning: String,
    pub text: Vec<Piece>,
    pub media: Vec<Media>,
    pub poll: Option<Poll>,
    /// A link's title and address, when the text does not just repeat it.
    pub card: Option<(String, String)>,
    pub quote: Option<Box<Post>>,
    pub url: String,
    /// Who the post names (for a reply), without its author.
    pub mentions: Vec<String>,
    pub replies: u32,
    pub boosts: u32,
    pub favorites: u32,
    pub boosted: bool,
    pub favorited: bool,
    pub bookmarked: bool,
    /// The user's own filter that covers it, and whether it asks to leave the post out.
    pub filter: Option<(String, bool)>,
}

fn some(s: String) -> Option<String> {
    (!s.is_empty()).then_some(s)
}

impl Post {
    /// A status; a boost is the post boosted, with who did it. None if it is not one.
    pub fn read(j: J) -> Option<Post> {
        let inner = j.get("reblog");
        if inner.is_object() {
            let mut p = Post::one(inner, 0)?;
            p.place = j.get("id").id();
            p.boosted_by = Some(Person::read(j.get("account")).name);
            if p.filter.is_none() {
                p.filter = filter(j);
            }
            return Some(p);
        }
        Post::one(j, 0)
    }

    fn one(j: J, depth: u32) -> Option<Post> {
        let id = j.get("id").id();
        if !j.get("account").is_object() || id.is_empty() {
            return None;
        }
        let by = Person::read(j.get("account"));
        let named: Vec<(String, String)> = j.get("mentions").items().map(|m| (m.get("url").text(), m.get("acct").text())).collect();
        // a quote is {"state": "accepted", "quoted_status": {...}}; only an accepted one is shown
        let q = j.get("quote");
        let quote = if depth == 0 && q.get("state").text() == "accepted" { Post::one(q.get("quoted_status"), 1).map(Box::new) } else { None };
        let text = content::read(&j.get("content").text(), &named, quote.is_some());
        let mut mentions: Vec<String> = Vec::new();
        for (_, a) in named {
            if a != by.acct && !a.is_empty() && !mentions.contains(&a) {
                mentions.push(a);
            }
        }
        let p = j.get("poll");
        let poll = p.is_object().then(|| Poll {
            id: p.get("id").id(),
            options: p
                .get("options")
                .items()
                .map(|o| {
                    let n = o.get("votes_count");
                    (content::plain(&o.get("title").text()), (!n.is_null()).then(|| n.number()))
                })
                .collect(),
            votes: p.get("votes_count").number(),
            expired: p.get("expired").truth(),
            multiple: p.get("multiple").truth(),
            voted: p.get("voted").truth(),
        });
        let c = j.get("card");
        let card = some(c.get("url").text()).map(|u| (content::plain(c.get("title").text().trim()), u)).filter(|c| !c.0.is_empty());
        Some(Post {
            place: id.clone(),
            id,
            boosted_by: None,
            created: webtext::date::iso8601(&j.get("created_at").text()).unwrap_or(0),
            edited: !j.get("edited_at").is_null(),
            visibility: j.get("visibility").text(),
            reply_to: some(j.get("in_reply_to_id").id()),
            warning: content::plain(j.get("spoiler_text").text().trim()),
            text,
            media: j
                .get("media_attachments")
                .items()
                .map(|m| Media {
                    kind: m.get("type").text(),
                    description: content::plain(m.get("description").text().trim()),
                    preview: m.get("preview_url").text(),
                    url: m.get("url").text(),
                })
                .collect(),
            poll,
            card,
            quote,
            url: j.get("url").text(),
            mentions,
            replies: j.get("replies_count").number(),
            boosts: j.get("reblogs_count").number(),
            favorites: j.get("favourites_count").number(),
            boosted: j.get("reblogged").truth(),
            favorited: j.get("favourited").truth(),
            bookmarked: j.get("bookmarked").truth(),
            filter: filter(j),
            by,
        })
    }

    /// The text without marks or addresses' ends cut, for copying.
    pub fn plain_text(&self) -> String {
        content::to_plain(&self.text)
    }
}

fn filter(j: J) -> Option<(String, bool)> {
    let mut out: Option<(String, bool)> = None;
    for f in j.get("filtered").items() {
        let f = f.get("filter");
        let hide = f.get("filter_action").text() == "hide";
        if out.is_none() || hide {
            out = Some((content::plain(&f.get("title").text()), hide));
        }
    }
    out
}

/// What happened: "mention", "reblog", "favourite", "follow", "follow_request", "poll"...
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub id: String,
    pub kind: String,
    pub by: Person,
    pub created: i64,
    pub post: Option<Post>,
}

/// A private talk: who is in it and its newest post.
#[derive(Clone, Debug, PartialEq)]
pub struct Talk {
    pub id: String,
    pub unread: bool,
    pub people: Vec<Person>,
    pub last: Option<Post>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub person: Person,
    pub bio: Vec<Piece>,
    pub fields: Vec<(String, Vec<Piece>)>,
    pub url: String,
    pub posts: u32,
    pub following: u32,
    pub followers: u32,
    pub locked: bool,
    pub bot: bool,
}

impl Profile {
    pub fn read(j: J) -> Option<Profile> {
        let person = Person::read(j);
        if person.id.is_empty() {
            return None;
        }
        Some(Profile {
            person,
            bio: content::read(&j.get("note").text(), &[], false),
            fields: j
                .get("fields")
                .items()
                .map(|f| (content::plain(&f.get("name").text()), content::read(&f.get("value").text(), &[], false)))
                .collect(),
            url: j.get("url").text(),
            posts: j.get("statuses_count").number(),
            following: j.get("following_count").number(),
            followers: j.get("followers_count").number(),
            locked: j.get("locked").truth(),
            bot: j.get("bot").truth(),
        })
    }
}

/// How the user stands to someone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Relation {
    pub following: bool,
    pub requested: bool,
    pub follows_you: bool,
    pub muting: bool,
    pub blocking: bool,
}

impl Relation {
    /// One relationship, or the first of a list.
    pub fn read(j: J) -> Option<Relation> {
        let j = if j.is_array() { j.items().next()? } else { j };
        j.is_object().then(|| Relation {
            following: j.get("following").truth(),
            requested: j.get("requested").truth(),
            follows_you: j.get("followed_by").truth(),
            muting: j.get("muting").truth(),
            blocking: j.get("blocking").truth(),
        })
    }
}

pub fn posts(body: &[u8]) -> Vec<Post> {
    J::new(body).items().filter_map(Post::read).collect()
}

pub fn notices(body: &[u8]) -> Vec<Notice> {
    J::new(body)
        .items()
        .map(|n| Notice {
            id: n.get("id").id(),
            kind: n.get("type").text(),
            by: Person::read(n.get("account")),
            created: webtext::date::iso8601(&n.get("created_at").text()).unwrap_or(0),
            post: Post::read(n.get("status")),
        })
        .filter(|n| !n.id.is_empty())
        .collect()
}

pub fn talks(body: &[u8]) -> Vec<Talk> {
    J::new(body)
        .items()
        .map(|c| Talk {
            id: c.get("id").id(),
            unread: c.get("unread").truth(),
            people: c.get("accounts").items().map(Person::read).collect(),
            last: Post::read(c.get("last_status")),
        })
        .filter(|c| !c.id.is_empty())
        .collect()
}

/// A thread's posts after the one opened, each with how deep it answers (1: the post itself).
/// At most `max` of them.
pub fn replies(body: &[u8], of: &str, max: usize) -> Vec<(u32, Post)> {
    let mut out: Vec<(u32, Post)> = Vec::new();
    for p in J::new(body).get("descendants").items().filter_map(Post::read).take(max) {
        let to = p.reply_to.as_deref().unwrap_or("");
        let depth = if to == of { 1 } else { out.iter().find(|(_, q)| q.id == to).map_or(1, |(d, _)| d + 1) };
        out.push((depth, p));
    }
    out
}

/// The post that `of` answers, from its thread.
pub fn parent(body: &[u8]) -> Option<Post> {
    J::new(body).get("ancestors").items().last().and_then(Post::read)
}

/// Why the server refused: its own words, shortened.
pub fn refusal(body: &[u8]) -> Option<String> {
    let j = J::new(body);
    let t = some(j.get("error_description").text()).or_else(|| some(j.get("error").text()))?;
    Some(content::plain(&t).chars().take(160).collect())
}

/// A value in an address or a form's body.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// A form's body.
pub fn form(fields: &[(&str, &str)]) -> String {
    fields.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect::<Vec<_>>().join("&")
}

/// How long a post is by the server's count: an address is 23 characters however long, and of
/// "@name@server" only "@name" counts.
pub fn length(text: &str) -> usize {
    let mut n = 0;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let word = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let lower = rest.get(..8).unwrap_or("").to_ascii_lowercase();
        if (lower.starts_with("https://") && word > 8) || (lower.starts_with("http://") && word > 7) {
            n += 23;
            rest = &rest[word..];
            continue;
        }
        if c == '@' {
            let name = rest[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).map_or(rest.len(), |e| e + 1);
            n += name;
            rest = &rest[name..];
            if name > 1 && rest.starts_with('@') {
                let host = rest[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')).map_or(rest.len(), |e| e + 1);
                if host > 1 {
                    rest = &rest[host..];
                }
            }
            continue;
        }
        n += 1;
        rest = &rest[c.len_utf8()..];
    }
    n
}
