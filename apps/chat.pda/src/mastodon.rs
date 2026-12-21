//! Mastodon in Chat: signing in, the timelines, a post with its replies, people, notices,
//! private talks, and writing. The accounts are in `mastodon.txt` (`mastoapi::account`).
//!
//! Every screen is a `View` on a stack: Back shows the one before as it was. Requests carry
//! what they are for (`Want`); those for a screen are dropped when it is left. The account's
//! token goes only to its own server, never along with pictures or links, and is sealed in
//! the file (`keys.rs`).
use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use mastoapi::account::{self, Account, OOB};
use mastoapi::json::J;
use mastoapi::show::{self, When};
use mastoapi::{encode, form, Notice, Person, Post, Profile, Relation, Talk};
use pda::ctl::{self, flags, style, Kind as Ctl, Rect};
use pda::dialog::{self, Input};
use pda::net::{self, News, Request};
use pda::{AlertKind, Font, Sound};

use crate::keys::{is_sealed, Keys, State};
use crate::{bottom, button, net_words};

// reading
const P_PLACE: u16 = 60;
const B_BACK: u16 = 61; // "Refresh" when there is nothing to go back to
const VIEW: u16 = 62;
const B_POST: u16 = 63;
const B_REPLY: u16 = 64;
const B_BOOST: u16 = 65;
const B_FAV: u16 = 66;
const B_MORE: u16 = 67;
const B_FOLLOW: u16 = 68;
// writing
const P_WHO: u16 = 70;
const F_WARN: u16 = 71;
const F_TEXT: u16 = 72;
const L_COUNT: u16 = 73;
const B_SEND: u16 = 74;
const B_CANCEL: u16 = 75;
const L_WHO: u16 = 76;
const L_WARN: u16 = 77;
// signing in
const L_HOW: u16 = 80;
const QR: u16 = 81;
const B_CODE: u16 = 82;
const B_HERE: u16 = 83;
const B_LATER: u16 = 84;
// a picture
const PICTURE: u16 = 90;
const L_DESC: u16 = 91;
const B_DONE: u16 = 92;

const MN_FIND: u16 = 40;
const MN_REFRESH: u16 = 41;
const MN_WRITE: u16 = 42;
const MN_ACCOUNTS: u16 = 43;
const MN_FIND_TEXT: u16 = 44;
const MN_ABOUT: u16 = 45;
const MN_TOP: u16 = 46;
const MN_PASSWORD: u16 = 47;

const FILE: &str = "mastodon.txt";
const DRAFT: &str = "draft.txt";
/// The sign-in code can come on the card instead of being typed.
const CODE: &str = "code.txt";
const PICTURE_FILE: &str = "picture.tmp";
const PAGE: usize = 20;
/// Views kept to go back to.
const STACK: usize = 8;
/// How often new mentions are asked for while Mastodon is shown (ms).
const CHECK: u32 = 180_000;

const PLACES: [&str; 7] = ["Home", "Notifications", "Private", "Local", "Bookmarks", "Favorites", "Find..."];
const AUDIENCE: [(&str, &str); 4] =
    [("public", "Everyone"), ("unlisted", "Everyone, quietly"), ("private", "Followers"), ("direct", "Only those named")];

#[derive(Clone, PartialEq)]
enum Place {
    Home,
    Notices,
    Talks,
    Local,
    Bookmarks,
    Favorites,
    Tag(String),
    User(String),
    Thread(String),
}

impl Place {
    fn listed(k: usize) -> Option<Place> {
        Some(match k {
            0 => Place::Home,
            1 => Place::Notices,
            2 => Place::Talks,
            3 => Place::Local,
            4 => Place::Bookmarks,
            5 => Place::Favorites,
            _ => return None,
        })
    }
    fn title(&self) -> String {
        match self {
            Place::Home => PLACES[0].to_string(),
            Place::Notices => PLACES[1].to_string(),
            Place::Talks => PLACES[2].to_string(),
            Place::Local => PLACES[3].to_string(),
            Place::Bookmarks => PLACES[4].to_string(),
            Place::Favorites => PLACES[5].to_string(),
            Place::Tag(t) => format!("#{}", t),
            Place::User(a) => format!("@{}", a),
            Place::Thread(_) => "Post".to_string(),
        }
    }
}

enum Data {
    Waiting,
    /// It could not be had, and why.
    Failed(String),
    Posts(Vec<Post>),
    Notices(Vec<Notice>),
    Talks(Vec<Talk>),
    Post(Box<Post>),
}

struct View {
    place: Place,
    data: Data,
    /// The server has a page after this one, from here; what Older asks for.
    next: Option<String>,
    older: Option<String>,
    /// Not the newest page.
    paged: bool,
    scroll: i32,
    profile: Option<Profile>,
    relation: Option<Relation>,
    parent: Option<Post>,
    replies: Option<Vec<(u32, Post)>>,
    /// What the post's warning covers is shown.
    open: bool,
}

impl View {
    fn new(place: Place) -> View {
        View {
            place,
            data: Data::Waiting,
            next: None,
            older: None,
            paged: false,
            scroll: 0,
            profile: None,
            relation: None,
            parent: None,
            replies: None,
            open: false,
        }
    }

    /// Every post here, the replies and quotes too.
    fn each(&mut self, f: &mut dyn FnMut(&mut Post)) {
        let mut one = |p: &mut Post| {
            if let Some(q) = p.quote.as_mut() {
                f(q);
            }
            f(p);
        };
        match &mut self.data {
            Data::Posts(v) => v.iter_mut().for_each(&mut one),
            Data::Notices(v) => v.iter_mut().filter_map(|n| n.post.as_mut()).for_each(&mut one),
            Data::Talks(v) => v.iter_mut().filter_map(|t| t.last.as_mut()).for_each(&mut one),
            Data::Post(p) => one(p),
            _ => {}
        }
        self.parent.iter_mut().for_each(&mut one);
        self.replies.iter_mut().flatten().for_each(|r| one(&mut r.1));
    }

    fn post(&self) -> Option<&Post> {
        match &self.data {
            Data::Post(p) => Some(p),
            _ => None,
        }
    }
}

/// What a request is for.
#[derive(Clone, PartialEq)]
enum Want {
    Instance,
    OldInstance,
    Register,
    Token,
    Me,
    Page { older: bool },
    Post,
    Thread,
    Profile,
    Relation,
    Search(String),
    Picture(String),
    Act(&'static str),
    Vote,
    Delete(String),
    Sent,
    /// A post of one's own as it was written, to edit it.
    Source(String),
    Edited,
    Mentions,
    Nothing,
}

impl Want {
    /// Asked for the screen shown: of no use once it is left.
    fn for_view(&self) -> bool {
        matches!(self, Want::Page { .. } | Want::Post | Want::Thread | Want::Profile | Want::Relation | Want::Picture(_) | Want::Search(_))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    None,
    SignIn,
    Read,
    Write,
    Picture,
}

/// A post being written.
#[derive(Clone, Default)]
struct Draft {
    reply_to: String,
    /// The post of one's own being edited (its audience stays); empty for a new one.
    edit: String,
    audience: usize,
    warning: String,
    text: String,
    /// Keeps the server from posting it twice when the answer is lost.
    key: String,
}

pub struct Masto {
    pub accounts: Vec<Account>,
    keys: Keys,
    /// The password was just forgotten: signing in again was agreed to.
    forgot: bool,
    cur: usize,
    screen: Screen,
    asked: Vec<(i32, Want)>,
    views: Vec<View>,
    draft: Draft,
    sending: bool,
    /// A post is kept from last time: said once home is there.
    tell_draft: bool,
    /// New mentions since Notifications was looked at.
    mentions: usize,
    newest: String,
    check_at: u32,
    /// The server being signed in to, until it has a client of ours.
    signing: Option<Account>,
}

fn when_date(t: i64) -> String {
    pda::time::format(pda::time::Form::MonthDay, t + offset())
}

/// Seconds between the device's time and UTC.
fn offset() -> i64 {
    pda::time::utc().map_or(0, |u| pda::time::now() - u)
}

fn when() -> When<'static> {
    When { now: pda::time::utc().unwrap_or_else(pda::time::now), date: &when_date }
}

/// Whether the status line says what is being waited for.
static BUSY: AtomicBool = AtomicBool::new(false);

fn say(t: &str) {
    BUSY.store(false, Relaxed);
    dialog::status(Some(t), 3500);
}

/// Says what is being waited for, until `arrived`.
fn busy(t: &str) {
    BUSY.store(true, Relaxed);
    dialog::status(Some(t), 0);
}

/// The answer is here: takes `busy`'s words away, but not other news.
fn arrived() {
    if BUSY.load(Relaxed) {
        hush();
    }
}

fn hush() {
    BUSY.store(false, Relaxed);
    dialog::status(None, 0);
}

fn new_key() -> String {
    let mut b = [0u8; 16];
    if pda::crypto::random_bytes(&mut b).is_err() {
        b[..4].copy_from_slice(&pda::time::millis().to_le_bytes());
        b[4..12].copy_from_slice(&pda::time::now().to_le_bytes());
    }
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

impl Masto {
    pub fn load() -> Masto {
        let mut accounts = account::parse(&pda::fs::read_to_string(FILE).unwrap_or_default());
        let plain = |a: &Account| [&a.secret, &a.token].iter().any(|v| !v.is_empty() && !is_sealed(v));
        let was_plain = accounts.iter().any(plain);
        let keys = Keys::load(accounts.iter().any(|a| is_sealed(&a.secret) || is_sealed(&a.token)));
        keys.open_all(&mut accounts);
        let mut m = Masto {
            accounts,
            keys,
            forgot: false,
            cur: 0,
            screen: Screen::None,
            asked: Vec::new(),
            views: Vec::new(),
            draft: Draft::default(),
            sending: false,
            tell_draft: false,
            mentions: 0,
            newest: String::new(),
            check_at: 0,
            signing: None,
        };
        // written by an older Chat, or by hand: sealed from now on
        if was_plain && (matches!(m.keys.state, State::New | State::Open)) && m.keys.ready() {
            m.save();
        }
        m
    }

    fn save(&mut self) {
        let (list, whole) = self.keys.seal_all(&self.accounts);
        if pda::fs::write(FILE, account::text(&list)).is_err() {
            say("The account could not be saved: is the card in?");
        } else if !whole {
            say("The account's key could not be sealed, so it is not kept: sign in again next time.");
        }
    }

    /// The accounts are open, after asking for the password if there is one.
    fn unlock(&mut self) -> bool {
        while self.keys.state == State::Locked {
            let Some(p) = dialog::prompt("Mastodon", "Chat's password:", "", Input::Password, 60) else { return false };
            busy("Opening...");
            let good = self.keys.unlock(&p);
            arrived();
            pda::form_draw();
            if good {
                self.keys.open_all(&mut self.accounts);
                self.save(); // (one added by hand in the meantime)
                break;
            }
            match pda::alert(AlertKind::Warning, "Mastodon", "That is not Chat's password.", "Try Again|Forget...|Cancel") {
                Some(0) => {}
                Some(1) => {
                    let q = "Without the password the saved accounts can't be opened. Take it away and sign in to each again?";
                    if pda::alert(AlertKind::Confirm, "Forget Password", q, "Sign In Again|Cancel") == Some(0) {
                        self.keys.forget();
                        self.forgot = true;
                        self.keys.open_all(&mut self.accounts);
                        self.save();
                    }
                }
                _ => return false,
            }
        }
        if self.keys.state == State::None && self.accounts.iter().any(|a| is_sealed(&a.token)) {
            pda::alert(AlertKind::Warning, "Mastodon", "The key to the saved accounts could not be read from the device. Try again later.", "OK");
            return false;
        }
        true
    }

    /// A new password, typed twice.
    fn ask_password(&mut self) {
        let Some(p) = dialog::prompt("Chat's Password", "New password:", "", Input::Password, 60) else { return };
        if p.chars().count() < 4 {
            pda::alert(AlertKind::Info, "Chat's Password", "Four characters or more.", "OK");
            return;
        }
        let Some(again) = dialog::prompt("Chat's Password", "The same again:", "", Input::Password, 60) else { return };
        if p != again {
            pda::alert(AlertKind::Warning, "Chat's Password", "The two are not the same. Nothing was changed.", "OK");
            return;
        }
        self.put_password(Some(&p), "Chat asks for it the first time Mastodon is opened.");
    }

    fn put_password(&mut self, p: Option<&str>, done: &str) {
        busy("Sealing...");
        let good = self.keys.set_password(p);
        arrived();
        pda::form_draw();
        let (kind, t) = if good { (AlertKind::Info, done) } else { (AlertKind::Warning, "The password could not be changed: is the card in?") };
        pda::alert(kind, "Chat's Password", t, "OK");
    }

    fn password(&mut self) {
        if !self.keys.has_password() {
            let q = "The accounts' keys are sealed for this Almanac already. A password also keeps out somebody who has the Almanac itself.";
            if pda::alert(AlertKind::Info, "Chat's Password", q, "Set...|Cancel") == Some(0) {
                self.ask_password();
            }
            return;
        }
        let Some(p) = dialog::prompt("Chat's Password", "The password now:", "", Input::Password, 60) else { return };
        busy("Opening...");
        let good = self.keys.unlock(&p);
        arrived();
        pda::form_draw();
        if !good {
            pda::alert(AlertKind::Warning, "Chat's Password", "That is not Chat's password.", "OK");
            return;
        }
        match pda::alert(AlertKind::Confirm, "Chat's Password", "Choose another password, or go without one?", "Change...|Remove|Cancel") {
            Some(0) => self.ask_password(),
            Some(1) => self.put_password(None, "Chat no longer asks for a password."),
            _ => {}
        }
    }

    pub fn shown(&self) -> bool {
        self.screen != Screen::None
    }

    /// Chat's key is open (after asking for the password, if there is one): for Matrix too.
    pub(crate) fn unlock_keys(&mut self) -> bool {
        self.unlock()
    }

    /// Seals another part's secret (Matrix's tokens) with Chat's key, bound to `tag`.
    pub(crate) fn seal_token(&mut self, tag: &str, token: &str) -> Option<String> {
        let a = Account { server: tag.to_string(), token: token.to_string(), ..Account::default() };
        let (list, whole) = self.keys.seal_all(&[a]);
        whole.then(|| list[0].token.clone()).filter(|t| !t.is_empty())
    }

    /// Opens what `seal_token` sealed; None if it can't be opened here.
    pub(crate) fn open_token(&mut self, tag: &str, sealed: &str) -> Option<String> {
        let mut list = [Account { server: tag.to_string(), token: sealed.to_string(), ..Account::default() }];
        self.keys.open_all(&mut list);
        let t = core::mem::take(&mut list[0].token);
        (!t.is_empty() && !is_sealed(&t)).then_some(t)
    }

    /// Another part of Chat is shown: what was asked for goes, a post being written is kept.
    pub fn leave(&mut self) {
        self.keep_draft();
        // (but the server is still told that a key is no longer good)
        self.asked.retain(|(id, w)| {
            if *w != Want::Nothing {
                net::close(*id);
            }
            *w == Want::Nothing
        });
        self.views.clear();
        self.screen = Screen::None;
        self.sending = false;
        let _ = pda::fs::remove(PICTURE_FILE);
    }

    /// Milliseconds until the next look for mentions.
    pub fn due(&self) -> Option<u32> {
        (self.shown() && self.account().is_some_and(|a| !a.token.is_empty()))
            .then(|| self.check_at.wrapping_sub(pda::time::millis()))
            .map(|d| if d > CHECK { 0 } else { d })
    }

    pub fn timer(&mut self) {
        if self.due() == Some(0) {
            self.look_for_mentions();
        }
    }

    fn look_for_mentions(&mut self) {
        self.check_at = pda::time::millis().wrapping_add(CHECK);
        if self.asked.iter().any(|(_, w)| *w == Want::Mentions) {
            return;
        }
        let seen = self.account().map_or(String::new(), |a| a.seen.clone());
        let after = if seen.is_empty() { String::new() } else { format!("&since_id={}", encode(&seen)) };
        self.get(Want::Mentions, &format!("/api/v1/notifications?types%5B%5D=mention&limit=10{}", after));
    }

    fn account(&self) -> Option<&Account> {
        self.accounts.get(self.cur)
    }

    // ---- Requests ----

    /// Sends a request to the account's server; false when it could not start.
    fn ask(&mut self, want: Want, method: &str, path: &str, fields: &[(&str, &str)]) -> bool {
        let a = match (&self.signing, &want) {
            (Some(a), Want::Instance | Want::OldInstance | Want::Register) => a.clone(),
            _ => match self.account() {
                Some(a) => a.clone(),
                None => return false,
            },
        };
        // room for one more (the system allows four): a look for mentions can wait
        if self.asked.len() >= net::MAX {
            if let Some(k) = self.asked.iter().position(|(_, w)| *w == Want::Mentions) {
                net::close(self.asked.remove(k).0);
            }
        }
        let url = a.at(path);
        let body = form(fields);
        let bearer = format!("Bearer {}", a.token);
        let mut r = Request::new(method, &url).no_cookies().max_bytes(700_000).header("Accept", "application/json");
        if !a.token.is_empty() {
            // only to this server: a redirect is refused rather than followed
            r = r.header("Authorization", &bearer).no_redirects();
        }
        if method == "POST" || method == "PUT" {
            r = r.header("Content-Type", "application/x-www-form-urlencoded").body(body.as_bytes());
        }
        if want == Want::Sent {
            r = r.header("Idempotency-Key", &self.draft.key);
        }
        let quiet = matches!(want, Want::Mentions | Want::Nothing);
        match r.send() {
            Ok(id) => {
                self.asked.push((id, want));
                true
            }
            Err(e) => {
                if !quiet {
                    let t = if e == pda::Error::Denied {
                        "Chat may not use the network: allow it in the launcher's Info."
                    } else {
                        "The request could not be started."
                    };
                    self.failed(&want, t);
                }
                false
            }
        }
    }

    fn get(&mut self, want: Want, path: &str) -> bool {
        self.ask(want, "GET", path, &[])
    }

    fn drop_view_requests(&mut self) {
        self.asked.retain(|(id, w)| {
            if w.for_view() {
                net::close(*id);
            }
            !w.for_view()
        });
    }

    /// Something went wrong with a request: in the view if it has nothing else to show.
    fn failed(&mut self, want: &Want, why: &str) {
        match want {
            Want::Mentions | Want::Nothing | Want::Relation => {}
            Want::Page { .. } | Want::Post | Want::Profile if self.views.last().is_some_and(|v| matches!(v.data, Data::Waiting)) => {
                if let Some(v) = self.views.last_mut() {
                    v.data = Data::Failed(why.to_string());
                }
                self.draw_view(false);
            }
            Want::Sent | Want::Edited => {
                self.sending = false;
                pda::alert(AlertKind::Warning, if *want == Want::Sent { "Not Posted" } else { "Not Saved" }, why, "OK");
                arrived();
                pda::form_draw();
            }
            Want::Instance | Want::OldInstance | Want::Register | Want::Token | Want::Me => {
                pda::alert(AlertKind::Warning, "Mastodon", why, "OK");
                arrived();
                pda::form_draw();
            }
            Want::Thread => {
                if let Some(v) = self.views.last_mut() {
                    v.replies = Some(Vec::new());
                }
                self.draw_view(true);
                say(why);
            }
            _ => say(why),
        }
    }

    /// News of one of our requests; `None` if it is not ours.
    pub fn net(&mut self, id: i32, news: News) -> Option<()> {
        let k = self.asked.iter().position(|(i, _)| *i == id)?;
        let News::Done(result) = news else { return Some(()) };
        let (_, want) = self.asked.remove(k);
        let a = net::answer(id);
        let next = next_page(&net::header(id, "Link").unwrap_or_default());
        let from = net::url(id);
        net::close(id);
        let a = match (result, a) {
            (Ok(_), Ok(a)) => a,
            (Err(e), _) => {
                self.failed(&want, net_words(e));
                return Some(());
            }
            (_, Err(_)) => {
                self.failed(&want, "There was no memory for the answer.");
                return Some(());
            }
        };
        let good = (200..300).contains(&a.status);
        if !good {
            if want == Want::Instance && a.status == 404 {
                self.get(Want::OldInstance, "/api/v1/instance");
                return Some(());
            }
            if a.status == 401 && !matches!(want, Want::Instance | Want::OldInstance | Want::Register | Want::Token | Want::Nothing) && !self.shown_signed_out() {
                return Some(());
            }
            let words = mastoapi::refusal(&a.body);
            let why = match (a.status, words, &want) {
                (_, _, Want::Instance | Want::OldInstance) => "No Mastodon server answers there. Is the name right?".to_string(),
                (400, _, Want::Token) => "The server did not take the code. It may have run out: open the page again for a new one.".to_string(),
                (404, _, Want::Profile) => "Nobody by that name is known here.".to_string(),
                (404, _, _) => "It is no longer there.".to_string(),
                (429, _, _) => "The server asks to wait a few minutes.".to_string(),
                (300..=399, _, _) => "The server has moved: sign in again with its new name.".to_string(),
                (500..=599, _, _) => "The server has trouble of its own. Try again later.".to_string(),
                (_, Some(w), _) => format!("The server says: {}", w),
                (s, None, _) => format!("The server refused ({}).", s),
            };
            if matches!(want, Want::Picture(_)) {
                say("The picture could not be had.");
            } else {
                self.failed(&want, &why);
            }
            return Some(());
        }
        self.answered(want, &a.body, next, &from);
        Some(())
    }

    /// The server no longer knows the token. False when it was said already.
    fn shown_signed_out(&mut self) -> bool {
        let cur = self.cur;
        match self.accounts.get_mut(cur) {
            Some(a) if !a.token.is_empty() => {
                a.token.clear();
                self.save();
                self.drop_view_requests();
                pda::alert(AlertKind::Warning, "Signed Out", "The server no longer lets Chat into this account. Sign in again to go on.", "OK");
                self.show_sign_in();
                false
            }
            _ => true,
        }
    }

    fn answered(&mut self, want: Want, body: &[u8], next: Option<String>, from: &str) {
        match want {
            Want::Instance | Want::OldInstance => {
                let j = J::new(body);
                if !j.is_object() || j.get("version").is_null() {
                    return self.failed(&want, "No Mastodon server answers there. Is the name right?");
                }
                let Some(a) = self.signing.as_mut() else { return };
                // the address that answered: "example.org" may send us to "social.example.org"
                if let Some(s) = from.strip_prefix("https://").and_then(account::server_from) {
                    a.server = s;
                }
                let m = j.get("configuration").get("statuses").get("max_characters").number();
                let m = if m == 0 { j.get("max_toot_chars").number() } else { m };
                a.max = if m == 0 { 500 } else { m as usize };
                self.ask(
                    Want::Register,
                    "POST",
                    "/api/v1/apps",
                    &[("client_name", "Almanac Chat"), ("redirect_uris", OOB), ("scopes", "read write")],
                );
            }
            Want::Register => {
                let j = J::new(body);
                let Some(mut a) = self.signing.take() else { return };
                a.client = j.get("client_id").text();
                a.secret = j.get("client_secret").text();
                if a.client.is_empty() {
                    return self.failed(&want, "The server did not let Chat register.");
                }
                // one sign-in under way per server is enough
                self.accounts.retain(|b| !(b.token.is_empty() && b.server == a.server));
                self.accounts.push(a);
                self.cur = self.accounts.len() - 1;
                self.save();
                arrived();
                self.show_sign_in();
            }
            Want::Token => {
                let token = J::new(body).get("access_token").text();
                if token.is_empty() {
                    return self.failed(&want, "The server's answer had no key in it.");
                }
                let cur = self.cur;
                if let Some(a) = self.accounts.get_mut(cur) {
                    a.token = token;
                }
                self.save();
                self.get(Want::Me, "/api/v1/accounts/verify_credentials");
            }
            Want::Me => {
                let me = Person::read(J::new(body));
                let cur = self.cur;
                let mut twin = None;
                if let Some(a) = self.accounts.get_mut(cur) {
                    a.user = me.acct;
                    a.id = me.id;
                    let (s, u) = (a.server.clone(), a.user.clone());
                    twin = self.accounts.iter().enumerate().position(|(i, b)| i != cur && b.server == s && b.user == u);
                }
                if let Some(t) = twin {
                    self.accounts.remove(t); // signed in again: the old entry goes
                    if t < cur {
                        self.cur -= 1;
                    }
                }
                self.save();
                arrived();
                self.open_home();
            }
            Want::Page { older } => {
                let Some(v) = self.views.last_mut() else { return };
                v.data = match v.place {
                    Place::Notices => Data::Notices(mastoapi::notices(body)),
                    Place::Talks => Data::Talks(mastoapi::talks(body)),
                    _ => Data::Posts(mastoapi::posts(body)),
                };
                v.paged = older;
                v.next = next;
                v.scroll = 0;
                arrived();
                self.draw_view(false);
                if core::mem::take(&mut self.tell_draft) {
                    say("Your unfinished post: tap Post.");
                }
                if self.views.last().is_some_and(|v| v.place == Place::Notices) && !older {
                    self.notices_seen();
                }
            }
            Want::Post => {
                let Some(p) = Post::read(J::new(body)) else { return self.failed(&want, "The server's answer made no sense.") };
                let id = p.id.clone();
                if let Some(v) = self.views.last_mut() {
                    v.data = Data::Post(Box::new(p));
                }
                self.draw_view(false);
                self.get(Want::Thread, &format!("/api/v1/statuses/{}/context", encode(&id)));
            }
            Want::Thread => {
                let Some(v) = self.views.last_mut() else { return };
                let Some(id) = v.post().map(|p| p.id.clone()) else { return };
                v.replies = Some(mastoapi::replies(body, &id, 100));
                v.parent = mastoapi::parent(body);
                arrived();
                self.draw_view(true);
            }
            Want::Profile => {
                let Some(p) = Profile::read(J::new(body)) else { return self.failed(&want, "Nobody by that name is known here.") };
                let id = encode(&p.person.id);
                if let Some(v) = self.views.last_mut() {
                    v.profile = Some(p);
                }
                self.get(Want::Page { older: false }, &format!("/api/v1/accounts/{}/statuses?limit={}", id, PAGE));
                self.get(Want::Relation, &format!("/api/v1/accounts/relationships?id%5B%5D={}", id));
            }
            Want::Relation => {
                if let Some(v) = self.views.last_mut() {
                    v.relation = Relation::read(J::new(body));
                }
                self.show_view();
            }
            Want::Search(q) => {
                let j = J::new(body);
                let people: Vec<Person> = j.get("accounts").items().map(Person::read).filter(|p| !p.acct.is_empty()).collect();
                let mut names: Vec<String> = people.iter().map(|p| format!("{} (@{})", p.name, p.acct)).collect();
                names.push(format!("The tag #{}", q));
                let chosen = dialog::choose("Find", &names, Some(0));
                // "Looking..." goes after the dialog: its own loop would take the redraw
                arrived();
                pda::form_draw();
                match chosen {
                    Some(k) if k < people.len() => self.go(Place::User(people[k].acct.clone())),
                    Some(_) => self.go(Place::Tag(q)),
                    None => {}
                }
            }
            Want::Picture(d) => {
                arrived();
                if pda::fs::write(PICTURE_FILE, body).is_err() {
                    return say("There is no room for the picture on the card.");
                }
                self.show_picture(&d);
            }
            Want::Act(what) => {
                let j = J::new(body);
                if let Some(p) = Post::read(j) {
                    self.replace(&p);
                    say(match what {
                        "reblog" => "Boosted.",
                        "unreblog" => "The boost is taken back.",
                        "favourite" => "A favorite now.",
                        "unfavourite" => "No longer a favorite.",
                        "bookmark" => "Bookmarked.",
                        _ => "No longer bookmarked.",
                    });
                } else if let Some(r) = Relation::read(j) {
                    if let Some(v) = self.views.last_mut() {
                        v.relation = Some(r);
                    }
                    say(match what {
                        "follow" if r.requested => "Asked to follow: they decide.",
                        "follow" => "You follow them now.",
                        "unfollow" => "You no longer follow them.",
                        "mute" => "Muted: their posts stay away.",
                        "unmute" => "No longer muted.",
                        "block" => "Blocked.",
                        _ => "No longer blocked.",
                    });
                }
                self.show_view();
            }
            Want::Vote => {
                // the answer is the poll alone: the post is read again for it
                if let Some(id) = self.views.last().and_then(|v| v.post()).map(|p| p.id.clone()) {
                    say("Your vote is counted.");
                    self.get(Want::Post, &format!("/api/v1/statuses/{}", encode(&id)));
                }
            }
            Want::Delete(id) => {
                for v in self.views.iter_mut() {
                    if let Data::Posts(p) = &mut v.data {
                        p.retain(|p| p.id != id);
                    }
                    if let Some(r) = v.replies.as_mut() {
                        r.retain(|(_, p)| p.id != id);
                    }
                }
                if self.views.last().and_then(|v| v.post()).is_some_and(|p| p.id == id) {
                    self.back();
                }
                say("Deleted.");
            }
            Want::Sent => {
                self.sending = false;
                self.draft = Draft::default();
                let _ = pda::fs::remove(DRAFT);
                self.screen = Screen::Read;
                self.show_view();
                say("Posted.");
                // the new post shows where it belongs
                if matches!(self.views.last().map(|v| &v.place), Some(Place::Home | Place::Thread(_) | Place::Talks)) {
                    self.refresh();
                }
            }
            Want::Source(ref id) => {
                let id = id.clone();
                let j = J::new(body);
                if !j.is_object() || j.get("text").is_null() {
                    return self.failed(&want, "The server's answer made no sense.");
                }
                let audience = self.views.last().and_then(|v| v.post()).filter(|p| p.id == id).and_then(|p| AUDIENCE.iter().position(|a| a.0 == p.visibility)).unwrap_or(0);
                let d = Draft { edit: id, audience, warning: j.get("spoiler_text").text(), text: j.get("text").text(), ..Draft::default() };
                arrived();
                self.write(d);
            }
            Want::Edited => {
                self.sending = false;
                self.draft = Draft::default();
                let _ = pda::fs::remove(DRAFT);
                if let Some(p) = Post::read(J::new(body)) {
                    self.replace(&p);
                }
                self.screen = Screen::Read;
                self.show_view();
                say("Saved.");
            }
            Want::Mentions => {
                let list = mastoapi::notices(body);
                let newest = list.first().map_or(String::new(), |n| n.id.clone());
                let here = self.views.last().is_some_and(|v| v.place == Place::Notices);
                let first = self.account().is_some_and(|a| a.seen.is_empty());
                if !list.is_empty() && show::is_newer(&newest, &self.newest) {
                    self.newest = newest;
                    if !here && !first {
                        self.mentions = list.len();
                        if pda::settings::int("sound") == 0 {
                            pda::sound(Sound::Message);
                        }
                        if self.screen == Screen::Read {
                            self.draw_place();
                            // the count says it too: a kept post's message stays
                            if pda::fs::size(DRAFT).is_err() {
                                say(&if list.len() == 1 { format!("{} mentioned you.", list[0].by.name) } else { format!("{} new mentions.", list.len()) });
                            }
                        }
                    }
                }
                if first {
                    // the first look only finds where "new" starts
                    let n = self.newest.clone();
                    self.set_seen(&n);
                }
            }
            Want::Nothing => {}
        }
    }

    fn set_seen(&mut self, id: &str) {
        let cur = self.cur;
        if let Some(a) = self.accounts.get_mut(cur) {
            if show::is_newer(id, &a.seen) {
                a.seen = id.to_string();
                self.save();
            }
        }
    }

    /// Notifications is shown: what is on it is no longer new (the marks stay until it is
    /// drawn again).
    fn notices_seen(&mut self) {
        self.mentions = 0;
        let newest = match self.views.last().map(|v| &v.data) {
            Some(Data::Notices(l)) => l.first().map_or(String::new(), |n| n.id.clone()),
            _ => return,
        };
        self.set_seen(&newest);
        self.draw_place();
    }

    /// A post changed (a boost, a favorite): everywhere it is kept.
    fn replace(&mut self, new: &Post) {
        for v in self.views.iter_mut() {
            v.each(&mut |p| {
                if p.id == new.id {
                    let (place, by) = (p.place.clone(), p.boosted_by.take());
                    *p = new.clone();
                    p.place = place;
                    p.boosted_by = by;
                }
            });
        }
    }

    // ---- Signing in ----

    pub fn new_account(&mut self) {
        if !self.unlock() {
            return;
        }
        let Some(t) = dialog::prompt("Mastodon Account", "Server:", "", Input::Text, 100) else { return };
        if t.trim().is_empty() {
            return;
        }
        let Some(server) = account::server_from(&t) else {
            pda::alert(AlertKind::Info, "Mastodon Account", "Give the server's name, such as mastodon.social.", "OK");
            return;
        };
        self.register(server);
    }

    fn register(&mut self, server: String) {
        self.signing = Some(Account { server, max: 500, ..Account::default() });
        if self.get(Want::Instance, "/api/v2/instance") {
            busy("Asking the server...");
        }
    }

    /// Opens an account: its home, or the rest of its sign-in. False: the list stays.
    pub fn open(&mut self, k: usize) -> bool {
        if !self.unlock() {
            return false;
        }
        self.cur = k;
        self.views.clear();
        self.mentions = 0;
        self.newest.clear();
        self.check_at = pda::time::millis();
        let Some(a) = self.account() else { return false };
        if a.client.is_empty() || a.secret.is_empty() {
            let server = a.server.clone();
            let q = "This account's key can't be opened here: it was sealed on another Almanac, or with a key that is gone. Sign in again?";
            if core::mem::take(&mut self.forgot) || pda::alert(AlertKind::Info, "Mastodon", q, "Sign In|Cancel") == Some(0) {
                self.register(server);
            }
            return false;
        } else if a.token.is_empty() {
            self.show_sign_in();
        } else if a.user.is_empty() {
            self.screen = Screen::SignIn;
            self.get(Want::Me, "/api/v1/accounts/verify_credentials");
        } else {
            self.open_home();
        }
        true
    }

    fn open_home(&mut self) {
        self.screen = Screen::Read;
        self.menus();
        self.go(Place::Home);
        self.tell_draft = self.kept_draft().is_some();
        self.look_for_mentions();
    }

    pub fn sign_out(&mut self, k: usize) -> bool {
        if !self.unlock() {
            return false;
        }
        let Some(a) = self.accounts.get(k).cloned() else { return false };
        let q = if a.token.is_empty() {
            format!("Forget the sign-in to {}?", a.server)
        } else {
            format!("Sign out of {}? The account itself stays as it is.", a.title())
        };
        if pda::alert(AlertKind::Confirm, "Sign Out", &q, "Sign Out|Cancel") != Some(0) {
            return false;
        }
        self.cur = k;
        if !a.token.is_empty() {
            // tells the server that the key is no longer good
            self.ask(Want::Nothing, "POST", "/oauth/revoke", &[("client_id", &a.client), ("client_secret", &a.secret), ("token", &a.token)]);
        }
        self.accounts.remove(k);
        self.cur = 0;
        self.save();
        true
    }

    fn show_sign_in(&mut self) {
        let Some(a) = self.account().cloned() else { return };
        self.screen = Screen::SignIn;
        self.views.clear();
        self.menus();
        ctl::clear();
        let s = pda::screen();
        pda::title(&format!("Sign In: {}", a.server));
        let h = 2 * Font::Std.height() + 2;
        let _ = ctl::add(L_HOW, Ctl::Label, Rect::new(4, 16, s.width - 8, h), "Scan with a phone, let Chat in, then enter the code it shows.", 0);
        let _ = ctl::set_style(L_HOW, style::LABEL_WRAP);
        let top = 16 + h;
        let side = (bottom() - top).min(s.width - 8);
        let _ = ctl::add(QR, Ctl::Qr, Rect::new((s.width - side) / 2, top, side, side), "", 0);
        let _ = ctl::set_style(QR, style::QR_LOW);
        let _ = ctl::set_long_text(QR, &a.sign_in_page());
        let x = button(B_CODE, 1, "Enter Code...") + 4;
        let x = x + button(B_HERE, x, "Open Here") + 3;
        button(B_LATER, x, "Later");
        pda::form_draw();
        // the code may have come on the card, from a computer
        if let Ok(c) = pda::fs::read_to_string(CODE) {
            let _ = pda::fs::remove(CODE);
            if !c.trim().is_empty() {
                self.use_code(c.trim());
            }
        }
    }

    fn use_code(&mut self, code: &str) {
        let Some(a) = self.account().cloned() else { return };
        let code: String = code.split_whitespace().collect();
        let sent = self.ask(
            Want::Token,
            "POST",
            "/oauth/token",
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("client_id", &a.client),
                ("client_secret", &a.secret),
                ("redirect_uri", OOB),
                ("scope", "read write"),
            ],
        );
        if sent {
            busy("Signing in...");
        }
    }

    // ---- Reading ----

    /// A new view of `place` on top of the ones before.
    fn go(&mut self, place: Place) {
        self.keep_scroll();
        self.drop_view_requests();
        // the list's places start afresh; people, tags and posts stack up
        if Place::listed_any(&place) {
            self.views.clear();
        } else if self.views.len() >= STACK {
            self.views.remove(1);
        }
        self.views.push(View::new(place));
        self.screen = Screen::Read;
        self.show_view();
        self.fetch(None);
    }

    fn open_post(&mut self, id: &str) {
        let mut found: Option<Post> = None;
        if let Some(v) = self.views.last_mut() {
            v.each(&mut |p| {
                if p.id == id && found.is_none() {
                    found = Some(p.clone());
                }
            });
        }
        self.keep_scroll();
        self.drop_view_requests();
        if self.views.len() >= STACK {
            self.views.remove(1);
        }
        let mut v = View::new(Place::Thread(id.to_string()));
        if let Some(p) = found {
            v.open = p.warning.is_empty();
            v.data = Data::Post(Box::new(p));
        }
        self.views.push(v);
        self.show_view();
        self.fetch(None);
    }

    fn back(&mut self) {
        if self.views.len() > 1 {
            self.drop_view_requests();
            hush();
            self.views.pop();
            self.show_view();
        }
    }

    fn keep_scroll(&mut self) {
        if self.screen == Screen::Read {
            if let Some(v) = self.views.last_mut() {
                v.scroll = ctl::value(VIEW).unwrap_or(0);
            }
        }
    }

    /// Asks for what the shown view needs: its newest page, or the one after `older`.
    fn fetch(&mut self, older: Option<String>) {
        let Some(v) = self.views.last() else { return };
        let place = v.place.clone();
        let have = v.post().map(|p| p.id.clone());
        let who = v.profile.as_ref().map(|p| p.person.id.clone());
        let path = match &place {
            Place::Home => "/api/v1/timelines/home?".to_string(),
            Place::Notices => "/api/v1/notifications?".to_string(),
            Place::Talks => "/api/v1/conversations?".to_string(),
            Place::Local => "/api/v1/timelines/public?local=true&".to_string(),
            Place::Bookmarks => "/api/v1/bookmarks?".to_string(),
            Place::Favorites => "/api/v1/favourites?".to_string(),
            Place::Tag(t) => format!("/api/v1/timelines/tag/{}?", encode(t)),
            Place::User(a) => match who {
                Some(id) => format!("/api/v1/accounts/{}/statuses?", encode(&id)),
                None => {
                    self.get(Want::Profile, &format!("/api/v1/accounts/lookup?acct={}", encode(a)));
                    return;
                }
            },
            Place::Thread(id) => {
                match have {
                    Some(id) => self.get(Want::Thread, &format!("/api/v1/statuses/{}/context", encode(&id))),
                    None => self.get(Want::Post, &format!("/api/v1/statuses/{}", encode(id))),
                };
                return;
            }
        };
        let after = older.as_ref().map_or(String::new(), |o| format!("&max_id={}", encode(o)));
        self.get(Want::Page { older: older.is_some() }, &format!("{}limit={}{}", path, PAGE, after));
    }

    fn refresh(&mut self) {
        self.drop_view_requests();
        busy("Getting the newest...");
        if let Some(v) = self.views.last_mut() {
            if matches!(v.data, Data::Failed(_)) {
                v.data = Data::Waiting;
            }
        }
        // a post is read again whole (its counts too)
        if let Some(Place::Thread(id)) = self.views.last().map(|v| v.place.clone()) {
            self.get(Want::Post, &format!("/api/v1/statuses/{}", encode(&id)));
        } else {
            self.fetch(None);
        }
    }

    fn show_view(&mut self) {
        if self.screen != Screen::Read {
            return;
        }
        let Some(v) = self.views.last() else { return };
        let s = pda::screen();
        let fh = Font::Std.height() + 2;
        let deep = self.views.len() > 1;
        let thread = matches!(v.place, Place::Thread(_));
        let user = matches!(v.place, Place::User(_));
        let me = self.account().map_or(String::new(), |a| a.user.clone());
        let mine = matches!(&v.place, Place::User(a) if *a == me);
        let r = v.relation;
        let (boosted, fav) = v.post().map_or((false, false), |p| (p.boosted, p.favorited));
        ctl::clear();
        pda::title(&self.account().map_or(String::new(), |a| a.title()));
        let bt = if deep { "Back" } else { "Refresh" };
        let bw = pda::text_width(Font::Std, bt) + 14;
        let _ = ctl::add(P_PLACE, Ctl::Popup, Rect::new(2, 19, s.width - bw - 10, fh), "", 0);
        let _ = ctl::set_items(P_PLACE, &self.places());
        let _ = ctl::add(B_BACK, Ctl::Button, Rect::new(s.width - bw - 2, 18, bw, fh + 2), bt, 0);
        let top = 20 + fh + 3;
        let _ = ctl::add(VIEW, Ctl::TextView, Rect::new(2, top, s.width - 4, bottom() - top - 2), "", 0);
        if thread {
            let mut x = button(B_REPLY, 1, "Reply") + 4;
            x += button(B_BOOST, x, if boosted { "Unboost" } else { "Boost" }) + 3;
            x += button(B_FAV, x, if fav { "Unfavorite" } else { "Favorite" }) + 3;
            button(B_MORE, x, "More");
        } else if user && !mine {
            let t = match r {
                Some(r) if r.following => "Unfollow",
                Some(r) if r.requested => "Take Back",
                _ => "Follow",
            };
            let x = button(B_FOLLOW, 1, t) + 4;
            button(B_MORE, x, "More");
        } else {
            button(B_POST, 1, "Post");
        }
        self.draw_view(false);
        pda::form_draw();
    }

    fn places(&self) -> Vec<String> {
        let n = self.mentions;
        PLACES.iter().enumerate().map(|(k, t)| if k == 1 && n > 0 { format!("{} ({})", t, n) } else { t.to_string() }).collect()
    }

    fn draw_place(&mut self) {
        if self.screen != Screen::Read {
            return;
        }
        let items = self.places();
        let place = self.views.last().map(|v| v.place.clone());
        let k = place.as_ref().and_then(|p| (0..6).find(|&k| Place::listed(k).as_ref() == Some(p)));
        let mut t = match k {
            Some(k) => items[k].clone(),
            None => place.map_or(String::new(), |p| p.title()),
        };
        if self.mentions > 0 && k != Some(1) {
            t.push_str(&format!(" (!{})", self.mentions));
        }
        let _ = ctl::set_items(P_PLACE, &items);
        let _ = ctl::set_value(P_PLACE, k.map_or(-1, |k| k as i32));
        let _ = ctl::set_text(P_PLACE, &t);
        ctl::draw(P_PLACE);
    }

    /// The view's text. With `stay`, where it is scrolled to is kept as the user has it now.
    fn draw_view(&mut self, stay: bool) {
        if self.screen != Screen::Read {
            return;
        }
        let seen = self.account().map_or(String::new(), |a| a.seen.clone());
        let Some(v) = self.views.last_mut() else { return };
        if stay {
            v.scroll = ctl::value(VIEW).unwrap_or(0);
        }
        let w = when();
        let full = |n: usize| v.next.is_some() || n >= PAGE;
        let (text, older) = match &v.data {
            Data::Waiting => ("Getting it...".to_string(), None),
            Data::Failed(why) => (format!("**{}**", mastoapi::content::escape(why)), None),
            Data::Posts(list) => {
                let top = match (&v.profile, v.paged) {
                    (Some(p), false) => show::profile(p, v.relation),
                    _ => String::new(),
                };
                let (t, o) = show::timeline(top, list, full(list.len()), v.paged, &w);
                // some lists go on from a place of the server's own, not a post's
                let last = list.last().map(|p| &p.place);
                let o = if o.is_some() && o.as_ref() == last { v.next.clone().or(o) } else { o };
                (t, o)
            }
            Data::Notices(list) => show::notice_page(list, &seen, full(list.len()), v.paged, &w),
            Data::Talks(list) => (show::talk_page(list, &w), None),
            Data::Post(p) => (show::opened(p, v.parent.as_ref(), v.replies.as_deref(), v.open, &w), None),
        };
        v.older = older;
        let _ = ctl::set_long_text(VIEW, &text);
        let _ = ctl::set_value(VIEW, v.scroll);
        ctl::draw(VIEW);
        self.draw_place();
    }

    fn tapped(&mut self, target: &str) {
        hush();
        let (kind, rest) = target.split_once(':').unwrap_or((target, ""));
        match kind {
            "post" => {
                // opening a private talk's newest post marks the talk read
                let talk = match self.views.last_mut().map(|v| &mut v.data) {
                    Some(Data::Talks(l)) => l.iter_mut().find(|t| t.unread && t.last.as_ref().is_some_and(|p| p.id == rest)).map(|t| {
                        t.unread = false;
                        t.id.clone()
                    }),
                    _ => None,
                };
                self.open_post(rest);
                if let Some(t) = talk {
                    self.ask(Want::Nothing, "POST", &format!("/api/v1/conversations/{}/read", encode(&t)), &[]);
                }
            }
            "user" => self.go(Place::User(rest.to_string())),
            "tag" => self.go(Place::Tag(rest.to_string())),
            "older" => {
                if let Some(o) = self.views.last().and_then(|v| v.older.clone()) {
                    self.drop_view_requests();
                    busy("Getting older ones...");
                    self.fetch(Some(o));
                }
            }
            "newer" => self.refresh(),
            "show" => {
                if let Some(v) = self.views.last_mut() {
                    v.open = true;
                }
                self.draw_view(true);
            }
            "pic" => {
                let m = self.views.last().and_then(|v| v.post()).and_then(|p| p.media.get(rest.parse::<usize>().ok()?)).cloned();
                let Some(m) = m else { return };
                let url = if m.preview.is_empty() { m.url } else { m.preview };
                self.drop_view_requests();
                // another server's, or the same: without the account's key either way
                match Request::get(&url).no_cookies().max_bytes(700_000).send() {
                    Ok(id) => {
                        self.asked.push((id, Want::Picture(m.description)));
                        busy("Getting the picture...");
                    }
                    Err(_) => say("The picture could not be had."),
                }
            }
            _ => open_outside(target),
        }
    }

    fn show_picture(&mut self, description: &str) {
        if let Err(e) = ctl::picture_size(PICTURE_FILE) {
            let _ = pda::fs::remove(PICTURE_FILE);
            return say(if e == pda::Error::NoMemory { "The picture is too big for here." } else { "This kind of picture can't be shown here." });
        }
        self.keep_scroll();
        self.screen = Screen::Picture;
        ctl::clear();
        let s = pda::screen();
        pda::title("Picture");
        let lines = if description.is_empty() { 0 } else { 3 };
        let dh = lines * Font::Small.height() + 2;
        let _ = ctl::add(PICTURE, Ctl::Picture, Rect::new(0, 18, s.width, bottom() - 20 - dh), "", 0);
        let _ = ctl::set_picture(PICTURE, PICTURE_FILE);
        if lines > 0 {
            let _ = ctl::add(L_DESC, Ctl::TextView, Rect::new(2, bottom() - dh - 1, s.width - 4, dh), "", 0);
            let _ = ctl::set_long_text(L_DESC, &format!("{{s|{}}}", mastoapi::content::escape(description)));
        }
        button(B_DONE, 1, "Done");
        pda::form_draw();
    }

    // ---- Doing ----

    fn act(&mut self, what: &'static str, undo: &'static str, on: bool) {
        let Some(id) = self.views.last().and_then(|v| v.post()).map(|p| p.id.clone()) else { return };
        let what = if on { undo } else { what };
        self.ask(Want::Act(what), "POST", &format!("/api/v1/statuses/{}/{}", encode(&id), what), &[]);
    }

    fn relate(&mut self, what: &'static str) {
        let Some(id) = self.views.last().and_then(|v| v.profile.as_ref()).map(|p| p.person.id.clone()) else { return };
        self.ask(Want::Act(what), "POST", &format!("/api/v1/accounts/{}/{}", encode(&id), what), &[]);
    }

    fn more_post(&mut self) {
        let Some(p) = self.views.last().and_then(|v| v.post()).cloned() else { return };
        let mine = self.account().is_some_and(|a| a.id == p.by.id);
        let mut items: Vec<&str> = Vec::from([
            if p.bookmarked { "Remove Bookmark" } else { "Bookmark" },
            "Copy Text",
            "Copy Address",
            "Open in Browser",
        ]);
        if p.poll.as_ref().is_some_and(|q| !q.expired && !q.voted) && !mine {
            items.push("Vote...");
        }
        if mine {
            items.push("Edit...");
            items.push("Delete...");
        }
        let Some(k) = dialog::choose("Post", &items, None) else { return };
        match items[k] {
            "Copy Text" => {
                dialog::clipboard_set(&p.plain_text());
                say("Copied.");
            }
            "Copy Address" => {
                dialog::clipboard_set(&p.url);
                say("Copied.");
            }
            "Open in Browser" => open_outside(&p.url),
            "Vote..." => {
                let Some(q) = p.poll else { return };
                if q.multiple {
                    return say("This poll takes several choices: vote in the browser.");
                }
                let names: Vec<&str> = q.options.iter().map(|o| o.0.as_str()).collect();
                if let Some(k) = dialog::choose("Vote", &names, None) {
                    self.ask(Want::Vote, "POST", &format!("/api/v1/polls/{}/votes", encode(&q.id)), &[("choices[]", &k.to_string())]);
                }
            }
            "Edit..." => {
                if self.get(Want::Source(p.id.clone()), &format!("/api/v1/statuses/{}/source", encode(&p.id))) {
                    busy("Loading...");
                }
            }
            "Delete..." => {
                if pda::alert(AlertKind::Confirm, "Delete Post", "Delete this post from the server? Copies on other servers may stay.", "Delete|Cancel") == Some(0) {
                    self.ask(Want::Delete(p.id.clone()), "DELETE", &format!("/api/v1/statuses/{}", encode(&p.id)), &[]);
                }
            }
            _ => self.act("bookmark", "unbookmark", p.bookmarked),
        }
    }

    fn more_person(&mut self) {
        let Some(v) = self.views.last() else { return };
        let Some(p) = v.profile.clone() else { return };
        let r = v.relation.unwrap_or_default();
        let items = [
            "Write To...",
            "Write Privately...",
            if r.muting { "Unmute" } else { "Mute" },
            if r.blocking { "Unblock" } else { "Block..." },
            "Open in Browser",
        ];
        match dialog::choose(&p.person.name, &items, None) {
            Some(k @ (0 | 1)) => self.write(Draft { audience: if k == 1 { 3 } else { 0 }, text: format!("@{} ", p.person.acct), ..Draft::default() }),
            Some(2) => self.relate(if r.muting { "unmute" } else { "mute" }),
            Some(3) if r.blocking => self.relate("unblock"),
            Some(3) => {
                let q = format!("Block {}? Neither of you will see the other's posts.", p.person.name);
                if pda::alert(AlertKind::Confirm, "Block", &q, "Block|Cancel") == Some(0) {
                    self.relate("block");
                }
            }
            Some(_) => open_outside(&p.url),
            None => {}
        }
    }

    fn find(&mut self) {
        let Some(q) = dialog::prompt("Find", "Find:", "", Input::Text, 100) else { return };
        let q = q.trim();
        if let Some(t) = q.strip_prefix('#') {
            let t: String = t.chars().filter(|c| c.is_alphanumeric() || *c == '_').collect();
            if !t.is_empty() {
                self.go(Place::Tag(t));
            }
        } else if !q.is_empty() {
            self.drop_view_requests();
            let tag: String = q.chars().filter(|c| c.is_alphanumeric() || *c == '_').collect();
            if self.get(Want::Search(tag), &format!("/api/v2/search?type=accounts&limit=10&resolve=true&q={}", encode(q))) {
                busy("Looking...");
            }
        }
    }

    // ---- Writing ----

    fn reply(&mut self) {
        let Some(p) = self.views.last().and_then(|v| v.post()).cloned() else { return };
        let me = self.account().map_or(String::new(), |a| a.user.clone());
        // no wider than the post answered
        let audience = AUDIENCE.iter().position(|a| a.0 == p.visibility).unwrap_or(0);
        let d = Draft { reply_to: p.id.clone(), audience, warning: p.warning.clone(), text: show::reply_names(&p, &me), ..Draft::default() };
        self.write(d);
    }

    fn write(&mut self, d: Draft) {
        hush();
        self.keep_scroll();
        self.draft = d;
        if self.draft.key.is_empty() {
            self.draft.key = new_key();
        }
        self.screen = Screen::Write;
        ctl::clear();
        let s = pda::screen();
        let editing = !self.draft.edit.is_empty();
        pda::title(if editing {
            "Edit Post"
        } else if self.draft.reply_to.is_empty() {
            "New Post"
        } else {
            "Reply"
        });
        let fh = Font::Std.height() + 2;
        let lw = pda::text_width(Font::Bold, "Warning:") + 4;
        for (id, y, t) in [(L_WHO, 20, "Seen by:"), (L_WARN, 22 + fh, "Warning:")] {
            let _ = ctl::add(id, Ctl::Label, Rect::new(2, y, lw, fh), t, flags::RIGHT);
            let _ = ctl::set_font(id, Font::Bold);
        }
        let names: Vec<&str> = AUDIENCE.iter().map(|a| a.1).collect();
        if editing {
            // Mastodon keeps a post's audience: shown, not changed
            let _ = ctl::add(P_WHO, Ctl::Label, Rect::new(lw + 6, 20, s.width - lw - 8, fh), names[self.draft.audience], 0);
        } else {
            let _ = ctl::add(P_WHO, Ctl::Popup, Rect::new(lw + 6, 20, s.width - lw - 8, fh), "", 0);
            let _ = ctl::set_items(P_WHO, &names);
            let _ = ctl::set_value(P_WHO, self.draft.audience as i32);
            let _ = ctl::set_text(P_WHO, names[self.draft.audience]);
        }
        let _ = ctl::field(F_WARN, Rect::new(lw + 6, 22 + fh, s.width - lw - 10, fh), 200, &self.draft.warning, 0);
        let _ = ctl::set_hint(F_WARN, "none");
        let top = 28 + 2 * fh;
        let _ = ctl::field(F_TEXT, Rect::new(4, top, s.width - 8, bottom() - top - 4), self.cap(), &self.draft.text, flags::MULTILINE);
        let x = button(B_SEND, 1, if editing { "Save" } else { "Post" }) + 4;
        let x = x + button(B_CANCEL, x, "Cancel") + 4;
        let _ = ctl::add(L_COUNT, Ctl::Label, Rect::new(x, bottom() + 4, s.width - x - 4, fh), "", flags::RIGHT);
        self.count();
        pda::form_draw();
        let _ = ctl::focus(F_TEXT);
    }

    fn max(&self) -> usize {
        self.account().map_or(500, |a| a.max)
    }
    /// Bytes the field holds: letters beyond ASCII take two and more.
    fn cap(&self) -> usize {
        (self.max() * 3).clamp(1500, 12_000)
    }

    fn count(&mut self) {
        let n = mastoapi::length(ctl::field_text(F_TEXT).trim()) + ctl::field_text(F_WARN).trim().chars().count();
        let left = self.max() as i64 - n as i64;
        let _ = ctl::set_text(L_COUNT, &if left < 0 { format!("{} too long", -left) } else { format!("{} left", left) });
        ctl::draw(L_COUNT);
    }

    fn take_draft(&mut self) {
        self.draft.text = ctl::field_text(F_TEXT);
        self.draft.warning = ctl::field_text(F_WARN).trim().to_string();
        if !self.draft.edit.is_empty() {
            return; // its audience stays
        }
        self.draft.audience = ctl::value(P_WHO).ok().and_then(|v| usize::try_from(v).ok()).filter(|&v| v < AUDIENCE.len()).unwrap_or(0);
    }

    fn send(&mut self) {
        if self.sending {
            return;
        }
        self.take_draft();
        let d = self.draft.clone();
        let text = d.text.trim();
        if text.is_empty() {
            return say("Write something first.");
        }
        if mastoapi::length(text) + d.warning.chars().count() > self.max() {
            return say(&format!("This server takes {} characters.", self.max()));
        }
        if !d.edit.is_empty() {
            // the warning is sent even when empty: that takes it away
            let f = [("status", text), ("spoiler_text", d.warning.as_str())];
            if self.ask(Want::Edited, "PUT", &format!("/api/v1/statuses/{}", encode(&d.edit)), &f) {
                self.sending = true;
                busy("Saving...");
            }
            return;
        }
        let named = text.split_whitespace().any(|w| w.trim_start_matches(['(', '"']).starts_with('@') && w.len() > 1);
        if d.audience == 3 && !named && pda::alert(AlertKind::Confirm, "Post", "It names nobody (@name), so only you will see it. Post it?", "Post|Cancel") != Some(0) {
            return;
        }
        let mut f: Vec<(&str, &str)> = Vec::from([("status", text), ("visibility", AUDIENCE[d.audience].0)]);
        if !d.warning.is_empty() {
            f.push(("spoiler_text", &d.warning));
        }
        if !d.reply_to.is_empty() {
            f.push(("in_reply_to_id", &d.reply_to));
        }
        if self.ask(Want::Sent, "POST", "/api/v1/statuses", &f) {
            self.sending = true;
            busy("Posting...");
        }
    }

    fn cancel_write(&mut self) {
        self.take_draft();
        let names_only = self.draft.text.split_whitespace().all(|w| w.starts_with('@'));
        if !names_only && pda::alert(AlertKind::Confirm, "Cancel", "Throw away what you wrote?", "Throw Away|Keep Writing") != Some(0) {
            return;
        }
        if let Some(k) = self.asked.iter().position(|(_, w)| matches!(w, Want::Sent | Want::Edited)) {
            net::close(self.asked.remove(k).0);
        }
        self.sending = false;
        self.draft = Draft::default();
        let _ = pda::fs::remove(DRAFT);
        self.screen = Screen::Read;
        self.show_view();
    }

    /// Chat closes (or shows something else) in the middle of writing: kept for next time.
    fn keep_draft(&mut self) {
        if self.screen != Screen::Write {
            return;
        }
        self.take_draft();
        let d = &self.draft;
        if d.text.split_whitespace().all(|w| w.starts_with('@')) {
            return;
        }
        let who = self.account().map_or(String::new(), |a| a.title());
        let to = if d.edit.is_empty() { d.reply_to.clone() } else { format!("edit:{}", d.edit) };
        let t = format!("{}\n{}\n{}\n{}\n{}\n{}", who, to, AUDIENCE[d.audience].0, d.key, d.warning.replace('\n', " "), d.text);
        let _ = pda::fs::write(DRAFT, t);
    }

    /// The post kept, if it is this account's.
    fn kept_draft(&self) -> Option<Draft> {
        let t = pda::fs::read_to_string(DRAFT).ok()?;
        let mut l = t.splitn(6, '\n');
        if l.next()? != self.account()?.title() {
            return None;
        }
        let to = l.next()?;
        let (reply_to, edit) = match to.strip_prefix("edit:") {
            Some(id) => (String::new(), id.to_string()),
            None => (to.to_string(), String::new()),
        };
        let who = l.next()?;
        Some(Draft {
            reply_to,
            edit,
            audience: AUDIENCE.iter().position(|a| a.0 == who)?,
            key: l.next()?.to_string(),
            warning: l.next()?.to_string(),
            text: l.next()?.to_string(),
        })
    }

    fn new_post(&mut self) {
        let mut d = self.kept_draft().unwrap_or_default();
        if d.text.is_empty() {
            if let Some(Place::Tag(t)) = self.views.last().map(|v| &v.place) {
                d.text = format!("\n\n#{}", t);
            }
        }
        self.write(d);
    }

    // ---- Events ----

    fn menus(&self) {
        pda::menu::clear();
        let mut items: Vec<(&str, u16, &str, Option<char>)> = Vec::new();
        if self.screen != Screen::SignIn {
            items.extend([
                ("Mastodon", MN_WRITE, "New Post...", Some('N')),
                ("Mastodon", MN_FIND, "Find...", Some('F')),
                ("Mastodon", MN_REFRESH, "Refresh", Some('R')),
                ("Mastodon", MN_TOP, "Go to Top", Some('T')),
                ("Mastodon", MN_FIND_TEXT, "Find on This Page", None),
            ]);
        }
        items.extend([("Mastodon", MN_ACCOUNTS, "Accounts", None), ("Options", MN_PASSWORD, "Password...", None), ("Options", MN_ABOUT, "About Chat", None)]);
        for (menu, id, label, key) in items {
            let _ = pda::menu::add(menu, id, label, key);
        }
    }

    /// True: show Chat's list of networks and accounts.
    pub fn menu(&mut self, id: u16) -> bool {
        match id {
            MN_ACCOUNTS => return self.done_writing(),
            MN_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "Mastodon",
                    "Chat looks for new mentions every few minutes while it is open. The accounts' keys are sealed on the card for this Almanac; Options, Password adds one of yours. Private posts can be read by the servers' keepers.",
                    "OK",
                );
            }
            MN_PASSWORD => self.password(),
            _ if self.screen != Screen::Read => say("Finish this first."),
            MN_WRITE => self.new_post(),
            MN_FIND => self.find(),
            MN_REFRESH => self.refresh(),
            MN_TOP => {
                let _ = ctl::set_value(VIEW, 0);
                ctl::draw(VIEW);
            }
            MN_FIND_TEXT => {
                let _ = ctl::find_bar(VIEW);
            }
            _ => {}
        }
        false
    }

    /// Leaving for the list: what was being written is kept.
    fn done_writing(&mut self) -> bool {
        self.leave();
        true
    }

    /// True: show Chat's list of networks and accounts.
    pub fn control(&mut self, id: u16, value: i32) -> bool {
        match (self.screen, id) {
            (Screen::SignIn, B_CODE) => {
                if let Some(c) = dialog::prompt("Sign In", "Code:", "", Input::Text, 120) {
                    if !c.trim().is_empty() {
                        self.use_code(&c);
                    }
                }
            }
            (Screen::SignIn, B_HERE) => {
                let url = self.account().map_or(String::new(), |a| a.sign_in_page());
                if pda::alert(AlertKind::Info, "Open Here", "The page opens in the browser. Copy the code it shows, come back to Chat, open this account and tap Enter Code.", "Open|Cancel") == Some(0) {
                    open_outside(&url);
                }
            }
            (Screen::SignIn, B_LATER) => {
                self.leave();
                return true;
            }
            (Screen::Read, P_PLACE) => {
                hush();
                match Place::listed(value as usize) {
                    Some(p) => self.go(p),
                    None => {
                        self.draw_place(); // not "Find..."
                        self.find();
                    }
                }
            }
            (Screen::Read, B_BACK) => {
                if self.views.len() > 1 {
                    self.back();
                } else {
                    self.refresh();
                }
            }
            (Screen::Read, VIEW) => {
                if let Some(t) = ctl::link(VIEW, value) {
                    self.tapped(&t);
                }
            }
            (Screen::Read, B_POST) => self.new_post(),
            (Screen::Read, B_REPLY) => self.reply(),
            (Screen::Read, B_BOOST) => {
                let (on, v) = self.views.last().and_then(|v| v.post()).map_or((false, String::new()), |p| (p.boosted, p.visibility.clone()));
                if matches!(v.as_str(), "private" | "direct") && !on {
                    say("Only posts everyone can see can be boosted.");
                } else {
                    self.act("reblog", "unreblog", on);
                }
            }
            (Screen::Read, B_FAV) => {
                let on = self.views.last().and_then(|v| v.post()).is_some_and(|p| p.favorited);
                self.act("favourite", "unfavourite", on);
            }
            (Screen::Read, B_FOLLOW) => {
                let r = self.views.last().and_then(|v| v.relation).unwrap_or_default();
                self.relate(if r.following || r.requested { "unfollow" } else { "follow" });
            }
            (Screen::Read, B_MORE) => {
                if matches!(self.views.last().map(|v| &v.place), Some(Place::User(_))) {
                    self.more_person();
                } else {
                    self.more_post();
                }
            }
            (Screen::Write, F_TEXT | F_WARN) => self.count(),
            (Screen::Write, P_WHO) => {
                let _ = ctl::set_text(P_WHO, AUDIENCE.get(value as usize).map_or("", |a| a.1));
                ctl::draw(P_WHO);
            }
            (Screen::Write, B_SEND) => self.send(),
            (Screen::Write, B_CANCEL) => self.cancel_write(),
            (Screen::Picture, B_DONE) => {
                let _ = pda::fs::remove(PICTURE_FILE);
                self.screen = Screen::Read;
                self.show_view();
            }
            _ => {}
        }
        false
    }
}

impl Place {
    /// One of the popup's own places.
    fn listed_any(p: &Place) -> bool {
        !matches!(p, Place::Tag(_) | Place::User(_) | Place::Thread(_))
    }
}

fn open_outside(url: &str) {
    if let Ok(false) | Err(_) = pda::handoff::open(url) {
        say("No app here opens that link.");
    }
}

/// The `max_id` of a Link header's rel="next".
fn next_page(link: &str) -> Option<String> {
    let part = link.split(',').find(|p| p.contains("rel=\"next\""))?;
    let q = part.split_once('<')?.1.split_once('>')?.0.split_once('?')?.1;
    q.split('&').find_map(|f| f.strip_prefix("max_id=")).map(|v| v.to_string())
}
