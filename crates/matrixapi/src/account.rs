//! The accounts file, `matrix.txt`: an account a line, fields separated by tabs:
//!
//! ```text
//! account <user id> <homeserver> <device id> <token>
//! ```
//!
//! The token is sealed by Chat (`sealed1:` and hex, as Mastodon's are); this file only carries
//! the text. A token left empty means "sign in again". Lines Chat doesn't know are kept.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Account {
    pub user: String,
    pub server: String,
    pub device: String,
    pub token: String,
}

impl Account {
    /// "@sam:example.org", as shown in the list.
    pub fn title(&self) -> String {
        self.user.clone()
    }
}

pub fn parse(text: &str) -> (Vec<Account>, Vec<String>) {
    let mut v = Vec::new();
    let mut other = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.first() == Some(&"account") && f.len() >= 3 && f[1].starts_with('@') {
            v.push(Account {
                user: f[1].to_string(),
                server: f[2].trim_end_matches('/').to_string(),
                device: f.get(3).unwrap_or(&"").to_string(),
                token: f.get(4).unwrap_or(&"").to_string(),
            });
        } else if !line.trim().is_empty() && !line.starts_with('#') {
            other.push(line.to_string());
        }
    }
    (v, other)
}

pub fn text(list: &[Account], other: &[String]) -> String {
    let mut s = String::from("# Chat's Matrix accounts: user, homeserver, device, sealed token\n");
    for a in list {
        s.push_str(&format!("account\t{}\t{}\t{}\t{}\n", a.user, a.server, a.device, a.token));
    }
    for o in other {
        s.push_str(o);
        s.push('\n');
    }
    s
}
