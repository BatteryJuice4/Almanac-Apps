//! One-time login codes, no device calls: HOTP (RFC 4226) and TOTP (RFC 6238) with SHA-1,
//! SHA-256 or SHA-512, base32 secrets (RFC 4648), and `otpauth://` links as the key-uri
//! format of Google Authenticator defines them (what sites show as a QR code).
//!
//! The Authenticator keeps its accounts as such links, one a line (`Account::to_uri`), in its
//! encrypted file: an open format any other authenticator can import.
#![no_std]

extern crate alloc;

pub mod sha;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
pub use sha::Algo;

/// The secret's bytes from base32 text: case, spaces, hyphens and `=` padding ignored.
/// `None` for other letters or an empty secret.
pub fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut buf, mut bits) = (0u32, 0u32);
    for c in text.chars() {
        let v = match c.to_ascii_uppercase() {
            c @ 'A'..='Z' => c as u32 - 'A' as u32,
            c @ '2'..='7' => c as u32 - '2' as u32 + 26,
            ' ' | '-' | '=' | '\t' => continue,
            _ => return None,
        };
        buf = (buf << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Base32 without padding, in capitals.
pub fn base32_encode(data: &[u8]) -> String {
    const A: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut s = String::new();
    let (mut buf, mut bits) = (0u32, 0u32);
    for b in data {
        buf = (buf << 8) | *b as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            s.push(A[((buf >> bits) & 31) as usize] as char);
        }
        buf &= (1 << bits) - 1;
    }
    if bits > 0 {
        s.push(A[((buf << (5 - bits)) & 31) as usize] as char);
    }
    s
}

/// The HOTP value for `counter`: `digits` digits (6 to 10) as a number.
pub fn hotp(secret: &[u8], counter: u64, algo: Algo, digits: u32) -> u32 {
    let mac = sha::hmac(algo, secret, &counter.to_be_bytes());
    let off = (mac[mac.len() - 1] & 0x0f) as usize;
    let bin = u32::from_be_bytes([mac[off] & 0x7f, mac[off + 1], mac[off + 2], mac[off + 3]]);
    bin % 10u32.pow(digits.min(9)) // 10 digits: the 31-bit number as it is
}

/// The TOTP value at UTC time `t`.
pub fn totp(secret: &[u8], t: i64, period: u32, algo: Algo, digits: u32) -> u32 {
    hotp(secret, t.max(0) as u64 / period.max(1) as u64, algo, digits)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Changes every `period` seconds.
    Totp { period: u32 },
    /// Changes when asked; `counter` is the next one to use.
    Hotp { counter: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// Who it is for ("GitHub"); may be empty.
    pub issuer: String,
    /// Which account ("sam@example.org").
    pub name: String,
    pub secret: Vec<u8>,
    pub algo: Algo,
    pub digits: u32,
    pub kind: Kind,
}

/// Why an otpauth link was refused, in words for the user.
pub type Refusal = &'static str;

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(core::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

impl Account {
    /// Reads `otpauth://totp/Issuer:name?secret=...&issuer=...` (or `hotp` with `counter`).
    pub fn from_uri(uri: &str) -> Result<Account, Refusal> {
        let uri = uri.trim();
        let rest = match uri.get(..10) {
            Some(p) if p.eq_ignore_ascii_case("otpauth://") => &uri[10..],
            _ => return Err("This isn't an otpauth:// link."),
        };
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let (kind, label) = path.split_once('/').unwrap_or((path, ""));
        let label = percent_decode(label);
        let (mut issuer, name) = match label.split_once(':') {
            Some((i, n)) => (i.trim().to_string(), n.trim().to_string()),
            None => (String::new(), label.trim().to_string()),
        };
        let mut secret = None;
        let (mut algo, mut digits, mut period, mut counter) = (Algo::Sha1, 6, 30, None);
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            let v = percent_decode(v);
            match k.to_ascii_lowercase().as_str() {
                "secret" => secret = Some(base32_decode(&v).ok_or("Its secret isn't base32.")?),
                "issuer" if !v.trim().is_empty() => issuer = v.trim().to_string(),
                "algorithm" => algo = Algo::from_name(&v).ok_or("It uses a hash this app doesn't know.")?,
                "digits" => digits = v.parse().ok().filter(|d| (6..=10).contains(d)).ok_or("It asks for a number of digits this app can't make.")?,
                "period" => period = v.parse().ok().filter(|p| (1..=3600).contains(p)).ok_or("Its period isn't a number of seconds.")?,
                "counter" => counter = Some(v.parse().map_err(|_| "Its counter isn't a number.")?),
                _ => {}
            }
        }
        let secret = secret.ok_or("It has no secret.")?;
        let kind = match kind.to_ascii_lowercase().as_str() {
            "totp" => Kind::Totp { period },
            "hotp" => Kind::Hotp { counter: counter.unwrap_or(0) },
            _ => return Err("It is neither a timed (totp) nor a counter (hotp) code."),
        };
        if name.is_empty() && issuer.is_empty() {
            return Err("It doesn't say which account it is for.");
        }
        Ok(Account { issuer, name, secret, algo, digits, kind })
    }

    /// The account as an otpauth link (what the app keeps, and its QR codes show).
    pub fn to_uri(&self) -> String {
        let label = if self.issuer.is_empty() {
            percent_encode(&self.name)
        } else {
            format!("{}:{}", percent_encode(&self.issuer), percent_encode(&self.name))
        };
        let mut s = format!(
            "otpauth://{}/{}?secret={}",
            if matches!(self.kind, Kind::Totp { .. }) { "totp" } else { "hotp" },
            label,
            base32_encode(&self.secret)
        );
        if !self.issuer.is_empty() {
            s += &format!("&issuer={}", percent_encode(&self.issuer));
        }
        if self.algo != Algo::Sha1 {
            s += &format!("&algorithm={}", self.algo.name());
        }
        if self.digits != 6 {
            s += &format!("&digits={}", self.digits);
        }
        match self.kind {
            Kind::Totp { period } if period != 30 => s += &format!("&period={}", period),
            Kind::Hotp { counter } => s += &format!("&counter={}", counter),
            _ => {}
        }
        s
    }

    /// "GitHub (sam)", "GitHub" or "sam".
    pub fn title(&self) -> String {
        match (self.issuer.is_empty(), self.name.is_empty()) {
            (false, false) => format!("{} ({})", self.issuer, self.name),
            (false, true) => self.issuer.clone(),
            _ => self.name.clone(),
        }
    }

    /// The code now (a timed one) or for the counter (a counter one), without spaces.
    pub fn code(&self, utc: i64) -> String {
        let v = match self.kind {
            Kind::Totp { period } => totp(&self.secret, utc, period, self.algo, self.digits),
            Kind::Hotp { counter } => hotp(&self.secret, counter, self.algo, self.digits),
        };
        format!("{:0w$}", v, w = self.digits as usize)
    }

    /// Seconds until a timed code changes (`None` for a counter one).
    pub fn seconds_left(&self, utc: i64) -> Option<u32> {
        match self.kind {
            Kind::Totp { period } => Some(period - (utc.max(0) as u64 % period as u64) as u32),
            Kind::Hotp { .. } => None,
        }
    }
}

/// A code in groups for reading aloud: "123 456", "1234 5678", "12 345 678 9" ...
pub fn grouped(code: &str) -> String {
    let n = code.len();
    let size = match n {
        6 | 9 => 3,
        8 => 4,
        _ => 3,
    };
    let mut s = String::new();
    for (i, c) in code.chars().enumerate() {
        if i > 0 && i % size == 0 && n - i > 0 {
            s.push(' ');
        }
        s.push(c);
    }
    s
}

/// Accounts from text with one otpauth link a line (the app's own file, or an export from
/// another authenticator); blank lines and `#` lines skipped. Also says how many lines
/// couldn't be read.
pub fn parse_list(text: &str) -> (Vec<Account>, usize) {
    let mut v = Vec::new();
    let mut bad = 0;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        match Account::from_uri(line) {
            Ok(a) => v.push(a),
            Err(_) => bad += 1,
        }
    }
    (v, bad)
}

/// The accounts as text, one link a line.
pub fn list_text(accounts: &[Account]) -> String {
    accounts.iter().map(|a| a.to_uri() + "\n").collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc4226_values() {
        let want = [755224, 287082, 359152, 969429, 338314, 254676, 287922, 162583, 399871, 520489];
        for (c, w) in want.iter().enumerate() {
            assert_eq!(hotp(b"12345678901234567890", c as u64, Algo::Sha1, 6), *w);
        }
    }

    #[test]
    fn rfc6238_values() {
        let k1 = b"12345678901234567890";
        let k256 = b"12345678901234567890123456789012";
        let k512 = b"1234567890123456789012345678901234567890123456789012345678901234";
        let rows: [(i64, u32, u32, u32); 6] = [
            (59, 94287082, 46119246, 90693936),
            (1111111109, 7081804, 68084774, 25091201),
            (1111111111, 14050471, 67062674, 99943326),
            (1234567890, 89005924, 91819424, 93441116),
            (2000000000, 69279037, 90698825, 38618901),
            (20000000000, 65353130, 77737706, 47863826),
        ];
        for (t, a, b, c) in rows {
            assert_eq!(totp(k1, t, 30, Algo::Sha1, 8), a, "sha1 {}", t);
            assert_eq!(totp(k256, t, 30, Algo::Sha256, 8), b, "sha256 {}", t);
            assert_eq!(totp(k512, t, 30, Algo::Sha512, 8), c, "sha512 {}", t);
        }
    }

    #[test]
    fn base32() {
        assert_eq!(base32_decode("JBSWY3DPEHPK3PXP").unwrap(), b"Hello!\xde\xad\xbe\xef");
        assert_eq!(base32_decode("jbsw y3dp-ehpk 3pxp==").unwrap(), b"Hello!\xde\xad\xbe\xef");
        assert_eq!(base32_encode(b"Hello!\xde\xad\xbe\xef"), "JBSWY3DPEHPK3PXP");
        assert_eq!(base32_encode(b"f"), "MY");
        assert_eq!(base32_decode("MY").unwrap(), b"f");
        assert!(base32_decode("JBSW1").is_none());
        assert!(base32_decode("  ").is_none());
    }

    #[test]
    fn links() {
        let a = Account::from_uri("otpauth://totp/Example:alice@google.com?secret=JBSWY3DPEHPK3PXP&issuer=Example").unwrap();
        assert_eq!(a.issuer, "Example");
        assert_eq!(a.name, "alice@google.com");
        assert_eq!(a.kind, Kind::Totp { period: 30 });
        assert_eq!(a.title(), "Example (alice@google.com)");
        assert_eq!(Account::from_uri(&a.to_uri()).unwrap(), a);

        let b = Account::from_uri("otpauth://hotp/My%20Bank%3A%20Sam?secret=GEZDGNBV&counter=7&digits=8&algorithm=SHA256").unwrap();
        assert_eq!(b.issuer, "My Bank");
        assert_eq!(b.name, "Sam");
        assert_eq!(b.digits, 8);
        assert_eq!(b.algo, Algo::Sha256);
        assert_eq!(b.kind, Kind::Hotp { counter: 7 });
        assert_eq!(Account::from_uri(&b.to_uri()).unwrap(), b);

        // the issuer parameter wins over the label's
        let c = Account::from_uri("otpauth://totp/Old:sam?secret=MY&issuer=New&period=60").unwrap();
        assert_eq!(c.issuer, "New");
        assert_eq!(c.seconds_left(61), Some(59));

        assert!(Account::from_uri("https://example.com").is_err());
        assert!(Account::from_uri("otpauth://totp/x?secret=0000").is_err());
        assert!(Account::from_uri("otpauth://totp/x").is_err());
        assert!(Account::from_uri("otpauth://totp/x?secret=MY&digits=4").is_err());
        assert!(Account::from_uri("otpauth://push/x?secret=MY").is_err());
    }

    #[test]
    fn codes_and_lists() {
        let a = Account::from_uri("otpauth://totp/T:t?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&digits=8").unwrap();
        assert_eq!(a.code(59), "94287082");
        assert_eq!(a.code(1111111109), "07081804");
        assert_eq!(grouped("123456"), "123 456");
        assert_eq!(grouped("12345678"), "1234 5678");
        assert_eq!(grouped("1234567"), "123 456 7");
        let text = format!("# mine\n{}\nnot a link\n\n{}", a.to_uri(), a.to_uri());
        let (v, bad) = parse_list(&text);
        assert_eq!((v.len(), bad), (2, 1));
        assert_eq!(parse_list(&list_text(&v)).0, v);
    }
}
