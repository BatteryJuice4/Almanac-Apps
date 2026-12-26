//! Matrix for the Almanac's Chat app: no device calls, so it is tested on the PC (`cargo test`
//! here). Our own client from the Matrix client-server API (spec.matrix.org, v1.x):
//!
//! - finding the homeserver: `GET https://<server>/.well-known/matrix/client`
//!   (`m.homeserver.base_url`), else the server itself
//! - signing in: `POST /_matrix/client/v3/login` with a password (`m.login.password`), or an
//!   access token the user already has (from another client)
//! - `GET /_matrix/client/v3/sync` (a filter keeps it small; `since` for what is new, and a
//!   timeout so the server holds the answer until something happens)
//! - `PUT /_matrix/client/v3/rooms/<room>/send/m.room.message/<txn>` to say something
//! - `GET /rooms/<room>/messages?dir=b` for older lines, `POST /rooms/<room>/join` or
//!   `/leave` for invitations, `POST /rooms/<room>/receipt/m.read/<event>` once read,
//!   `POST /logout`
//!
//! Encrypted rooms: `e2ee` (Olm and Megolm, by our copy of vodozemac). Without it (a
//! [`State::apply_sync`] with no [`e2ee::Crypto`]) their lines are shown as encrypted.
//!
//! - this file: rooms, their lines, what a sync changes, the Markdown a room is shown as
//! - `account`: the accounts file (`matrix.txt`)
//! - `e2ee`: this device's keys, room keys, reading and writing encrypted lines
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod account;
pub mod e2ee;
pub mod keys;
pub mod ssss;
pub mod verify;
pub mod xsign;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod e2ee_tests;
#[cfg(test)]
mod ssss_tests;
#[cfg(test)]
mod xsign_tests;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use ircchat::{escape, find_links};
use mastoapi::json::J;

/// Lines kept for each room.
pub const KEEP: usize = 150;
/// How long the server may hold a sync (ms): under the network's own time limit.
pub const SYNC_WAIT: u32 = 25_000;

/// `s` as a JSON string, quotes included.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A part of a path or query, percent-encoded (room ids hold '!' and ':').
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

/// "@sam:example.org" as ("sam", "example.org"); None if it is not a Matrix ID.
pub fn split_id(id: &str) -> Option<(&str, &str)> {
    let rest = id.strip_prefix('@')?;
    let (local, server) = rest.split_once(':')?;
    (!local.is_empty() && !server.is_empty() && !server.contains('/')).then_some((local, server))
}

/// Where to ask for the homeserver: the well-known file of the ID's server.
pub fn well_known_url(server: &str) -> String {
    format!("https://{}/.well-known/matrix/client", server)
}

/// The homeserver's address from the well-known answer, without a slash at the end.
pub fn base_from_well_known(body: &[u8]) -> Option<String> {
    let u = J::new(body).get("m.homeserver").get("base_url").text();
    let u = u.trim().trim_end_matches('/');
    (u.starts_with("https://") || u.starts_with("http://")).then(|| u.to_string())
}

/// The password sign-in's body.
pub fn login_body(user: &str, password: &str, device_name: &str) -> String {
    format!(
        "{{\"type\": \"m.login.password\", \"identifier\": {{\"type\": \"m.id.user\", \"user\": {}}}, \"password\": {}, \"initial_device_display_name\": {}}}",
        quote(user),
        quote(password),
        quote(device_name)
    )
}

/// What a sign-in gives: (access token, user id, device id).
pub fn parse_login(body: &[u8]) -> Option<(String, String, String)> {
    let j = J::new(body);
    let t = j.get("access_token").text();
    let u = j.get("user_id").text();
    (!t.is_empty() && !u.is_empty()).then(|| (t, u, j.get("device_id").text()))
}

/// The server's error (`{"errcode": ..., "error": ...}`): (code, words).
pub fn parse_error(body: &[u8]) -> (String, String) {
    let j = J::new(body);
    (j.get("errcode").text(), j.get("error").text())
}

/// The sync's filter, written into its address: few lines a room, members loaded lazily, no
/// presence or account data.
pub fn sync_path(since: Option<&str>, wait_ms: u32) -> String {
    let filter = "{\"room\":{\"timeline\":{\"limit\":30},\"state\":{\"lazy_load_members\":true},\"ephemeral\":{\"types\":[]}},\"presence\":{\"types\":[]},\"account_data\":{\"types\":[]}}";
    let mut p = format!("/_matrix/client/v3/sync?filter={}", encode(filter));
    if let Some(s) = since {
        p.push_str(&format!("&since={}&timeout={}", encode(s), wait_ms));
    } else {
        p.push_str("&timeout=0");
    }
    p
}

pub fn send_path(room: &str, txn: &str) -> String {
    format!("/_matrix/client/v3/rooms/{}/send/m.room.message/{}", encode(room), encode(txn))
}

/// Any room event of type `kind`.
pub fn send_event_path(room: &str, kind: &str, txn: &str) -> String {
    format!("/_matrix/client/v3/rooms/{}/send/{}/{}", encode(room), encode(kind), encode(txn))
}

pub fn messages_path(room: &str, from: &str) -> String {
    format!("/_matrix/client/v3/rooms/{}/messages?dir=b&limit=30&from={}", encode(room), encode(from))
}

pub fn receipt_path(room: &str, event: &str) -> String {
    format!("/_matrix/client/v3/rooms/{}/receipt/m.read/{}", encode(room), encode(event))
}

pub fn join_path(room: &str) -> String {
    format!("/_matrix/client/v3/rooms/{}/join", encode(room))
}

/// Joining by an alias ("#room:server") or an id.
pub fn join_alias_path(room: &str) -> String {
    format!("/_matrix/client/v3/join/{}", encode(room))
}

/// Who a token belongs to: (user id, device id).
pub fn parse_whoami(body: &[u8]) -> Option<(String, String)> {
    let j = J::new(body);
    let u = j.get("user_id").text();
    (!u.is_empty()).then(|| (u, j.get("device_id").text()))
}

pub fn leave_path(room: &str) -> String {
    format!("/_matrix/client/v3/rooms/{}/leave", encode(room))
}

/// A message's body: text, or "/me" as an emote.
pub fn message_body(text: &str) -> String {
    match text.strip_prefix("/me ") {
        Some(t) => format!("{{\"msgtype\": \"m.emote\", \"body\": {}}}", quote(t)),
        None => format!("{{\"msgtype\": \"m.text\", \"body\": {}}}", quote(text)),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Said,
    Did,
    Notice,
    /// A picture, file, sound or video: its name.
    Shared(String),
    /// Encrypted: can't be read here.
    Sealed,
    /// Encrypted, its key not here (yet): read when it comes.
    Waiting,
    /// Joined, left, renamed, a topic: words of their own.
    Info,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub sender: String,
    pub ts: u64,
    pub what: What,
    pub text: String,
    /// Names the user (their name or ID in the text).
    pub mention: bool,
    /// Encrypted, from a device its trusted sender has not verified (or not theirs at all).
    pub unsure: bool,
    /// Read with a key from the server's backup: who wrote it can't be shown.
    pub backup: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Room {
    pub id: String,
    pub name: String,
    pub alias: String,
    pub topic: String,
    /// Other members' names from the summary, for a room without a name.
    pub heroes: Vec<String>,
    pub encrypted: bool,
    /// Its encrypted lines are read here (the sync had an [`e2ee::Crypto`]).
    pub e2ee: bool,
    pub invited: bool,
    /// Who invited the user, for an invitation.
    pub inviter: String,
    pub lines: Vec<Line>,
    /// Display names by user ID.
    pub names: BTreeMap<String, String>,
    pub unread: u32,
    pub highlights: u32,
    /// Where older lines start (`messages?from=`), "" when there are none.
    pub older: String,
    /// The last line marked read on the server.
    pub read: String,
}

impl Room {
    /// The name shown: its name, else its alias, else who is in it.
    pub fn title(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        if !self.alias.is_empty() {
            return self.alias.clone();
        }
        if !self.heroes.is_empty() {
            let v: Vec<String> = self.heroes.iter().map(|h| self.who(h)).collect();
            return v.join(", ");
        }
        "Empty room".to_string()
    }

    /// A member's display name, or their ID's local part.
    pub fn who(&self, user: &str) -> String {
        match self.names.get(user) {
            Some(n) if !n.is_empty() => n.clone(),
            _ => split_id(user).map_or(user, |(l, _)| l).to_string(),
        }
    }

    /// Adds lines not already there (by id), oldest first, keeping the last `KEEP`.
    fn add(&mut self, lines: Vec<Line>, at_start: bool) {
        let mut fresh: Vec<Line> = lines.into_iter().filter(|l| l.id.is_empty() || !self.lines.iter().any(|x| x.id == l.id)).collect();
        if at_start {
            fresh.append(&mut self.lines);
            self.lines = fresh;
            self.lines.truncate(KEEP * 2);
        } else {
            self.lines.append(&mut fresh);
            if self.lines.len() > KEEP {
                let cut = self.lines.len() - KEEP;
                self.lines.drain(..cut);
            }
        }
    }

    /// The newest line's event id, for the read receipt.
    pub fn newest(&self) -> Option<&str> {
        self.lines.iter().rev().find(|l| !l.id.is_empty()).map(|l| l.id.as_str())
    }
}

/// Reads a state event into the room; true if it was one we keep.
fn take_state(room: &mut Room, e: &J) -> bool {
    let c = e.get("content");
    match e.get("type").text().as_str() {
        "m.room.name" => room.name = c.get("name").text(),
        "m.room.canonical_alias" => room.alias = c.get("alias").text(),
        "m.room.topic" => room.topic = c.get("topic").text(),
        "m.room.encryption" => room.encrypted = true,
        "m.room.member" => {
            let who = e.get("state_key").text();
            let name = c.get("displayname").text();
            if !who.is_empty() {
                room.names.insert(who, name);
            }
        }
        _ => return false,
    }
    true
}

/// What reading an event gave: itself, read (decrypted), waiting for its key, or unreadable.
enum Read {
    Plain,
    Read(String),
    Waiting,
    Sealed,
}

/// Encrypted events read with `crypto` (those whose key has not come are kept by it).
fn read_all(room: &str, events: &[J], mut crypto: Option<&mut e2ee::Crypto>) -> Vec<Read> {
    events
        .iter()
        .map(|e| {
            if e.get("type").text() != "m.room.encrypted" {
                if let Some(c) = crypto.as_deref_mut() {
                    c.room_event(room, e);
                }
                return Read::Plain;
            }
            let Some(c) = crypto.as_deref_mut() else { return Read::Sealed };
            match c.decrypt(room, e) {
                Ok(s) => {
                    c.room_event(room, &J::new(s.as_bytes()));
                    Read::Read(s)
                }
                Err(e2ee::Unread::NoKey) => {
                    c.wait(room, e);
                    Read::Waiting
                }
                Err(e2ee::Unread::Bad) => Read::Sealed,
            }
        })
        .collect()
}

fn line_read(room: &Room, e: &J, read: &Read, me: &str, my_name: &str) -> Option<Line> {
    match read {
        Read::Plain | Read::Sealed => line_of(room, e, me, my_name),
        Read::Read(s) => line_of(room, &J::new(s.as_bytes()), me, my_name),
        Read::Waiting => line_of(room, e, me, my_name).map(|l| Line { what: What::Waiting, ..l }),
    }
}

/// A timeline event as a line (None for what isn't shown: reactions, edits, redactions).
fn line_of(room: &Room, e: &J, me: &str, my_name: &str) -> Option<Line> {
    let kind = e.get("type").text();
    let sender = e.get("sender").text();
    let c = e.get("content");
    let ts = e.get("origin_server_ts").literal().parse::<u64>().unwrap_or(0);
    let id = e.get("event_id").text();
    let (what, text) = match kind.as_str() {
        "m.room.message" if c.get("msgtype").text() == "m.key.verification.request" => {
            (What::Info, format!("{} asked {} to verify", room.who(&sender), room.who(&c.get("to").text())))
        }
        "m.room.message" => {
            if !c.get("m.relates_to").get("rel_type").text().is_empty() && c.get("m.new_content").is_object() {
                return None; // an edit: the original is shown
            }
            let body = c.get("body").text();
            match c.get("msgtype").text().as_str() {
                "m.emote" => (What::Did, body),
                "m.notice" => (What::Notice, body),
                "m.image" | "m.file" | "m.audio" | "m.video" => (What::Shared(body.clone()), body),
                _ => (What::Said, body),
            }
        }
        "m.room.encrypted" => (What::Sealed, String::new()),
        "m.room.member" => {
            let who = e.get("state_key").text();
            let name = {
                let n = c.get("displayname").text();
                if n.is_empty() { room.who(&who) } else { n }
            };
            let t = match c.get("membership").text().as_str() {
                "join" => format!("{} joined", name),
                "leave" if who == sender => format!("{} left", name),
                "leave" => format!("{} was removed", name),
                "invite" => format!("{} was invited", name),
                "ban" => format!("{} was banned", name),
                _ => return None,
            };
            (What::Info, t)
        }
        "m.room.name" => (What::Info, format!("{} named the room {}", room.who(&sender), c.get("name").text())),
        "m.room.topic" => (What::Info, format!("{} set the topic: {}", room.who(&sender), c.get("topic").text())),
        "m.room.encryption" => (What::Info, "Messages here are encrypted from now on.".to_string()),
        _ => return None,
    };
    if e.get("unsigned").get("redacted_because").is_object() {
        return Some(Line { id, sender, ts, what: What::Info, text: "(deleted)".into(), mention: false, unsure: false, backup: false });
    }
    let low = text.to_lowercase();
    let mention = sender != me
        && matches!(what, What::Said | What::Did)
        && ((!my_name.is_empty() && low.contains(&my_name.to_lowercase())) || (!me.is_empty() && low.contains(&me.to_lowercase())));
    let unsure = e.get("almanac_unsure").truth();
    let backup = e.get("almanac_backup").truth();
    Some(Line { id, sender, ts, what, text, mention, unsure, backup })
}

/// The account's rooms and where the sync is.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub me: String,
    pub rooms: Vec<Room>,
    pub next_batch: String,
}

/// What a sync brought.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct News {
    /// Rooms with new lines, by id.
    pub changed: Vec<String>,
    /// New lines that name the user.
    pub mentions: u32,
    /// New invitations.
    pub invites: u32,
    /// The answer held nothing new (the same batch): wait before asking again.
    pub idle: bool,
    /// Room keys that came (encrypted rooms).
    pub room_keys: u32,
}

impl State {
    pub fn new(me: &str) -> State {
        State { me: me.to_string(), ..Default::default() }
    }

    pub fn room(&self, id: &str) -> Option<&Room> {
        self.rooms.iter().find(|r| r.id == id)
    }

    fn room_mut(&mut self, id: &str) -> &mut Room {
        if let Some(i) = self.rooms.iter().position(|r| r.id == id) {
            return &mut self.rooms[i];
        }
        self.rooms.push(Room { id: id.to_string(), ..Default::default() });
        self.rooms.last_mut().unwrap()
    }

    /// My display name in a room (for mentions).
    fn my_name(&self, room: &Room) -> String {
        room.names.get(&self.me).cloned().unwrap_or_else(|| split_id(&self.me).map_or("", |(l, _)| l).to_string())
    }

    /// Takes in a sync's answer.
    pub fn apply_sync(&mut self, body: &[u8]) -> Option<News> {
        self.apply_sync_with(body, None)
    }

    /// Takes in a sync's answer, reading encrypted lines with `crypto` (its to-device events
    /// and key counts too).
    pub fn apply_sync_with(&mut self, body: &[u8], mut crypto: Option<&mut e2ee::Crypto>) -> Option<News> {
        let j = J::new(body);
        let batch = j.get("next_batch").text();
        if batch.is_empty() {
            return None;
        }
        let mut news = News { idle: batch == self.next_batch, ..Default::default() };
        if let Some(c) = crypto.as_deref_mut() {
            let took = c.take_sync(&j);
            news.room_keys = took.room_keys;
        }
        let rooms = j.get("rooms");
        for (id, r) in members(rooms.get("join")) {
            let first = self.room(&id).is_none();
            let me = self.me.clone();
            let room = self.room_mut(&id);
            room.invited = false;
            for e in r.get("state").get("events").items() {
                take_state(room, &e);
            }
            let s = r.get("summary");
            let heroes: Vec<String> = s.get("m.heroes").items().map(|h| h.text()).collect();
            if !heroes.is_empty() {
                room.heroes = heroes;
            }
            let tl = r.get("timeline");
            let events: Vec<J> = tl.get("events").items().collect();
            for e in &events {
                if !e.get("state_key").is_null() {
                    take_state(room, e);
                    if e.get("type").text() == "m.room.member" {
                        if let Some(c) = crypto.as_deref_mut() {
                            c.forget_members(&id);
                        }
                    }
                }
            }
            room.e2ee = crypto.is_some();
            let read = read_all(&id, &events, crypto.as_deref_mut());
            if first || tl.get("limited").truth() {
                let p = tl.get("prev_batch").text();
                if !p.is_empty() {
                    room.older = p;
                }
            }
            let my_name = {
                let r: &Room = room;
                r.names.get(&me).cloned().unwrap_or_else(|| split_id(&me).map_or("", |(l, _)| l).to_string())
            };
            let lines: Vec<Line> = events.iter().zip(&read).filter_map(|(e, x)| line_read(room, e, x, &me, &my_name)).collect();
            let before = room.lines.len();
            let had: Vec<String> = room.lines.iter().map(|l| l.id.clone()).collect();
            let new_mentions = lines.iter().filter(|l| l.mention && !had.contains(&l.id)).count() as u32;
            room.add(lines, false);
            let n = r.get("unread_notifications");
            if n.is_object() {
                room.unread = n.get("notification_count").literal().parse().unwrap_or(room.unread);
                room.highlights = n.get("highlight_count").literal().parse().unwrap_or(room.highlights);
            }
            if room.lines.len() != before || room.lines.last().map(|l| &l.id) != had.last() {
                news.changed.push(id.clone());
            }
            if !first {
                news.mentions += new_mentions;
            }
        }
        for (id, r) in members(rooms.get("invite")) {
            let me = self.me.clone();
            let known = self.room(&id).is_some_and(|x| x.invited);
            let room = self.room_mut(&id);
            room.invited = true;
            for e in r.get("invite_state").get("events").items() {
                take_state(room, &e);
                if e.get("type").text() == "m.room.member" && e.get("state_key").text() == me {
                    room.inviter = e.get("sender").text();
                }
            }
            if !known {
                news.invites += 1;
                news.changed.push(id.clone());
            }
        }
        for (id, _) in members(rooms.get("leave")) {
            self.rooms.retain(|r| r.id != id);
            news.changed.push(id);
        }
        if let Some(c) = crypto {
            self.read_waiting(c, &mut news);
        }
        self.next_batch = batch;
        Some(news)
    }

    /// Lines that waited for their key, read now (a key came outside a sync: from the backup
    /// or another device): the rooms changed.
    pub fn read_waiting_now(&mut self, c: &mut e2ee::Crypto) -> Vec<String> {
        let mut news = News::default();
        self.read_waiting(c, &mut news);
        news.changed
    }

    /// Lines that waited for their key, read now that it came.
    fn read_waiting(&mut self, c: &mut e2ee::Crypto, news: &mut News) {
        for (room_id, ev) in c.retry() {
            let me = self.me.clone();
            let Some(i) = self.rooms.iter().position(|r| r.id == room_id) else { continue };
            let my_name = self.my_name(&self.rooms[i]);
            let room = &mut self.rooms[i];
            let e = J::new(ev.as_bytes());
            let Some(line) = line_of(room, &e, &me, &my_name) else { continue };
            if let Some(l) = room.lines.iter_mut().find(|l| l.id == line.id) {
                *l = line;
                if !news.changed.contains(&room_id) {
                    news.changed.push(room_id.clone());
                }
            }
        }
    }

    /// A line of one's own, sent (its event id from the answer), shown before the sync brings
    /// it back (which then finds it there).
    pub fn add_own(&mut self, room_id: &str, event_id: &str, text: &str, ts: u64) {
        let me = self.me.clone();
        let Some(room) = self.rooms.iter_mut().find(|r| r.id == room_id) else { return };
        let (what, text) = match text.strip_prefix("/me ") {
            Some(t) => (What::Did, t.to_string()),
            None => (What::Said, text.to_string()),
        };
        room.add(alloc::vec![Line { id: event_id.to_string(), sender: me, ts, what, text, mention: false, unsure: false, backup: false }], false);
    }

    /// Takes in older lines (`messages?dir=b`).
    pub fn apply_older(&mut self, room_id: &str, body: &[u8]) -> usize {
        self.apply_older_with(room_id, body, None)
    }

    /// Takes in older lines, reading encrypted ones with `crypto`.
    pub fn apply_older_with(&mut self, room_id: &str, body: &[u8], crypto: Option<&mut e2ee::Crypto>) -> usize {
        let j = J::new(body);
        let me = self.me.clone();
        let Some(i) = self.rooms.iter().position(|r| r.id == room_id) else { return 0 };
        let my_name = self.my_name(&self.rooms[i]);
        let room = &mut self.rooms[i];
        for e in j.get("state").items() {
            take_state(room, &e);
        }
        let events: Vec<J> = j.get("chunk").items().collect();
        let read = read_all(room_id, &events, crypto);
        let mut lines: Vec<Line> = events.iter().zip(&read).filter_map(|(e, x)| line_read(room, e, x, &me, &my_name)).collect();
        lines.reverse(); // they come newest first
        let n = lines.len();
        room.add(lines, true);
        room.older = j.get("end").text();
        n
    }

    /// Rooms in the order shown: invitations, then those with mentions, then unread, then by
    /// the newest line.
    pub fn order(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.rooms.len()).collect();
        v.sort_by_key(|&i| {
            let r = &self.rooms[i];
            let newest = r.lines.last().map_or(0, |l| l.ts);
            (!r.invited, r.highlights == 0, r.unread == 0, u64::MAX - newest, r.title().to_lowercase())
        });
        v
    }
}

/// An object's members as (name, value).
fn members(j: J) -> Vec<(String, J)> {
    j.members().collect()
}

/// A room's lines as the text view's Markdown, a line each; `times` puts the time (minutes
/// of the day, from `minute_of`) before each.
pub fn render(room: &Room, times: bool, minute_of: impl Fn(u64) -> i32) -> String {
    let mut out: Vec<String> = Vec::new();
    if room.encrypted && room.e2ee {
        out.push("{s|Messages in this room are end-to-end encrypted.}".to_string());
    } else if room.encrypted {
        out.push("{s|Messages in this room are encrypted: Chat can't read or send them here.}".to_string());
    }
    for l in &room.lines {
        let mut s = String::new();
        if times && l.ts > 0 {
            s.push_str(&format!("{{s|{}}} ", ircchat::clock(minute_of(l.ts))));
        }
        let who = escape(&room.who(&l.sender));
        let text = linked(&l.text);
        match &l.what {
            What::Said if l.mention => s.push_str(&format!("**{}: {}**", who, text)),
            What::Said => s.push_str(&format!("**{}:** {}", who, text)),
            What::Did => s.push_str(&format!("{{i|* {} {}}}", who, text)),
            What::Notice => s.push_str(&format!("**{}:** {{s|{}}}", who, text)),
            What::Shared(name) => s.push_str(&format!("**{}:** {{i|shared {}}}", who, escape(name))),
            What::Sealed if room.e2ee => s.push_str(&format!("**{}:** {{s|(encrypted: can't be read on this device)}}", who)),
            What::Sealed => s.push_str(&format!("**{}:** {{s|(encrypted)}}", who)),
            What::Waiting => s.push_str(&format!("**{}:** {{s|(encrypted: waiting for its key)}}", who)),
            What::Info => s.push_str(&format!("{{s|{}}}", escape(&l.text))),
        }
        if l.unsure {
            s.push_str(" {s|(unverified device)}");
        } else if l.backup {
            s.push_str(" {s|(key from backup)}");
        }
        if !times && (s.starts_with(['#', '>', '-', '+', ':']) || s.starts_with(|c: char| c.is_ascii_digit())) {
            s.insert(0, '\\');
        }
        out.push(s);
    }
    if out.is_empty() {
        out.push("{s|Nothing said here yet.}".to_string());
    }
    out.join("\\\n")
}

/// Web addresses as links; the rest escaped. Room aliases are left as text.
fn linked(text: &str) -> String {
    let mut s = String::new();
    let mut at = 0;
    for (a, b, target) in find_links(text) {
        if !target.contains("://") {
            continue;
        }
        s.push_str(&escape(&text[at..a]));
        let shown = escape(&text[a..b]).replace("](", "]\\(");
        s.push_str(&format!("[{}]({})", shown, target));
        at = b;
    }
    s.push_str(&escape(&text[at..]));
    s
}
