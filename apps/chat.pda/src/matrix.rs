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
//!
//! Cross-signing and verification (`matrixapi::xsign`, `verify`, `ssss`): Options ▸
//! Encryption... sets cross-signing up (the password, asked by the server; then a recovery key
//! to write down), or verifies this device with another of the user's (emoji compared; that
//! device sends the keys), or with the recovery key. Matrix ▸ Verify Person... compares emoji
//! with someone in the room shown. A request from elsewhere is asked about as it comes.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use matrixapi::account::{self, Account};
use matrixapi::e2ee::{self, Crypto, Out};
use matrixapi::verify::{Prompt, EMOJI};
use matrixapi::{ssss, xsign};
use matrixapi::{self as mx, State};
use pda::ctl::{self, style, Kind as Ctl, Rect};
use pda::dialog::{self, Input};
use pda::net::{self, News, Request};
use pda::{AlertKind, Font, Sound};

use crate::mastodon::Masto;
use crate::{bottom, button, net_words};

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
const MN_VERIFY: u16 = 106;
// The QR code screen (verification).
const L_QR_HOW: u16 = 107;
const QR_CODE: u16 = 108;
const B_SCANNED: u16 = 109;
const B_EMOJI: u16 = 110;
const B_QR_STOP: u16 = 111;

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
    /// A room event of the crypto's (a verification step) sent: its local request name.
    RoomSent(Option<String>),
    /// A request of the crypto's (the key backup): its answer goes back to it.
    Crypto(matrixapi::keys::Ask),
    /// Setting cross-signing up: first without the password, then with it.
    Setup(String),
    SetupAuth,
    /// Secret storage: the default key, its description, then each secret.
    SsDefault,
    SsKey(String),
    SsSecret { name: String, kid: String, key: [u8; 32] },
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
    /// A verification's QR code is shown instead of the room (its id).
    qr: Option<String>,
    /// The room shown, by id.
    room: String,
    /// The rooms in the popup's order (indices into the state's rooms).
    order: Vec<usize>,
    asked: Vec<(i32, Want)>,
    /// Requests waiting for a free place (an app has four at a time, the sync holding one):
    /// (method, path, body, what for).
    later: Vec<(String, String, String, Want)>,
    /// When the next sync may go (millis), after an idle or failed one.
    sync_at: Option<u32>,
    txn: u32,
    /// The account's encryption, when it can be kept (sealed) and its device is ours.
    crypto: Option<Crypto>,
    /// Its own key, for the saved file.
    crypto_key: [u8; 32],
    /// Encrypted events waiting for their steps: (room, type, content, local request name);
    /// a line's text for showing it once sent.
    outbox: Vec<(String, String, String, Option<String>, String)>,
    /// Secrets taken from secret storage in this go.
    ss_left: u32,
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
            qr: None,
            room: String::new(),
            order: Vec::new(),
            asked: Vec::new(),
            later: Vec::new(),
            sync_at: None,
            txn: 0,
            crypto: None,
            crypto_key: [0; 32],
            outbox: Vec::new(),
            ss_left: 0,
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
                        self.offer_qr();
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
        self.offer_qr();
        self.save_crypto_as(&sealed);
    }

    /// Verifications offer a QR code where the system shows binary ones (revision 70).
    fn offer_qr(&mut self) {
        let can = pda::api_version().1 >= 70;
        if let Some(c) = self.crypto.as_mut() {
            c.set_can_show_qr(can);
        }
    }

    /// A verification's QR code, for the other device to scan, in place of the room.
    fn show_qr(&mut self, id: String, other: &str, data: &[u8]) {
        self.qr = Some(id);
        ctl::clear();
        let s = pda::screen();
        pda::title("Verify");
        let h = 3 * Font::Std.height() + 2;
        // (a label holds 63 bytes)
        let how = format!("Scan with {}, then tap Scanned when it's done.", other);
        let _ = ctl::add(L_QR_HOW, Ctl::Label, Rect::new(4, 16, s.width - 8, h), &how, 0);
        let _ = ctl::set_style(L_QR_HOW, style::LABEL_WRAP);
        let top = 16 + h;
        let side = (bottom() - top).min(s.width - 8);
        let _ = ctl::add(QR_CODE, Ctl::Qr, Rect::new((s.width - side) / 2, top, side, side), "", 0);
        let _ = ctl::set_style(QR_CODE, style::QR_LOW);
        let _ = ctl::set_qr_bytes(QR_CODE, data);
        let x = button(B_SCANNED, 1, "Scanned") + 4;
        let x = x + button(B_EMOJI, x, "Emoji") + 3;
        button(B_QR_STOP, x, "Stop");
        let _ = ctl::set_style(B_SCANNED, style::BUTTON_DEFAULT);
        pda::form_draw();
    }

    /// Back to the room from the QR code.
    fn close_qr(&mut self) {
        if self.qr.take().is_some() {
            self.show();
        }
    }

    /// The QR code screen's buttons.
    fn qr_control(&mut self, id: u16) {
        let Some(v) = self.qr.clone() else { return };
        match id {
            B_SCANNED => {
                if let Some(c) = self.crypto.as_mut() {
                    c.qr_scanned(&v);
                }
                dialog::status(Some("Waiting for the other device..."), 3500); // then Stop shows again
            }
            B_EMOJI => {
                if let Some(c) = self.crypto.as_mut() {
                    c.use_emoji(&v);
                }
                self.close_qr();
            }
            _ => {
                if let Some(c) = self.crypto.as_mut() {
                    c.cancel(&v, false);
                }
                self.close_qr();
            }
        }
        self.crypto_tick();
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
        if self.wants().any(|w| matches!(w, Want::Upload | Want::OwnKeys)) {
            return;
        }
        let Some(c) = self.crypto.as_ref() else { return };
        if !c.published() && !self.own_checked {
            let b = c.own_query_body();
            self.ask("POST", e2ee::QUERY_PATH, &b, Want::OwnKeys);
            return;
        }
        if c.published() && c.has_identity().is_none() && !self.wants().any(|w| *w == Want::Query(String::new())) {
            // Our cross-signing identity, once per start (it says whether this device is signed).
            let b = c.own_query_body();
            self.ask("POST", e2ee::QUERY_PATH, &b, Want::Query(String::new()));
        }
        let Some(body) = self.crypto.as_mut().and_then(|c| c.upload_body()) else { return };
        self.save_crypto(); // the new keys, before the server has them
        self.ask("POST", e2ee::UPLOAD_PATH, &body, Want::Upload);
    }

    /// The next step for the first encrypted line waiting, or the line itself.
    fn send_step(&mut self) {
        if self.wants().any(|w| matches!(w, Want::Members(_) | Want::Query(_) | Want::Claim(_) | Want::Share(_))) {
            return;
        }
        let Some((room, kind, content, local, text)) = self.outbox.first().cloned() else { return };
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
        let Some(content) = c.encrypt(&room, &kind, &content) else {
            return say("The line could not be encrypted.");
        };
        self.save_crypto(); // before it goes: the room key's count must not go back
        self.txn += 1;
        let path = e2ee::send_encrypted_path(&room, &format!("almanac{}-{}", pda::time::millis(), self.txn));
        let want = if kind == "m.room.message" && local.is_none() { Want::Sent { room, text } } else { Want::RoomSent(local) };
        self.ask("PUT", &path, &content, want);
        self.send_step();
    }

    /// Sends what the crypto queued (verification steps, secrets, signatures), asks about
    /// people a verification needs, and shows what a verification asks of the user.
    fn crypto_tick(&mut self) {
        if let Some(c) = self.crypto.as_mut() {
            c.keys_tick(); // keys for waiting lines asked for; the backup kept up to date
        }
        self.crypto_sends();
        let query = self.crypto.as_ref().and_then(|c| c.users_query_body());
        if let Some(q) = query {
            if !self.wants().any(|w| *w == Want::Query(String::new())) {
                self.ask("POST", e2ee::QUERY_PATH, &q, Want::Query(String::new()));
            }
        }
        while let Some(p) = self.crypto.as_mut().and_then(|c| c.next_prompt()) {
            self.prompt(p);
        }
    }

    /// Sends what the crypto queued.
    fn crypto_sends(&mut self) {
        let outs = self.crypto.as_mut().map(|c| c.take_out()).unwrap_or_default();
        for o in outs {
            self.txn += 1;
            let txn = format!("almanac{}-{}", pda::time::millis(), self.txn);
            match o {
                Out::ToDevice { kind, body } => {
                    self.ask("PUT", &format!("/_matrix/client/v3/sendToDevice/{}/{}", mx::encode(&kind), mx::encode(&txn)), &body, Want::Nothing);
                }
                Out::Room { room, kind, content, local } => {
                    let encrypted = self.state.as_ref().and_then(|s| s.room(&room)).is_some_and(|r| r.encrypted);
                    if encrypted {
                        self.outbox.push((room, kind, content, local, String::new()));
                        self.send_step();
                    } else {
                        self.ask("PUT", &mx::send_event_path(&room, &kind, &txn), &content, Want::RoomSent(local));
                    }
                }
                Out::Signatures(body) => {
                    self.ask("POST", xsign::SIGNATURES_PATH, &body, Want::Nothing);
                }
                Out::Http { method, path, body, what } => {
                    self.ask(method, &path, &body, Want::Crypto(what));
                }
            }
        }
        self.save_crypto();
    }

    /// What a verification asks of the user.
    fn prompt(&mut self, p: Prompt) {
        let name = |who: &str| self.state.as_ref().map_or(who.to_string(), |s| s.rooms.iter().find_map(|r| r.names.get(who).filter(|n| !n.is_empty()).cloned()).unwrap_or_else(|| who.to_string()));
        match p {
            Prompt::Asked { id, who, device, own } => {
                let q = if own {
                    format!("Another of your devices ({}) asks to verify this one. Did you start this there?", device)
                } else {
                    format!("{} asks to verify you, comparing emoji.", name(&who))
                };
                let yes = pda::alert(AlertKind::Confirm, "Verification", &q, "Verify|Not Now") == Some(0);
                if let Some(c) = self.crypto.as_mut() {
                    if yes {
                        c.accept(&id);
                    } else {
                        c.cancel(&id, false);
                    }
                }
            }
            Prompt::Compare { id, who, emoji, numbers } => {
                let words: Vec<&str> = emoji.iter().map(|&i| EMOJI[i as usize]).collect();
                let other = if who == self.crypto.as_ref().map_or("", |c| c.user()) { "your other device".to_string() } else { name(&who) };
                let q = format!(
                    "Does {} show these?

{}

or the numbers {} {} {}",
                    other,
                    words.join(", "),
                    numbers.0,
                    numbers.1,
                    numbers.2
                );
                let a = pda::alert(AlertKind::Confirm, "Compare", &q, "They Match|They Differ|Stop");
                if let Some(c) = self.crypto.as_mut() {
                    match a {
                        Some(0) => c.confirm(&id),
                        Some(1) => c.cancel(&id, true),
                        _ => c.cancel(&id, false),
                    }
                }
            }
            Prompt::Qr { id, who, data } => {
                let other = if who == self.crypto.as_ref().map_or("", |c| c.user()) { "your other device".to_string() } else { format!("{}'s app", name(&who)) };
                self.show_qr(id, &other, &data);
            }
            Prompt::Finished { id, who, ok, why } => {
                if self.qr.as_deref() == Some(id.as_str()) {
                    dialog::status(None, 0);
                    self.close_qr();
                }
                let own = who == self.crypto.as_ref().map_or("", |c| c.user());
                if ok {
                    say(if own { "Verified with your other device." } else { "Verified." });
                } else {
                    say(&format!("Verification stopped: {}", why));
                }
                self.refresh(false);
            }
        }
        self.crypto_sends();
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
        self.later.clear();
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

    /// What is asked or waiting to be asked.
    fn wants(&self) -> impl Iterator<Item = &Want> {
        self.asked.iter().map(|a| &a.1).chain(self.later.iter().map(|l| &l.3))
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
            Err(pda::Error::Limit) => {
                // All places taken: it goes when one is free.
                self.later.push((method.to_string(), path.to_string(), body.to_string(), want));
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
        if !self.shown || self.wants().any(|w| *w == Want::Sync) {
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
            ("Matrix", MN_VERIFY, "Verify Person...", None),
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
        if !self.shown || self.qr.is_some() {
            return; // (the sync goes on under a QR code: its answer comes that way)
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
            self.outbox.push((self.room.clone(), "m.room.message".into(), mx::message_body(text), None, text.to_string()));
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
                pda::alert(AlertKind::Info, "About Chat", "Chat 1.9\nMatrix: rooms, invitations, older lines and writing, encrypted rooms too (with vodozemac, Apache-2.0), cross-signing, verifying by emoji or QR code, and the key backup. Chat asks the server only while a Matrix account is shown.", "OK");
            }
            MN_KEYS => self.keys_info(),
            MN_VERIFY => self.verify_person(),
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
        let state = match (c.has_identity(), c.own_trusted(), c.this_device_signed()) {
            (None, _, _) => "Cross-signing: not known yet (try again in a moment).",
            (Some(false), _, _) => "Cross-signing is not set up: other apps can't tell this device is yours. Set Up asks for your password and gives you a recovery key.",
            (Some(true), true, true) => "Verified: this device is signed as yours.",
            (Some(true), true, false) => "Your identity is trusted here; this device is being signed.",
            (Some(true), false, _) => "Not verified yet: verify this device with another of yours, or with your recovery key.",
        };
        let mut t = format!("{}\n\nThis device: {}\nIts key: {}", state, c.device(), c.fingerprint());
        if c.waiting() > 0 {
            t.push_str(&format!("\nLines waiting for their key: {}.", c.waiting()));
        }
        match (c.has_identity(), c.own_trusted()) {
            (Some(false), _) => {
                if pda::alert(AlertKind::Info, "Encryption", &t, "Set Up|Close") == Some(0) {
                    self.setup_cross_signing();
                }
            }
            (Some(true), false) => match pda::alert(AlertKind::Info, "Encryption", &t, "Verify|Recovery Key|Close") {
                Some(0) => {
                    if let Some(c) = self.crypto.as_mut() {
                        c.set_now(utc_ms());
                        c.verify_own();
                    }
                    self.crypto_tick();
                    say("Accept on your other device, then compare the emoji.");
                }
                Some(1) => {
                    let me = self.crypto.as_ref().map(|c| c.user().to_string()).unwrap_or_default();
                    self.ask("GET", &ssss::account_data_path(&me, ssss::DEFAULT_KEY), "", Want::SsDefault);
                }
                _ => {}
            },
            _ => {
                pda::alert(AlertKind::Info, "Encryption", &t, "OK");
            }
        }
    }

    /// Sets cross-signing up: the server asks for the password (user-interactive auth).
    fn setup_cross_signing(&mut self) {
        let Some(pw) = dialog::prompt("Set Up", "Your password:", "", Input::Password, 200) else { return };
        let Some(body) = self.crypto.as_mut().map(|c| c.setup_body(None)) else { return };
        dialog::status(Some("Setting up..."), 0); // before: the answer may come at once
        if !self.ask("POST", xsign::DEVICE_SIGNING_PATH, &body, Want::Setup(pw)) {
            dialog::status(None, 0);
        }
    }

    /// Cross-signing set up: this device signed, then secret storage with a new recovery key.
    fn set_up(&mut self) {
        dialog::status(None, 0);
        let Some(c) = self.crypto.as_mut() else { return };
        c.setup_done();
        let mut key = [0u8; 32];
        if !fill_random(&mut key) {
            return say("No random numbers for the recovery key.");
        }
        let bodies = c.secret_storage_bodies(&key);
        let me = c.user().to_string();
        for (kind, content) in bodies {
            self.ask("PUT", &ssss::account_data_path(&me, &kind), &content, Want::Nothing);
        }
        self.crypto_sends();
        let t = format!(
            "Cross-signing is set up. Write down this recovery key and keep it safe: with it any new device of yours can be verified.\n\n{}",
            ssss::recovery_key(&key)
        );
        pda::alert(AlertKind::Info, "Recovery Key", &t, "Done");
    }

    /// The recovery key (or passphrase) typed in, for secret storage's key `info`.
    fn recovery(&mut self, info: ssss::KeyInfo) {
        let Some(t) = dialog::prompt("Recovery Key", "Your recovery key (or its passphrase):", "", Input::Password, 200) else { return };
        let key = match ssss::parse_recovery_key(&t) {
            Some(k) => Some(k),
            None => info.passphrase.as_ref().map(|(salt, rounds, _)| {
                dialog::status(Some("Working it out: this can take a minute..."), 0);
                let k = ssss::passphrase_key(&t, salt, *rounds);
                dialog::status(None, 0);
                k
            }),
        };
        let Some(key) = key.filter(|k| info.check(k)) else {
            return say("That is not this account's recovery key.");
        };
        let me = self.crypto.as_ref().map(|c| c.user().to_string()).unwrap_or_default();
        // The backup's key too, if the account has a backup (Chat then reads older lines from it).
        let names = [ssss::MASTER, ssss::SELF_SIGNING, ssss::USER_SIGNING, matrixapi::keys::BACKUP_SECRET];
        self.ss_left = names.len() as u32;
        for name in names {
            self.ask("GET", &ssss::account_data_path(&me, name), "", Want::SsSecret { name: name.into(), kid: info.id.clone(), key });
        }
    }

    /// Verifies someone in the room shown.
    fn verify_person(&mut self) {
        let Some(r) = self.state.as_ref().and_then(|s| s.room(&self.room)).cloned() else { return };
        if self.crypto.is_none() {
            return say("This sign-in has no encryption keys of Chat's own: it can't verify.");
        }
        let me = self.crypto.as_ref().map(|c| c.user().to_string()).unwrap_or_default();
        let guess = if r.heroes.len() == 1 { r.heroes[0].clone() } else { String::new() };
        let Some(who) = dialog::prompt("Verify Person", "Matrix ID of someone in this room:", &guess, Input::Text, 120) else { return };
        let who = who.trim().to_string();
        if mx::split_id(&who).is_none() || who == me {
            return say("Give someone else's Matrix ID, such as @sam:matrix.org.");
        }
        if let Some(c) = self.crypto.as_mut() {
            c.set_now(utc_ms());
            c.verify_user(&r.id, &who);
        }
        self.crypto_tick();
        say("Asked: they accept in their app, then you both compare emoji.");
    }

    /// A control while Matrix is shown; true: back to the accounts.
    pub fn control(&mut self, id: u16, value: i32) -> bool {
        if self.qr.is_some() {
            self.qr_control(id);
            return false;
        }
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
        let r = self.answer(id, news, masto);
        if r.is_some() {
            self.send_later();
        }
        r
    }

    /// Requests that waited for a place, sent while there are places (after each answer: the
    /// answer's own place, and what its handling asked for).
    fn send_later(&mut self) {
        while !self.later.is_empty() {
            let waiting = self.later.len();
            let (m, p, b, w) = self.later.remove(0);
            self.ask(&m, &p, &b, w);
            if self.later.len() == waiting {
                // No place: it went back at the end; put it first again.
                let last = self.later.pop().expect("just put back");
                self.later.insert(0, last);
                break;
            }
        }
    }

    fn answer(&mut self, id: i32, news: News, masto: &mut Masto) -> Option<()> {
        let k = self.asked.iter().position(|(i, _)| *i == id)?;
        let News::Done(result) = news else { return Some(()) };
        let (_, want) = self.asked.remove(k);
        let a = net::answer(id);
        net::close(id);
        self.send_later();
        // A key upload that fails on the way goes again after the next sync.
        let quiet = matches!(want, Want::Nothing | Want::Upload | Want::OwnKeys | Want::RoomSent(_) | Want::Crypto(_));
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
                self.step_failed(&want);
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
        if let Want::Setup(pw) = &want {
            if a.status == 401 {
                let me = self.crypto.as_ref().map(|c| c.user().to_string()).unwrap_or_default();
                let Some(session) = xsign::parse_uia(&a.body) else {
                    dialog::status(None, 0);
                    say("This server wants another way of signing in for this: set cross-signing up in another Matrix app.");
                    return Some(());
                };
                let body = self.crypto.as_mut().map(|c| c.setup_body(Some(&xsign::password_auth(&me, pw, &session)))).unwrap_or_default();
                self.ask("POST", xsign::DEVICE_SIGNING_PATH, &body, Want::SetupAuth);
                return Some(());
            }
        }
        if want == Want::SetupAuth && a.status == 401 {
            dialog::status(None, 0);
            say("The server did not take the password.");
            return Some(());
        }
        if want == Want::SsDefault && a.status == 404 {
            say("This account has no recovery key: verify with another device instead.");
            return Some(());
        }
        if let Want::SsSecret { name, kid, key } = &want {
            // Each answered, found or not (an account may have no backup).
            let secret = if good { ssss::parse_secret(&a.body, kid).and_then(|s| ssss::decrypt(key, name, &s)) } else { None };
            if let (Some(s), Some(c)) = (secret, self.crypto.as_mut()) {
                c.take_secret(name, &String::from_utf8_lossy(&s));
            }
            self.crypto_tick();
            self.ss_left = self.ss_left.saturating_sub(1);
            if self.ss_left == 0 {
                let ok = self.crypto.as_ref().is_some_and(|c| c.own_trusted());
                say(if ok { "Verified: this device is signed as yours." } else { "The keys in secret storage don't match this account's: verify with another device instead." });
            }
            return Some(());
        }
        if let Want::Crypto(what) = want {
            if let Some(c) = self.crypto.as_mut() {
                c.answered(what, a.status as u16, &a.body);
                // A key from the backup: its lines are read at once.
                let changed = self.state.as_mut().map(|s| s.read_waiting_now(c)).unwrap_or_default();
                if changed.contains(&self.room) {
                    self.refresh(false);
                }
            }
            self.crypto_tick(); // the backup known now: keys for waiting lines asked for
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
                if let Some(c) = self.crypto.as_mut() {
                    c.take_query(&a.body); // our identity too
                }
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
                self.crypto_tick();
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
            Want::RoomSent(local) => {
                let event = mastoapi::json::J::new(&a.body).get("event_id").text();
                if let (Some(l), Some(c)) = (local, self.crypto.as_mut()) {
                    c.room_request_sent(&l, &event);
                }
            }
            Want::Setup(_) | Want::SetupAuth => self.set_up(),
            Want::SsDefault => {
                let id = ssss::parse_default_key(&a.body);
                let me = self.crypto.as_ref().map(|c| c.user().to_string()).unwrap_or_default();
                if id.is_empty() {
                    say("This account has no recovery key: verify with another device instead.");
                } else {
                    self.ask("GET", &ssss::account_data_path(&me, &ssss::key_type(&id)), "", Want::SsKey(id));
                }
            }
            Want::SsKey(id) => match ssss::KeyInfo::parse(&id, &a.body) {
                Some(info) => self.recovery(info),
                None => say("This account's recovery key is of a kind Chat does not know."),
            },
            Want::WellKnown { .. } | Want::Nothing | Want::Crypto(_) | Want::SsSecret { .. } => {} // handled above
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
        if let (Want::Crypto(what), Some(c)) = (want, self.crypto.as_mut()) {
            c.answered(what.clone(), 0, b""); // no answer: it tries again later
            return;
        }
        let room = match want {
            Want::Members(r) | Want::Query(r) | Want::Claim(r) | Want::Share(r) => r.clone(),
            _ => return,
        };
        if let Some(c) = self.crypto.as_mut() {
            c.new_room_key(&room);
        }
        self.outbox.retain(|o| o.0 != room);
        say("The encrypted line could not be sent.");
    }

    fn synced(&mut self, body: &[u8]) {
        let first = self.state.as_ref().is_some_and(|s| s.next_batch.is_empty());
        if let Some(c) = self.crypto.as_mut() {
            c.set_now(utc_ms());
        }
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
        self.crypto_tick();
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
