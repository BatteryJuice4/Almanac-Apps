//! Web forms: what a page's `<form>`s hold, how their controls show in the page's text, and
//! what is sent when one is submitted (`application/x-www-form-urlencoded`).
//!
//! The converter (`html.rs`) adds each form to `Doc::forms` and writes each visible control
//! into the text as a link to `f:FORM.FIELD`: `[ Search ]` for a text field, `[x]` / `[ ]`
//! for a check box, `(o)` / `( )` for a radio button, `[ Choice v ]` for a list and
//! `[ Go ]` for a button. The app edits the values and calls [`Form::submission`].
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Password,
    /// Sent but never shown.
    Hidden,
    Check,
    Radio,
    /// A list (`<select>`): `options`, `value` the chosen one's value.
    Select,
    /// Several lines (`<textarea>`).
    Area,
    /// A button that sends the form (`<input type=submit>`, `<button>`).
    Submit,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub kind: Kind,
    pub name: String,
    pub value: String,
    /// What the user is shown: the field's label, placeholder or name.
    pub label: String,
    /// A list's choices: (shown, value).
    pub options: Vec<(String, String)>,
    /// A check box or radio button ticked.
    pub checked: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Form {
    /// Where it is sent: an absolute address.
    pub action: String,
    pub post: bool,
    pub fields: Vec<Field>,
}

/// The most fields kept of one form, and forms of one page.
pub const FIELDS_MAX: usize = 64;
pub const FORMS_MAX: usize = 32;

impl Form {
    /// Fields the user sees (not hidden ones).
    pub fn visible(&self) -> impl Iterator<Item = (usize, &Field)> {
        self.fields.iter().enumerate().filter(|(_, f)| f.kind != Kind::Hidden)
    }

    /// The one text field of a search-like form, if that is all it has to fill in.
    pub fn single_text(&self) -> Option<usize> {
        let mut found = None;
        for (i, f) in self.visible() {
            match f.kind {
                Kind::Text | Kind::Area => {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(i);
                }
                Kind::Submit => {}
                _ => return None,
            }
        }
        found
    }

    /// The button pressed: the first one if none was named.
    pub fn first_submit(&self) -> Option<usize> {
        self.fields.iter().position(|f| f.kind == Kind::Submit)
    }

    /// Ticks radio button `i` and takes the tick from the others of its name.
    pub fn choose_radio(&mut self, i: usize) {
        let name = self.fields[i].name.clone();
        for (k, f) in self.fields.iter_mut().enumerate() {
            if f.kind == Kind::Radio && f.name == name {
                f.checked = k == i;
            }
        }
    }

    /// The pairs sent, in order: named fields with a value, the pressed button's own.
    pub fn pairs(&self, pressed: Option<usize>) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for (i, f) in self.fields.iter().enumerate() {
            if f.name.is_empty() {
                continue;
            }
            match f.kind {
                Kind::Check | Kind::Radio => {
                    if f.checked {
                        let v = if f.value.is_empty() { "on" } else { f.value.as_str() };
                        out.push((f.name.clone(), String::from(v)));
                    }
                }
                Kind::Submit => {
                    if pressed == Some(i) {
                        out.push((f.name.clone(), f.value.clone()));
                    }
                }
                _ => out.push((f.name.clone(), f.value.clone())),
            }
        }
        out
    }

    /// What to send when button `pressed` (or Enter) sends it: the address, and for a POST
    /// its body (`None` for a GET, whose query is in the address).
    pub fn submission(&self, pressed: Option<usize>) -> (String, Option<String>) {
        let q = encode(&self.pairs(pressed));
        if self.post {
            return (self.action.clone(), Some(q));
        }
        let base = self.action.split('#').next().unwrap_or("");
        let base = base.split('?').next().unwrap_or("");
        (format!("{}?{}", base, q), None)
    }
}

/// `application/x-www-form-urlencoded`: UTF-8, spaces as '+', the rest of the reserved
/// bytes as %XX.
pub fn encode(pairs: &[(String, String)]) -> String {
    let mut s = String::new();
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            s.push('&');
        }
        encode_into(&mut s, k);
        s.push('=');
        encode_into(&mut s, v);
    }
    s
}

fn encode_into(out: &mut String, t: &str) {
    for b in t.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
}

/// The address a form is sent to: `action` against the page's, the page itself if empty.
pub fn action_url(base: &str, action: &str) -> String {
    let a = action.trim();
    if a.is_empty() {
        String::from(base)
    } else {
        url::resolve(base, a)
    }
}

/// Text short enough for a control's link: at most `max` characters, with "..." if cut.
pub fn short(t: &str, max: usize) -> String {
    let t = t.trim();
    if t.chars().count() <= max {
        return String::from(t);
    }
    let mut s: String = t.chars().take(max.saturating_sub(3)).collect();
    s.push_str("...");
    s
}

/// What a control shows in the page (not escaped).
pub fn shown(f: &Field) -> String {
    match f.kind {
        Kind::Text | Kind::Area => {
            let t = if f.value.is_empty() { f.label.as_str() } else { f.value.as_str() };
            format!("[ {} ]", short(t, 24))
        }
        Kind::Password => {
            if f.value.is_empty() {
                format!("[ {} ]", short(&f.label, 24))
            } else {
                String::from("[ ****** ]")
            }
        }
        Kind::Check => String::from(if f.checked { "[x]" } else { "[ ]" }),
        Kind::Radio => String::from(if f.checked { "(o)" } else { "( )" }),
        Kind::Select => {
            let t = f.options.iter().find(|o| o.1 == f.value).map(|o| o.0.as_str()).unwrap_or("");
            format!("[ {} v ]", short(t, 24))
        }
        Kind::Submit => format!("[ {} ]", short(button_text(f), 24)),
        Kind::Hidden => String::new(),
    }
}

fn button_text(f: &Field) -> &str {
    if !f.label.is_empty() {
        &f.label
    } else if !f.value.is_empty() {
        &f.value
    } else {
        "Submit"
    }
}

/// A line for the field in the form's list of fields.
pub fn line(f: &Field) -> String {
    let what = short(&f.label, 20);
    match f.kind {
        Kind::Text | Kind::Area => format!("{}: {}", what, short(&f.value, 24)),
        Kind::Password => format!("{}: {}", what, if f.value.is_empty() { "" } else { "******" }),
        Kind::Check => format!("{} {}", if f.checked { "[x]" } else { "[ ]" }, what),
        Kind::Radio => format!("{} {}", if f.checked { "(o)" } else { "( )" }, what),
        Kind::Select => {
            let t = f.options.iter().find(|o| o.1 == f.value).map(|o| o.0.as_str()).unwrap_or("");
            format!("{}: {}", what, short(t, 24))
        }
        Kind::Submit => format!("> {}", short(button_text(f), 24)),
        Kind::Hidden => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(kind: Kind, name: &str, value: &str) -> Field {
        Field { kind, name: name.into(), value: value.into(), label: name.into(), options: Vec::new(), checked: false }
    }

    #[test]
    fn submitting() {
        let mut f = Form { action: "https://s.test/find?old=1#x".into(), post: false, fields: Vec::new() };
        f.fields.push(field(Kind::Hidden, "lang", "en"));
        f.fields.push(field(Kind::Text, "q", "caf\u{e9} & tea"));
        f.fields.push(field(Kind::Check, "safe", ""));
        f.fields.push(field(Kind::Radio, "size", "s"));
        f.fields.push(field(Kind::Radio, "size", "l"));
        f.fields.push(field(Kind::Submit, "go", "Search"));
        f.fields.push(field(Kind::Submit, "", "Other"));
        assert_eq!(f.single_text(), None); // a check box to fill in too
        f.fields[2].checked = true;
        f.choose_radio(4);
        assert!(!f.fields[3].checked && f.fields[4].checked);
        let (u, body) = f.submission(Some(5));
        assert_eq!(u, "https://s.test/find?lang=en&q=caf%C3%A9+%26+tea&safe=on&size=l&go=Search");
        assert!(body.is_none());
        f.post = true;
        let (u, body) = f.submission(None);
        assert_eq!(u, "https://s.test/find?old=1#x");
        assert_eq!(body.unwrap(), "lang=en&q=caf%C3%A9+%26+tea&safe=on&size=l");
        let s = Form { action: "https://s.test/".into(), post: false, fields: alloc::vec![field(Kind::Text, "q", ""), field(Kind::Submit, "", "Go")] };
        assert_eq!(s.single_text(), Some(0));
        assert_eq!(action_url("https://s.test/a/b", ""), "https://s.test/a/b");
        assert_eq!(action_url("https://s.test/a/b", "c?d"), "https://s.test/a/c?d");
    }
}
