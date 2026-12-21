//! The app's file, `home.txt`, plain text, a setting a line:
//!
//! ```text
//! almanac-home 1
//! server http://homeassistant.local:8123
//! token sealed1:<hex>
//! view Favourites
//! fav light.kitchen
//! pin 1 light.kitchen
//! titleicon 1
//! ```
//!
//! The token is sealed by the app (AES-256-GCM with the app's own key, which the device keeps
//! and the card does not, pda.h revision 64); this file only carries the text. Unknown lines
//! are kept, so a later version's settings survive an older one.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const MARK: &str = "sealed1:";
/// Title-row icons for entities: ids 1-3 (0 is the app's own).
pub const PINS: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub server: String,
    /// `sealed1:` and hex, or "" for none.
    pub token: String,
    /// The view last shown, by its name.
    pub view: String,
    pub favourites: Vec<String>,
    /// Title-row icons 1-3: the entity each shows.
    pub pins: [Option<String>; PINS],
    /// The app's own title-row icon is wanted.
    pub title_icon: bool,
    other: Vec<String>,
}

impl Settings {
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let line = line.trim_end();
            let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "almanac-home" | "" => {}
                "server" => s.server = rest.trim().to_string(),
                "token" => s.token = rest.trim().to_string(),
                "view" => s.view = rest.trim().to_string(),
                "fav" if rest.contains('.') => s.favourites.push(rest.trim().to_string()),
                "pin" => {
                    let (n, id) = rest.split_once(' ').unwrap_or(("", ""));
                    if let Ok(n) = n.parse::<usize>() {
                        if (1..=PINS).contains(&n) && id.contains('.') {
                            s.pins[n - 1] = Some(id.trim().to_string());
                        }
                    }
                }
                "titleicon" => s.title_icon = rest.trim() == "1",
                _ => s.other.push(line.to_string()),
            }
        }
        s
    }

    pub fn to_text(&self) -> String {
        let mut out = String::from("almanac-home 1\n");
        if !self.server.is_empty() {
            out.push_str(&format!("server {}\n", self.server));
        }
        if !self.token.is_empty() {
            out.push_str(&format!("token {}\n", self.token));
        }
        if !self.view.is_empty() {
            out.push_str(&format!("view {}\n", self.view));
        }
        for f in &self.favourites {
            out.push_str(&format!("fav {}\n", f));
        }
        for (i, p) in self.pins.iter().enumerate() {
            if let Some(id) = p {
                out.push_str(&format!("pin {} {}\n", i + 1, id));
            }
        }
        if self.title_icon {
            out.push_str("titleicon 1\n");
        }
        for o in &self.other {
            out.push_str(o);
            out.push('\n');
        }
        out
    }

    pub fn is_favourite(&self, id: &str) -> bool {
        self.favourites.iter().any(|f| f == id)
    }

    pub fn set_favourite(&mut self, id: &str, on: bool) {
        self.favourites.retain(|f| f != id);
        if on {
            self.favourites.push(id.to_string());
        }
    }

    /// The title-row icon (1-3) showing `id`, if any.
    pub fn pin_of(&self, id: &str) -> Option<usize> {
        self.pins.iter().position(|p| p.as_deref() == Some(id)).map(|i| i + 1)
    }

    /// Pins `id` to the first free icon (1-3); None when all three are taken.
    pub fn pin(&mut self, id: &str) -> Option<usize> {
        if let Some(n) = self.pin_of(id) {
            return Some(n);
        }
        let i = self.pins.iter().position(|p| p.is_none())?;
        self.pins[i] = Some(id.to_string());
        Some(i + 1)
    }

    /// Unpins `id`; the icon it had.
    pub fn unpin(&mut self, id: &str) -> Option<usize> {
        let n = self.pin_of(id)?;
        self.pins[n - 1] = None;
        Some(n)
    }
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    (0..s.len() / 2).map(|i| u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()).collect()
}

/// What the token's seal is bound to: the server it is for.
pub fn aad(server: &str) -> String {
    format!("almanac-home {}", server)
}
