//! The saved accounts' tokens, sealed. Each `secret` and `token` in `mastodon.txt` is
//! `sealed1:` and hex of AES-256-GCM with a random key, bound to its server and its name.
//! That key is in `key.txt`, itself sealed: with the app's own key, which the system keeps in
//! the device and not on the card (pda.h revision 64), or, with a password, with
//! HMAC(app key, PBKDF2(password)), so a password can't be guessed from the card alone and
//! changing it rewrites one small file. With no such key (an older system, a failed read)
//! nothing is written open: the sign-in lasts until Chat closes.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use mastoapi::account::Account;
use pda::crypto;

const FILE: &str = "key.txt";
const MARK: &str = "sealed1:";
const ROUNDS: u32 = 20_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    /// No key yet: the first save makes one.
    New,
    Open,
    /// It waits for the password.
    Locked,
    /// Sealed on another Almanac, or this one's memory was erased: sign in again.
    Lost,
    /// The device's key can't be had: nothing is kept, what is there is left alone.
    None,
}

struct Lock {
    salt: [u8; 16],
    rounds: u32,
}

pub struct Keys {
    pub state: State,
    key: [u8; 32],
    lock: Option<Lock>,
    sealed: Vec<u8>,
}

impl Drop for Keys {
    fn drop(&mut self) {
        crypto::wipe(&mut self.key);
    }
}

pub fn is_sealed(v: &str) -> bool {
    v.starts_with(MARK)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    (0..s.len() / 2).map(|i| u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()).collect()
}

/// Tells this device's key file from another's without giving the key away.
fn device_mark(app: &[u8; 32]) -> String {
    crypto::hmac_sha256(app, b"chat device").map(|m| hex(&m[..8])).unwrap_or_default()
}

/// What seals the key: the app's key, with the password in it if there is one.
fn outer(app: &[u8; 32], lock: Option<&Lock>, password: &str) -> Option<[u8; 32]> {
    let Some(l) = lock else { return Some(*app) };
    let mut k = [0u8; 32];
    crypto::pbkdf2(password.as_bytes(), &l.salt, l.rounds, &mut k).ok()?;
    let out = crypto::hmac_sha256(app, &k).ok();
    crypto::wipe(&mut k);
    out
}

fn aad(server: &str, name: &str) -> String {
    format!("chat {} {}", server, name)
}

impl Keys {
    /// Reads the key file. `used`: there are sealed accounts.
    pub fn load(used: bool) -> Keys {
        let mut k = Keys { state: State::None, key: [0; 32], lock: None, sealed: Vec::new() };
        let Ok(mut app) = crypto::app_key() else { return k };
        let text = match pda::fs::read_to_string(FILE) {
            Ok(t) => t,
            Err(pda::Error::NotFound) => {
                k.state = if used { State::Lost } else { State::New };
                return k;
            }
            Err(_) => return k, // perhaps there: left alone
        };
        k.state = State::Lost;
        let mut device = "";
        for l in text.lines() {
            let mut w = l.split_whitespace();
            match (w.next(), w.next(), w.next()) {
                (Some("device"), Some(d), _) => device = d,
                (Some("password"), Some(n), Some(s)) => {
                    let salt = unhex(s).and_then(|s| s.try_into().ok());
                    let rounds = n.parse().ok().filter(|n| (1..=crypto::PBKDF2_MAX_ITERATIONS).contains(n));
                    let (Some(salt), Some(rounds)) = (salt, rounds) else { return k };
                    k.lock = Some(Lock { salt, rounds });
                }
                (Some("key"), Some(b), _) => k.sealed = unhex(b).unwrap_or_default(),
                _ => {}
            }
        }
        if device == device_mark(&app) {
            k.state = State::Locked;
            if k.lock.is_none() && !k.unlock("") {
                k.state = State::Lost;
            }
        }
        crypto::wipe(&mut app);
        k
    }

    pub fn has_password(&self) -> bool {
        self.lock.is_some()
    }

    /// Is this the password? (An open key stays as it is.)
    pub fn unlock(&mut self, password: &str) -> bool {
        let Ok(mut app) = crypto::app_key() else { return false };
        let got = outer(&app, self.lock.as_ref(), password).and_then(|mut o| {
            let r = crypto::decrypt(&o, &self.sealed, b"chat key 1").ok();
            crypto::wipe(&mut o);
            r
        });
        crypto::wipe(&mut app);
        let Some(mut got) = got else { return false };
        let good = got.len() == 32;
        if good {
            self.key.copy_from_slice(&got);
            self.state = State::Open;
        }
        crypto::wipe(&mut got);
        good
    }

    /// Writes the key file, with a password if given.
    fn write(&mut self, password: Option<&str>) -> bool {
        let Ok(mut app) = crypto::app_key() else { return false };
        let mut lock = None;
        if password.is_some() {
            let mut l = Lock { salt: [0; 16], rounds: ROUNDS };
            if crypto::random_bytes(&mut l.salt).is_err() {
                return false;
            }
            lock = Some(l);
        }
        let sealed = outer(&app, lock.as_ref(), password.unwrap_or("")).and_then(|mut o| {
            let r = crypto::encrypt(&o, &self.key, b"chat key 1").ok();
            crypto::wipe(&mut o);
            r
        });
        let device = device_mark(&app);
        crypto::wipe(&mut app);
        let Some(sealed) = sealed else { return false };
        let mut t = String::from("# Opens the accounts in mastodon.txt, on this Almanac only. Without it: sign in again.\n");
        t += &format!("device {}\n", device);
        if let Some(l) = &lock {
            t += &format!("password {} {}\n", l.rounds, hex(&l.salt));
        }
        t += &format!("key {}\n", hex(&sealed));
        if pda::fs::write(FILE, t).is_err() {
            return false;
        }
        self.lock = lock;
        self.sealed = sealed;
        true
    }

    /// Changes or takes away (None) the password of an open key.
    pub fn set_password(&mut self, password: Option<&str>) -> bool {
        self.ready() && self.write(password)
    }

    /// There is a key to seal with, made now if there was none (or only a lost one).
    pub fn ready(&mut self) -> bool {
        match self.state {
            State::Open => true,
            State::New | State::Lost => {
                if crypto::random_bytes(&mut self.key).is_err() || !self.write(None) {
                    return false;
                }
                self.state = State::Open;
                true
            }
            State::Locked | State::None => false,
        }
    }

    /// The password is gone: so is the key, and every token sealed with it.
    pub fn forget(&mut self) {
        let _ = pda::fs::remove(FILE);
        crypto::wipe(&mut self.key);
        self.lock = None;
        self.sealed.clear();
        self.state = State::Lost;
    }

    /// The accounts as they are written: secrets sealed, or left out when they can't be.
    /// False when something was left out.
    pub fn seal_all(&mut self, list: &[Account]) -> (Vec<Account>, bool) {
        let open = !list.iter().any(|a| !a.secret.is_empty() || !a.token.is_empty()) || self.ready();
        let mut whole = true;
        let mut out = list.to_vec();
        for a in &mut out {
            for (name, v) in [("secret", &mut a.secret), ("token", &mut a.token)] {
                if v.is_empty() || is_sealed(v) {
                    continue;
                }
                let b = if open { crypto::encrypt(&self.key, v.as_bytes(), aad(&a.server, name).as_bytes()).ok() } else { None };
                whole &= b.is_some();
                *v = b.map(|b| format!("{}{}", MARK, hex(&b))).unwrap_or_default();
            }
        }
        (out, whole)
    }

    /// Opens what is sealed. One that doesn't open is cleared, for signing in again; while
    /// the password is waited for, or the device's key can't be had, all stay as they are.
    pub fn open_all(&self, list: &mut [Account]) {
        if matches!(self.state, State::Locked | State::None) {
            return;
        }
        for a in list {
            let mut lost = false;
            for (name, v) in [("secret", &mut a.secret), ("token", &mut a.token)] {
                if let Some(h) = v.strip_prefix(MARK) {
                    let t = (self.state == State::Open)
                        .then(|| unhex(h))
                        .flatten()
                        .and_then(|b| crypto::decrypt(&self.key, &b, aad(&a.server, name).as_bytes()).ok())
                        .and_then(|b| String::from_utf8(b).ok());
                    lost |= t.is_none();
                    *v = t.unwrap_or_default();
                }
            }
            if lost {
                a.token.clear();
                a.secret.clear();
                a.client.clear(); // registers again
            }
        }
    }
}
