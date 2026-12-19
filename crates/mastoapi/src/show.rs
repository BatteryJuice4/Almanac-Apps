//! Posts, notices, talks and profiles as the text view's markup. What can be tapped is a link
//! whose target says what it is: "post:ID", "user:ACCT", "tag:NAME", "pic:N" (the post's N-th
//! picture), "show" (what a warning covers), "older", "newer", or a web address.
use crate::content::{escape, link, plain, to_markup};
use crate::{Notice, Post, Profile, Relation, Talk};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// What the text view takes is 32767 bytes; pages stop before it.
pub const ROOM: usize = 31_000;
/// Characters of a post shown in a list; the rest after opening it.
const LIST_TEXT: usize = 600;

/// The time now (UTC) and how to write an older date.
pub struct When<'a> {
    pub now: i64,
    pub date: &'a dyn Fn(i64) -> String,
}

impl When<'_> {
    /// "now", "5m", "3h", "2d", then the date.
    pub fn ago(&self, t: i64) -> String {
        let s = self.now - t;
        if t == 0 {
            String::new()
        } else if s < 60 {
            "now".to_string()
        } else if s < 3600 {
            format!("{}m", s / 60)
        } else if s < 86400 {
            format!("{}h", s / 3600)
        } else if s < 7 * 86400 {
            format!("{}d", s / 86400)
        } else {
            (self.date)(t)
        }
    }
}

fn count(n: u32, one: &str, many: &str) -> Option<String> {
    (n > 0).then(|| format!("{} {}", n, if n == 1 { one } else { many }))
}

fn audience(v: &str) -> &'static str {
    match v {
        "private" => "followers",
        "direct" => "private",
        "unlisted" => "quiet",
        _ => "",
    }
}

/// "{s|3 replies, 2 boosts}" with the user's own marks, "" if there is nothing to say.
fn counts(p: &Post) -> String {
    let mut v: Vec<String> = Vec::new();
    v.extend(count(p.replies, "reply", "replies"));
    v.extend(count(p.boosts, "boost", "boosts"));
    v.extend(count(p.favorites, "favorite", "favorites"));
    for (on, t) in [(p.boosted, "you boosted"), (p.favorited, "your favorite"), (p.bookmarked, "bookmarked")] {
        if on {
            v.push(t.to_string());
        }
    }
    if v.is_empty() {
        String::new()
    } else {
        format!("{{s|{}}}", v.join(", "))
    }
}

/// Who wrote it and when, the name leading to `to`.
fn head(p: &Post, to: &str, when: &When) -> String {
    let mut small: Vec<String> = Vec::new();
    if p.by.acct != p.by.name {
        small.push(format!("@{}", escape(&p.by.acct)));
    }
    small.push(when.ago(p.created));
    if p.edited {
        small.push("edited".to_string());
    }
    let a = audience(&p.visibility);
    if !a.is_empty() {
        small.push(a.to_string());
    }
    small.retain(|s| !s.is_empty());
    format!("**{}** {{s|{}}}", link(&p.by.name, to), small.join(", "))
}

fn media_word(kind: &str) -> &'static str {
    match kind {
        "image" => "Picture",
        "gifv" | "video" => "Video",
        "audio" => "Sound",
        _ => "Attachment",
    }
}

/// A post in a list: tapping its name opens it.
pub fn in_list(p: &Post, when: &When) -> String {
    let mut lines: Vec<String> = Vec::new();
    if let Some(b) = &p.boosted_by {
        lines.push(format!("{{s|{} boosted}}", escape(b)));
    }
    lines.push(head(p, &format!("post:{}", p.id), when));
    if let Some((title, _)) = &p.filter {
        lines.push(format!("{{i|Filtered: {}}}", escape(title)));
        return lines.join("\\\n");
    }
    if p.warning.is_empty() {
        let (t, cut) = to_markup(&p.text, LIST_TEXT);
        if !t.is_empty() {
            lines.push(if cut { format!("{} {}", t, link("more...", &format!("post:{}", p.id))) } else { t });
        }
        let mut with: Vec<String> = Vec::new();
        for m in &p.media {
            let w = media_word(&m.kind);
            with.push(if m.description.is_empty() {
                w.to_string()
            } else {
                let short: String = m.description.chars().take(60).collect();
                let dots = if short.len() < m.description.len() { "..." } else { "" };
                format!("{}: {}{}", w, escape(&short), dots)
            });
        }
        if p.poll.is_some() {
            with.push("Poll".to_string());
        }
        if let Some(q) = &p.quote {
            with.push(format!("Quotes {}", escape(&q.by.name)));
        }
        if !with.is_empty() {
            lines.push(format!("{{i|{}}}", with.join("; ")));
        }
    } else {
        lines.push(format!("{{i|Warning: {}}}", escape(&p.warning)));
    }
    let c = counts(p);
    if !c.is_empty() {
        lines.push(c);
    }
    lines.join("\\\n")
}

/// Pages: the parts with a rule between, as many as there is room for. Also how many went in.
fn join(top: String, parts: impl Iterator<Item = String>) -> (String, usize) {
    let mut s = top;
    let mut n = 0;
    for p in parts {
        if s.len() + p.len() > ROOM {
            break;
        }
        if !s.is_empty() {
            s.push_str("\n\n---\n\n");
        }
        s.push_str(&p);
        n += 1;
    }
    (s, n)
}

fn ends(mut s: String, newer: bool, older: bool) -> String {
    let mut l: Vec<&str> = Vec::new();
    if newer {
        l.push("[Newest](newer)");
    }
    if older {
        l.push("[Older](older)");
    }
    if !l.is_empty() {
        if !s.is_empty() {
            s.push_str("\n\n---\n\n");
        }
        s.push_str(&format!("**{}**", l.join("   ")));
    }
    s
}

/// A page of posts under `top` (a profile's head, or ""), and the place its "Older" starts
/// from (None at the end).
pub fn timeline(top: String, posts: &[Post], full: bool, newer: bool, when: &When) -> (String, Option<String>) {
    let shown: Vec<&Post> = posts.iter().filter(|p| !p.filter.as_ref().is_some_and(|f| f.1)).collect();
    let (s, n) = join(top, shown.iter().map(|p| in_list(p, when)));
    let older = if n < shown.len() {
        shown.get(n.wrapping_sub(1)).map(|p| p.place.clone())
    } else if full {
        posts.last().map(|p| p.place.clone())
    } else {
        None
    };
    let s = if s.is_empty() && older.is_none() { "Nothing here.".to_string() } else { s };
    (ends(s, newer, older.is_some()), older)
}

fn happened(kind: &str) -> &'static str {
    match kind {
        "mention" => "mentioned you",
        "status" => "posted",
        "reblog" => "boosted your post",
        "favourite" => "marked your post a favorite",
        "follow" => "follows you",
        "follow_request" => "asks to follow you",
        "poll" => "ran a poll that has ended",
        "update" => "edited a post",
        "quote" => "quoted your post",
        "quoted_update" => "edited a post you quoted",
        "moderation_warning" => "(the moderators) sent you a warning",
        "severed_relationships" => "was cut off from here by a block",
        _ => "has news: see the server's page",
    }
}

pub fn notice_page(list: &[Notice], seen: &str, full: bool, newer: bool, when: &When) -> (String, Option<String>) {
    let (s, n) = join(
        String::new(),
        list.iter().map(|n| {
            let new = if is_newer(&n.id, seen) { "{r|New:} " } else { "" };
            let mut t = format!("{}**{}** {} {{s|{}}}", new, link(&n.by.name, &format!("user:{}", n.by.acct)), happened(&n.kind), when.ago(n.created));
            if let Some(p) = &n.post {
                t.push_str("\n\n");
                if matches!(n.kind.as_str(), "mention" | "status" | "quote") {
                    t.push_str(&format!(": {}", in_list(p, when)));
                } else {
                    let words: String = p.plain_text().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
                    let words = if words.is_empty() { "your post".to_string() } else { words };
                    t.push_str(&format!(": {{s|{}}}", link(&words, &format!("post:{}", p.id))));
                }
            }
            t
        }),
    );
    let older = if n < list.len() || full { list.get(n.wrapping_sub(1)).map(|n| n.id.clone()) } else { None };
    let s = if s.is_empty() { "Nothing here.".to_string() } else { s };
    (ends(s, newer, older.is_some()), older)
}

/// Ids are numbers of any length written as text, or on some servers sortable words.
pub fn is_newer(id: &str, than: &str) -> bool {
    (id.len(), id) > (than.len(), than)
}

pub fn talk_page(list: &[Talk], when: &When) -> String {
    let (s, _) = join(
        String::new(),
        list.iter().map(|t| {
            let who: Vec<&str> = t.people.iter().map(|p| p.name.as_str()).collect();
            let who = if who.is_empty() { "Yourself".to_string() } else { who.join(", ") };
            let new = if t.unread { "{r|New:} " } else { "" };
            match &t.last {
                Some(p) => {
                    let words: String = p.plain_text().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
                    let words = if p.warning.is_empty() { escape(&words) } else { format!("{{i|Warning: {}}}", escape(&p.warning)) };
                    format!("{}**{}** {{s|{}}}\\\n{{i|{}:}} {}", new, link(&who, &format!("post:{}", p.id)), when.ago(p.created), escape(&p.by.name), words)
                }
                None => format!("{}**{}**", new, escape(&who)),
            }
        }),
    );
    if s.is_empty() {
        "No private talks yet. To start one, open someone's page and choose More, Write Privately.".to_string()
    } else {
        s
    }
}

/// A profile's head, above its posts.
pub fn profile(p: &Profile, r: Option<Relation>) -> String {
    let mut s = format!("## {}\n\n@{}", escape(&p.person.name), escape(&p.person.acct));
    let mut about: Vec<&str> = Vec::new();
    if p.bot {
        about.push("a program posts here");
    }
    if p.locked {
        about.push("chooses who may follow");
    }
    if let Some(r) = r {
        for (on, t) in [
            (r.following, "you follow them"),
            (r.requested, "you asked to follow"),
            (r.follows_you, "follows you"),
            (r.muting, "muted"),
            (r.blocking, "blocked"),
        ] {
            if on {
                about.push(t);
            }
        }
    }
    if !about.is_empty() {
        s.push_str(&format!("\\\n{{i|{}}}", about.join(", ")));
    }
    let (bio, _) = to_markup(&p.bio, 2000);
    if !bio.is_empty() {
        s.push_str(&format!("\n\n{}", bio));
    }
    let f: Vec<String> = p.fields.iter().take(8).map(|(k, v)| format!("**{}:** {}", escape(k), to_markup(v, 200).0.replace("\\\n", " "))).collect();
    if !f.is_empty() {
        s.push_str(&format!("\n\n{}", f.join("\\\n")));
    }
    s.push_str(&format!("\n\n{{s|{} posts, follows {}, {} followers}}", p.posts, p.following, p.followers));
    s
}

/// A post opened: all of it, then its replies. `open`: what its warning covers is shown.
pub fn opened(p: &Post, parent: Option<&Post>, replies: Option<&[(u32, Post)]>, open: bool, when: &When) -> String {
    let mut b: Vec<String> = Vec::new();
    if let Some(q) = parent {
        let words: String = q.plain_text().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
        let words = if q.warning.is_empty() { words } else { q.warning.clone() };
        b.push(format!("{{s|In reply to {}: {}}}", link(&q.by.name, &format!("post:{}", q.id)), escape(&words)));
    } else if let Some(id) = &p.reply_to {
        b.push(format!("{{s|{}}}", link("In reply to another post", &format!("post:{}", id))));
    }
    b.push(head(p, &format!("user:{}", p.by.acct), when));
    let covered = !p.warning.is_empty();
    if covered {
        b.push(format!("{{i|Warning: {}}}", escape(&p.warning)));
        if !open {
            b.push(link("Show it", "show"));
        }
    }
    if !covered || open {
        let (t, _) = to_markup(&p.text, 12_000);
        if !t.is_empty() {
            b.push(t);
        }
        for (i, m) in p.media.iter().enumerate() {
            let w = media_word(&m.kind);
            let to = if m.kind == "image" || (!m.preview.is_empty() && m.kind != "audio") { format!("pic:{}", i) } else { m.url.clone() };
            let d = if m.description.is_empty() { "no description".to_string() } else { m.description.chars().take(1500).collect() };
            b.push(format!("{}: {{i|{}}}", link(w, &to), escape(&d)));
        }
        if let Some(poll) = &p.poll {
            let mut l: Vec<String> = Vec::new();
            for (t, n) in &poll.options {
                l.push(match n {
                    Some(n) if poll.votes > 0 => format!("**{}%** {}", (*n as u64 * 100 + poll.votes as u64 / 2) / poll.votes as u64, escape(t)),
                    _ => format!("\u{2022} {}", escape(t)),
                });
            }
            let state = if poll.expired {
                "ended"
            } else if poll.voted {
                "you voted"
            } else {
                "vote from More"
            };
            l.push(format!("{{s|{} {}, {}}}", poll.votes, if poll.votes == 1 { "vote" } else { "votes" }, state));
            b.push(l.join("\\\n"));
        }
        if let Some(q) = &p.quote {
            b.push(format!(": {}", in_list(q, when)));
        }
        if let Some((title, url)) = &p.card {
            b.push(format!("{{s|Link:}} {}", link(title, url)));
        }
    }
    let c = counts(p);
    if !c.is_empty() {
        b.push(c);
    }
    let mut s = b.join("\n\n");
    match replies {
        None => s.push_str("\n\n---\n\n{s|Getting the replies...}"),
        Some([]) => {}
        Some(list) => {
            s.push_str("\n\n---");
            for (depth, r) in list {
                let mark = match depth {
                    0 | 1 => "",
                    2 => ": ",
                    3 => ":: ",
                    _ => "::: ",
                };
                // the mark belongs to the block's first line only; the rest hangs under it
                let t = in_list(r, when);
                if s.len() + t.len() > ROOM {
                    s.push_str("\n\n{s|More replies are on the server's page.}");
                    break;
                }
                s.push_str(&format!("\n\n{}{}", mark, t));
            }
        }
    }
    s
}

/// Names for a reply: who wrote it and who it names, without the user. In `acct` form.
pub fn reply_names(p: &Post, me: &str) -> String {
    let mut s = String::new();
    for a in core::iter::once(&p.by.acct).chain(&p.mentions) {
        if a != me {
            s.push_str(&format!("@{} ", a));
        }
    }
    s
}

/// The server's words on one line, as the device shows them.
pub fn line(s: &str) -> String {
    plain(s).split_whitespace().collect::<Vec<_>>().join(" ")
}
