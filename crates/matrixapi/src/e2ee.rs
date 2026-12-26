//! Encrypted rooms: Olm between devices and Megolm in rooms, done by our copy of vodozemac
//! (`vodozemac/ALMANAC.md`). Like the rest of this crate it makes no calls: it writes the
//! bodies Chat sends and reads the answers Chat gets, so all of it is tested on the PC.
//!
//! From the client-server API's "End-to-end encryption" chapter (spec.matrix.org v1.x):
//!
//! - this device's keys and one-time keys: `POST /_matrix/client/v3/keys/upload`, signed over
//!   canonical JSON; topped up when the sync's `device_one_time_keys_count` runs low
//! - room keys arrive as Olm-encrypted to-device events (`m.room_key`, in the sync's
//!   `to_device`); a room's lines (`m.room.encrypted`, `m.megolm.v1.aes-sha2`) are read with them;
//!   a line whose key has not come yet waits, and is read when it does
//! - sending: the members' devices (`/rooms/<room>/joined_members`, `POST /keys/query`), Olm
//!   sessions to those without one (`POST /keys/claim`), the room's key to each
//!   (`PUT /sendToDevice/m.room.encrypted/<txn>`), then the line itself, Megolm-encrypted
//!
//! Trust (`xsign.rs`, `verify.rs`): a device's keys are taken the first time they are seen, its
//! signature checked, and a later change refused (the device is left out). Cross-signing says
//! which devices their owners signed; a person is trusted once verified here (emoji or
//! numbers compared) or signed by our user-signing key. Room keys still go to every device of
//! every member; lines from a trusted person's unverified device are marked.
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use mastoapi::json::J;
use vodozemac::megolm::{
    GroupSession, GroupSessionPickle, InboundGroupSession, InboundGroupSessionPickle, MegolmMessage, SessionConfig as MegolmConfig,
    SessionKey,
};
use vodozemac::olm::{Account, AccountPickle, OlmMessage, Session, SessionConfig as OlmConfig, SessionPickle};
use vodozemac::{base64_decode, base64_encode, Curve25519PublicKey, Ed25519PublicKey, Ed25519Signature};

use crate::keys::{Ask, Backup};
use crate::verify::Verif;
use crate::xsign::{Ident, Xs};
use crate::{encode, quote};

pub use vodozemac::set_random_source;

pub const OLM: &str = "m.olm.v1.curve25519-aes-sha2";
pub const MEGOLM: &str = "m.megolm.v1.aes-sha2";
pub const UPLOAD_PATH: &str = "/_matrix/client/v3/keys/upload";
pub const QUERY_PATH: &str = "/_matrix/client/v3/keys/query";
pub const CLAIM_PATH: &str = "/_matrix/client/v3/keys/claim";

/// Olm sessions kept for each other device (newest first).
const OLM_PER_DEVICE: usize = 3;
/// Room keys kept (the oldest go first): about 1 KB each.
const INBOUND_MAX: usize = 400;
/// Lines kept waiting for their key.
const WAITING_MAX: usize = 200;
/// A room's own key is changed after this many lines or this long (the spec's defaults).
const ROTATE_MSGS: u32 = 100;
const ROTATE_MS: u64 = 7 * 24 * 3600 * 1000;
/// Saved state's first line.
const MAGIC: &str = "almanac-matrix-e2ee 1";

pub fn members_path(room: &str) -> String {
    format!("/_matrix/client/v3/rooms/{}/joined_members", encode(room))
}

pub fn to_device_path(txn: &str) -> String {
    format!("/_matrix/client/v3/sendToDevice/m.room.encrypted/{}", encode(txn))
}

pub fn send_encrypted_path(room: &str, txn: &str) -> String {
    format!("/_matrix/client/v3/rooms/{}/send/m.room.encrypted/{}", encode(room), encode(txn))
}

/// The members' ids from `joined_members`.
pub fn parse_members(body: &[u8]) -> Vec<String> {
    J::new(body).get("joined").members().map(|(id, _)| id).collect()
}

/// Why a line can't be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    /// Its room key has not come (yet): kept, and read when it does.
    NoKey,
    /// Damaged, replayed, from another room, or not Megolm.
    Bad,
}

/// Another device, from `keys/query`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Device {
    pub user: String,
    pub id: String,
    pub curve: String,
    pub ed: String,
    /// Signed by its owner's self-signing key (a cross-signed device).
    pub signed: bool,
    /// Verified here (emoji or numbers compared with it).
    pub verified: bool,
    /// Its keys as canonical JSON without signatures (to sign it).
    pub json: String,
}

/// What Chat must send for the crypto (verification, secrets, signatures).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// `PUT /sendToDevice/<kind>/<txn>` with this body.
    ToDevice { kind: String, body: String },
    /// A room event (encrypted first if the room is). `local` names a verification request
    /// whose event id Chat reports back ([`Crypto::room_request_sent`]).
    Room { room: String, kind: String, content: String, local: Option<String> },
    /// `POST /keys/signatures/upload` with this body.
    Signatures(String),
    /// Any other request; its answer goes to [`Crypto::answered`] with `what`.
    Http { method: &'static str, path: String, body: String, what: Ask },
}

pub(crate) struct OlmS {
    pub(crate) curve: String,
    pub(crate) s: Session,
}

pub(crate) struct InS {
    pub(crate) room: String,
    pub(crate) id: String,
    /// The Curve25519 key of the device that sent the key.
    pub(crate) sender_key: String,
    pub(crate) s: InboundGroupSession,
    /// In the server's key backup.
    pub(crate) backed: bool,
    /// Taken from the backup: who made it can't be shown.
    pub(crate) from_backup: bool,
}

struct OutS {
    room: String,
    s: GroupSession,
    made_ms: u64,
    /// Devices given this key, as "user device".
    shared: Vec<String>,
}

pub struct Crypto {
    pub(crate) me: String,
    pub(crate) device: String,
    pub(crate) account: Account,
    /// The device keys are on the server.
    published: bool,
    /// The server's count of our unused one-time keys (None: not told yet).
    otk_count: Option<u32>,
    /// The server has no unused fallback key of ours.
    need_fallback: bool,
    pub(crate) olm: Vec<OlmS>,
    pub(crate) inbound: Vec<InS>,
    outbound: Vec<OutS>,
    /// Known devices by user.
    pub(crate) devices: BTreeMap<String, Vec<Device>>,
    /// Users whose device lists must be asked for again.
    pub(crate) stale: Vec<String>,
    /// Users to ask about now (a verification with someone not known yet).
    pub(crate) need_users: Vec<String>,
    /// Cross-signing identities by user (one with an empty master: the user has none).
    pub(crate) ids: BTreeMap<String, Ident>,
    /// Our own cross-signing private keys, those we have.
    pub(crate) xs: Xs,
    /// Our device is signed by our self-signing key (as the server has it).
    pub(crate) self_signed: bool,
    /// Verifications under way.
    pub(crate) verifs: Vec<Verif>,
    /// Secrets asked of our other devices: (request id, name).
    pub(crate) asked_secrets: Vec<(String, String)>,
    /// What to send.
    pub(crate) out: Vec<Out>,
    /// The time (ms since 1970), for verification requests' age.
    pub(crate) now_ms: u64,
    /// A counter for ids made here.
    pub(crate) serial: u32,
    /// Members by room.
    members: BTreeMap<String, Vec<String>>,
    /// Lines waiting for their key: (room, event as JSON).
    pub(crate) waiting: Vec<(String, String)>,
    /// The server's key backup, once its key is known.
    pub(crate) backup: Option<Backup>,
    /// Chat can show a QR code (verification offers it).
    pub(crate) qr_show: bool,
    /// A backup upload is out.
    pub(crate) backup_busy: bool,
    /// Which backup is current is being asked.
    pub(crate) backup_asking: bool,
    /// Room keys asked of our other devices: (session id, request id).
    pub(crate) asked_keys: Vec<(String, String)>,
    /// Sessions looked for in the backup (each once a version).
    pub(crate) tried_backup: Vec<String>,
    /// (session id, message index, event id) seen, to refuse a replay.
    seen: Vec<(String, u32, String)>,
    /// Room keys that came in the last to-device events.
    pub(crate) new_keys: u32,
    /// Changed since [`Crypto::take_dirty`]: to be saved.
    pub(crate) dirty: bool,
    /// Devices (Curve25519 keys) a claim gave no one-time key for: not asked again until their
    /// user's devices are asked for again.
    tried: Vec<String>,
}

/// What a sync's to-device part and counts brought.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Took {
    pub room_keys: u32,
    pub bad: u32,
}

impl Crypto {
    /// A new device's keys (made from the random source given to vodozemac).
    pub fn new(me: &str, device: &str) -> Crypto {
        Crypto {
            me: me.to_string(),
            device: device.to_string(),
            account: Account::new(),
            published: false,
            otk_count: None,
            need_fallback: true,
            olm: Vec::new(),
            inbound: Vec::new(),
            outbound: Vec::new(),
            devices: BTreeMap::new(),
            stale: Vec::new(),
            need_users: Vec::new(),
            ids: BTreeMap::new(),
            xs: Xs::default(),
            self_signed: false,
            verifs: Vec::new(),
            asked_secrets: Vec::new(),
            out: Vec::new(),
            now_ms: 0,
            serial: 0,
            members: BTreeMap::new(),
            waiting: Vec::new(),
            seen: Vec::new(),
            new_keys: 0,
            dirty: true,
            tried: Vec::new(),
            backup: None,
            backup_busy: false,
            qr_show: false,
            backup_asking: false,
            asked_keys: Vec::new(),
            tried_backup: Vec::new(),
        }
    }

    /// True once after anything that must be saved changed (keys, sessions, waiting lines).
    /// Save after every encrypted line sent: a room key used again from an older copy would
    /// repeat its message numbers, which the others refuse.
    pub fn take_dirty(&mut self) -> bool {
        core::mem::take(&mut self.dirty)
    }

    pub fn user(&self) -> &str {
        &self.me
    }

    pub fn curve_key(&self) -> String {
        self.account.curve25519_key().to_base64()
    }

    pub fn ed_key(&self) -> String {
        self.account.ed25519_key().to_base64()
    }

    pub fn device(&self) -> &str {
        &self.device
    }

    /// The fingerprint shown to the user (the Ed25519 key in groups of four).
    pub fn fingerprint(&self) -> String {
        let k = self.ed_key();
        let v: Vec<String> = k.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect();
        v.join(" ")
    }

    // ---- keys/upload ----

    fn signed(&self, canonical: &str) -> String {
        format!(
            "{{{}:{{{}:{}}}}}",
            quote(&self.me),
            quote(&format!("ed25519:{}", self.device)),
            quote(&self.account.sign(canonical.as_bytes()).to_base64())
        )
    }

    /// Our device's keys as canonical JSON, unsigned (what each signature is over).
    pub(crate) fn device_keys_unsigned(&self) -> String {
        format!(
            "{{\"algorithms\":[{},{}],\"device_id\":{},\"keys\":{{{}:{},{}:{}}},\"user_id\":{}}}",
            quote(OLM),
            quote(MEGOLM),
            quote(&self.device),
            quote(&format!("curve25519:{}", self.device)),
            quote(&self.curve_key()),
            quote(&format!("ed25519:{}", self.device)),
            quote(&self.ed_key()),
            quote(&self.me)
        )
    }

    fn device_keys_json(&self) -> String {
        let unsigned = self.device_keys_unsigned();
        let sig = self.signed(&unsigned);
        format!("{},\"signatures\":{}}}", &unsigned[..unsigned.len() - 1], sig)
    }

    fn signed_key(&self, key: &Curve25519PublicKey, fallback: bool) -> String {
        let unsigned = if fallback {
            format!("{{\"fallback\":true,\"key\":{}}}", quote(&key.to_base64()))
        } else {
            format!("{{\"key\":{}}}", quote(&key.to_base64()))
        };
        format!("{},\"signatures\":{}}}", &unsigned[..unsigned.len() - 1], self.signed(&unsigned))
    }

    /// What to send to `keys/upload` now, if anything: the device keys once, one-time keys
    /// when the server has fewer than half of what it may hold, a fallback key when it has none.
    pub fn upload_body(&mut self) -> Option<String> {
        let max = self.account.max_number_of_one_time_keys() / 2;
        let mut parts: Vec<String> = Vec::new();
        if !self.published {
            parts.push(format!("\"device_keys\":{}", self.device_keys_json()));
        }
        let have = self.otk_count.unwrap_or(0) as usize;
        if self.otk_count.is_some() || !self.published {
            let unpublished = self.account.one_time_keys().len();
            if have + unpublished < max / 2 {
                self.account.generate_one_time_keys(max - have - unpublished);
            }
        }
        let otks = self.account.one_time_keys();
        if !otks.is_empty() {
            let v: Vec<String> = otks
                .iter()
                .map(|(id, k)| format!("{}:{}", quote(&format!("signed_curve25519:{}", id.to_base64())), self.signed_key(k, false)))
                .collect();
            parts.push(format!("\"one_time_keys\":{{{}}}", v.join(",")));
        }
        if self.need_fallback && self.account.fallback_key().is_empty() {
            self.account.generate_fallback_key();
        }
        let fb = self.account.fallback_key();
        if !fb.is_empty() {
            let v: Vec<String> = fb
                .iter()
                .map(|(id, k)| format!("{}:{}", quote(&format!("signed_curve25519:{}", id.to_base64())), self.signed_key(k, true)))
                .collect();
            parts.push(format!("\"fallback_keys\":{{{}}}", v.join(",")));
        }
        (!parts.is_empty()).then(|| format!("{{{}}}", parts.join(",")))
    }

    /// Whether the device keys must still go up (and so whether the device must first be
    /// checked: see [`Crypto::own_query_body`]).
    pub fn published(&self) -> bool {
        self.published
    }

    /// `keys/query` for our own user, asked before the first upload.
    pub fn own_query_body(&self) -> String {
        format!("{{\"device_keys\":{{{}:[]}}}}", quote(&self.me))
    }

    /// From that answer: true if this device already has other keys on the server (a sign-in
    /// by token shares another app's device). Then this one must not upload: its keys would
    /// take the other app's place.
    pub fn device_taken(&self, body: &[u8]) -> bool {
        let d = J::new(body).get("device_keys").get(&self.me).get(&self.device);
        let ed = d.get("keys").get(&format!("ed25519:{}", self.device)).text();
        !ed.is_empty() && ed != self.ed_key()
    }

    /// The server took the upload (its answer counts our one-time keys).
    pub fn uploaded(&mut self, body: &[u8]) {
        self.dirty = true;
        self.account.mark_keys_as_published();
        self.published = true;
        self.need_fallback = false;
        let n = J::new(body).get("one_time_key_counts").get("signed_curve25519");
        if !n.is_null() {
            self.otk_count = Some(n.number());
        }
    }

    /// The server lost our device keys (or forgot the device): send them again.
    pub fn republish(&mut self) {
        self.published = false;
    }

    // ---- the sync ----

    /// Takes in a sync's counts, device-list changes and to-device events.
    pub fn take_sync(&mut self, j: &J) -> Took {
        let n = j.get("device_one_time_keys_count").get("signed_curve25519");
        self.otk_count = Some(if n.is_null() { 0 } else { n.number() });
        let fb = j.get("device_unused_fallback_key_types");
        if fb.is_array() {
            self.need_fallback = !fb.items().any(|t| t.text() == "signed_curve25519");
        }
        let dl = j.get("device_lists");
        for u in dl.get("changed").items() {
            let u = u.text();
            if self.devices.contains_key(&u) && !self.stale.contains(&u) {
                self.stale.push(u);
            }
        }
        for u in dl.get("left").items() {
            let u = u.text();
            self.devices.remove(&u);
            self.stale.retain(|x| *x != u);
        }
        let mut took = Took::default();
        for e in j.get("to_device").get("events").items() {
            let kind = e.get("type").text();
            if kind != "m.room.encrypted" {
                self.plain_to_device(&kind, &e);
                continue;
            }
            match self.olm_decrypt(&e) {
                Some(n) => took.room_keys += n,
                None => took.bad += 1,
            }
        }
        self.new_keys += took.room_keys;
        if took.room_keys + took.bad > 0 {
            self.dirty = true; // Olm sessions moved on
        }
        took
    }

    /// An Olm to-device event: Some(room keys taken, 0 or 1), None if it couldn't be read.
    fn olm_decrypt(&mut self, e: &J) -> Option<u32> {
        let c = e.get("content");
        if c.get("algorithm").text() != OLM {
            return None;
        }
        let sender = e.get("sender").text();
        let their_curve = c.get("sender_key").text();
        let mine = c.get("ciphertext").get(&self.curve_key());
        let kind = mine.get("type").literal().parse::<usize>().ok()?;
        let bytes = base64_decode(mine.get("body").text()).ok()?;
        let msg = OlmMessage::from_parts(kind, &bytes).ok()?;
        let mut plain = None;
        for o in self.olm.iter_mut().filter(|o| o.curve == their_curve) {
            if let Ok(p) = o.s.decrypt(&msg) {
                plain = Some(p);
                break;
            }
        }
        if plain.is_none() {
            if let OlmMessage::PreKey(pre) = &msg {
                let key = Curve25519PublicKey::from_base64(&their_curve).ok()?;
                let made = self.account.create_inbound_session(OlmConfig::version_1(), key, pre).ok()?;
                self.add_olm(their_curve.clone(), made.session);
                plain = Some(made.plaintext);
            }
        }
        let plain = plain?;
        let p = J::new(&plain);
        // The checks the spec asks for: it was meant for us, and from who the server says.
        if p.get("recipient").text() != self.me || p.get("recipient_keys").get("ed25519").text() != self.ed_key() || p.get("sender").text() != sender {
            return None;
        }
        let kind = p.get("type").text();
        if kind != "m.room_key" {
            self.olm_to_device(&kind, &sender, &their_curve, &p);
            return Some(0);
        }
        let k = p.get("content");
        if k.get("algorithm").text() != MEGOLM {
            return Some(0);
        }
        let room = k.get("room_id").text();
        let id = k.get("session_id").text();
        let key = SessionKey::from_base64(&k.get("session_key").text()).ok()?;
        let s = InboundGroupSession::new(&key, MegolmConfig::version_1());
        if s.session_id() != id || room.is_empty() {
            return None;
        }
        if self.inbound.iter().any(|x| x.room == room && x.id == id) {
            return Some(0);
        }
        self.add_inbound(InS { room, id, sender_key: their_curve, s, backed: false, from_backup: false });
        Some(1)
    }

    fn add_olm(&mut self, curve: String, s: Session) {
        self.dirty = true;
        self.olm.insert(0, OlmS { curve: curve.clone(), s });
        let mut n = 0;
        self.olm.retain(|o| {
            if o.curve != curve {
                return true;
            }
            n += 1;
            n <= OLM_PER_DEVICE
        });
    }

    pub(crate) fn add_inbound(&mut self, s: InS) {
        self.dirty = true;
        self.inbound.push(s);
        if self.inbound.len() > INBOUND_MAX {
            self.inbound.remove(0);
        }
    }

    /// A room's encrypted event, read: the event as JSON with its plaintext's type and content,
    /// for the room's usual reading.
    pub fn decrypt(&mut self, room: &str, e: &J) -> Result<String, Unread> {
        let c = e.get("content");
        if c.get("algorithm").text() != MEGOLM {
            return Err(Unread::Bad);
        }
        let id = c.get("session_id").text();
        let event_id = e.get("event_id").text();
        let Some(s) = self.inbound.iter_mut().find(|s| s.room == room && s.id == id) else {
            return Err(Unread::NoKey);
        };
        let msg = MegolmMessage::from_base64(&c.get("ciphertext").text()).map_err(|_| Unread::Bad)?;
        let d = s.s.decrypt(&msg).map_err(|_| Unread::Bad)?;
        // The same index twice with another event id is a replay.
        if let Some(x) = self.seen.iter().find(|x| x.0 == id && x.1 == d.message_index) {
            if x.2 != event_id {
                return Err(Unread::Bad);
            }
        } else {
            self.seen.push((id.clone(), d.message_index, event_id));
            if self.seen.len() > 2000 {
                self.seen.drain(..500);
            }
        }
        let p = J::new(&d.plaintext);
        if p.get("room_id").text() != room || p.get("type").text().is_empty() {
            return Err(Unread::Bad);
        }
        let content = p.get("content");
        let content = if content.is_object() { core::str::from_utf8(raw(&content)).unwrap_or("{}") } else { "{}" };
        let (sender_key, from_backup) = self.inbound.iter().find(|s| s.room == room && s.id == id).map(|s| (s.sender_key.clone(), s.from_backup)).unwrap_or_default();
        let unsure = self.unsure(&e.get("sender").text(), &sender_key);
        let mut out = format!(
            "{{\"almanac_unsure\":{},\"almanac_backup\":{},\"type\":{},\"content\":{},\"sender\":{},\"event_id\":{},\"origin_server_ts\":{}",
            unsure,
            from_backup,
            quote(&p.get("type").text()),
            content,
            quote(&e.get("sender").text()),
            quote(&e.get("event_id").text()),
            e.get("origin_server_ts").literal().parse::<u64>().unwrap_or(0)
        );
        let u = e.get("unsigned");
        if u.is_object() {
            out.push_str(",\"unsigned\":");
            out.push_str(core::str::from_utf8(raw(&u)).unwrap_or("{}"));
        }
        out.push('}');
        Ok(out)
    }

    /// Keeps a line whose key has not come, to read when it does.
    pub fn wait(&mut self, room: &str, e: &J) {
        let id = e.get("event_id").text();
        if id.is_empty() || self.waiting.iter().any(|(_, w)| J::new(w.as_bytes()).get("event_id").text() == id) {
            return;
        }
        self.dirty = true;
        self.waiting.push((room.to_string(), String::from_utf8_lossy(raw(e)).into_owned()));
        if self.waiting.len() > WAITING_MAX {
            self.waiting.remove(0);
        }
    }

    /// Lines that can be read now that new keys came: (room, event as JSON, read).
    pub fn retry(&mut self) -> Vec<(String, String)> {
        if self.new_keys == 0 {
            return Vec::new();
        }
        self.new_keys = 0;
        self.dirty = true;
        let waiting = core::mem::take(&mut self.waiting);
        let mut out = Vec::new();
        for (room, ev) in waiting {
            match self.decrypt(&room, &J::new(ev.as_bytes())) {
                Ok(read) => out.push((room, read)),
                Err(Unread::NoKey) => self.waiting.push((room, ev)),
                Err(Unread::Bad) => {}
            }
        }
        out
    }

    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    // ---- sending: members, devices, Olm sessions, the room's key ----

    /// A room's members (from `joined_members`).
    pub fn set_members(&mut self, room: &str, members: Vec<String>) {
        let before = self.members.insert(room.to_string(), members.clone());
        // Someone left: the room's key must not reach them, so a new one is made.
        if before.is_some_and(|b| b.iter().any(|u| !members.contains(u))) {
            self.outbound.retain(|o| o.room != room);
        }
    }

    /// The members are not known (or a member event came): ask `joined_members`.
    pub fn knows_members(&self, room: &str) -> bool {
        self.members.contains_key(room)
    }

    pub fn forget_members(&mut self, room: &str) {
        self.members.remove(room);
    }

    fn people(&self, room: &str) -> Vec<String> {
        let mut v = self.members.get(room).cloned().unwrap_or_default();
        if !v.contains(&self.me) {
            v.push(self.me.clone());
        }
        v
    }

    /// The `keys/query` body for members whose devices are not known (or changed).
    pub fn query_body(&self, room: &str) -> Option<String> {
        let want: Vec<String> = self.people(room).into_iter().filter(|u| !self.devices.contains_key(u) || self.stale.contains(u)).collect();
        if want.is_empty() {
            return None;
        }
        let v: Vec<String> = want.iter().map(|u| format!("{}:[]", quote(u))).collect();
        Some(format!("{{\"device_keys\":{{{}}}}}", v.join(",")))
    }

    /// Takes in `keys/query`'s answer: each device's keys, signed by itself (and by its owner's
    /// self-signing key, when cross-signed), and the users' cross-signing keys. A device seen
    /// before whose keys changed is left out.
    pub fn take_query(&mut self, body: &[u8]) {
        self.dirty = true;
        let j = J::new(body);
        self.take_identities(&j);
        for (user, devs) in j.get("device_keys").members() {
            self.need_users.retain(|u| *u != user);
            let ssk = self.ids.get(&user).map(|i| i.ssk.clone()).unwrap_or_default();
            let old = self.devices.remove(&user).unwrap_or_default();
            let mut list = Vec::new();
            for (id, d) in devs.members() {
                if d.get("user_id").text() != user || d.get("device_id").text() != id {
                    continue;
                }
                let curve = d.get("keys").get(&format!("curve25519:{}", id)).text();
                let ed = d.get("keys").get(&format!("ed25519:{}", id)).text();
                let sig = d.get("signatures").get(&user).get(&format!("ed25519:{}", id)).text();
                if !verify(&ed, &canonical(&d, &["signatures", "unsigned"]), &sig) {
                    continue;
                }
                if old.iter().any(|o| o.id == id && (o.curve != curve || o.ed != ed)) {
                    continue;
                }
                let json = canonical(&d, &["signatures", "unsigned"]);
                let ssk_sig = d.get("signatures").get(&user).get(&format!("ed25519:{}", ssk)).text();
                let signed = !ssk.is_empty() && verify(&ssk, &json, &ssk_sig);
                if user == self.me && id == self.device {
                    self.self_signed = signed && ed == self.ed_key();
                    continue;
                }
                let verified = old.iter().any(|o| o.id == id && o.verified);
                list.push(Device { user: user.clone(), id, curve, ed, signed, verified, json });
            }
            self.stale.retain(|x| *x != user);
            self.tried.retain(|t| !list.iter().any(|d| d.curve == *t));
            self.devices.insert(user, list);
        }
    }

    pub fn devices_of(&self, user: &str) -> &[Device] {
        self.devices.get(user).map_or(&[], |v| v.as_slice())
    }

    pub(crate) fn room_devices(&self, room: &str) -> Vec<Device> {
        self.people(room).iter().flat_map(|u| self.devices_of(u).iter().cloned()).collect()
    }

    /// The `keys/claim` body for the room's devices that have no Olm session with us.
    pub fn claim_body(&self, room: &str) -> Option<String> {
        let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for d in self.room_devices(room) {
            if !self.olm.iter().any(|o| o.curve == d.curve) && !self.tried.contains(&d.curve) {
                by.entry(d.user.clone()).or_default().push(format!("{}:\"signed_curve25519\"", quote(&d.id)));
            }
        }
        if by.is_empty() {
            return None;
        }
        let v: Vec<String> = by.iter().map(|(u, ds)| format!("{}:{{{}}}", quote(u), ds.join(","))).collect();
        Some(format!("{{\"one_time_keys\":{{{}}}}}", v.join(",")))
    }

    /// Takes in `keys/claim`'s answer for `room`: an Olm session with each device whose key's
    /// signature is good. Returns how many were made; the room's devices still without one go
    /// without the room's key (until their user's devices are asked for again).
    pub fn take_claim(&mut self, room: &str, body: &[u8]) -> u32 {
        let made = self.claimed(body);
        for d in self.room_devices(room) {
            if !self.olm.iter().any(|o| o.curve == d.curve) && !self.tried.contains(&d.curve) {
                self.tried.push(d.curve);
            }
        }
        made
    }

    fn claimed(&mut self, body: &[u8]) -> u32 {
        let j = J::new(body);
        let mut made = 0;
        for (user, devs) in j.get("one_time_keys").members() {
            for (id, keys) in devs.members() {
                let Some(d) = self.devices_of(&user).iter().find(|d| d.id == id).cloned() else { continue };
                for (kid, k) in keys.members() {
                    if !kid.starts_with("signed_curve25519:") {
                        continue;
                    }
                    let sig = k.get("signatures").get(&user).get(&format!("ed25519:{}", id)).text();
                    if !verify(&d.ed, &canonical(&k, &["signatures", "unsigned"]), &sig) {
                        continue;
                    }
                    let (Ok(ik), Ok(otk)) = (Curve25519PublicKey::from_base64(&d.curve), Curve25519PublicKey::from_base64(&k.get("key").text())) else {
                        continue;
                    };
                    if let Ok(s) = self.account.create_outbound_session(OlmConfig::version_1(), ik, otk) {
                        self.add_olm(d.curve.clone(), s);
                        made += 1;
                    }
                    break;
                }
            }
        }
        made
    }

    /// Makes the room's key if it has none (or it is due for a change) and returns the
    /// `sendToDevice` body giving it to the devices that don't have it, if any.
    pub fn share_body(&mut self, room: &str, now_ms: u64) -> Option<String> {
        let due = |o: &OutS| o.s.message_index() >= ROTATE_MSGS || now_ms.saturating_sub(o.made_ms) >= ROTATE_MS;
        if self.outbound.iter().any(|o| o.room == room && due(o)) {
            self.outbound.retain(|o| o.room != room);
        }
        if !self.outbound.iter().any(|o| o.room == room) {
            let s = GroupSession::new(MegolmConfig::version_1());
            // Our own copy, to read our lines when they come back.
            let ins = InboundGroupSession::new(&s.session_key(), MegolmConfig::version_1());
            self.add_inbound(InS { room: room.to_string(), id: ins.session_id(), sender_key: self.curve_key(), s: ins, backed: false, from_backup: false });
            self.outbound.push(OutS { room: room.to_string(), s, made_ms: now_ms, shared: Vec::new() });
        }
        let devices = self.room_devices(room);
        let oi = self.outbound.iter().position(|o| o.room == room)?;
        let key_content = {
            let o = &self.outbound[oi];
            format!(
                "{{\"algorithm\":{},\"room_id\":{},\"session_id\":{},\"session_key\":{}}}",
                quote(MEGOLM),
                quote(room),
                quote(&o.s.session_id()),
                quote(&o.s.session_key().to_base64())
            )
        };
        let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut given = Vec::new();
        for d in devices {
            let tag = format!("{} {}", d.user, d.id);
            if self.outbound[oi].shared.contains(&tag) {
                continue;
            }
            let Some(content) = self.olm_encrypt(&d, "m.room_key", &key_content) else { continue };
            by.entry(d.user.clone()).or_default().push(format!("{}:{}", quote(&d.id), content));
            given.push(tag);
        }
        self.outbound[oi].shared.extend(given);
        self.dirty = true;
        if by.is_empty() {
            return None;
        }
        let v: Vec<String> = by.iter().map(|(u, ds)| format!("{}:{{{}}}", quote(u), ds.join(","))).collect();
        Some(format!("{{\"messages\":{{{}}}}}", v.join(",")))
    }

    /// A to-device event's content, Olm-encrypted for one device (None without a session).
    pub(crate) fn olm_encrypt(&mut self, d: &Device, kind: &str, content: &str) -> Option<String> {
        let plain = format!(
            "{{\"type\":{},\"content\":{},\"sender\":{},\"sender_device\":{},\"keys\":{{\"ed25519\":{}}},\"recipient\":{},\"recipient_keys\":{{\"ed25519\":{}}}}}",
            quote(kind),
            content,
            quote(&self.me),
            quote(&self.device),
            quote(&self.ed_key()),
            quote(&d.user),
            quote(&d.ed)
        );
        let my_curve = self.curve_key();
        let o = self.olm.iter_mut().find(|o| o.curve == d.curve)?;
        let (t, bytes) = o.s.encrypt(plain.as_bytes()).ok()?.to_parts();
        Some(format!(
            "{{\"algorithm\":{},\"sender_key\":{},\"ciphertext\":{{{}:{{\"type\":{},\"body\":{}}}}}}}",
            quote(OLM),
            quote(&my_curve),
            quote(&d.curve),
            t,
            quote(&base64_encode(bytes))
        ))
    }

    /// A line for the room, Megolm-encrypted: the `m.room.encrypted` content to send. Call
    /// [`Crypto::share_body`] first (it makes the key).
    pub fn encrypt(&mut self, room: &str, kind: &str, content: &str) -> Option<String> {
        let my_curve = self.curve_key();
        let device = self.device.clone();
        let o = self.outbound.iter_mut().find(|o| o.room == room)?;
        let plain = format!("{{\"type\":{},\"content\":{},\"room_id\":{}}}", quote(kind), content, quote(room));
        let m = o.s.encrypt(plain.as_bytes());
        self.dirty = true;
        Some(format!(
            "{{\"algorithm\":{},\"sender_key\":{},\"ciphertext\":{},\"session_id\":{},\"device_id\":{}}}",
            quote(MEGOLM),
            quote(&my_curve),
            quote(&m.to_base64()),
            quote(&o.s.session_id()),
            quote(&device)
        ))
    }

    /// Drops the room's key (a member left, or the user asks): the next line makes a new one.
    pub fn new_room_key(&mut self, room: &str) {
        self.dirty = true;
        self.outbound.retain(|o| o.room != room);
    }

    // ---- saving ----

    /// Everything as text, each secret part encrypted with `key` (vodozemac's pickles).
    pub fn save(&self, key: &[u8; 32]) -> String {
        let mut out = String::new();
        let line = |out: &mut String, parts: &[&str]| {
            out.push_str(&parts.join(" "));
            out.push('\n');
        };
        line(&mut out, &[MAGIC]);
        line(&mut out, &["me", &self.me, &self.device, if self.published { "1" } else { "0" }]);
        line(&mut out, &["account", &self.account.pickle().encrypt(key)]);
        for o in self.olm.iter().rev() {
            line(&mut out, &["olm", &o.curve, &o.s.pickle().encrypt(key)]);
        }
        for s in &self.inbound {
            let flags = match (s.backed, s.from_backup) {
                (false, false) => "-",
                (true, false) => "b",
                (false, true) => "i",
                (true, true) => "bi",
            };
            line(&mut out, &["in", &s.room, &s.id, &s.sender_key, &s.s.pickle().encrypt(key), flags]);
        }
        for o in &self.outbound {
            line(&mut out, &["out", &o.room, &o.made_ms.to_string(), &o.s.pickle().encrypt(key)]);
            for t in &o.shared {
                let (u, d) = t.split_once(' ').unwrap_or((t, ""));
                line(&mut out, &["shared", &o.room, u, d]);
            }
        }
        for d in self.devices.values().flatten() {
            let json = base64_encode(&d.json);
            line(&mut out, &["dev", &d.user, &d.id, &d.curve, &d.ed, if d.signed { "1" } else { "0" }, if d.verified { "1" } else { "0" }, if json.is_empty() { "-" } else { &json }]);
        }
        self.save_xsign(&mut out, key);
        self.save_keys(&mut out, key);
        for (room, ev) in &self.waiting {
            line(&mut out, &["wait", room, &base64_encode(ev)]);
        }
        out
    }

    /// Saved text read back; None if it is not ours or the key is wrong.
    pub fn load(text: &str, key: &[u8; 32]) -> Option<Crypto> {
        let mut lines = text.lines();
        if lines.next()? != MAGIC {
            return None;
        }
        let mut c: Option<Crypto> = None;
        let (mut me, mut device, mut published) = (String::new(), String::new(), false);
        for l in lines {
            let p: Vec<&str> = l.split(' ').collect();
            match (p[0], p.len()) {
                ("me", 4) => {
                    me = p[1].to_string();
                    device = p[2].to_string();
                    published = p[3] == "1";
                }
                ("account", 2) => {
                    let mut x = Crypto::new(&me, &device);
                    x.account = Account::from_pickle(AccountPickle::from_encrypted(p[1], key).ok()?);
                    x.published = published;
                    x.dirty = false;
                    c = Some(x);
                }
                (_, _) if c.is_none() => return None,
                ("olm", 3) => {
                    if let Ok(s) = SessionPickle::from_encrypted(p[2], key) {
                        let c = c.as_mut()?;
                        c.add_olm(p[1].to_string(), Session::from_pickle(s));
                    }
                }
                ("in", 5) | ("in", 6) => {
                    if let Ok(s) = InboundGroupSessionPickle::from_encrypted(p[4], key) {
                        let c = c.as_mut()?;
                        let flags = p.get(5).copied().unwrap_or("-");
                        c.inbound.push(InS {
                            room: p[1].into(),
                            id: p[2].into(),
                            sender_key: p[3].into(),
                            s: InboundGroupSession::from_pickle(s),
                            backed: flags.contains('b'),
                            from_backup: flags.contains('i'),
                        });
                    }
                }
                ("out", 4) => {
                    if let Ok(s) = GroupSessionPickle::from_encrypted(p[3], key) {
                        let c = c.as_mut()?;
                        c.outbound.push(OutS { room: p[1].into(), s: GroupSession::from_pickle(s), made_ms: p[2].parse().unwrap_or(0), shared: Vec::new() });
                    }
                }
                ("shared", 4) => {
                    let c = c.as_mut()?;
                    if let Some(o) = c.outbound.iter_mut().find(|o| o.room == p[1]) {
                        o.shared.push(format!("{} {}", p[2], p[3]));
                    }
                }
                ("dev", 5) => {
                    let c = c.as_mut()?;
                    c.devices.entry(p[1].to_string()).or_default().push(Device { user: p[1].into(), id: p[2].into(), curve: p[3].into(), ed: p[4].into(), ..Default::default() });
                }
                ("dev", 8) => {
                    let c = c.as_mut()?;
                    let json = base64_decode(p[7]).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                    c.devices.entry(p[1].to_string()).or_default().push(Device {
                        user: p[1].into(),
                        id: p[2].into(),
                        curve: p[3].into(),
                        ed: p[4].into(),
                        signed: p[5] == "1",
                        verified: p[6] == "1",
                        json,
                    });
                }
                ("id", _) | ("xs", _) | ("selfsigned", _) => {
                    let c = c.as_mut()?;
                    c.load_xsign(&p, key);
                }
                ("backup", _) => {
                    let c = c.as_mut()?;
                    c.load_keys(&p, key);
                }
                ("wait", 3) => {
                    let c = c.as_mut()?;
                    if let Ok(b) = base64_decode(p[2]) {
                        c.waiting.push((p[1].to_string(), String::from_utf8_lossy(&b).into_owned()));
                    }
                }
                _ => {}
            }
        }
        c.map(|mut c| {
            c.dirty = false;
            c
        })
    }
}

/// A piece of JSON's own text.
fn raw<'a>(j: &J<'a>) -> &'a [u8] {
    j.bytes()
}

/// An Ed25519 signature checked (all base64).
pub fn verify(key: &str, message: &str, sig: &str) -> bool {
    let (Ok(k), Ok(s)) = (Ed25519PublicKey::from_base64(key), Ed25519Signature::from_base64(sig)) else {
        return false;
    };
    k.verify(message.as_bytes(), &s).is_ok()
}

/// Canonical JSON (the spec's appendix): members sorted, no spaces, strings escaped only where
/// they must be; `skip` leaves out top-level members.
pub fn canonical(j: &J, skip: &[&str]) -> String {
    let mut out = String::new();
    put(&mut out, j, skip);
    out
}

fn put(out: &mut String, j: &J, skip: &[&str]) {
    if j.is_object() {
        let mut m: Vec<(String, J)> = j.members().filter(|(k, _)| !skip.contains(&k.as_str())).collect();
        m.sort_by(|a, b| a.0.cmp(&b.0));
        out.push('{');
        for (i, (k, v)) in m.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&quote(k));
            out.push(':');
            put(out, v, &[]);
        }
        out.push('}');
    } else if j.is_array() {
        out.push('[');
        for (i, v) in j.items().enumerate() {
            if i > 0 {
                out.push(',');
            }
            put(out, &v, &[]);
        }
        out.push(']');
    } else if j.is_string() {
        out.push_str(&quote(&j.text()));
    } else if j.is_null() {
        out.push_str("null");
    } else {
        out.push_str(j.literal());
    }
}
