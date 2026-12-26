//! Room keys from elsewhere: older lines made readable.
//!
//! - **Asking our other devices** (`m.room_key_request`, unencrypted to-device): for a line
//!   waiting for its key, once this device is verified. A key that comes back
//!   (`m.forwarded_room_key`, inside Olm) is taken only if we asked for it and it came from a
//!   verified device of ours; the others are then told to stop (`request_cancellation`).
//! - **Answering them**: a verified device of ours that asks for a key we have gets it, sent by
//!   Olm (the spec's rule: keys go only to the user's own verified devices).
//! - **The server's key backup** (`m.megolm_backup.v1.curve25519-aes-sha2`): its private key is
//!   the secret `m.megolm_backup.v1` (base64 of 32 bytes), from secret storage or from another
//!   device after a verification. With it a waiting line's key is fetched one session at a time
//!   (`GET /room_keys/keys/{room}/{session}`: a PDA does not hold a whole backup), and keys made or
//!   received here are added to it, so other apps can read what this device saw.
//!
//! A backed-up key: an ephemeral Curve25519 key, ECDH with the backup's key, HKDF-SHA-256 (salt
//! 32 zero bytes, empty info) to 80 bytes: AES key, MAC key, IV; AES-256-CBC with PKCS#7; the MAC
//! is the first 8 bytes of HMAC-SHA-256 of an **empty string** (libolm's bug, kept by everyone;
//! the spec says so). A key from the backup can't show who made it (anyone may add to a backup),
//! so its lines are marked, as Element marks them.
use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use aes::Aes256;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use mastoapi::json::J;
use sha2::Sha256;
use vodozemac::megolm::{ExportedSessionKey, InboundGroupSession, SessionConfig as MegolmConfig};
use vodozemac::{base64_decode, base64_encode, Curve25519PublicKey, Curve25519SecretKey};

use crate::e2ee::{Crypto, InS, Out, MEGOLM};
use crate::xsign::Trust;
use crate::{encode, quote};

/// The backup's private key, as a secret.
pub const BACKUP_SECRET: &str = "m.megolm_backup.v1";
pub const BACKUP_ALGORITHM: &str = "m.megolm_backup.v1.curve25519-aes-sha2";
pub const BACKUP_VERSION_PATH: &str = "/_matrix/client/v3/room_keys/version";
/// Keys added to the backup in one request.
const UPLOAD_BATCH: usize = 25;
/// Keys asked of other devices and the backup, kept to ask each once.
const ASKED_MAX: usize = 300;

/// The server's backup, once its key is known.
pub(crate) struct Backup {
    pub(crate) key: [u8; 32],
    /// None until the server said which version is current (and that it is ours).
    pub(crate) version: Option<String>,
}

/// A request the crypto wants made, and what its answer is for ([`Crypto::answered`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    BackupVersion,
    BackupKey { room: String, session: String },
    /// The session ids sent.
    BackupSent(Vec<String>),
}

pub fn backup_key_path(room: &str, session: &str, version: &str) -> String {
    format!("/_matrix/client/v3/room_keys/keys/{}/{}?version={}", encode(room), encode(session), encode(version))
}

pub fn backup_keys_path(version: &str) -> String {
    format!("/_matrix/client/v3/room_keys/keys?version={}", encode(version))
}

/// The backup's three keys from the ECDH secret.
fn backup_keys(shared: &[u8]) -> ([u8; 32], [u8; 32], [u8; 16]) {
    let mut okm = [0u8; 80];
    let _ = Hkdf::<Sha256>::new(Some(&[0u8; 32]), shared).expand(b"", &mut okm);
    let (mut a, mut m, mut iv) = ([0u8; 32], [0u8; 32], [0u8; 16]);
    a.copy_from_slice(&okm[..32]);
    m.copy_from_slice(&okm[32..64]);
    iv.copy_from_slice(&okm[64..]);
    (a, m, iv)
}

fn empty_mac(mac_key: &[u8; 32]) -> [u8; 8] {
    let m = <Hmac<Sha256> as KeyInit>::new_from_slice(mac_key).expect("any key length");
    let full: [u8; 32] = m.finalize().into_bytes().into();
    let mut out = [0u8; 8];
    out.copy_from_slice(&full[..8]);
    out
}

/// AES-256-CBC with PKCS#7 padding.
fn cbc_encrypt(key: &[u8; 32], iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let aes = Aes256::new_from_slice(key).expect("32 bytes");
    let pad = 16 - data.len() % 16;
    let mut buf = data.to_vec();
    buf.resize(data.len() + pad, pad as u8);
    let mut prev = *iv;
    for chunk in buf.chunks_mut(16) {
        let mut block = aes::Block::default();
        for i in 0..16 {
            block[i] = chunk[i] ^ prev[i];
        }
        aes.encrypt_block(&mut block);
        chunk.copy_from_slice(&block);
        prev.copy_from_slice(&block);
    }
    buf
}

fn cbc_decrypt(key: &[u8; 32], iv: &[u8; 16], data: &[u8]) -> Option<Vec<u8>> {
    if data.is_empty() || data.len() % 16 != 0 {
        return None;
    }
    let aes = Aes256::new_from_slice(key).ok()?;
    let mut out = Vec::with_capacity(data.len());
    let mut prev = *iv;
    for chunk in data.chunks(16) {
        let mut block = aes::Block::default();
        block.copy_from_slice(chunk);
        aes.decrypt_block(&mut block);
        for i in 0..16 {
            out.push(block[i] ^ prev[i]);
        }
        prev.copy_from_slice(chunk);
    }
    let pad = *out.last()? as usize;
    if pad == 0 || pad > 16 || out[out.len() - pad..].iter().any(|&b| b as usize != pad) {
        return None;
    }
    out.truncate(out.len() - pad);
    Some(out)
}

/// The backup's public key for its private key (unpadded base64).
pub fn backup_public(key: &[u8; 32]) -> String {
    Curve25519PublicKey::from(&Curve25519SecretKey::from_slice(key)).to_base64()
}

/// A key's `session_data` for the backup whose public key is `public`; `eph` is the ephemeral
/// private key (random; given for tests).
pub fn seal_for_backup(public: &str, plain: &str, eph: &[u8; 32]) -> Option<String> {
    let their = Curve25519PublicKey::from_base64(public).ok()?;
    let e = Curve25519SecretKey::from_slice(eph);
    let shared = e.diffie_hellman(&their)?;
    let (a, m, iv) = backup_keys(shared.as_bytes());
    let ct = cbc_encrypt(&a, &iv, plain.as_bytes());
    Some(format!(
        "{{\"ephemeral\":{},\"ciphertext\":{},\"mac\":{}}}",
        quote(&Curve25519PublicKey::from(&e).to_base64()),
        quote(&base64_encode(&ct)),
        quote(&base64_encode(empty_mac(&m)))
    ))
}

/// A backed-up key's plaintext (BackedUpSessionData JSON); None if it does not open.
pub fn open_from_backup(key: &[u8; 32], session_data: &J) -> Option<String> {
    let eph = Curve25519PublicKey::from_base64(session_data.get("ephemeral").text().trim_end_matches('=')).ok()?;
    let ct = base64_decode(session_data.get("ciphertext").text().trim_end_matches('=')).ok()?;
    let mac = base64_decode(session_data.get("mac").text().trim_end_matches('=')).ok()?;
    let shared = Curve25519SecretKey::from_slice(key).diffie_hellman(&eph)?;
    let (a, m, iv) = backup_keys(shared.as_bytes());
    // The MAC as everyone makes it (of nothing); one of the ciphertext, as the spec meant, too.
    let mut full = <Hmac<Sha256> as KeyInit>::new_from_slice(&m).expect("any key length");
    full.update(&ct);
    let meant: [u8; 32] = full.finalize().into_bytes().into();
    if mac[..] != empty_mac(&m)[..] && mac[..] != meant[..8] {
        return None;
    }
    String::from_utf8(cbc_decrypt(&a, &iv, &ct)?).ok()
}

impl Crypto {
    /// The backup's private key (the secret, base64): kept, and the server asked which backup is
    /// current. False if it is not 32 bytes.
    pub(crate) fn take_backup_key(&mut self, text: &str) -> bool {
        let Ok(b) = base64_decode(text.trim().trim_end_matches('=')) else { return false };
        let Ok(key) = <[u8; 32]>::try_from(&b[..]) else { return false };
        if self.backup.as_ref().is_some_and(|x| x.key == key && x.version.is_some()) {
            return true;
        }
        self.backup = Some(Backup { key, version: None });
        self.dirty = true;
        self.backup_asking = false;
        self.ask_backup_version();
        true
    }

    /// Asks which backup is current, unless that is asked already.
    fn ask_backup_version(&mut self) {
        if !self.backup_asking {
            self.backup_asking = true;
            self.out.push(Out::Http { method: "GET", path: BACKUP_VERSION_PATH.into(), body: String::new(), what: Ask::BackupVersion });
        }
    }

    /// The backup's key is known and its version checked.
    pub fn has_backup(&self) -> bool {
        self.backup.as_ref().is_some_and(|b| b.version.is_some())
    }

    /// The answer to a request the crypto asked for.
    pub fn answered(&mut self, what: Ask, status: u16, body: &[u8]) {
        let good = (200..300).contains(&status);
        match what {
            Ask::BackupVersion => {
                self.backup_asking = false;
                let j = J::new(body);
                let Some(b) = self.backup.as_mut() else { return };
                let public = j.get("auth_data").get("public_key").text();
                if good && j.get("algorithm").text() == BACKUP_ALGORITHM && public.trim_end_matches('=') == backup_public(&b.key) {
                    b.version = Some(j.get("version").text());
                    self.dirty = true;
                    self.tried_backup.clear(); // a new version may hold what the last did not
                } else if good || status == 404 {
                    // Another backup (made after our key) or none: our key is no use.
                    self.backup = None;
                    self.dirty = true;
                }
            }
            Ask::BackupKey { room, session } => {
                if !good {
                    return;
                }
                let j = J::new(body);
                let Some(b) = self.backup.as_ref() else { return };
                let Some(plain) = open_from_backup(&b.key, &j.get("session_data")) else { return };
                let p = J::new(plain.as_bytes());
                if p.get("algorithm").text() != MEGOLM {
                    return;
                }
                self.import_key(&room, &session, &p.get("session_key").text(), &p.get("sender_key").text(), true);
            }
            Ask::BackupSent(ids) => {
                self.backup_busy = false;
                if good {
                    for s in self.inbound.iter_mut().filter(|s| ids.contains(&s.id)) {
                        s.backed = true;
                    }
                    self.dirty = true;
                } else if status == 403 || status == 404 {
                    // Not the current version any more: ask again (a new one is not ours).
                    if let Some(b) = self.backup.as_mut() {
                        b.version = None;
                    }
                    self.ask_backup_version();
                }
            }
        }
    }

    /// A key from elsewhere (exported at some index) for a session: taken if new, or if it
    /// reads further back than the one we have. True if taken.
    fn import_key(&mut self, room: &str, session: &str, key: &str, sender_key: &str, from_backup: bool) -> bool {
        let Ok(k) = ExportedSessionKey::from_base64(key) else { return false };
        let s = InboundGroupSession::import(&k, MegolmConfig::version_1());
        if s.session_id() != session || room.is_empty() {
            return false;
        }
        if let Some(have) = self.inbound.iter().find(|x| x.room == room && x.id == session) {
            if have.s.first_known_index() <= s.first_known_index() {
                return false;
            }
        }
        self.inbound.retain(|x| !(x.room == room && x.id == session));
        // A key we had backed up stays so only if it is the same one; this one is the server's.
        self.add_inbound(InS { room: room.into(), id: session.into(), sender_key: sender_key.into(), s, backed: from_backup, from_backup });
        self.new_keys += 1;
        true
    }

    /// Asks for the keys of lines waiting for them (our other devices, the backup), and adds
    /// keys not yet backed up to the backup. Called after each sync and answer.
    pub fn keys_tick(&mut self) {
        if self.backup.as_ref().is_some_and(|b| b.version.is_none()) {
            self.ask_backup_version(); // after a restart, or a version asked for that never came
        }
        let mut want: Vec<(String, String, String)> = Vec::new(); // room, session, sender key
        for (room, ev) in &self.waiting {
            let c = J::new(ev.as_bytes());
            let c = c.get("content");
            let s = c.get("session_id").text();
            if !s.is_empty() && !want.iter().any(|w| w.1 == s) {
                want.push((room.clone(), s, c.get("sender_key").text()));
            }
        }
        let others = self.devices_of(&self.me).iter().any(|d| d.id != self.device && self.device_trust(d) == Trust::Verified);
        let ask_devices = others && self.own_trusted();
        let version = self.backup.as_ref().and_then(|b| b.version.clone());
        for (room, session, sender_key) in want {
            if ask_devices && !self.asked_keys.iter().any(|(s, _)| *s == session) {
                self.serial += 1;
                let rid = format!("almanac{}k{}", self.now_ms, self.serial);
                let content = format!(
                    "{{\"action\":\"request\",\"body\":{{\"algorithm\":{},\"room_id\":{},\"sender_key\":{},\"session_id\":{}}},\"request_id\":{},\"requesting_device_id\":{}}}",
                    quote(MEGOLM),
                    quote(&room),
                    quote(&sender_key),
                    quote(&session),
                    quote(&rid),
                    quote(&self.device)
                );
                let body = format!("{{\"messages\":{{{}:{{\"*\":{}}}}}}}", quote(&self.me), content);
                self.out.push(Out::ToDevice { kind: "m.room_key_request".into(), body });
                self.asked_keys.push((session.clone(), rid));
                if self.asked_keys.len() > ASKED_MAX {
                    self.asked_keys.remove(0);
                }
            }
            if let Some(v) = &version {
                if !self.tried_backup.contains(&session) {
                    self.out.push(Out::Http { method: "GET", path: backup_key_path(&room, &session, v), body: String::new(), what: Ask::BackupKey { room, session: session.clone() } });
                    self.tried_backup.push(session);
                    if self.tried_backup.len() > ASKED_MAX {
                        self.tried_backup.remove(0);
                    }
                }
            }
        }
        self.backup_upload();
    }

    /// Up to [`UPLOAD_BATCH`] keys not yet in the backup, sent (one request at a time).
    fn backup_upload(&mut self) {
        let Some(b) = self.backup.as_ref() else { return };
        let Some(version) = b.version.clone() else { return };
        if self.backup_busy {
            return;
        }
        let public = backup_public(&b.key);
        let mut rooms: Vec<(String, Vec<String>)> = Vec::new();
        let mut ids = Vec::new();
        let picked: Vec<usize> = self.inbound.iter().enumerate().filter(|(_, s)| !s.backed).map(|(i, _)| i).take(UPLOAD_BATCH).collect();
        for i in picked {
            let s = &self.inbound[i];
            let claimed = self.ed_of_curve(&s.sender_key);
            let plain = format!(
                "{{\"algorithm\":{},\"forwarding_curve25519_key_chain\":[],\"sender_claimed_keys\":{{\"ed25519\":{}}},\"sender_key\":{},\"session_key\":{}}}",
                quote(MEGOLM),
                quote(&claimed),
                quote(&s.sender_key),
                quote(&s.s.export_at_first_known_index().to_base64())
            );
            let mut eph = [0u8; 32];
            vodozemac::random_bytes(&mut eph);
            let Some(data) = seal_for_backup(&public, &plain, &eph) else { continue };
            let verified = s.sender_key == self.curve_key() || self.devices.values().flatten().any(|d| d.curve == s.sender_key && self.device_trust(d) == Trust::Verified);
            let entry = format!(
                "{}:{{\"first_message_index\":{},\"forwarded_count\":0,\"is_verified\":{},\"session_data\":{}}}",
                quote(&s.id),
                s.s.first_known_index(),
                verified,
                data
            );
            match rooms.iter_mut().find(|r| r.0 == s.room) {
                Some(r) => r.1.push(entry),
                None => rooms.push((s.room.clone(), alloc::vec![entry])),
            }
            ids.push(s.id.clone());
        }
        if ids.is_empty() {
            return;
        }
        let rooms: Vec<String> = rooms.iter().map(|(r, e)| format!("{}:{{\"sessions\":{{{}}}}}", quote(r), e.join(","))).collect();
        let body = format!("{{\"rooms\":{{{}}}}}", rooms.join(","));
        self.backup_busy = true;
        self.out.push(Out::Http { method: "PUT", path: backup_keys_path(&version), body, what: Ask::BackupSent(ids) });
    }

    /// The Ed25519 key of the device with this Curve25519 key (ours included); "" if unknown.
    fn ed_of_curve(&self, curve: &str) -> String {
        if curve == self.curve_key() {
            return self.ed_key();
        }
        self.devices.values().flatten().find(|d| d.curve == curve).map(|d| d.ed.clone()).unwrap_or_default()
    }

    /// An `m.forwarded_room_key` (inside Olm): taken if we asked and a verified device of ours
    /// sent it; the request is then called off on the others.
    pub(crate) fn forwarded_key(&mut self, sender: &str, curve: &str, p: &J) {
        let c = p.get("content");
        let session = c.get("session_id").text();
        let Some(i) = self.asked_keys.iter().position(|(s, _)| *s == session) else { return };
        if sender != self.me || c.get("algorithm").text() != MEGOLM {
            return;
        }
        let ok = self.devices_of(&self.me).iter().any(|d| d.curve == curve && d.id != self.device && self.device_trust(d) == Trust::Verified);
        if !ok {
            return;
        }
        if self.import_key(&c.get("room_id").text(), &session, &c.get("session_key").text(), &c.get("sender_key").text(), false) {
            let rid = self.asked_keys[i].1.clone(); // kept: never asked again
            let content = format!("{{\"action\":\"request_cancellation\",\"request_id\":{},\"requesting_device_id\":{}}}", quote(&rid), quote(&self.device));
            let body = format!("{{\"messages\":{{{}:{{\"*\":{}}}}}}}", quote(&self.me), content);
            self.out.push(Out::ToDevice { kind: "m.room_key_request".into(), body });
        }
    }

    /// Another device of ours asks for a room key: sent by Olm if it is verified, we have the
    /// key and a session with it.
    pub(crate) fn key_asked(&mut self, sender: &str, c: &J) {
        if sender != self.me || c.get("action").text() != "request" {
            return;
        }
        let dev = c.get("requesting_device_id").text();
        let Some(d) = self.devices_of(&self.me).iter().find(|d| d.id == dev).cloned() else { return };
        if dev == self.device || self.device_trust(&d) != Trust::Verified {
            return;
        }
        let b = c.get("body");
        let (room, session) = (b.get("room_id").text(), b.get("session_id").text());
        let Some(s) = self.inbound.iter().find(|s| s.room == room && s.id == session) else { return };
        let content = format!(
            "{{\"algorithm\":{},\"forwarding_curve25519_key_chain\":[],\"room_id\":{},\"sender_claimed_ed25519_key\":{},\"sender_key\":{},\"session_id\":{},\"session_key\":{}}}",
            quote(MEGOLM),
            quote(&room),
            quote(&self.ed_of_curve(&s.sender_key)),
            quote(&s.sender_key),
            quote(&session),
            quote(&s.s.export_at_first_known_index().to_base64())
        );
        if let Some(enc) = self.olm_encrypt(&d, "m.forwarded_room_key", &content) {
            let body = format!("{{\"messages\":{{{}:{{{}:{}}}}}}}", quote(&self.me), quote(&d.id), enc);
            self.out.push(Out::ToDevice { kind: "m.room.encrypted".into(), body });
        }
    }

    /// The backup's key for another device of ours (secret sharing), base64.
    pub(crate) fn backup_secret(&self) -> Option<String> {
        self.backup.as_ref().map(|b| base64_encode(b.key))
    }

    pub(crate) fn save_keys(&self, out: &mut String, key: &[u8; 32]) {
        if let Some(b) = &self.backup {
            let s = crate::ssss::encrypt(key, "almanac.backup", &b.key, {
                let mut iv = [0u8; 16];
                vodozemac::random_bytes(&mut iv);
                iv
            });
            out.push_str(&format!("backup {} {} {} {}\n", b.version.as_deref().unwrap_or("-"), s.iv, s.ciphertext, s.mac));
        }
    }

    pub(crate) fn load_keys(&mut self, p: &[&str], key: &[u8; 32]) {
        if p.len() == 5 && p[0] == "backup" {
            let s = crate::ssss::Sealed { iv: p[2].into(), ciphertext: p[3].into(), mac: p[4].into() };
            if let Some(k) = crate::ssss::decrypt(key, "almanac.backup", &s).and_then(|b| <[u8; 32]>::try_from(&b[..]).ok()) {
                self.backup = Some(Backup { key: k, version: if p[1] == "-" { None } else { Some(p[1].to_string()) } });
            }
        }
    }
}
