//! Verification by comparing emoji or numbers (the spec's "Key verification framework" and
//! "SAS verification", `m.sas.v1` with `curve25519-hkdf-sha256`, `sha256` and
//! `hkdf-hmac-sha256.v2`), done by vodozemac's `sas` module.
//!
//! Between one's own devices it goes by to-device events (`transaction_id`); with someone else,
//! in a room the two share: an `m.room.message` of msgtype `m.key.verification.request`, then
//! events that point to it (`m.relates_to`, `m.reference`), whose event id plays the
//! transaction id's part.
//!
//! request → ready → start → accept (its commitment: SHA-256 of the accepter's key and the
//! start's canonical JSON) → key, key → both show the same 7 emoji / 3 numbers → each sends a
//! MAC of its device key (and master key) → each checks the other's → done.
//!
//! The one who asked sends the start; if both do, the start of the larger user ID (then device
//! ID) is ignored, as the spec says.
//!
//! **QR codes** (`m.qr_code.show.v1`, `m.reciprocate.v1`): the Almanac has no camera, so it only
//! shows a code, offered once both are ready if the other side can scan and Chat said it can
//! show one ([`Crypto::set_can_show_qr`]). The code: "MATRIX", version 2, a mode, the request's
//! id (its length in 2 bytes, big-endian), two 32-byte keys and a random secret:
//! - 0x00 another person: our master key, theirs as we know it;
//! - 0x01 another device of ours, this one trusted: our master key, that device's key;
//! - 0x02 another device of ours, this one not trusted yet: this device's key, the master key
//!   as we were told it.
//! The scanner checks the keys and sends a start of method `m.reciprocate.v1` with the secret;
//! once the secret matches and the user says the other device reports success, the second key
//! is trusted (their identity, their device, or ours), and both send done.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use mastoapi::json::J;
use sha2::{Digest, Sha256};
use vodozemac::sas::{EstablishedSas, Mac, Sas};
use vodozemac::{base64_encode, Curve25519PublicKey};

use crate::e2ee::{canonical, Crypto, Out};
use crate::quote;

/// The emoji's names in the spec's order (`sas-emoji.json`), shown with each picture.
pub const EMOJI: [&str; 64] = [
    "Dog", "Cat", "Lion", "Horse", "Unicorn", "Pig", "Elephant", "Rabbit", "Panda", "Rooster", "Penguin", "Turtle", "Fish", "Octopus", "Butterfly",
    "Flower", "Tree", "Cactus", "Mushroom", "Globe", "Moon", "Cloud", "Fire", "Banana", "Apple", "Strawberry", "Corn", "Pizza", "Cake", "Heart",
    "Smiley", "Robot", "Hat", "Glasses", "Spanner", "Santa", "Thumbs Up", "Umbrella", "Hourglass", "Clock", "Gift", "Light Bulb", "Book", "Pencil",
    "Paperclip", "Scissors", "Lock", "Key", "Hammer", "Telephone", "Flag", "Train", "Bicycle", "Aeroplane", "Rocket", "Trophy", "Ball", "Guitar",
    "Trumpet", "Bell", "Anchor", "Headphones", "Folder", "Pin",
];

const SAS_METHOD: &str = "m.sas.v1";
const QR_SHOW: &str = "m.qr_code.show.v1";
const QR_SCAN: &str = "m.qr_code.scan.v1";
const RECIPROCATE: &str = "m.reciprocate.v1";
const KEY_AGREEMENT: &str = "curve25519-hkdf-sha256";
const MAC_METHOD: &str = "hkdf-hmac-sha256.v2";
/// A request older than this (or this far ahead, half) is ignored.
const TOO_OLD_MS: u64 = 10 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Channel {
    ToDevice,
    Room(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// They asked: the user says yes or no.
    Asked,
    /// We asked: waiting for them.
    Requested,
    Ready,
    Started,
    /// The emoji are shown: the user compares them.
    Compare,
    /// The user said they match: waiting for the other side's MAC or done.
    Confirmed,
    Done,
    Cancelled,
}

/// What Chat shows next for a verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prompt {
    /// Someone asks to verify: `own` when it is another device of ours.
    Asked { id: String, who: String, device: String, own: bool },
    /// Compare these: the emoji's indices (in [`EMOJI`]) and the numbers.
    Compare { id: String, who: String, emoji: [u8; 7], numbers: (u16, u16, u16) },
    /// Finished: verified, or not (why).
    Finished { id: String, who: String, ok: bool, why: String },
    /// Show this QR code (binary, byte mode) for the other device to scan; then
    /// [`Crypto::qr_scanned`] once it reports success, or [`Crypto::use_emoji`].
    Qr { id: String, who: String, data: Vec<u8> },
}

/// A QR code shown: what it vouches for, and how far it got.
struct Qr {
    mode: u8,
    /// The second key (unpadded base64): trusted once the other side scanned.
    key2: String,
    secret: [u8; 16],
    /// The user said the other device reports success.
    said: bool,
    /// The other device sent the secret back.
    reciprocated: bool,
}

pub struct Verif {
    pub id: String,
    pub channel: Channel,
    pub them: String,
    pub their_device: String,
    pub step: Step,
    pub we_asked: bool,
    /// Prompted for this step already.
    prompted: Option<Step>,
    sas: Option<Sas>,
    est: Option<EstablishedSas>,
    our_key: String,
    their_key: String,
    we_started: bool,
    /// The start's content, canonical (for the commitment).
    start: String,
    commitment: String,
    their_mac: Option<String>,
    sent_done: bool,
    got_done: bool,
    pub why: String,
    /// The methods the other side named in its request or ready.
    their_methods: Vec<String>,
    qr: Option<Qr>,
}

impl Verif {
    fn new(id: &str, channel: Channel, them: &str, their_device: &str, step: Step, we_asked: bool) -> Verif {
        Verif {
            id: id.into(),
            channel,
            them: them.into(),
            their_device: their_device.into(),
            step,
            we_asked,
            prompted: None,
            sas: None,
            est: None,
            our_key: String::new(),
            their_key: String::new(),
            we_started: false,
            start: String::new(),
            commitment: String::new(),
            their_mac: None,
            sent_done: false,
            got_done: false,
            why: String::new(),
            their_methods: Vec::new(),
            qr: None,
        }
    }

    fn live(&self) -> bool {
        !matches!(self.step, Step::Done | Step::Cancelled)
    }
}

fn sha256_b64(parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    base64_encode(h.finalize())
}

impl Crypto {
    fn vi(&self, id: &str) -> Option<usize> {
        self.verifs.iter().position(|v| v.id == id)
    }

    /// Sends a verification event of `kind` with these `fields` (JSON members, no braces).
    fn vsend(&mut self, i: usize, kind: &str, fields: &str) {
        let v = &self.verifs[i];
        let sep = if fields.is_empty() { "" } else { "," };
        match &v.channel {
            Channel::ToDevice => {
                let content = format!("{{{}{}\"transaction_id\":{}}}", fields, sep, quote(&v.id));
                let to = if v.their_device.is_empty() { "*".to_string() } else { v.their_device.clone() };
                let body = format!("{{\"messages\":{{{}:{{{}:{}}}}}}}", quote(&v.them), quote(&to), content);
                self.out.push(Out::ToDevice { kind: kind.into(), body });
            }
            Channel::Room(room) => {
                let content = format!("{{{}{}\"m.relates_to\":{{\"rel_type\":\"m.reference\",\"event_id\":{}}}}}", fields, sep, quote(&v.id));
                self.out.push(Out::Room { room: room.clone(), kind: kind.into(), content, local: None });
            }
        }
    }

    fn vcancel(&mut self, i: usize, code: &str, why: &str) {
        if self.verifs[i].live() {
            self.vsend(i, "m.key.verification.cancel", &format!("\"code\":{},\"reason\":{}", quote(code), quote(why)));
        }
        self.verifs[i].step = Step::Cancelled;
        self.verifs[i].why = why.to_string();
    }

    // ---- what the user starts ----

    /// Verifies this device with another of ours: asks all of them (the first to say yes goes
    /// on). Returns its id.
    pub fn verify_own(&mut self) -> String {
        self.serial += 1;
        let id = format!("almanac{}x{}", self.now_ms, self.serial);
        let me = self.me.clone();
        self.verifs.retain(|v| v.live());
        self.verifs.push(Verif::new(&id, Channel::ToDevice, &me, "", Step::Requested, true));
        let i = self.verifs.len() - 1;
        let fields = format!("\"from_device\":{},\"methods\":[{}],\"timestamp\":{}", quote(&self.device), self.our_methods(), self.now_ms);
        self.vsend(i, "m.key.verification.request", &fields);
        if !self.need_users.contains(&me) {
            self.need_users.push(me);
        }
        id
    }

    /// Verifies someone in a room the two share. Its id is local until Chat says what event id
    /// the request got ([`Crypto::room_request_sent`]).
    pub fn verify_user(&mut self, room: &str, user: &str) -> String {
        self.serial += 1;
        let local = format!("local:{}", self.serial);
        self.verifs.retain(|v| v.live());
        self.verifs.push(Verif::new(&local, Channel::Room(room.into()), user, "", Step::Requested, true));
        let content = format!(
            "{{\"msgtype\":\"m.key.verification.request\",\"body\":{},\"from_device\":{},\"methods\":[{}],\"to\":{}}}",
            quote(&format!("{} asks to verify you, but your app does not show it.", self.me)),
            quote(&self.device),
            self.our_methods(),
            quote(user)
        );
        self.out.push(Out::Room { room: room.into(), kind: "m.room.message".into(), content, local: Some(local.clone()) });
        if !self.need_users.iter().any(|u| u == user) {
            self.need_users.push(user.to_string());
        }
        local
    }

    /// The room request went out as `event_id`.
    pub fn room_request_sent(&mut self, local: &str, event_id: &str) {
        if let Some(i) = self.vi(local) {
            self.verifs[i].id = event_id.to_string();
        }
    }

    /// The user agrees to a request.
    pub fn accept(&mut self, id: &str) {
        let Some(i) = self.vi(id) else { return };
        if self.verifs[i].step != Step::Asked {
            return;
        }
        self.verifs[i].step = Step::Ready;
        let fields = format!("\"from_device\":{},\"methods\":[{}]", quote(&self.device), self.our_methods());
        self.vsend(i, "m.key.verification.ready", &fields);
    }

    /// The user says no, or stops (`m.user`); or the emoji differ (`m.mismatched_sas`).
    pub fn cancel(&mut self, id: &str, mismatch: bool) {
        let Some(i) = self.vi(id) else { return };
        if mismatch {
            self.vcancel(i, "m.mismatched_sas", "The emoji did not match.");
        } else {
            self.vcancel(i, "m.user", "Stopped.");
        }
        self.verifs[i].prompted = Some(Step::Cancelled);
    }

    /// The user says the emoji match: our MAC goes, and theirs is checked if it came.
    pub fn confirm(&mut self, id: &str) {
        let Some(i) = self.vi(id) else { return };
        if self.verifs[i].step != Step::Compare {
            return;
        }
        self.verifs[i].step = Step::Confirmed;
        self.send_mac(i);
        if self.verifs[i].their_mac.is_some() {
            self.check_mac(i);
        }
    }

    pub fn sas_of(&self, id: &str) -> Option<([u8; 7], (u16, u16, u16))> {
        let i = self.vi(id)?;
        let b = self.sas_bytes(i)?;
        Some((b.emoji_indices(), b.decimals()))
    }

    /// The next thing to show the user, once each.
    pub fn next_prompt(&mut self) -> Option<Prompt> {
        for i in 0..self.verifs.len() {
            let v = &self.verifs[i];
            if v.prompted == Some(v.step) {
                continue;
            }
            let (id, who) = (v.id.clone(), v.them.clone());
            let p = match v.step {
                Step::Asked => Prompt::Asked { id, who, device: v.their_device.clone(), own: v.them == self.me },
                Step::Done => Prompt::Finished { id, who, ok: true, why: String::new() },
                Step::Cancelled => Prompt::Finished { id, who, ok: false, why: v.why.clone() },
                Step::Compare => {
                    let Some(b) = self.sas_bytes(i) else { continue };
                    Prompt::Compare { id, who, emoji: b.emoji_indices(), numbers: b.decimals() }
                }
                Step::Ready => {
                    let Some(data) = self.qr_data(i) else { continue };
                    Prompt::Qr { id, who, data }
                }
                _ => continue,
            };
            self.verifs[i].prompted = Some(self.verifs[i].step);
            return Some(p);
        }
        // Finished ones, once shown, go.
        self.verifs.retain(|v| v.live() || v.prompted != Some(v.step));
        None
    }

    pub fn verifications(&self) -> &[Verif] {
        &self.verifs
    }

    // ---- what comes ----

    /// A to-device event that is not encrypted.
    pub(crate) fn plain_to_device(&mut self, kind: &str, e: &J) {
        let sender = e.get("sender").text();
        let c = e.get("content");
        if kind.starts_with("m.key.verification.") {
            self.verif_event(kind, &sender, &c, None, 0);
        } else if kind == "m.secret.request" {
            self.secret_asked(&sender, &c);
        } else if kind == "m.room_key_request" {
            self.key_asked(&sender, &c);
        }
    }

    /// A to-device event inside Olm (other than a room key).
    pub(crate) fn olm_to_device(&mut self, kind: &str, sender: &str, curve: &str, p: &J) {
        if kind == "m.secret.send" {
            self.secret_came(sender, curve, p);
        } else if kind == "m.forwarded_room_key" {
            self.forwarded_key(sender, curve, p);
        } else if kind.starts_with("m.key.verification.") {
            self.verif_event(kind, sender, &p.get("content"), None, 0);
        }
    }

    /// A room event (read or decrypted): verification requests and steps.
    pub fn room_event(&mut self, room: &str, e: &J) {
        let kind = e.get("type").text();
        let c = e.get("content");
        let sender = e.get("sender").text();
        let ts = e.get("origin_server_ts").literal().parse::<u64>().unwrap_or(0);
        if kind == "m.room.message" && c.get("msgtype").text() == "m.key.verification.request" {
            if sender == self.me || c.get("to").text() != self.me {
                return;
            }
            let id = e.get("event_id").text();
            self.verif_event("m.key.verification.request", &sender, &c, Some((room, &id)), ts);
        } else if kind.starts_with("m.key.verification.") && sender != self.me {
            let id = c.get("m.relates_to").get("event_id").text();
            self.verif_event(&kind, &sender, &c, Some((room, &id)), ts);
        }
    }

    fn fresh(&self, ts: u64) -> bool {
        self.now_ms == 0 || ts == 0 || (ts + TOO_OLD_MS >= self.now_ms && ts <= self.now_ms + TOO_OLD_MS / 2)
    }

    fn verif_event(&mut self, kind: &str, sender: &str, c: &J, room: Option<(&str, &str)>, ts: u64) {
        let step = kind.trim_start_matches("m.key.verification.");
        let id = match room {
            Some((_, id)) => id.to_string(),
            None => c.get("transaction_id").text(),
        };
        if id.is_empty() {
            return;
        }
        if step == "request" {
            let from = c.get("from_device").text();
            let ts = if room.is_some() { ts } else { c.get("timestamp").literal().parse().unwrap_or(0) };
            if (sender == self.me && from == self.device) || !self.fresh(ts) || self.vi(&id).is_some() {
                return;
            }
            if !c.get("methods").items().any(|m| m.text() == SAS_METHOD) {
                return;
            }
            let channel = room.map_or(Channel::ToDevice, |(r, _)| Channel::Room(r.into()));
            let mut v = Verif::new(&id, channel, sender, &from, Step::Asked, false);
            v.their_methods = c.get("methods").items().map(|m| m.text()).collect();
            self.verifs.push(v);
            if !self.need_users.iter().any(|u| u == sender) {
                self.need_users.push(sender.to_string());
            }
            return;
        }
        let Some(i) = self.vi(&id) else { return };
        if self.verifs[i].them != sender || !self.verifs[i].live() {
            return;
        }
        // A to-device verification with ourselves: only the device it is with.
        let from = c.get("from_device").text();
        if !self.verifs[i].their_device.is_empty() && !from.is_empty() && from != self.verifs[i].their_device {
            if step == "ready" || step == "start" {
                return; // another of our devices answered too late
            }
        }
        match step {
            "ready" => {
                if self.verifs[i].step == Step::Requested {
                    self.verifs[i].their_methods = c.get("methods").items().map(|m| m.text()).collect();
                }
                self.got_ready(i, &from)
            }
            "start" => self.got_start(i, c),
            "accept" => self.got_accept(i, c),
            "key" => self.got_key(i, c),
            "mac" => {
                self.verifs[i].their_mac = Some(String::from_utf8_lossy(c.bytes()).into_owned());
                if self.verifs[i].step == Step::Confirmed {
                    self.check_mac(i);
                }
            }
            "done" => {
                self.verifs[i].got_done = true;
                if self.verifs[i].sent_done {
                    self.verifs[i].step = Step::Done;
                }
            }
            "cancel" => {
                self.verifs[i].step = Step::Cancelled;
                let r = c.get("reason").text();
                self.verifs[i].why = if r.is_empty() { c.get("code").text() } else { r };
            }
            _ => {}
        }
    }

    fn got_ready(&mut self, i: usize, from: &str) {
        if self.verifs[i].step != Step::Requested || from.is_empty() {
            return;
        }
        self.verifs[i].their_device = from.to_string();
        self.verifs[i].step = Step::Ready;
        if self.qr_possible(i) {
            return; // a QR code is offered first; the user may ask for emoji instead
        }
        // We asked: we start.
        self.send_sas_start(i);
    }

    /// Our start for emoji (the one who asked; or either, after a QR code was passed over).
    fn send_sas_start(&mut self, i: usize) {
        let sas = Sas::new();
        let fields = format!(
            "\"from_device\":{},\"method\":{},\"key_agreement_protocols\":[{}],\"hashes\":[\"sha256\"],\"message_authentication_codes\":[{}],\"short_authentication_string\":[\"decimal\",\"emoji\"]",
            quote(&self.device),
            quote(SAS_METHOD),
            quote(KEY_AGREEMENT),
            quote(MAC_METHOD)
        );
        let v = &mut self.verifs[i];
        v.our_key = sas.public_key().to_base64();
        v.sas = Some(sas);
        v.we_started = true;
        v.step = Step::Started;
        // The commitment is over the start's content as sent, transaction id or relation too.
        let full = match &v.channel {
            Channel::ToDevice => format!("{{{},\"transaction_id\":{}}}", fields, quote(&v.id)),
            Channel::Room(_) => format!("{{{},\"m.relates_to\":{{\"rel_type\":\"m.reference\",\"event_id\":{}}}}}", fields, quote(&v.id)),
        };
        v.start = canonical(&J::new(full.as_bytes()), &[]);
        self.vsend(i, "m.key.verification.start", &fields);
    }

    fn got_start(&mut self, i: usize, c: &J) {
        let v = &self.verifs[i];
        if !v.we_started && !v.start.is_empty() && canonical(c, &[]) == v.start {
            return; // the same start again (a server may send a to-device event twice)
        }
        if c.get("method").text() == RECIPROCATE {
            return self.got_reciprocate(i, c);
        }
        if v.we_started {
            // Both started: the larger (user, device) one's start is ignored.
            let ours = (self.me.as_str(), self.device.as_str());
            let theirs = (v.them.as_str(), v.their_device.as_str());
            if ours < theirs {
                return;
            }
        } else if !matches!(v.step, Step::Ready | Step::Requested) {
            return self.vcancel(i, "m.unexpected_message", "Out of order.");
        }
        let has = |field: &str, want: &str| c.get(field).items().any(|x| x.text() == want);
        if c.get("method").text() != SAS_METHOD {
            return self.vcancel(i, "m.unknown_method", "Only emoji or numbers are known here.");
        }
        if !has("key_agreement_protocols", KEY_AGREEMENT) || !has("hashes", "sha256") || !has("message_authentication_codes", MAC_METHOD) {
            return self.vcancel(i, "m.unknown_method", "The other app's way of checking is not known here.");
        }
        let mut sas_kinds = Vec::new();
        for k in ["decimal", "emoji"] {
            if has("short_authentication_string", k) {
                sas_kinds.push(quote(k));
            }
        }
        if !sas_kinds.contains(&quote("decimal")) {
            return self.vcancel(i, "m.unknown_method", "No numbers to compare.");
        }
        let from = c.get("from_device").text();
        let sas = Sas::new();
        let our_key = sas.public_key().to_base64();
        let start = canonical(c, &[]);
        let commitment = sha256_b64(&[our_key.as_bytes(), start.as_bytes()]);
        let v = &mut self.verifs[i];
        if !from.is_empty() {
            v.their_device = from;
        }
        v.we_started = false;
        v.sas = Some(sas);
        v.our_key = our_key;
        v.start = start;
        v.step = Step::Started;
        let fields = format!(
            "\"method\":{},\"key_agreement_protocol\":{},\"hash\":\"sha256\",\"message_authentication_code\":{},\"short_authentication_string\":[{}],\"commitment\":{}",
            quote(SAS_METHOD),
            quote(KEY_AGREEMENT),
            quote(MAC_METHOD),
            sas_kinds.join(","),
            quote(&commitment)
        );
        self.vsend(i, "m.key.verification.accept", &fields);
    }

    fn got_accept(&mut self, i: usize, c: &J) {
        let v = &mut self.verifs[i];
        if !v.we_started || v.step != Step::Started || !v.commitment.is_empty() {
            return;
        }
        if c.get("key_agreement_protocol").text() != KEY_AGREEMENT || c.get("message_authentication_code").text() != MAC_METHOD || c.get("hash").text() != "sha256" {
            return self.vcancel(i, "m.unknown_method", "The other app chose a way not offered.");
        }
        v.commitment = c.get("commitment").text();
        let key = v.our_key.clone();
        self.vsend(i, "m.key.verification.key", &format!("\"key\":{}", quote(&key)));
    }

    fn got_key(&mut self, i: usize, c: &J) {
        let key = c.get("key").text();
        let v = &mut self.verifs[i];
        if v.step != Step::Started || !v.their_key.is_empty() {
            return;
        }
        if v.we_started {
            if v.commitment.is_empty() {
                return self.vcancel(i, "m.unexpected_message", "Out of order.");
            }
            if sha256_b64(&[key.as_bytes(), v.start.as_bytes()]) != v.commitment {
                return self.vcancel(i, "m.mismatched_commitment", "The other device's key did not match what it promised.");
            }
        }
        let Ok(their) = Curve25519PublicKey::from_base64(&key) else {
            return self.vcancel(i, "m.key_mismatch", "A damaged key.");
        };
        let Some(sas) = v.sas.take() else { return };
        let Ok(est) = sas.diffie_hellman(their) else {
            return self.vcancel(i, "m.key_mismatch", "A bad key.");
        };
        v.est = Some(est);
        v.their_key = key;
        v.step = Step::Compare;
        if !v.we_started {
            let ours = v.our_key.clone();
            self.vsend(i, "m.key.verification.key", &format!("\"key\":{}", quote(&ours)));
        }
    }

    fn sas_bytes(&self, i: usize) -> Option<vodozemac::sas::SasBytes> {
        let v = &self.verifs[i];
        let est = v.est.as_ref()?;
        let (me, them) = ((self.me.as_str(), self.device.as_str(), v.our_key.as_str()), (v.them.as_str(), v.their_device.as_str(), v.their_key.as_str()));
        let (s, a) = if v.we_started { (me, them) } else { (them, me) };
        let info = format!("MATRIX_KEY_VERIFICATION_SAS|{}|{}|{}|{}|{}|{}|{}", s.0, s.1, s.2, a.0, a.1, a.2, v.id);
        Some(est.bytes(&info))
    }

    /// Our keys to vouch for: this device's, and our master key if our identity is trusted.
    fn our_mac_keys(&self) -> Vec<(String, String)> {
        let mut v = alloc::vec![(format!("ed25519:{}", self.device), self.ed_key())];
        if self.own_trusted() {
            if let Some(id) = self.ids.get(&self.me) {
                v.push((format!("ed25519:{}", id.master), id.master.clone()));
            }
        }
        v.sort();
        v
    }

    fn send_mac(&mut self, i: usize) {
        let keys = self.our_mac_keys();
        let v = &self.verifs[i];
        let Some(est) = v.est.as_ref() else { return };
        let base = format!("MATRIX_KEY_VERIFICATION_MAC{}{}{}{}{}", self.me, self.device, v.them, v.their_device, v.id);
        let macs: Vec<String> = keys.iter().map(|(kid, k)| format!("{}:{}", quote(kid), quote(&est.calculate_mac(k, &format!("{}{}", base, kid)).to_base64()))).collect();
        let ids: Vec<&str> = keys.iter().map(|(k, _)| k.as_str()).collect();
        let all = est.calculate_mac(&ids.join(","), &format!("{}KEY_IDS", base)).to_base64();
        self.vsend(i, "m.key.verification.mac", &format!("\"mac\":{{{}}},\"keys\":{}", macs.join(","), quote(&all)));
    }

    fn check_mac(&mut self, i: usize) {
        let Some(text) = self.verifs[i].their_mac.clone() else { return };
        let j = J::new(text.as_bytes());
        let v = &self.verifs[i];
        let Some(est) = v.est.as_ref() else { return };
        let base = format!("MATRIX_KEY_VERIFICATION_MAC{}{}{}{}{}", v.them, v.their_device, self.me, self.device, v.id);
        let mut ids: Vec<String> = j.get("mac").members().map(|(k, _)| k).collect();
        ids.sort();
        let ok_list = Mac::from_base64(&j.get("keys").text()).is_ok_and(|m| est.verify_mac(&ids.join(","), &format!("{}KEY_IDS", base), &m).is_ok());
        if !ok_list {
            return self.vcancel(i, "m.key_mismatch", "The other device's check did not match.");
        }
        let dev_kid = format!("ed25519:{}", v.their_device);
        let Some(dev) = self.devices_of(&v.them).iter().find(|d| d.id == v.their_device).cloned() else {
            return self.vcancel(i, "m.key_mismatch", "The other device is not known yet: try again.");
        };
        let master = self.ids.get(&v.them).map(|i| i.master.clone()).unwrap_or_default();
        let (mut device_ok, mut master_ok) = (false, false);
        for (kid, m) in j.get("mac").members() {
            let key = if kid == dev_kid {
                dev.ed.clone()
            } else if !master.is_empty() && kid == format!("ed25519:{}", master) {
                master.clone()
            } else {
                continue; // a key we know nothing of
            };
            let good = Mac::from_base64(&m.text()).is_ok_and(|mac| est.verify_mac(&key, &format!("{}{}", base, kid), &mac).is_ok());
            if !good {
                return self.vcancel(i, "m.key_mismatch", "A key did not match.");
            }
            if kid == dev_kid {
                device_ok = true;
            } else {
                master_ok = true;
            }
        }
        if !device_ok {
            return self.vcancel(i, "m.key_mismatch", "The other device did not vouch for its key.");
        }
        // Verified.
        let them = v.them.clone();
        let their_device = v.their_device.clone();
        for d in self.devices.get_mut(&them).into_iter().flatten() {
            if d.id == their_device {
                d.verified = true;
            }
        }
        if master_ok {
            if let Some(id) = self.ids.get_mut(&them) {
                id.verified = true;
                id.changed = false;
            }
        }
        self.dirty = true;
        if them == self.me {
            self.sign_device(&dev);
            if master_ok {
                self.request_secrets();
            }
        } else if master_ok {
            self.sign_user(&them);
        }
        self.verifs[i].sent_done = true;
        self.vsend(i, "m.key.verification.done", "");
        if self.verifs[i].got_done || matches!(self.verifs[i].channel, Channel::ToDevice) {
            self.verifs[i].step = Step::Done;
        }
    }

    // ---- QR codes ----

    fn our_methods(&self) -> String {
        if self.qr_show {
            [SAS_METHOD, QR_SHOW, RECIPROCATE].iter().map(|m| quote(m)).collect::<Vec<_>>().join(",")
        } else {
            quote(SAS_METHOD)
        }
    }

    /// Chat can show QR codes: verifications offer them from now on.
    pub fn set_can_show_qr(&mut self, on: bool) {
        self.qr_show = on;
    }

    /// The mode and two keys of the code we could show for verification `i`.
    fn qr_keys(&self, i: usize) -> Option<(u8, String, String)> {
        let v = &self.verifs[i];
        let ours = self.ids.get(&self.me).map(|x| x.master.clone()).filter(|m| !m.is_empty());
        if v.them == self.me {
            if self.own_trusted() {
                let dev = self.devices_of(&self.me).iter().find(|d| d.id == v.their_device)?.ed.clone();
                Some((0x01, ours?, dev))
            } else {
                Some((0x02, self.ed_key(), ours?))
            }
        } else {
            let theirs = self.ids.get(&v.them).map(|x| x.master.clone()).filter(|m| !m.is_empty())?;
            if !self.own_trusted() {
                return None;
            }
            Some((0x00, ours?, theirs))
        }
    }

    fn qr_possible(&self, i: usize) -> bool {
        let v = &self.verifs[i];
        self.qr_show && v.their_methods.iter().any(|m| m == QR_SCAN) && v.their_methods.iter().any(|m| m == RECIPROCATE) && self.qr_keys(i).is_some()
    }

    /// The code for verification `i` (its secret made the first time).
    fn qr_data(&mut self, i: usize) -> Option<Vec<u8>> {
        if !self.qr_possible(i) {
            return None;
        }
        let (mode, k1, k2) = self.qr_keys(i)?;
        let b1 = vodozemac::base64_decode(&k1).ok().filter(|b| b.len() == 32)?;
        let b2 = vodozemac::base64_decode(&k2).ok().filter(|b| b.len() == 32)?;
        let v = &mut self.verifs[i];
        if v.qr.as_ref().is_none_or(|q| q.key2 != k2 || q.mode != mode) {
            let mut secret = [0u8; 16];
            vodozemac::random_bytes(&mut secret);
            v.qr = Some(Qr { mode, key2: k2, secret, said: false, reciprocated: false });
        }
        let q = v.qr.as_ref()?;
        let id = v.id.as_bytes();
        let mut d = Vec::with_capacity(6 + 2 + 2 + id.len() + 64 + 16);
        d.extend_from_slice(b"MATRIX");
        d.push(0x02);
        d.push(q.mode);
        d.extend_from_slice(&(id.len() as u16).to_be_bytes());
        d.extend_from_slice(id);
        d.extend_from_slice(&b1);
        d.extend_from_slice(&b2);
        d.extend_from_slice(&q.secret);
        Some(d)
    }

    /// The user passes over the QR code: emoji instead.
    pub fn use_emoji(&mut self, id: &str) {
        let Some(i) = self.vi(id) else { return };
        if self.verifs[i].step == Step::Ready {
            self.send_sas_start(i);
        }
    }

    /// The user says the other device reports it scanned the code: finished once its secret came
    /// (now, or when it comes).
    pub fn qr_scanned(&mut self, id: &str) {
        let Some(i) = self.vi(id) else { return };
        let Some(q) = self.verifs[i].qr.as_mut() else { return };
        q.said = true;
        if q.reciprocated {
            self.qr_finish(i);
        }
    }

    fn got_reciprocate(&mut self, i: usize, c: &J) {
        let got = vodozemac::base64_decode(c.get("secret").text().trim_end_matches('=')).unwrap_or_default();
        let v = &mut self.verifs[i];
        let Some(q) = v.qr.as_mut() else {
            return self.vcancel(i, "m.unexpected_message", "No QR code was shown.");
        };
        if got.len() != q.secret.len() || got.iter().zip(q.secret.iter()).fold(0u8, |a, (x, y)| a | (x ^ y)) != 0 {
            return self.vcancel(i, "m.key_mismatch", "The scanned code did not match.");
        }
        q.reciprocated = true;
        let from = c.get("from_device").text();
        if !from.is_empty() {
            v.their_device = from;
        }
        v.step = Step::Started;
        if q.said {
            self.qr_finish(i);
        }
    }

    /// The scanned code's second key is trusted; done.
    fn qr_finish(&mut self, i: usize) {
        let Some(q) = self.verifs[i].qr.as_ref() else { return };
        let (mode, key2) = (q.mode, q.key2.clone());
        let them = self.verifs[i].them.clone();
        let their_device = self.verifs[i].their_device.clone();
        match mode {
            0x00 => {
                let Some(id) = self.ids.get_mut(&them).filter(|x| x.master == key2) else {
                    return self.vcancel(i, "m.key_mismatch", "Their keys changed meanwhile.");
                };
                id.verified = true;
                id.changed = false;
                self.sign_user(&them);
            }
            0x01 => {
                let Some(d) = self.devices_of(&them).iter().find(|d| d.id == their_device && d.ed == key2).cloned() else {
                    return self.vcancel(i, "m.key_mismatch", "The other device's key changed meanwhile.");
                };
                for x in self.devices.get_mut(&them).into_iter().flatten() {
                    if x.id == their_device {
                        x.verified = true;
                    }
                }
                self.sign_device(&d);
            }
            _ => {
                let me = self.me.clone();
                let Some(id) = self.ids.get_mut(&me).filter(|x| x.master == key2) else {
                    return self.vcancel(i, "m.key_mismatch", "Your keys changed meanwhile.");
                };
                id.verified = true;
                id.changed = false;
                self.request_secrets();
            }
        }
        self.dirty = true;
        self.verifs[i].sent_done = true;
        self.vsend(i, "m.key.verification.done", "");
        if self.verifs[i].got_done || matches!(self.verifs[i].channel, Channel::ToDevice) {
            self.verifs[i].step = Step::Done;
        }
    }
}
