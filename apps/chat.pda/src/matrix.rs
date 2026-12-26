//! Matrix in Chat: signing in (a password or an access token), the rooms and their lines,
//! invitations, older lines, writing. The accounts are in `matrix.txt`
//! (`matrixapi::account`), their tokens sealed with the same key as Mastodon's (`keys.rs`).
//!
//! While a Matrix account is shown, Chat keeps one sync open: the server holds it until
//! something happens (up to 25 s), and the next goes out when it answers, as the protocol
//! intends. A server that answers at once with nothing new is asked again only after 30 s.
//! Leaving the account closes it: nothing is asked in the background.
//!
//! Encrypted rooms (`matrixapi::e2ee`): each account's device keys, Olm sessions and room keys
//! are in `e2ee-<account>.txt`, encrypted with a key of their own that is sealed like the
//! tokens. Keys go up after a sync when the server is short of them; a line whose key has not
//! come waits and is read when it does. Writing into an encrypted room goes in steps, each
//! when the last is answered: the members, their devices, Olm sessions with new devices, the
//! room's key to each, then the line. A sign-in by token from another app shares that app's
//! device, whose keys Chat does not have: there encrypted rooms stay unreadable.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use matrixapi::account::{self, Account};
use matrixapi::e2ee::{self, Crypto};
use matrixapi::{self as mx, State};
use pda::ctl::{self, style, Kind as Ctl, Rect};
use pda::dialog::{self, Input};
use pda::net::{self, News, Request};
use pda::{AlertKind, Font, Sound};

use crate::mastodon::Masto;
use crate::{bottom, net_words};

const P_ROOM: u16 = 100;
const B_BACK: u16 = 101;
const L_TOPIC: u16 = 102;
const VIEW: u16 = 103;
const F_SAY: u16 = 104;
const B_SEND: u16 = 105;

const MN_OLDER: u16 = 100;
const MN_JOIN: u16 = 101;
const MN_LEAVE: u16 = 102;
const MN_ACCOUNTS: u16 = 103;
const MN_ABOUT: u16 = 104;
const MN_KEYS: u16 = 105;

const FILE: &str = "matrix.txt";
/// After a sync that brought nothing (or failed), the next waits this long (ms).
const IDLE_WAIT: u32 = 30_000;

#[derive(Clone, PartialEq)]
enum Login {
    Password(String),
    Token(String),
}

#[derive(Clone, PartialEq)]
enum Want {
    /// The homeserver's address, for signing in as `user`.
    WellKnown { user: String, login: Login },
    Login { server: String },
    WhoAmI { server: String, token: String },
    Sync,
    Older(String),
    Sent { room: String, text: String },
    Join(String),
    Leave(String),
    /// Encryption: keys up, then the steps of an encrypted line.
    Upload,
    /// Before the first upload: does the server know this device's keys already?
    OwnKeys,
    Members(String),
    Query(String),
    Claim(String),
    Share(String),
    Nothing,
}

pub struct Matrix {
    pub accounts: Vec<Account>,
    other: Vec<String>,
    cur: usize,
    /// The open token of the account shown.
    token: String,
    state: Option<State>,
    shown: bool,
    /// The room shown, by id.
    room: String,
    /// The rooms in the popup's order (indices into the state's rooms).
    order: Vec<usize>,
    asked: Vec<(i32, Want)>,
    /// When the next sync may go (millis), after an idle or failed one.
    sync_at: Option<u32>,
    txn: u32,
    /// The account's encryption, when it can be kept (sealed) and its device is ours.
    crypto: Option<Crypto>,
    /// Its own key, for the saved file.
    crypto_key: [u8; 32],
    /// Encrypted lines waiting for their steps: (room, text).
    outbox: Vec<(String, String)>,
    /// The server was asked whether this device has keys already (before the first upload).
    own_checked: bool,
}

fn fill_random(out: &mut [u8]) -> bool {
    pda::crypto::random_bytes(out).is_ok()
}

/// The account's encryption file.
fn e2ee_file(user: &str) -> String {
    let name: String = user.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    format!("e2ee-{}.txt", name)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

fn unhex(s: &str) -> Option<[u8; 32]> {
    let mut k = [0u8; 32];
    if s.len() != 64 {
        return None;
    }
    for (i, b) in k.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(k)
}

fn say(t: &str) {
    dialog::status(Some(t), 3500);
}

fn utc_ms() -> u64 {
    (pda::time::utc().unwrap_or_else(pda::time::now).max(0) as u64) * 1000
}

/// A line's time as minutes of the device's day.
fn minute_of(ts: u64) -> i32 {
    let off = pda::time::utc().map_or(0, |u| pda::time::now() - u);
    ((ts / 1000) as i64 + off).rem_euclid(86400) as i32 / 60
}

impl Matrix {
    pub fn load() -> Matrix {
        e2ee::set_random_source(fill_random);
        let (accounts, other) = account::parse(&pda::fs::read_to_string(FILE).unwrap_or_default());
        Matrix {
            accounts,
            other,
            cur: 0,
            token: String::new(),
            state: None,
            shown: false,
            room: String::new(),
            order: Vec::new(),
            asked: Vec::new(),
            sync_at: None,
            txn: 0,
            crypto: None,
            crypto_key: [0; 32],
            outbox: Vec::new(),
            own_checked: false,
        }
    }

    // ---- encryption's file ----

    /// The account's encryption read (or made: a new device's keys). None when it can't be
    /// kept sealed, or the file is another device's (signed in again).
    fn open_crypto(&mut self, masto: &mut Masto, user: &str, device: &str) {
        self.crypto = None;
        self.outbox.clear();
        self.own_checked = false;
        if device.is_empty() {
            return;
        }
        let tag = format!("matrix-e2ee:{}", user);
        let file = e2ee_file(user);
        let text = pda::fs::read_to_string(&file).unwrap_or_default();
        if let Some((sealed, rest)) = text.split_once('\n') {
            let key = masto.open_token(&tag, sealed).and_then(|k| unhex(&k));
            if let Some(key) = key {
                if let Some(c) = Crypto::load(rest, &key) {
                    if c.device() == device && c.user() == user {
                        self.crypto_key = key;
                        self.crypto = Some(c);
                        return;
                    }
                }
            } else if !text.is_empty() {
                say("This account's encryption keys can't be opened here: new ones are made.");
            }
        }
        let mut key = [0u8; 32];
        if !fill_random(&mut key) {
            return;
        }
        let Some(sealed) = masto.seal_token(&tag, &hex(&key)) else { return };
        self.crypto_key = key;
        self.crypto = Some(Crypto::new(user, device));
        self.save_crypto_as(&sealed);
    }

    fn save_crypto_as(&mut self, sealed: &str) {
        let Some(c) = self.crypto.as_mut() else { return };
        c.take_dirty();
        let text = format!("{}\n{}", sealed, c.save(&self.crypto_key));
        if pda::fs::write(&e2ee_file(c.user()), text).is_err() {
            say("The encryption keys could not be saved: is the card in?");
        }
    }

    /// Saves the encryption if it changed.
    fn save_crypto(&mut self) {
        let Some(c) = self.crypto.as_mut() else { return };
        if !c.take_dirty() {
            return;
        }
        let file = e2ee_file(c.user());
        let old = pda::fs::read_to_string(&file).unwrap_or_default();
        let sealed = old.split_once('\n').map(|(s, _)| s.to_string()).unwrap_or_default();
        if sealed.is_empty() {
            return;
        }
        self.save_crypto_as(&sealed);
    }

    /// Sends this device's keys if the server is short of them.
    fn upload_keys(&mut self) {
        if self.asked.iter().any(|a| matches!(a.1, Want::Upload | Want::OwnKeys)) {
            return;
        }
        let Some(c) = self.crypto.as_ref() else { return };
        if !c.published() && !self.own_checked {
            let b = c.own_query_body();
            self.ask("POST", e2ee::QUERY_PATH, &b, Want::OwnKeys);
            return;
        }
        let Some(body) = self.crypto.as_mut().and_then(|c| c.upload_body()) else { return };
        self.save_crypto(); // the new keys, before the server has them
        self.ask("POST", e2ee::UPLOAD_PATH, &body, Want::Upload);
    }

    /// The next step for the first encrypted line waiting, or the line itself.
    fn send_step(&mut self) {
        if self.asked.iter().any(|a| matches!(a.1, Want::Members(_) | Want::Query(_) | Want::Claim(_) | Want::Share(_))) {
            return;
        }
        let Some((room, text)) = self.outbox.first().cloned() else { return };
        let Some(c) = self.crypto.as_mut() else {
            self.outbox.clear();
            return;
        };
        if !c.knows_members(&room) {
            self.ask("GET", &e2ee::members_path(&room), "", Want::Members(room));
            return;
        }
        if let Some(b) = c.query_body(&room) {
            self.ask("POST", e2ee::QUERY_PATH, &b, Want::Query(room));
            return;
        }
        if let Some(b) = c.claim_body(&room) {
            self.ask("POST", e2ee::CLAIM_PATH, &b, Want::Claim(room));
            return;
        }
        if let Some(b) = c.share_body(&room, utc_ms()) {
            self.save_crypto();
            self.txn += 1;
            let path = e2ee::to_device_path(&format!("almanac{}-{}", pda::time::millis(), self.txn));
            self.ask("PUT", &path, &b, Want::Share(room));
            return;
        }
        self.outbox.remove(0);
        let Some(content) = c.encrypt(&room, "m.room.message", &mx::message_body(&text)) else {
            return say("The line could not be encrypted.");
        };
        self.save_crypto(); // before it goes: the room key's count must not go back
        self.txn += 1;
        let path = e2ee::send_encrypted_path(&room, &format!("almanac{}-{}", pda::time::millis(), self.txn));
        self.ask("PUT", &path, &content, Want::Sent { room, text });
        self.send_step();
    }

    fn save(&self) {
        if pda::fs::write(FILE, account::text(&self.accounts, &self.other)).is_err() {
            say("The account could not be saved: is the card in?");
        }
    }

    pub fn shown(&self) -> bool {
        self.shown
    }

    /// Another part of Chat is shown: the sync and the rest are closed.
    pub fn leave(&mut self) {
        for (id, _) in self.asked.drain(..) {
            net::close(id);
        }
        self.shown = false;
        self.sync_at = None;
    }

    /// Milliseconds until the next sync may go, while one is waited for.
    pub fn due(&self) -> Option<u32> {
        let at = self.sync_at?;
        let d = at.wrapping_sub(pda::time::millis());
        Some(if d > IDLE_WAIT { 0 } else { d })
    }

    pub fn timer(&mut self) {
        if self.due() == Some(0) {
            self.sync_at = None;
            self.sync();
        }
    }

    fn server(&self) -> String {
        self.accounts.get(self.cur).map(|a| a.server.clone()).unwrap_or_default()
    }

    /// A request to the homeserver (or to `server` with `token` while signing in).
    fn ask(&mut self, method: &str, path: &str, body: &str, want: Want) -> bool {
        let (server, token) = match &want {
            Want::Login { server } => (server.clone(), String::new()),
            Want::WhoAmI { server, token } => (server.clone(), token.clone()),
            _ => (self.server(), self.token.clone()),
        };
        let url = if let Want::WellKnown { user, .. } = &want {
            mx::well_known_url(mx::split_id(user).map_or("", |(_, s)| s))
        } else {
            format!("{}{}", server, path)
        };
        let auth = format!("Bearer {}", token);
        let mut req = Request::new(method, &url).max_bytes(net::BODY_MAX);
        if !token.is_empty() {
            req = req.header("Authorization", &auth);
        }
        if !body.is_empty() || method != "GET" {
            req = req.header("Content-Type", "application/json").body(body.as_bytes());
        }
        match req.send() {
            Ok(id) => {
                self.asked.push((id, want));
                true
            }
            Err(pda::Error::Denied) => {
                pda::alert(AlertKind::Error, "Matrix", "Chat is not allowed to use the network. Allow it from the launcher: hold its icon, then Info.", "OK");
                false
            }
            Err(_) => {
                say("The request could not be sent.");
                false
            }
        }
    }

    fn sync(&mut self) {
        if !self.shown || self.asked.iter().any(|a| a.1 == Want::Sync) {
            return;
        }
        let since = self.state.as_ref().map(|s| s.next_batch.clone()).filter(|b| !b.is_empty());
        let path = mx::sync_path(since.as_deref(), mx::SYNC_WAIT);
        if !self.ask("GET", &path, "", Want::Sync) {
            self.sync_at = Some(pda::time::millis().wrapping_add(IDLE_WAIT));
        }
    }

    // ---- accounts ----

    pub fn new_account(&mut self, masto: &mut Masto) {
        if !masto.unlock_keys() {
            return;
        }
        let Some(t) = dialog::prompt("Matrix Account", "Matrix ID (@name:server):", "", Input::Text, 120) else { return };
        let t = t.trim();
        let user = if t.starts_with('@') { t.to_string() } else { format!("@{}", t) };
        if mx::split_id(&user).is_none() {
            pda::alert(AlertKind::Info, "Matrix Account", "Give your Matrix ID, such as @sam:matrix.org.", "OK");
            return;
        }
        let how = pda::alert(
            AlertKind::Confirm,
            "Matrix Account",
            "Sign in with your password, or with an access token from another Matrix app (in its settings, under Help or Advanced)?",
            "Password|Token|Cancel",
        );
        let login = match how {
            Some(0) => match dialog::prompt("Matrix Account", "Password:", "", Input::Password, 200) {
                Some(p) if !p.is_empty() => Login::Password(p),
                _ => return,
            },
            Some(1) => match dialog::prompt("Matrix Account", "Access token:", "", Input::Password, 400) {
                Some(p) if !p.trim().is_empty() => Login::Token(p.trim().to_string()),
                _ => return,
            },
            _ => return,
        };
        if self.ask("GET", "", "", Want::WellKnown { user, login }) {
            dialog::status(Some("Finding the server..."), 0);
        }
    }

    /// The homeserver is known: signs in there.
    fn sign_in(&mut self, user: String, server: String, login: Login) {
        match login {
            Login::Password(p) => {
                let local = mx::split_id(&user).map_or("", |(l, _)| l).to_string();
                let body = mx::login_body(&local, &p, "Almanac Chat");
                if self.ask("POST", "/_matrix/client/v3/login", &body, Want::Login { server }) {
                    dialog::status(Some("Signing in..."), 0);
                }
            }
            Login::Token(t) => {
                self.ask("GET", "/_matrix/client/v3/account/whoami", "", Want::WhoAmI { server, token: t });
            }
        }
    }

    fn signed_in(&mut self, masto: &mut Masto, user: String, server: String, device: String, token: String) {
        let sealed = masto.seal_token(&format!("matrix:{}", user), &token);
        if sealed.is_none() {
            say("The token could not be sealed, so it is kept only until Chat closes.");
        }
        let a = Account { user: user.clone(), server, device, token: sealed.unwrap_or_default() };
        let k = match self.accounts.iter().position(|x| x.user == user) {
            Some(k) => {
                self.accounts[k] = a;
                k
            }
            None => {
                self.accounts.push(a);
                self.accounts.len() - 1
            }
        };
        self.save();
        self.cur = k;
        self.token = token;
        self.state = Some(State::new(&user));
        let device = self.accounts[k].device.clone();
        self.open_crypto(masto, &user, &device);
        self.show();
    }

    /// Opens account `k`. False: the list stays.
    pub fn open(&mut self, k: usize, masto: &mut Masto) -> bool {
        if !masto.unlock_keys() {
            return false;
        }
        let Some(a) = self.accounts.get(k).cloned() else { return false };
        let token = if a.token.is_empty() { None } else { masto.open_token(&format!("matrix:{}", a.user), &a.token) };
        let Some(token) = token.or_else(|| (self.cur == k && !self.token.is_empty()).then(|| self.token.clone())) else {
            let q = "This account's token can't be opened here (or was never kept). Sign in again?";
            if pda::alert(AlertKind::Info, "Matrix", q, "Sign In|Cancel") == Some(0) {
                self.new_account(masto);
            }
            return false;
        };
        if self.cur != k || self.state.is_none() {
            self.state = Some(State::new(&a.user));
            self.room.clear();
            self.open_crypto(masto, &a.user, &a.device);
        }
        self.cur = k;
        self.token = token;
        self.show();
        true
    }

    pub fn sign_out(&mut self, k: usize) -> bool {
        let Some(a) = self.accounts.get(k).cloned() else { return false };
        let q = format!("Sign out of {}? Its rooms stay as they are on the server.", a.user);
        if pda::alert(AlertKind::Confirm, "Sign Out", &q, "Sign Out|Cancel") != Some(0) {
            return false;
        }
        if self.cur == k && !self.token.is_empty() {
            self.ask("POST", "/_matrix/client/v3/logout", "{}", Want::Nothing); // the server forgets the token
            self.token.clear();
            self.state = None;
            self.crypto = None;
            self.outbox.clear();
        }
        // The device is gone with the sign-in: its keys too.
        let _ = pda::fs::remove(&e2ee_file(&a.user));
        self.accounts.remove(k);
        self.cur = 0;
        self.save();
        true
    }

    // ---- the screen ----

    fn menus(&self) {
        pda::menu::clear();
        for (m, id, label, key) in [
            ("Matrix", MN_OLDER, "Older Messages", Some('O')),
            ("Matrix", MN_JOIN, "Join a Room...", Some('J')),
            ("Matrix", MN_LEAVE, "Leave Room...", None),
            ("Matrix", MN_ACCOUNTS, "Accounts", None),
            ("Options", MN_KEYS, "Encryption...", None),
            ("Options", MN_ABOUT, "About Chat", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
    }

    fn show(&mut self) {
        self.shown = true;
        self.menus();
        ctl::clear();
        let s = pda::screen();
        let fh = Font::Std.height() + 2;
        let bw = pda::text_width(Font::Std, "Back") + 14;
        let _ = ctl::add(P_ROOM, Ctl::Popup, Rect::new(2, 19, s.width - bw - 10, fh), "", 0);
        let _ = ctl::add(B_BACK, Ctl::Button, Rect::new(s.width - bw - 2, 18, bw, fh + 2), "Back", 0);
        let sh = Font::Small.height() + 1;
        let _ = ctl::add(L_TOPIC, Ctl::Label, Rect::new(3, 20 + fh + 2, s.width - 6, sh), "", 0);
        let _ = ctl::set_font(L_TOPIC, Font::Small);
        let _ = ctl::set_style(L_TOPIC, style::LABEL_MIDDLE);
        let top = 20 + fh + 2 + sh + 2;
        let _ = ctl::add(VIEW, Ctl::TextView, Rect::new(2, top, s.width - 4, bottom() - top - 2), "", 0);
        let sw = pda::text_width(Font::Std, "Send") + 14;
        let _ = ctl::field(F_SAY, Rect::new(3, bottom() + 4, s.width - sw - 12, fh), 1000, "", 0);
        let _ = ctl::set_hint(F_SAY, "Say something");
        let _ = ctl::add(B_SEND, Ctl::Button, Rect::new(s.width - sw - 2, bottom() + 2, sw, fh + 2), "Send", 0);
        let _ = ctl::set_style(B_SEND, style::BUTTON_DEFAULT);
        let user = self.accounts.get(self.cur).map(|a| a.user.clone()).unwrap_or_default();
        pda::title(&user);
        pda::form_draw();
        self.refresh(true);
        let _ = ctl::focus(F_SAY);
        if self.state.as_ref().is_some_and(|s| s.next_batch.is_empty()) {
            dialog::status(Some("Asking the server..."), 0);
        }
        self.sync();
    }

    /// The room shown drawn again; with `all`, the popup and topic too.
    fn refresh(&mut self, all: bool) {
        if !self.shown {
            return;
        }
        let Some(st) = self.state.as_ref() else { return };
        if all {
            self.order = st.order();
            if self.room.is_empty() || st.room(&self.room).is_none() {
                self.room = self.order.iter().map(|&i| &st.rooms[i]).find(|r| !r.invited).map(|r| r.id.clone()).unwrap_or_default();
            }
            let names: Vec<String> = self
                .order
                .iter()
                .map(|&i| {
                    let r = &st.rooms[i];
                    if r.invited {
                        format!("Invited: {}", r.title())
                    } else if r.unread > 0 && r.id != self.room {
                        format!("{} ({})", r.title(), r.unread)
                    } else {
                        r.title()
                    }
                })
                .collect();
            let at = self.order.iter().position(|&i| st.rooms[i].id == self.room);
            let _ = ctl::set_items(P_ROOM, &names);
            let _ = ctl::set_value(P_ROOM, at.map_or(-1, |a| a as i32));
            let _ = ctl::set_text(P_ROOM, at.map_or("No rooms yet", |a| names[a].as_str()));
            ctl::draw(P_ROOM);
        }
        let Some(r) = st.room(&self.room) else {
            let _ = ctl::set_long_text(VIEW, "{s|No rooms yet: join one from the menu (Join a Room).}");
            ctl::draw(VIEW);
            return;
        };
        let times = pda::settings::int("times") == 0;
        let _ = ctl::set_text(L_TOPIC, &r.topic);
        ctl::draw(L_TOPIC);
        let _ = ctl::set_long_text(VIEW, &mx::render(r, times, minute_of));
        let _ = ctl::set_value(VIEW, 1_000_000);
        ctl::draw(VIEW);
        self.mark_read();
    }

    /// Tells the server the room shown is read up to its newest line.
    fn mark_read(&mut self) {
        let Some(st) = self.state.as_mut() else { return };
        let Some(r) = st.rooms.iter_mut().find(|r| r.id == self.room) else { return };
        let Some(newest) = r.newest().map(|s| s.to_string()) else { return };
        if r.read == newest || newest.is_empty() {
            return;
        }
        r.read = newest.clone();
        r.unread = 0;
        r.highlights = 0;
        let path = mx::receipt_path(&self.room, &newest);
        self.ask("POST", &path, "{}", Want::Nothing);
    }

    fn choose_room(&mut self, value: i32) {
        let Some(&i) = usize::try_from(value).ok().and_then(|v| self.order.get(v)) else { return };
        let Some(r) = self.state.as_ref().map(|s| s.rooms[i].clone()) else { return };
        if r.invited {
            self.refresh(true); // the popup shows the room shown while asked
            let who = if r.inviter.is_empty() { "Somebody".to_string() } else { r.who(&r.inviter) };
            let q = format!("{} invited you to {}.", who, r.title());
            match pda::alert(AlertKind::Confirm, "Invitation", &q, "Join|Decline|Later") {
                Some(0) => {
                    self.ask("POST", &mx::join_path(&r.id), "{}", Want::Join(r.id.clone()));
                }
                Some(1) => {
                    self.ask("POST", &mx::leave_path(&r.id), "{}", Want::Leave(r.id.clone()));
                }
                _ => {}
            }
            return self.refresh(true);
        }
        self.room = r.id;
        self.refresh(true);
    }

    fn say_it(&mut self) {
        let text = ctl::field_text(F_SAY);
        let text = text.trim();
        if text.is_empty() || self.room.is_empty() {
            return;
        }
        if self.state.as_ref().and_then(|s| s.room(&self.room)).is_some_and(|r| r.encrypted) {
            if self.crypto.is_none() {
                return say("This room is encrypted, and this sign-in has no keys of Chat's own: it can't send here.");
            }
            self.outbox.push((self.room.clone(), text.to_string()));
            let _ = ctl::set_text(F_SAY, "");
            ctl::draw(F_SAY);
            return self.send_step();
        }
        self.txn += 1;
        let txn = format!("almanac{}-{}", pda::time::millis(), self.txn);
        let path = mx::send_path(&self.room, &txn);
        let room = self.room.clone();
        if self.ask("PUT", &path, &mx::message_body(text), Want::Sent { room, text: text.to_string() }) {
            let _ = ctl::set_text(F_SAY, "");
            ctl::draw(F_SAY);
        }
    }

    fn older(&mut self) {
        let Some(r) = self.state.as_ref().and_then(|s| s.room(&self.room)) else { return };
        if r.older.is_empty() {
            return say("There is nothing older.");
        }
        let path = mx::messages_path(&r.id, &r.older);
        let id = r.id.clone();
        if self.ask("GET", &path, "", Want::Older(id)) {
            dialog::status(Some("Asking for older lines..."), 0);
        }
    }

    fn join_by_name(&mut self) {
        let Some(t) = dialog::prompt("Join a Room", "Room (#name:server):", "", Input::Text, 200) else { return };
        let t = t.trim().to_string();
        if !(t.starts_with('#') || t.starts_with('!')) || !t.contains(':') {
            return say("Give the room's address, such as #almanac:matrix.org.");
        }
        if self.ask("POST", &mx::join_alias_path(&t), "{}", Want::Join(t)) {
            dialog::status(Some("Joining..."), 0);
        }
    }

    fn leave_room(&mut self) {
        let Some(r) = self.state.as_ref().and_then(|s| s.room(&self.room)).cloned() else { return };
        let q = format!("Leave {}?", r.title());
        if pda::alert(AlertKind::Confirm, "Leave Room", &q, "Leave|Cancel") == Some(0) {
            self.ask("POST", &mx::leave_path(&r.id), "{}", Want::Leave(r.id));
        }
    }

    /// A menu item while Matrix is shown; true: back to the accounts.
    pub fn menu(&mut self, id: u16) -> bool {
        match id {
            MN_OLDER => self.older(),
            MN_JOIN => self.join_by_name(),
            MN_LEAVE => self.leave_room(),
            MN_ACCOUNTS => return true,
            MN_ABOUT => {
                pda::alert(AlertKind::Info, "About Chat", "Chat 1.6\nMatrix: rooms, invitations, older lines and writing, encrypted rooms too (with vodozemac, Apache-2.0). Chat asks the server only while a Matrix account is shown.", "OK");
            }
            MN_KEYS => self.keys_info(),
            _ => {}
        }
        false
    }

    /// This device's keys, to compare with what other apps show for it.
    fn keys_info(&mut self) {
        let Some(c) = self.crypto.as_ref() else {
            let t = "This sign-in has no encryption keys of Chat's own (a token from another app, or keys that can't be sealed here), so encrypted rooms can't be read. Sign in with a password to have them.";
            pda::alert(AlertKind::Info, "Encryption", t, "OK");
            return;
        };
        let t = format!(
            "This device: {}\nIts key: {}\n\nOther apps list it under your sessions; the key should match. Lines waiting for their key: {}.\n\nNot checked yet: other people's devices are trusted as first seen.",
            c.device(),
            c.fingerprint(),
            c.waiting()
        );
        pda::alert(AlertKind::Info, "Encryption", &t, "OK");
    }

    /// A control while Matrix is shown; true: back to the accounts.
    pub fn control(&mut self, id: u16, value: i32) -> bool {
        match id {
            B_BACK => return true,
            P_ROOM => self.choose_room(value),
            B_SEND => self.say_it(),
            VIEW => {
                if let Some(target) = ctl::link(VIEW, value) {
                    if let Ok(false) | Err(_) = pda::handoff::open(&target) {
                        say("No app here opens that link.");
                    }
                }
            }
            _ => {}
        }
        false
    }

    // ---- answers ----

    /// News for one of Matrix's requests (None: not one of them).
    pub fn net(&mut self, id: i32, news: News, masto: &mut Masto) -> Option<()> {
        let k = self.asked.iter().position(|(i, _)| *i == id)?;
        let News::Done(result) = news else { return Some(()) };
        let (_, want) = self.asked.remove(k);
        let a = net::answer(id);
        net::close(id);
        // A key upload that fails on the way goes again after the next sync.
        let quiet = matches!(want, Want::Nothing | Want::Upload | Want::OwnKeys);
        let a = match (result, a) {
            (Ok(_), Ok(a)) => a,
            (Err(e), _) => {
                self.step_failed(&want);
                if let Want::WellKnown { user, login } = want {
                    // no well-known file to be had: the server is its own homeserver
                    let server = format!("https://{}", mx::split_id(&user).map_or("", |(_, s)| s));
                    self.sign_in(user, server, login);
                } else if want == Want::Sync {
                    self.sync_at = Some(pda::time::millis().wrapping_add(IDLE_WAIT));
                    dialog::status(Some(net_words(e)), 3500);
                } else if !quiet {
                    say(net_words(e));
                }
                return Some(());
            }
            (_, Err(_)) => {
                say("There was no memory for the answer.");
                return Some(());
            }
        };
        let good = (200..300).contains(&a.status);
        if let Want::WellKnown { user, login } = want {
            let found = if good { mx::base_from_well_known(&a.body) } else { None };
            let server = found.unwrap_or_else(|| format!("https://{}", mx::split_id(&user).map_or("", |(_, s)| s)));
            self.sign_in(user, server, login);
            return Some(());
        }
        if !good {
            self.step_failed(&want);
            if want == Want::Upload && a.status == 400 {
                self.no_crypto("The server refused this device's encryption keys: encrypted rooms can't be read here.");
                return Some(());
            }
            if quiet {
                return Some(());
            }
            let (code, words) = mx::parse_error(&a.body);
            if a.status == 401 && code == "M_UNKNOWN_TOKEN" && !matches!(want, Want::Login { .. } | Want::WhoAmI { .. }) {
                self.token.clear();
                if let Some(acc) = self.accounts.get_mut(self.cur) {
                    acc.token.clear();
                }
                self.save();
                pda::alert(AlertKind::Warning, "Signed Out", "The server no longer knows this sign-in. Sign in again to go on.", "OK");
                return Some(());
            }
            if want == Want::Sync {
                self.sync_at = Some(pda::time::millis().wrapping_add(IDLE_WAIT));
            }
            let why = match (a.status, code.as_str()) {
                (403, "M_FORBIDDEN") if matches!(want, Want::Login { .. }) => "The server did not take the name or password.".to_string(),
                (401, _) if matches!(want, Want::WhoAmI { .. }) => "The server did not take the token.".to_string(),
                (404, _) if matches!(want, Want::Login { .. } | Want::WhoAmI { .. }) => "No Matrix server answers there.".to_string(),
                (429, _) => "The server asks to wait a little.".to_string(),
                (_, _) if !words.is_empty() => format!("The server says: {}", words),
                (s, _) => format!("The server refused ({}).", s),
            };
            say(&why);
            return Some(());
        }
        match want {
            Want::Login { server } => {
                dialog::status(None, 0);
                match mx::parse_login(&a.body) {
                    Some((token, user, device)) => self.signed_in(masto, user, server, device, token),
                    None => say("The server's answer was not understood."),
                }
            }
            Want::WhoAmI { server, token } => match mx::parse_whoami(&a.body) {
                Some((user, device)) => self.signed_in(masto, user, server, device, token),
                None => say("The server's answer was not understood."),
            },
            Want::Sync => self.synced(&a.body),
            Want::Older(room) => {
                dialog::status(None, 0);
                let n = self.state.as_mut().map_or(0, |s| s.apply_older_with(&room, &a.body, self.crypto.as_mut()));
                self.save_crypto();
                if n == 0 {
                    say("There is nothing older.");
                }
                if room == self.room {
                    self.refresh(false);
                    let _ = ctl::set_value(VIEW, 0);
                    ctl::draw(VIEW);
                }
            }
            Want::Sent { room, text } => {
                let event = mastoapi::json::J::new(&a.body).get("event_id").text();
                if let Some(s) = self.state.as_mut() {
                    s.add_own(&room, &event, &text, utc_ms());
                }
                if room == self.room {
                    self.refresh(false);
                }
            }
            Want::Join(room) => {
                dialog::status(None, 0);
                let id = mastoapi::json::J::new(&a.body).get("room_id").text();
                say("Joined.");
                if let Some(s) = self.state.as_mut() {
                    if let Some(r) = s.rooms.iter_mut().find(|r| r.id == room || r.id == id) {
                        r.invited = false;
                    }
                }
                if !id.is_empty() {
                    self.room = id;
                }
                self.refresh(true);
            }
            Want::Leave(room) => {
                if let Some(s) = self.state.as_mut() {
                    s.rooms.retain(|r| r.id != room);
                }
                if self.room == room {
                    self.room.clear();
                }
                self.refresh(true);
            }
            Want::Upload => {
                if let Some(c) = self.crypto.as_mut() {
                    c.uploaded(&a.body);
                }
                self.save_crypto();
                self.upload_keys(); // more, if the server can hold more
            }
            Want::OwnKeys => {
                if self.crypto.as_ref().is_some_and(|c| c.device_taken(&a.body)) {
                    self.no_crypto("This sign-in shares another app's device, which has its own encryption keys: encrypted rooms can't be read here. Sign in with a password to have them.");
                } else {
                    self.own_checked = true;
                    self.upload_keys();
                }
            }
            Want::Members(room) => {
                if let Some(c) = self.crypto.as_mut() {
                    c.set_members(&room, e2ee::parse_members(&a.body));
                }
                self.send_step();
            }
            Want::Query(_) => {
                if let Some(c) = self.crypto.as_mut() {
                    c.take_query(&a.body);
                }
                self.save_crypto();
                self.send_step();
            }
            Want::Claim(room) => {
                // Devices with no one-time key to be had go without this line's key.
                if let Some(c) = self.crypto.as_mut() {
                    c.take_claim(&room, &a.body);
                }
                self.save_crypto();
                self.send_step();
            }
            Want::Share(_) => self.send_step(),
            Want::WellKnown { .. } | Want::Nothing => {}
        }
        Some(())
    }

    /// No encryption for this account (its keys file goes).
    fn no_crypto(&mut self, why: &str) {
        if let Some(c) = self.crypto.take() {
            let _ = pda::fs::remove(&e2ee_file(c.user()));
        }
        self.outbox.clear();
        pda::alert(AlertKind::Info, "Encryption", why, "OK");
    }

    /// A step of an encrypted line failed: the line is dropped (and the room key made again,
    /// as some devices may not have it).
    fn step_failed(&mut self, want: &Want) {
        let room = match want {
            Want::Members(r) | Want::Query(r) | Want::Claim(r) | Want::Share(r) => r.clone(),
            _ => return,
        };
        if let Some(c) = self.crypto.as_mut() {
            c.new_room_key(&room);
        }
        self.outbox.retain(|(r, _)| *r != room);
        say("The encrypted line could not be sent.");
    }

    fn synced(&mut self, body: &[u8]) {
        let first = self.state.as_ref().is_some_and(|s| s.next_batch.is_empty());
        let crypto = self.crypto.as_mut();
        let Some(news) = self.state.as_mut().and_then(|s| s.apply_sync_with(body, crypto)) else {
            self.sync_at = Some(pda::time::millis().wrapping_add(IDLE_WAIT));
            return;
        };
        if first {
            dialog::status(None, 0);
        }
        self.save_crypto();
        self.upload_keys();
        if (news.mentions > 0 || news.invites > 0) && pda::settings::int("sound") == 0 {
            pda::sound(Sound::Message);
        }
        if first || !news.changed.is_empty() {
            let here = news.changed.iter().any(|c| *c == self.room);
            self.refresh(true);
            if !here && !first {
                ctl::draw(P_ROOM);
            }
        }
        if news.idle {
            self.sync_at = Some(pda::time::millis().wrapping_add(IDLE_WAIT));
        } else {
            self.sync();
        }
    }
}
