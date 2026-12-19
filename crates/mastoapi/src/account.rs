//! The accounts Chat keeps (`mastodon.txt`; the app seals `secret` and `token`): blocks of "key value" lines, each after "==".
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    /// The server's name, with a port if it has its own: "social.example".
    pub server: String,
    /// "ray", once signed in.
    pub user: String,
    pub id: String,
    /// This app's registration with the server.
    pub client: String,
    pub secret: String,
    /// The key to the account; "" until the sign-in is finished.
    pub token: String,
    /// Characters a post may have there.
    pub max: usize,
    /// The newest notice seen.
    pub seen: String,
}

impl Account {
    pub fn title(&self) -> String {
        if self.user.is_empty() {
            self.server.clone()
        } else {
            format!("@{}@{}", self.user, self.server)
        }
    }
    /// An address on the server.
    pub fn at(&self, path: &str) -> String {
        format!("https://{}{}", self.server, path)
    }
    /// Where the user lets the app in: the page shows a code to type here.
    pub fn sign_in_page(&self) -> String {
        self.at(&format!(
            "/oauth/authorize?response_type=code&client_id={}&redirect_uri={}&scope=read+write",
            crate::encode(&self.client),
            crate::encode(OOB)
        ))
    }
}

/// The address that means "show the code" instead of going back to an app.
pub const OOB: &str = "urn:ietf:wg:oauth:2.0:oob";

/// A server as typed ("https://Social.example/@ray", "@ray@social.example"): its name, with a
/// port if given. None if it cannot be one.
pub fn server_from(typed: &str) -> Option<String> {
    let t = typed.trim();
    let t = t.split_once("://").map_or(t, |p| p.1);
    let t = if t.contains('@') && !t.contains('/') { t.rsplit('@').next()? } else { t };
    let t = t.split(['/', '?', '#']).next()?.trim_end_matches('.').to_ascii_lowercase();
    let host = t.split(':').next()?;
    let good = host.contains('.') && host.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    let port = t.split_once(':').is_none_or(|(_, p)| p.parse::<u16>().is_ok_and(|n| n > 0));
    (good && port && t.len() <= 100).then_some(t)
}

pub fn parse(text: &str) -> Vec<Account> {
    let mut out: Vec<Account> = Vec::new();
    for l in text.lines() {
        let l = l.trim();
        if l == "==" {
            out.push(Account { max: 500, ..Account::default() });
            continue;
        }
        let (Some(a), Some((k, v))) = (out.last_mut(), l.split_once(' ')) else { continue };
        let v = v.trim().to_string();
        match k {
            "server" => a.server = server_from(&v).unwrap_or_default(),
            "user" => a.user = v,
            "id" => a.id = v,
            "client" => a.client = v,
            "secret" => a.secret = v,
            "token" => a.token = v,
            "max" => a.max = v.parse().unwrap_or(500),
            "seen" => a.seen = v,
            _ => {}
        }
    }
    out.retain(|a| !a.server.is_empty());
    out
}

pub fn text(list: &[Account]) -> String {
    let mut s = String::from("# Mastodon accounts (Almanac Chat). The secret and the token are sealed: key.txt.\n");
    for a in list {
        s.push_str("\n==\n");
        for (k, v) in [
            ("server", a.server.as_str()),
            ("user", &a.user),
            ("id", &a.id),
            ("client", &a.client),
            ("secret", &a.secret),
            ("token", &a.token),
            ("max", &a.max.to_string()),
            ("seen", &a.seen),
        ] {
            let v: String = v.chars().filter(|c| !c.is_control()).collect();
            if !v.is_empty() {
                s.push_str(&format!("{} {}\n", k, v));
            }
        }
    }
    s
}
