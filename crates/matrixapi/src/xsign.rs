//! Cross-signing (the spec's "Cross-signing"): each user has a master key, which signs their
//! self-signing key (which signs their devices) and their user-signing key (which signs other
//! users' master keys). From these:
//!
//! - a device is **cross-signed** when its owner's self-signing key signed it
//! - a person is **trusted** when verified here, or when our user-signing key signed their
//!   master key (and our own identity is trusted); we are trusted to ourselves when we hold our
//!   master or self-signing key, or verified another of our devices that has them
//! - a device is **verified** when verified here, or cross-signed by a trusted person
//!
//! Our own private keys come from setting cross-signing up here (`/keys/device_signing/upload`,
//! with the password: user-interactive auth), from secret storage (the recovery key,
//! `ssss.rs`), or from another of our devices after a verification (`m.secret.request`, answered
//! by an Olm-encrypted `m.secret.send`). With the self-signing key Chat signs its own device;
//! with the user-signing key, people it verified (`/keys/signatures/upload`).
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use mastoapi::json::J;
use vodozemac::{base64_decode, base64_encode, Ed25519SecretKey};

use crate::e2ee::{canonical, verify, Crypto, Device, Out};
use crate::quote;
use crate::ssss::{self, MASTER, SELF_SIGNING, USER_SIGNING};

pub const DEVICE_SIGNING_PATH: &str = "/_matrix/client/v3/keys/device_signing/upload";
pub const SIGNATURES_PATH: &str = "/_matrix/client/v3/keys/signatures/upload";

/// Someone's cross-signing keys as the server has them, and what we think of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ident {
    /// The master key ("" when the user has no cross-signing).
    pub master: String,
    /// The master key's object, canonical, without signatures (to sign it).
    pub master_json: String,
    /// The self-signing key, if the master key signed it.
    pub ssk: String,
    /// The user-signing key (ours only), if the master key signed it.
    pub usk: String,
    /// Verified here.
    pub verified: bool,
    /// Our user-signing key signed their master key.
    pub signed_by_us: bool,
    /// Their master key changed since it was verified (they reset their identity, or someone
    /// pretends to be them).
    pub changed: bool,
}

/// Our own private cross-signing keys, those we have.
#[derive(Default)]
pub struct Xs {
    pub(crate) master: Option<Ed25519SecretKey>,
    pub(crate) ssk: Option<Ed25519SecretKey>,
    pub(crate) usk: Option<Ed25519SecretKey>,
    /// Made by [`Crypto::setup_body`], waiting for the server to take them.
    pub(crate) pending: Option<[Ed25519SecretKey; 3]>,
}

/// How far a device is trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    Verified,
    /// Signed by its owner, who is not verified here.
    Signed,
    Unsigned,
}

/// A cross-signing key's object: `{"keys":..., "usage":[...], "user_id":...}`, canonical.
fn key_json(user: &str, usage: &str, public: &str) -> String {
    format!("{{\"keys\":{{{}:{}}},\"usage\":[{}],\"user_id\":{}}}", quote(&format!("ed25519:{}", public)), quote(public), quote(usage), quote(user))
}

/// `json` (canonical, unsigned) with `signatures` added: `{user: {key id: signature}}`.
fn with_signature(json: &str, user: &str, key_id: &str, sig: &str) -> String {
    format!("{},\"signatures\":{{{}:{{{}:{}}}}}}}", &json[..json.len() - 1], quote(user), quote(key_id), quote(sig))
}

fn public_of(k: &Ed25519SecretKey) -> String {
    k.public_key().to_base64()
}

/// A cross-signing key from `keys/query`: (public key, canonical JSON) if it is `usage` for
/// `user`.
fn read_key(j: &J, user: &str, usage: &str) -> Option<(String, String)> {
    if j.get("user_id").text() != user || !j.get("usage").items().any(|u| u.text() == usage) {
        return None;
    }
    let (_, k) = j.get("keys").members().next()?;
    Some((k.text(), canonical(j, &["signatures", "unsigned"])))
}

/// Signed by `signer`'s key `public` (an `ed25519:<public>` signature).
fn signed_by(j: &J, signer: &str, public: &str, json: &str) -> bool {
    let sig = j.get("signatures").get(signer).get(&format!("ed25519:{}", public)).text();
    !public.is_empty() && verify(public, json, &sig)
}

/// A secret (a private key) as stored: standard base64 of its 32 bytes, padded, as Element
/// writes it.
fn seed_text(k: &Ed25519SecretKey) -> String {
    let mut s = base64_encode(k.to_bytes().as_slice());
    while s.len() % 4 != 0 {
        s.push('=');
    }
    s
}

fn seed_of(text: &str) -> Option<Ed25519SecretKey> {
    let b = base64_decode(text.trim().trim_end_matches('=')).ok()?;
    let b: [u8; 32] = b.try_into().ok()?;
    Some(Ed25519SecretKey::from_slice(&b))
}

/// The server's user-interactive auth answer (401): its session, if a password stage alone
/// will do.
pub fn parse_uia(body: &[u8]) -> Option<String> {
    let j = J::new(body);
    let session = j.get("session").text();
    let ok = j.get("flows").items().any(|f| {
        let stages: Vec<String> = f.get("stages").items().map(|s| s.text()).collect();
        stages == ["m.login.password"]
    });
    (ok && !session.is_empty()).then_some(session)
}

/// The `auth` member for a password.
pub fn password_auth(user: &str, password: &str, session: &str) -> String {
    format!(
        "{{\"type\":\"m.login.password\",\"identifier\":{{\"type\":\"m.id.user\",\"user\":{}}},\"password\":{},\"session\":{}}}",
        quote(user),
        quote(password),
        quote(session)
    )
}

impl Crypto {
    /// The identities in a `keys/query` answer (our own first: others' trust needs it).
    pub(crate) fn take_identities(&mut self, j: &J) {
        let mut users: Vec<String> = j.get("device_keys").members().map(|(u, _)| u).collect();
        users.sort_by_key(|u| *u != self.me);
        for user in users {
            let old = self.ids.get(&user).cloned().unwrap_or_default();
            let mut id = Ident::default();
            let m = j.get("master_keys").get(&user);
            if let Some((public, json)) = read_key(&m, &user, "master") {
                id.master = public;
                id.master_json = json;
                let s = j.get("self_signing_keys").get(&user);
                if let Some((ssk, sj)) = read_key(&s, &user, "self_signing") {
                    if signed_by(&s, &user, &id.master, &sj) {
                        id.ssk = ssk;
                    }
                }
                let u = j.get("user_signing_keys").get(&user);
                if let Some((usk, uj)) = read_key(&u, &user, "user_signing") {
                    if signed_by(&u, &user, &id.master, &uj) {
                        id.usk = usk;
                    }
                }
                if user != self.me {
                    let my_usk = self.ids.get(&self.me).map(|i| i.usk.clone()).unwrap_or_default();
                    id.signed_by_us = signed_by(&m, &self.me, &my_usk, &id.master_json);
                }
            }
            if !old.master.is_empty() && old.master != id.master {
                // A new identity: what was verified was the old one.
                id.changed = old.verified || old.signed_by_us || old.changed;
                for d in self.devices.get_mut(&user).into_iter().flatten() {
                    d.verified = false;
                }
            } else {
                id.verified = old.verified;
                id.changed = old.changed;
            }
            if user == self.me {
                self.forget_wrong_keys(&id);
            }
            self.ids.insert(user, id);
        }
    }

    /// Our private keys that no longer match what the server has (reset from another app).
    fn forget_wrong_keys(&mut self, id: &Ident) {
        if self.xs.master.as_ref().is_some_and(|k| public_of(k) != id.master) {
            self.xs.master = None;
        }
        if self.xs.ssk.as_ref().is_some_and(|k| public_of(k) != id.ssk) {
            self.xs.ssk = None;
        }
        if self.xs.usk.as_ref().is_some_and(|k| public_of(k) != id.usk) {
            self.xs.usk = None;
        }
    }

    /// Our own identity on the server: None until asked (`keys/query` for ourselves), then
    /// whether there is one.
    pub fn has_identity(&self) -> Option<bool> {
        self.ids.get(&self.me).map(|i| !i.master.is_empty())
    }

    pub fn identity(&self, user: &str) -> Option<&Ident> {
        self.ids.get(user)
    }

    /// Our identity is trusted here (we can vouch for others with it).
    pub fn own_trusted(&self) -> bool {
        let Some(id) = self.ids.get(&self.me) else { return false };
        !id.master.is_empty()
            && (id.verified
                || self.xs.master.as_ref().is_some_and(|k| public_of(k) == id.master)
                || self.xs.ssk.as_ref().is_some_and(|k| public_of(k) == id.ssk))
    }

    pub fn user_trusted(&self, user: &str) -> bool {
        if user == self.me {
            return self.own_trusted();
        }
        let own_usk = self.ids.get(&self.me).is_some_and(|i| !i.usk.is_empty()) && self.own_trusted();
        self.ids.get(user).is_some_and(|i| !i.master.is_empty() && (i.verified || (i.signed_by_us && own_usk)))
    }

    pub fn device_trust(&self, d: &Device) -> Trust {
        if d.verified || (d.signed && self.user_trusted(&d.user)) {
            Trust::Verified
        } else if d.signed {
            Trust::Signed
        } else {
            Trust::Unsigned
        }
    }

    /// This device: signed by our self-signing key (as the server has it).
    pub fn this_device_signed(&self) -> bool {
        self.self_signed
    }

    /// Which private keys we hold: (master, self-signing, user-signing).
    pub fn holds(&self) -> (bool, bool, bool) {
        (self.xs.master.is_some(), self.xs.ssk.is_some(), self.xs.usk.is_some())
    }

    /// A line from `sender`'s device with Curve25519 key `curve`: to be marked? Only for people
    /// trusted here (as Element does): a device of theirs not verified, or not theirs at all.
    pub(crate) fn unsure(&self, sender: &str, curve: &str) -> bool {
        if curve == self.curve_key() || !self.user_trusted(sender) {
            return false;
        }
        match self.devices_of(sender).iter().find(|d| d.curve == curve) {
            Some(d) => self.device_trust(d) != Trust::Verified,
            None => true,
        }
    }

    // ---- setting cross-signing up ----

    /// `keys/device_signing/upload`'s body with new keys (made once, kept until the server
    /// takes them), and `auth` if given (the password, after the server asked for it).
    pub fn setup_body(&mut self, auth: Option<&str>) -> String {
        if self.xs.pending.is_none() {
            self.xs.pending = Some([Ed25519SecretKey::new(), Ed25519SecretKey::new(), Ed25519SecretKey::new()]);
        }
        let [m, s, u] = self.xs.pending.as_ref().unwrap();
        let mp = public_of(m);
        let master = key_json(&self.me, "master", &mp);
        let ssk = key_json(&self.me, "self_signing", &public_of(s));
        let usk = key_json(&self.me, "user_signing", &public_of(u));
        let kid = format!("ed25519:{}", mp);
        let ssk = with_signature(&ssk, &self.me, &kid, &m.sign(ssk.as_bytes()).to_base64());
        let usk = with_signature(&usk, &self.me, &kid, &m.sign(usk.as_bytes()).to_base64());
        let auth = auth.map_or(String::new(), |a| format!(",\"auth\":{}", a));
        format!("{{\"master_key\":{},\"self_signing_key\":{},\"user_signing_key\":{}{}}}", master, ssk, usk, auth)
    }

    /// The server took the new keys: they are ours, our identity is trusted, and this device
    /// gets signed (queued as [`Out::Signatures`]).
    pub fn setup_done(&mut self) {
        let Some([m, s, u]) = self.xs.pending.take() else { return };
        let id = Ident {
            master: public_of(&m),
            master_json: key_json(&self.me, "master", &public_of(&m)),
            ssk: public_of(&s),
            usk: public_of(&u),
            verified: true,
            ..Default::default()
        };
        self.ids.insert(self.me.clone(), id);
        self.xs = Xs { master: Some(m), ssk: Some(s), usk: Some(u), pending: None };
        self.dirty = true;
        self.sign_own_device();
    }

    /// Account data for secret storage with a new key (description, default, the three
    /// secrets): (type, content) to `PUT` each. The key is shown as [`ssss::recovery_key`].
    pub fn secret_storage_bodies(&self, key: &[u8; 32]) -> Vec<(String, String)> {
        let mut idb = [0u8; 24];
        vodozemac::random_bytes(&mut idb);
        let id: String = base64_encode(idb).chars().filter(|c| c.is_ascii_alphanumeric()).take(24).collect();
        let iv = || {
            let mut b = [0u8; 16];
            vodozemac::random_bytes(&mut b);
            b
        };
        let mut v = alloc::vec![(ssss::key_type(&id), ssss::KeyInfo::describe(key, iv()))];
        for (name, k) in [(MASTER, &self.xs.master), (SELF_SIGNING, &self.xs.ssk), (USER_SIGNING, &self.xs.usk)] {
            if let Some(k) = k {
                v.push((name.to_string(), ssss::secret_content(&id, key, name, &seed_text(k), iv())));
            }
        }
        v.push((ssss::DEFAULT_KEY.to_string(), format!("{{\"key\":{}}}", quote(&id))));
        v
    }

    // ---- secrets ----

    /// A private key from secret storage or another device: kept if it matches our identity
    /// (then this device is signed, if it can be now). False if it does not match.
    pub fn take_secret(&mut self, name: &str, text: &str) -> bool {
        if name == crate::keys::BACKUP_SECRET {
            return self.take_backup_key(text);
        }
        let Some(k) = seed_of(text) else { return false };
        let Some(id) = self.ids.get(&self.me).cloned() else { return false };
        let p = public_of(&k);
        let slot = match name {
            MASTER if p == id.master => &mut self.xs.master,
            SELF_SIGNING if p == id.ssk => &mut self.xs.ssk,
            USER_SIGNING if p == id.usk => &mut self.xs.usk,
            _ => return false,
        };
        *slot = Some(k);
        self.dirty = true;
        if name == SELF_SIGNING && !self.self_signed {
            self.sign_own_device();
        }
        true
    }

    /// The secrets we lack, asked of our other devices (each answers only if it verified us).
    pub fn request_secrets(&mut self) {
        let (m, s, u) = self.holds();
        let b = self.backup.is_some();
        for (name, have) in [(MASTER, m), (SELF_SIGNING, s), (USER_SIGNING, u), (crate::keys::BACKUP_SECRET, b)] {
            if have || self.asked_secrets.iter().any(|(_, n)| n == name) {
                continue;
            }
            self.serial += 1;
            let rid = format!("almanac{}{}", self.now_ms, self.serial);
            let content = format!(
                "{{\"name\":{},\"action\":\"request\",\"requesting_device_id\":{},\"request_id\":{}}}",
                quote(name),
                quote(&self.device),
                quote(&rid)
            );
            let body = format!("{{\"messages\":{{{}:{{\"*\":{}}}}}}}", quote(&self.me), content);
            self.out.push(Out::ToDevice { kind: "m.secret.request".into(), body });
            self.asked_secrets.push((rid, name.to_string()));
        }
    }

    /// An `m.secret.send` (Olm): taken if we asked for it and it came from a verified device of
    /// ours.
    pub(crate) fn secret_came(&mut self, sender: &str, curve: &str, p: &J) {
        let c = p.get("content");
        let rid = c.get("request_id").text();
        let Some(i) = self.asked_secrets.iter().position(|(r, _)| *r == rid) else { return };
        if sender != self.me {
            return;
        }
        let ok = self.devices_of(&self.me).iter().any(|d| d.curve == curve && self.device_trust(d) == Trust::Verified);
        if !ok {
            return;
        }
        let (_, name) = self.asked_secrets.remove(i);
        self.take_secret(&name, &c.get("secret").text());
    }

    /// Another of our devices asks for a secret: given, Olm-encrypted, if it is verified and we
    /// have a session with it.
    pub(crate) fn secret_asked(&mut self, sender: &str, c: &J) {
        if sender != self.me || c.get("action").text() != "request" {
            return;
        }
        let dev = c.get("requesting_device_id").text();
        let Some(d) = self.devices_of(&self.me).iter().find(|d| d.id == dev).cloned() else { return };
        if dev == self.device || self.device_trust(&d) != Trust::Verified {
            return;
        }
        let secret = match c.get("name").text().as_str() {
            MASTER => self.xs.master.as_ref().map(seed_text),
            SELF_SIGNING => self.xs.ssk.as_ref().map(seed_text),
            USER_SIGNING => self.xs.usk.as_ref().map(seed_text),
            crate::keys::BACKUP_SECRET => self.backup_secret(),
            _ => None,
        };
        let Some(secret) = secret else { return };
        let content = format!("{{\"request_id\":{},\"secret\":{}}}", quote(&c.get("request_id").text()), quote(&secret));
        if let Some(enc) = self.olm_encrypt(&d, "m.secret.send", &content) {
            let body = format!("{{\"messages\":{{{}:{{{}:{}}}}}}}", quote(&self.me), quote(&d.id), enc);
            self.out.push(Out::ToDevice { kind: "m.room.encrypted".into(), body });
        }
    }

    // ---- signing ----

    /// Signs this device with our self-signing key, and our master key with this device (so
    /// our other devices see this one vouches for it).
    pub(crate) fn sign_own_device(&mut self) {
        let Some(ssk) = self.xs.ssk.as_ref() else { return };
        let dev = self.device_keys_unsigned();
        let sig = ssk.sign(dev.as_bytes()).to_base64();
        let mut parts = alloc::vec![format!("{}:{}", quote(&self.device), with_signature(&dev, &self.me, &format!("ed25519:{}", public_of(ssk)), &sig))];
        if let Some(id) = self.ids.get(&self.me).filter(|i| !i.master_json.is_empty()) {
            let msig = self.account.sign(id.master_json.as_bytes()).to_base64();
            parts.push(format!("{}:{}", quote(&id.master), with_signature(&id.master_json, &self.me, &format!("ed25519:{}", self.device), &msig)));
        }
        self.out.push(Out::Signatures(format!("{{{}:{{{}}}}}", quote(&self.me), parts.join(","))));
        self.self_signed = true;
    }

    /// Signs another device of ours (verified here) with our self-signing key.
    pub(crate) fn sign_device(&mut self, d: &Device) {
        let Some(ssk) = self.xs.ssk.as_ref() else { return };
        if d.json.is_empty() {
            return;
        }
        let sig = ssk.sign(d.json.as_bytes()).to_base64();
        let obj = with_signature(&d.json, &self.me, &format!("ed25519:{}", public_of(ssk)), &sig);
        self.out.push(Out::Signatures(format!("{{{}:{{{}:{}}}}}", quote(&self.me), quote(&d.id), obj)));
    }

    /// Signs someone's master key (verified here) with our user-signing key.
    pub(crate) fn sign_user(&mut self, user: &str) {
        let Some(usk) = self.xs.usk.as_ref() else { return };
        let Some(id) = self.ids.get(user).filter(|i| !i.master_json.is_empty()) else { return };
        let sig = usk.sign(id.master_json.as_bytes()).to_base64();
        let obj = with_signature(&id.master_json, &self.me, &format!("ed25519:{}", public_of(usk)), &sig);
        let body = format!("{{{}:{{{}:{}}}}}", quote(user), quote(&id.master), obj);
        self.out.push(Out::Signatures(body));
        if let Some(i) = self.ids.get_mut(user) {
            i.signed_by_us = true;
        }
    }

    /// What Chat must send now.
    pub fn take_out(&mut self) -> Vec<Out> {
        core::mem::take(&mut self.out)
    }

    /// The time, for the age of verification requests.
    pub fn set_now(&mut self, ms: u64) {
        self.now_ms = ms;
    }

    /// `keys/query` for people a verification needs (None if none).
    pub fn users_query_body(&self) -> Option<String> {
        if self.need_users.is_empty() {
            return None;
        }
        let v: Vec<String> = self.need_users.iter().map(|u| format!("{}:[]", quote(u))).collect();
        Some(format!("{{\"device_keys\":{{{}}}}}", v.join(",")))
    }

    // ---- saving ----

    pub(crate) fn save_xsign(&self, out: &mut String, key: &[u8; 32]) {
        let dash = |s: &str| if s.is_empty() { "-".to_string() } else { s.to_string() };
        for (user, i) in &self.ids {
            let flags = format!("{}{}{}", i.verified as u8, i.signed_by_us as u8, i.changed as u8);
            let json = if i.master_json.is_empty() { "-".to_string() } else { base64_encode(&i.master_json) };
            out.push_str(&format!("id {} {} {} {} {} {}\n", user, dash(&i.master), dash(&i.ssk), dash(&i.usk), flags, json));
        }
        for (tag, name, k) in [("m", MASTER, &self.xs.master), ("s", SELF_SIGNING, &self.xs.ssk), ("u", USER_SIGNING, &self.xs.usk)] {
            if let Some(k) = k {
                let mut iv = [0u8; 16];
                vodozemac::random_bytes(&mut iv);
                let s = ssss::encrypt(key, &format!("almanac.{}", name), seed_text(k).as_bytes(), iv);
                out.push_str(&format!("xs {} {} {} {}\n", tag, s.iv, s.ciphertext, s.mac));
            }
        }
        if self.self_signed {
            out.push_str("selfsigned 1\n");
        }
    }

    pub(crate) fn load_xsign(&mut self, p: &[&str], key: &[u8; 32]) {
        let undash = |s: &str| if s == "-" { String::new() } else { s.to_string() };
        match (p[0], p.len()) {
            ("id", 7) => {
                let f = p[5].as_bytes();
                let json = base64_decode(p[6]).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                let id = Ident {
                    master: undash(p[2]),
                    master_json: json,
                    ssk: undash(p[3]),
                    usk: undash(p[4]),
                    verified: f.first() == Some(&b'1'),
                    signed_by_us: f.get(1) == Some(&b'1'),
                    changed: f.get(2) == Some(&b'1'),
                };
                self.ids.insert(p[1].to_string(), id);
            }
            ("xs", 5) => {
                let name = match p[1] {
                    "m" => MASTER,
                    "s" => SELF_SIGNING,
                    _ => USER_SIGNING,
                };
                let sealed = ssss::Sealed { iv: p[2].into(), ciphertext: p[3].into(), mac: p[4].into() };
                let k = ssss::decrypt(key, &format!("almanac.{}", name), &sealed).and_then(|b| seed_of(&String::from_utf8_lossy(&b)));
                match p[1] {
                    "m" => self.xs.master = k,
                    "s" => self.xs.ssk = k,
                    _ => self.xs.usk = k,
                }
            }
            ("selfsigned", 2) => self.self_signed = true,
            _ => {}
        }
    }
}
