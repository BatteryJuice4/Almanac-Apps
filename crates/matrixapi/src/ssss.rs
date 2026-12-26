//! Secret storage (the spec's "Secrets" module, `m.secret_storage.v1.aes-hmac-sha2`): secrets
//! kept encrypted in the account's data on the server, opened with the recovery key (or the
//! passphrase it was made from). Chat keeps the cross-signing keys there.
//!
//! - a secret's keys: HKDF-SHA-256 of the storage key, a salt of 32 zero bytes, the secret's
//!   name as the info: 64 bytes, the AES key then the MAC key
//! - AES-256-CTR with a random IV whose bit 63 is cleared; HMAC-SHA-256 of the ciphertext
//! - iv, ciphertext and mac in unpadded base64 (padded is read too)
//! - the key's own check: 32 zero bytes encrypted with the name ""
//! - the recovery key: 0x8B 0x01, the key, a parity byte (all XORed), in base58, a space after
//!   every fourth character
//! - a passphrase: PBKDF2 with SHA-512 (`m.pbkdf2`: salt, iterations, bits)
//!
//! The same encryption keeps Chat's own copies of the cross-signing keys in its file.
use aes::cipher::{BlockCipherEncrypt, KeyInit};
use aes::Aes256;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use mastoapi::json::J;
use sha2::{Sha256, Sha512};
use vodozemac::{base64_decode, base64_encode};

use crate::{encode, quote};

pub const ALGORITHM: &str = "m.secret_storage.v1.aes-hmac-sha2";
pub const DEFAULT_KEY: &str = "m.secret_storage.default_key";
pub const MASTER: &str = "m.cross_signing.master";
pub const SELF_SIGNING: &str = "m.cross_signing.self_signing";
pub const USER_SIGNING: &str = "m.cross_signing.user_signing";

const BASE58: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

/// The account data of type `kind`.
pub fn account_data_path(me: &str, kind: &str) -> String {
    format!("/_matrix/client/v3/user/{}/account_data/{}", encode(me), encode(kind))
}

/// The event type of a storage key's description.
pub fn key_type(id: &str) -> String {
    format!("m.secret_storage.key.{}", id)
}

fn derive(key: &[u8; 32], name: &str) -> ([u8; 32], [u8; 32]) {
    let mut okm = [0u8; 64];
    let _ = Hkdf::<Sha256>::new(Some(&[0u8; 32]), key).expand(name.as_bytes(), &mut okm);
    let (mut a, mut m) = ([0u8; 32], [0u8; 32]);
    a.copy_from_slice(&okm[..32]);
    m.copy_from_slice(&okm[32..]);
    (a, m)
}

/// AES-256-CTR (the counter is the whole IV, big-endian).
fn ctr(key: &[u8; 32], iv: &[u8; 16], data: &mut [u8]) {
    let Ok(aes) = Aes256::new_from_slice(key) else { return };
    let mut counter = *iv;
    for chunk in data.chunks_mut(16) {
        let mut block = aes::Block::default();
        block.copy_from_slice(&counter);
        aes.encrypt_block(&mut block);
        for (d, k) in chunk.iter_mut().zip(block.iter()) {
            *d ^= k;
        }
        for b in counter.iter_mut().rev() {
            *b = b.wrapping_add(1);
            if *b != 0 {
                break;
            }
        }
    }
}

fn mac_of(key: &[u8; 32], data: &[u8]) -> [u8; 32] {
    let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("any key length");
    m.update(data);
    m.finalize().into_bytes().into()
}

/// What one encryption gives: (iv, ciphertext, mac), unpadded base64.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sealed {
    pub iv: String,
    pub ciphertext: String,
    pub mac: String,
}

/// Encrypts `data` as the secret `name`, with `iv` (16 random bytes; bit 63 is cleared here).
pub fn encrypt(key: &[u8; 32], name: &str, data: &[u8], iv: [u8; 16]) -> Sealed {
    let mut iv = iv;
    iv[8] &= 0x7f;
    let (a, m) = derive(key, name);
    let mut ct = data.to_vec();
    ctr(&a, &iv, &mut ct);
    Sealed { iv: base64_encode(iv), ciphertext: base64_encode(&ct), mac: base64_encode(mac_of(&m, &ct)) }
}

/// Opens what [`encrypt`] sealed; None if the MAC does not match (a wrong key).
pub fn decrypt(key: &[u8; 32], name: &str, s: &Sealed) -> Option<Vec<u8>> {
    let iv: [u8; 16] = base64_decode(s.iv.trim_end_matches('=')).ok()?.try_into().ok()?;
    let mut ct = base64_decode(s.ciphertext.trim_end_matches('=')).ok()?;
    let mac = base64_decode(s.mac.trim_end_matches('=')).ok()?;
    let (a, m) = derive(key, name);
    if !same(&mac_of(&m, &ct), &mac) {
        return None;
    }
    ctr(&a, &iv, &mut ct);
    Some(ct)
}

/// Compared without stopping at the first difference.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// A storage key's description (`m.secret_storage.key.<id>`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyInfo {
    pub id: String,
    pub iv: String,
    pub mac: String,
    /// `m.pbkdf2`: (salt, iterations, bits).
    pub passphrase: Option<(String, u32, u32)>,
}

impl KeyInfo {
    pub fn parse(id: &str, body: &[u8]) -> Option<KeyInfo> {
        let j = J::new(body);
        if j.get("algorithm").text() != ALGORITHM {
            return None;
        }
        let p = j.get("passphrase");
        let passphrase = (p.get("algorithm").text() == "m.pbkdf2").then(|| {
            let bits = p.get("bits").number();
            (p.get("salt").text(), p.get("iterations").number(), if bits == 0 { 256 } else { bits })
        });
        Some(KeyInfo { id: id.into(), iv: j.get("iv").text(), mac: j.get("mac").text(), passphrase })
    }

    /// Whether `key` is this one (a description without a check takes any key, as the spec says).
    pub fn check(&self, key: &[u8; 32]) -> bool {
        if self.iv.is_empty() || self.mac.is_empty() {
            return true;
        }
        let Some(iv) = base64_decode(self.iv.trim_end_matches('=')).ok().and_then(|v| <[u8; 16]>::try_from(v).ok()) else {
            return false;
        };
        let mine = encrypt(key, "", &[0u8; 32], iv);
        let theirs = base64_decode(self.mac.trim_end_matches('=')).unwrap_or_default();
        same(&base64_decode(&mine.mac).unwrap_or_default(), &theirs)
    }

    /// The description to store for a new key.
    pub fn describe(key: &[u8; 32], iv: [u8; 16]) -> String {
        let s = encrypt(key, "", &[0u8; 32], iv);
        format!("{{\"algorithm\":{},\"iv\":{},\"mac\":{}}}", quote(ALGORITHM), quote(&s.iv), quote(&s.mac))
    }
}

/// The default key's id from `m.secret_storage.default_key`.
pub fn parse_default_key(body: &[u8]) -> String {
    J::new(body).get("key").text()
}

/// A stored secret (`{"encrypted": {<key id>: {iv, ciphertext, mac}}}`) for key `id`.
pub fn parse_secret(body: &[u8], id: &str) -> Option<Sealed> {
    let e = J::new(body).get("encrypted").get(id);
    let s = Sealed { iv: e.get("iv").text(), ciphertext: e.get("ciphertext").text(), mac: e.get("mac").text() };
    (!s.ciphertext.is_empty()).then_some(s)
}

/// A secret's account data, encrypted with key `id`.
pub fn secret_content(id: &str, key: &[u8; 32], name: &str, secret: &str, iv: [u8; 16]) -> String {
    let s = encrypt(key, name, secret.as_bytes(), iv);
    format!(
        "{{\"encrypted\":{{{}:{{\"iv\":{},\"ciphertext\":{},\"mac\":{}}}}}}}",
        quote(id),
        quote(&s.iv),
        quote(&s.ciphertext),
        quote(&s.mac)
    )
}

/// The recovery key as shown: base58 in groups of four.
pub fn recovery_key(key: &[u8; 32]) -> String {
    let mut raw = Vec::with_capacity(35);
    raw.extend_from_slice(&[0x8b, 0x01]);
    raw.extend_from_slice(key);
    raw.push(raw.iter().fold(0, |a, b| a ^ b));
    let s = base58(&raw);
    let v: Vec<String> = s.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect();
    v.join(" ")
}

/// A recovery key typed in (spaces anywhere); None if it is not one.
pub fn parse_recovery_key(text: &str) -> Option<[u8; 32]> {
    let s: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let raw = unbase58(&s)?;
    if raw.len() != 35 || raw[0] != 0x8b || raw[1] != 0x01 || raw.iter().fold(0, |a, b| a ^ b) != 0 {
        return None;
    }
    raw[2..34].try_into().ok()
}

fn base58(b: &[u8]) -> String {
    let zeros = b.iter().take_while(|&&x| x == 0).count();
    let mut digits: Vec<u8> = Vec::new(); // little-endian base 58
    for &x in b {
        let mut carry = x as u32;
        for d in digits.iter_mut() {
            carry += (*d as u32) << 8;
            *d = (carry % 58) as u8;
            carry /= 58;
        }
        while carry > 0 {
            digits.push((carry % 58) as u8);
            carry /= 58;
        }
    }
    let mut s = String::new();
    for _ in 0..zeros {
        s.push('1');
    }
    for &d in digits.iter().rev() {
        s.push(BASE58[d as usize] as char);
    }
    s
}

fn unbase58(s: &str) -> Option<Vec<u8>> {
    let zeros = s.bytes().take_while(|&c| c == b'1').count();
    let mut bytes: Vec<u8> = Vec::new(); // little-endian base 256
    for c in s.bytes() {
        let mut carry = BASE58.iter().position(|&x| x == c)? as u32;
        for b in bytes.iter_mut() {
            carry += (*b as u32) * 58;
            *b = carry as u8;
            carry >>= 8;
        }
        while carry > 0 {
            bytes.push(carry as u8);
            carry >>= 8;
        }
    }
    let mut out = alloc::vec![0u8; zeros];
    out.extend(bytes.iter().rev());
    Some(out)
}

/// The key a passphrase gives (`m.pbkdf2`): PBKDF2-HMAC-SHA-512, the first `bits` / 8 bytes
/// (256 bits: the whole key). Slow on purpose: many thousands of rounds.
pub fn passphrase_key(pass: &str, salt: &str, iterations: u32) -> [u8; 32] {
    let prf = <Hmac<Sha512> as KeyInit>::new_from_slice(pass.as_bytes()).expect("any key length");
    let mut u = {
        let mut m = prf.clone();
        m.update(salt.as_bytes());
        m.update(&1u32.to_be_bytes());
        m.finalize().into_bytes()
    };
    let mut t = u;
    for _ in 1..iterations.max(1) {
        let mut m = prf.clone();
        m.update(&u);
        u = m.finalize().into_bytes();
        for (a, b) in t.iter_mut().zip(u.iter()) {
            *a ^= b;
        }
    }
    let mut k = [0u8; 32];
    k.copy_from_slice(&t[..32]);
    k
}
