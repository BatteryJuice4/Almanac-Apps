//! Read Later, for wallabag servers (the user's own, or a hosted one): the articles saved
//! there, kept on the card to read without a network. Sync sends the changes made here
//! (archived, starred, deleted, links added), then reads the unread and starred articles
//! with their text and the newest archived ones without it. Nothing is asked in the
//! background: Sync runs when the user taps it, and once when the app opens on a network.
//!
//! The protocol, the library file (`library.txt`) and its queue of changes are
//! `crates/laterapi`'s; an article's text is `a<id>.html` in the app's folder, shown through
//! `webtext`'s HTML reader. The client secret and the refresh token are sealed with the app's
//! own key (pda.h revision 64); the password is used once and never kept.
//!
//! Other apps can send a link here (Send To, `"receives": ["text"]`): it is queued and sent
//! at the next sync.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use laterapi::{article_file, byline, parse_page, parse_token, refusal, row, tidy_address, Change, Entry, Library, Shelf, MARK};
use pda::ctl::{self, flags, style, Kind as Ctl, Rect};
use pda::net::{self, NetError, News, Request};
use pda::schedule::{self, Launch};
use pda::{crypto, dialog, AlertKind, App, Event, Font};
use webtext::doc::{escape, Doc};
use webtext::html;

const FILE: &str = "library.txt";
const NAME: &str = "Read Later";

// the list
const P_SHELF: u16 = 1;
const B_SYNC: u16 = 2;
const LIST: u16 = 3;
const L_STATUS: u16 = 4;
// setting up
const L_FIELD: u16 = 10; // 10-14
const F_FIELD: u16 = 20; // 20-24: server, client id, secret, user, password
const L_HELP: u16 = 30;
const L_HELP2: u16 = 31;
const B_CONNECT: u16 = 32;
const B_CANCEL: u16 = 33;
// an article
const VIEW: u16 = 40;
const B_DONE: u16 = 41;
const B_ARCHIVE: u16 = 42;
const B_STAR: u16 = 43;

const MN_SYNC: u16 = 1;
const MN_ADD: u16 = 2;
const MN_SERVER: u16 = 3;
const MN_ABOUT: u16 = 4;
const MN_ORIGINAL: u16 = 5;
const MN_DELETE: u16 = 6;

fn fh() -> i32 {
    Font::Std.height()
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, y: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Ctl::Button, Rect::new(x, y, w, fh() + 4), text, 0);
    w
}

fn net_words(e: NetError) -> &'static str {
    match e {
        NetError::Offline => "Wi-Fi is off or not connected.",
        NetError::Dns => "The server's name was not found.",
        NetError::Connect => "The server refused (is the port right?).",
        NetError::Timeout => "The server did not answer.",
        NetError::Tls | NetError::Cert | NetError::CertName | NetError::CertDate | NetError::CertChanged => "The secure connection failed.",
        _ => "The connection failed.",
    }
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

fn seal(aad: &str, secret: &str) -> String {
    let Ok(mut key) = crypto::app_key() else { return String::new() };
    let sealed = crypto::encrypt(&key, secret.as_bytes(), aad.as_bytes()).ok();
    crypto::wipe(&mut key);
    sealed.map(|s| format!("{}{}", MARK, hex(&s))).unwrap_or_default()
}

fn unseal(aad: &str, sealed: &str) -> Option<String> {
    let bytes = unhex(sealed.strip_prefix(MARK)?)?;
    let mut key = crypto::app_key().ok()?;
    let open = crypto::decrypt(&key, &bytes, aad.as_bytes()).ok();
    crypto::wipe(&mut key);
    String::from_utf8(open?).ok()
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Setup,
    List,
    Article,
}

#[derive(Clone, PartialEq)]
enum Want {
    /// The password grant: what the setup screen said.
    SignIn { server: String, client: String, secret: String, user: String },
    Refresh,
    Change,
    Page(Shelf, u32),
    /// An archived article's text, to read it.
    Text(u64),
}

struct ReadLater {
    lib: Library,
    screen: Screen,
    shelf: Shelf,
    /// The entries in the list shown (indices into lib.entries).
    rows: Vec<usize>,
    /// The article shown.
    open: u64,
    doc: Doc,
    part: usize,
    secret: String,
    refresh: String,
    access: String,
    /// When the access token runs out (millis).
    access_until: u32,
    asked: Vec<(i32, Want)>,
    /// A sync in progress: the entries the server gave so far.
    syncing: Option<Vec<Entry>>,
    /// The token was refused once during this sync: renewed and tried again.
    renewed: bool,
}

impl ReadLater {
    fn save(&self) {
        if pda::fs::write(FILE, self.lib.to_text()).is_err() {
            dialog::status(Some("The library could not be saved: is the card in?"), 3000);
        }
    }

    fn status(&self, text: &str) {
        if self.screen == Screen::List {
            let _ = ctl::set_text(L_STATUS, text);
            ctl::draw(L_STATUS);
        } else {
            dialog::status(Some(text), 2500);
        }
    }

    /// What the status line says when nothing is happening.
    fn quiet_status(&self) -> String {
        let n = self.lib.changes.len();
        if n > 0 {
            return format!("{} change{} to send.", n, if n == 1 { "" } else { "s" });
        }
        if self.lib.synced > 0 {
            return format!("Synced {}.", pda::time::format(pda::time::Form::Time, self.lib.synced * 60));
        }
        String::new()
    }

    // ---- requests ----

    fn ask(&mut self, method: &str, path: &str, body: &str, want: Want) -> bool {
        let server = match &want {
            Want::SignIn { server, .. } => server.clone(),
            _ => self.lib.server.clone(),
        };
        let url = format!("{}{}", server, path);
        let auth = format!("Bearer {}", self.access);
        let mut req = Request::new(method, &url).max_bytes(net::BODY_MAX);
        if !matches!(want, Want::SignIn { .. } | Want::Refresh) {
            req = req.header("Authorization", &auth);
        }
        if !body.is_empty() {
            req = req.header("Content-Type", "application/x-www-form-urlencoded").body(body.as_bytes());
        }
        match req.send() {
            Ok(id) => {
                self.asked.push((id, want));
                true
            }
            Err(pda::Error::Denied) => {
                pda::alert(AlertKind::Error, NAME, "Read Later is not allowed to use the network. Allow it from the launcher: hold its icon, then Info.", "OK");
                false
            }
            Err(_) => {
                self.status("The request could not be sent.");
                false
            }
        }
    }

    fn signed_in(&self) -> bool {
        !self.lib.server.is_empty() && !self.refresh.is_empty()
    }

    /// Starts a sync: a fresh token if needed, then the changes, then the lists.
    fn sync(&mut self) {
        if self.syncing.is_some() {
            return;
        }
        if !self.signed_in() {
            return self.show_setup();
        }
        self.syncing = Some(Vec::new());
        self.renewed = false;
        self.status("Syncing...");
        self.next_step();
    }

    fn token_fresh(&self) -> bool {
        !self.access.is_empty() && (self.access_until.wrapping_sub(pda::time::millis()) as i32) > 60_000
    }

    fn renew(&mut self) -> bool {
        let body = laterapi::refresh_body(&self.lib.client_id, &self.secret, &self.refresh);
        self.ask("POST", "/oauth/v2/token", &body, Want::Refresh)
    }

    /// The sync's next request: a token, a change, or the first page of the lists.
    fn next_step(&mut self) {
        if !self.token_fresh() {
            if !self.renew() {
                self.syncing = None;
            }
            return;
        }
        if let Some(c) = self.lib.changes.first().cloned() {
            let (m, p, b) = c.request();
            if !self.ask(m, &p, &b, Want::Change) {
                self.syncing = None;
            }
            return;
        }
        if !self.ask("GET", &Shelf::Unread.path(1), "", Want::Page(Shelf::Unread, 1)) {
            self.syncing = None;
        }
    }

    fn sync_failed(&mut self, why: &str) {
        self.syncing = None;
        self.status(why);
    }

    fn sync_done(&mut self) {
        let Some(fresh) = self.syncing.take() else { return };
        for id in self.lib.merge(fresh) {
            let _ = pda::fs::remove(&article_file(id));
        }
        // texts no entry keeps (an article added here that the server did not list, say)
        for name in pda::fs::list() {
            let id = name.strip_prefix('a').and_then(|n| n.strip_suffix(".html")).and_then(|n| n.parse::<u64>().ok());
            if let Some(id) = id {
                if !self.lib.entry(id).is_some_and(|e| e.kept) {
                    let _ = pda::fs::remove(&name);
                }
            }
        }
        self.lib.synced = pda::time::now() / 60;
        self.save();
        if self.screen == Screen::List {
            self.fill_list();
        }
        let n = self.lib.shelf_entries(Shelf::Unread).len();
        self.status(&format!("Synced: {} unread.", n));
    }

    fn take_page(&mut self, shelf: Shelf, page: u32, body: &[u8]) {
        let Some((items, pages)) = parse_page(body) else {
            return self.sync_failed("The server's answer was not understood.");
        };
        for (mut e, text) in items {
            if let Some(t) = text.filter(|t| !t.is_empty()) {
                if pda::fs::write(&article_file(e.id), t.as_bytes()).is_ok() {
                    e.kept = true;
                }
            }
            if let Some(v) = self.syncing.as_mut() {
                v.push(e);
            }
        }
        let limit = match shelf {
            Shelf::Unread => laterapi::UNREAD_PAGES,
            Shelf::Starred => 2,
            Shelf::Archive => 1,
        };
        let next = if page < pages.min(limit) {
            Some((shelf, page + 1))
        } else {
            match shelf {
                Shelf::Unread => Some((Shelf::Starred, 1)),
                Shelf::Starred => Some((Shelf::Archive, 1)),
                Shelf::Archive => None,
            }
        };
        match next {
            Some((s, p)) => {
                if !self.ask("GET", &s.path(p), "", Want::Page(s, p)) {
                    self.syncing = None;
                }
            }
            None => self.sync_done(),
        }
    }

    fn net_done(&mut self, id: i32) {
        let Some(at) = self.asked.iter().position(|a| a.0 == id) else { return net::close(id) };
        let (_, want) = self.asked.remove(at);
        let a = net::answer(id);
        net::close(id);
        let a = match a {
            Ok(a) => a,
            Err(_) => return self.sync_failed("There was no memory for the answer."),
        };
        if let Some(e) = a.error {
            let n = self.lib.changes.len();
            if e == NetError::Offline && n > 0 {
                let t = format!("No network: {} change{} kept to send.", n, if n == 1 { "" } else { "s" });
                return self.sync_failed(&t);
            }
            return self.sync_failed(net_words(e));
        }
        let ok = (200..300).contains(&a.status);
        if !ok {
            return self.refused(want, a.status, &a.body);
        }
        match want {
            Want::SignIn { server, client, secret, user } => {
                let Some((access, refresh, secs)) = parse_token(&a.body) else {
                    return self.status("The server's answer was not understood.");
                };
                if server != self.lib.server || user != self.lib.user {
                    // another library: what was kept belongs to the old one
                    for e in &self.lib.entries {
                        let _ = pda::fs::remove(&article_file(e.id));
                    }
                    self.lib.entries.clear();
                    self.lib.changes.retain(|c| matches!(c, Change::Add(_)));
                    self.lib.synced = 0;
                }
                self.lib.server = server;
                self.lib.client_id = client;
                self.lib.user = user;
                self.set_tokens(&secret, access, refresh, secs);
                self.show_list();
                self.sync();
            }
            Want::Refresh => {
                let Some((access, refresh, secs)) = parse_token(&a.body) else {
                    return self.sync_failed("The server's answer was not understood.");
                };
                let secret = self.secret.clone();
                self.set_tokens(&secret, access, refresh, secs);
                if self.syncing.is_some() {
                    self.next_step();
                }
            }
            Want::Change => self.change_sent(Some(&a.body)),
            Want::Page(shelf, page) => self.take_page(shelf, page, &a.body),
            Want::Text(id) => {
                let j = mastoapi::json::J::new(&a.body);
                let t = j.get("content").text();
                if !t.is_empty() && pda::fs::write(&article_file(id), t.as_bytes()).is_ok() {
                    if let Some(e) = self.lib.entry_mut(id) {
                        e.kept = true;
                    }
                    self.save();
                }
                if self.screen == Screen::Article && self.open == id {
                    self.show_article(id);
                }
            }
        }
    }

    /// The first queued change is done (or can't be, the article being gone): the next step.
    fn change_sent(&mut self, body: Option<&[u8]>) {
        if self.lib.changes.is_empty() {
            return self.next_step();
        }
        let c = self.lib.changes.remove(0);
        if let (Change::Add(_), Some(b)) = (&c, body) {
            // the server read the page: its text comes with the answer
            if let Some((e, Some(t))) = laterapi::parse_entry(&mastoapi::json::J::new(b)) {
                let _ = pda::fs::write(&article_file(e.id), t.as_bytes());
            }
        }
        self.save();
        if self.syncing.is_some() {
            self.next_step();
        }
    }

    fn refused(&mut self, want: Want, status: u16, body: &[u8]) {
        let words = refusal(body);
        match want {
            Want::SignIn { .. } => {
                let why = match status {
                    400 | 401 if !words.is_empty() => format!("The server says: {}", words),
                    400 | 401 => "The server did not take the name, password or client.".to_string(),
                    404 => "No wallabag server answers there.".to_string(),
                    s => format!("The server refused ({}).", s),
                };
                self.status(&why);
            }
            Want::Refresh => {
                self.syncing = None;
                self.access.clear();
                self.refresh.clear();
                self.lib.refresh.clear();
                self.save();
                pda::alert(AlertKind::Warning, NAME, "The server no longer keeps Read Later signed in. Sign in again to sync; what is on the card stays.", "OK");
                self.show_setup();
            }
            _ if status == 401 && !self.renewed && self.syncing.is_some() => {
                // the token ran out early: renew it and go on
                self.renewed = true;
                self.access.clear();
                self.next_step();
            }
            Want::Change if status == 404 => self.change_sent(None), // gone already
            Want::Text(_) => self.status("The article's text could not be had."),
            _ => {
                let why = if words.is_empty() { format!("The server refused ({}).", status) } else { format!("The server says: {}", words) };
                self.sync_failed(&why);
            }
        }
    }

    fn set_tokens(&mut self, secret: &str, access: String, refresh: String, secs: u32) {
        self.secret = secret.to_string();
        self.access = access;
        self.access_until = pda::time::millis().wrapping_add(secs.saturating_mul(1000));
        if !refresh.is_empty() {
            self.refresh = refresh;
        }
        let aad = self.lib.aad();
        self.lib.secret = seal(&aad, &self.secret);
        self.lib.refresh = seal(&aad, &self.refresh);
        if self.lib.refresh.is_empty() {
            self.status("The sign-in could not be sealed: it lasts until Read Later closes.");
        }
        self.save();
    }

    /// The menus for the screen shown: an article's own items only on an article.
    fn menus(&self) {
        pda::menu::clear();
        let mut items: Vec<(&str, u16, &str, Option<char>)> = alloc::vec![("Articles", MN_SYNC, "Sync", Some('S')), ("Articles", MN_ADD, "Add Link...", Some('A'))];
        if self.screen == Screen::Article {
            items.push(("Articles", MN_ORIGINAL, "Open Original", Some('O')));
            items.push(("Articles", MN_DELETE, "Delete Article...", None));
        }
        items.push(("Options", MN_SERVER, "Server...", None));
        items.push(("Options", MN_ABOUT, "About Read Later", None));
        for (m, id, label, key) in items {
            let _ = pda::menu::add(m, id, label, key);
        }
    }

    // ---- setting up ----

    fn show_setup(&mut self) {
        self.screen = Screen::Setup;
        self.menus();
        ctl::clear();
        pda::title(NAME);
        let s = pda::screen();
        let lw = pda::text_width(Font::Std, "Password:") + 8;
        let fw = s.width - lw - 8;
        let mut y = 22;
        let names = ["Server:", "Client ID:", "Secret:", "User:", "Password:"];
        let values = [self.lib.server.clone(), self.lib.client_id.clone(), self.secret.clone(), self.lib.user.clone(), String::new()];
        let hints = ["wallabag.example.org", "from API clients", "", "", ""];
        for i in 0..5 {
            let _ = ctl::add(L_FIELD + i as u16, Ctl::Label, Rect::new(4, y, lw, fh()), names[i], 0);
            let f = if i == 2 || i == 4 { flags::PASSWORD } else { 0 };
            let _ = ctl::field(F_FIELD + i as u16, Rect::new(4 + lw, y, fw, fh()), 200, &values[i], f);
            if !hints[i].is_empty() {
                let _ = ctl::set_hint(F_FIELD + i as u16, hints[i]);
            }
            y += fh() + 8;
        }
        y += 2;
        let help = ["The client: in wallabag, API clients management, Create.", "The password is used once and never kept."];
        for (i, t) in help.iter().enumerate() {
            let id = if i == 0 { L_HELP } else { L_HELP2 };
            let _ = ctl::add(id, Ctl::Label, Rect::new(4, y, s.width - 8, 2 * fh()), t, 0);
            let _ = ctl::set_style(id, style::LABEL_WRAP);
            y += 2 * fh() + 4;
        }
        let by = bottom() + 2;
        let x = 4 + button(B_CONNECT, 4, by, "Connect") + 4;
        if self.signed_in() || !self.lib.entries.is_empty() {
            button(B_CANCEL, x, by, "Cancel");
        }
        pda::form_draw();
        let _ = ctl::focus(F_FIELD);
    }

    fn connect(&mut self) {
        let field = |i: u16| ctl::field_text(F_FIELD + i).trim().to_string();
        let Some(server) = tidy_address(&field(0)) else {
            return dialog::status(Some("Write the server's address."), 2500);
        };
        let (client, secret, user, password) = (field(1), field(2), field(3), ctl::field_text(F_FIELD + 4));
        if client.is_empty() || secret.is_empty() {
            return dialog::status(Some("Write the API client's ID and secret."), 2500);
        }
        if user.is_empty() || password.is_empty() {
            return dialog::status(Some("Write your user name and password."), 2500);
        }
        let body = laterapi::password_body(&client, &secret, &user, &password);
        if self.ask("POST", "/oauth/v2/token", &body, Want::SignIn { server, client, secret, user }) {
            dialog::status(Some("Signing in..."), 0);
        }
    }

    // ---- the list ----

    fn show_list(&mut self) {
        self.screen = Screen::List;
        self.menus();
        ctl::clear();
        pda::title(NAME);
        let s = pda::screen();
        let fh2 = fh() + 2;
        let sw = pda::text_width(Font::Std, "Sync") + 14;
        let _ = ctl::add(P_SHELF, Ctl::Popup, Rect::new(2, 19, s.width - sw - 10, fh2), "", 0);
        let _ = ctl::add(B_SYNC, Ctl::Button, Rect::new(s.width - sw - 2, 18, sw, fh2 + 2), "Sync", 0);
        let top = 20 + fh2 + 4;
        let _ = ctl::add(LIST, Ctl::List, Rect::new(0, top, s.width, bottom() - top), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let _ = ctl::set_row_menu(LIST, &["Open", "Archive", "Star", "Delete..."]);
        let _ = ctl::add(L_STATUS, Ctl::Label, Rect::new(4, bottom() + 3, s.width - 8, fh()), "", 0);
        let _ = ctl::set_font(L_STATUS, Font::Small);
        self.fill_list();
        pda::form_draw();
    }

    fn fill_list(&mut self) {
        let names: Vec<String> = Shelf::ALL
            .iter()
            .map(|&sh| {
                let n = self.lib.shelf_entries(sh).len();
                if n > 0 { format!("{} ({})", sh.name(), n) } else { sh.name().to_string() }
            })
            .collect();
        let at = Shelf::ALL.iter().position(|&x| x == self.shelf).unwrap_or(0);
        let _ = ctl::set_items(P_SHELF, &names);
        let _ = ctl::set_value(P_SHELF, at as i32);
        let _ = ctl::set_text(P_SHELF, &names[at]);
        self.rows = self.lib.shelf_entries(self.shelf);
        let mut items: Vec<String> = self.rows.iter().map(|&i| row(&self.lib.entries[i])).collect();
        if items.is_empty() {
            items.push(
                match self.shelf {
                    Shelf::Unread if self.lib.synced == 0 => "Nothing here yet: tap Sync.",
                    Shelf::Unread => "All read.",
                    Shelf::Starred => "No starred articles.",
                    Shelf::Archive => "Nothing archived.",
                }
                .to_string(),
            );
        }
        let _ = ctl::set_items(LIST, &items);
        let _ = ctl::set_text(L_STATUS, &self.quiet_status());
        ctl::draw(P_SHELF);
        ctl::draw(LIST);
        ctl::draw(L_STATUS);
    }

    fn row_entry(&self, row: i32) -> Option<u64> {
        let i = *self.rows.get(usize::try_from(row).ok()?)?;
        Some(self.lib.entries[i].id)
    }

    /// A change from the list or an article: applied and saved, sent at the next sync.
    fn change(&mut self, c: Change, said: &str) {
        self.lib.change(c);
        self.save();
        self.status(said);
    }

    fn delete(&mut self, id: u64) -> bool {
        let Some(e) = self.lib.entry(id) else { return false };
        let q = format!("Delete \"{}\" from wallabag? It can't be had back.", e.title);
        if pda::alert(AlertKind::Confirm, "Delete Article", &q, "Delete|Cancel") != Some(0) {
            return false;
        }
        let _ = pda::fs::remove(&article_file(id));
        self.change(Change::Delete(id), "Deleted: the server is told at the next sync.");
        true
    }

    fn add_link(&mut self, given: Option<String>) {
        let url = match given {
            Some(u) => u,
            None => match dialog::prompt("Add Link", "Web address:", "https://", dialog::Input::Text, 400) {
                Some(u) => u,
                None => return,
            },
        };
        let url = url.trim().to_string();
        if !(url.starts_with("https://") || url.starts_with("http://")) || url.len() < 10 {
            return dialog::status(Some("Give a web address, such as https://example.org/page."), 3000);
        }
        self.lib.change(Change::Add(url));
        self.save();
        if self.screen == Screen::List {
            self.fill_list();
        }
        if self.signed_in() {
            self.status("Link saved: sending it...");
            self.sync();
        } else {
            self.status("Link saved: sent at the next sync.");
        }
    }

    // ---- an article ----

    fn article_doc(&self, e: &Entry) -> Doc {
        let text = if e.kept { pda::fs::read_to_string(&article_file(e.id)).ok() } else { None };
        let mut d = match &text {
            Some(t) => html::to_doc(&e.url, t),
            None => Doc::default(),
        };
        let title = if e.title.is_empty() { "(no title)" } else { e.title.as_str() };
        d.blocks.splice(0..0, [format!("# {}", escape(title)), format!("{{s|{}}}", escape(&byline(e)))]);
        d.title = e.title.clone();
        if text.is_none() {
            d.blocks.push(escape("Its text is not on the card: it comes when the network is there (or open the page itself from the menu)."));
        }
        d
    }

    fn show_article(&mut self, id: u64) {
        let Some(e) = self.lib.entry(id).cloned() else { return };
        self.screen = Screen::Article;
        self.open = id;
        self.menus();
        ctl::clear();
        pda::title(if e.domain.is_empty() { NAME } else { &e.domain });
        let s = pda::screen();
        let _ = ctl::add(VIEW, Ctl::TextView, Rect::new(0, 18, s.width, bottom() - 20), "", 0);
        let y = bottom() + 2;
        let mut x = 4;
        x += button(B_DONE, x, y, "Done") + 4;
        x += button(B_ARCHIVE, x, y, if e.archived { "Unread" } else { "Archive" }) + 4;
        button(B_STAR, x, y, if e.starred { "Unstar" } else { "Star" });
        self.doc = self.article_doc(&e);
        self.part = 0;
        let _ = ctl::set_long_text(VIEW, &self.doc.part_text(0));
        if e.place > 0 {
            let _ = ctl::set_value(VIEW, e.place);
        }
        pda::form_draw();
        if !e.kept && self.signed_in() && !self.asked.iter().any(|a| a.1 == Want::Text(id)) {
            if self.token_fresh() {
                self.ask("GET", &laterapi::entry_path(id), "", Want::Text(id));
            } else if self.syncing.is_none() {
                self.sync(); // a fresh token; the text comes with the archive's next look
            }
        }
    }

    /// Leaves the article: its place is kept.
    fn close_article(&mut self) {
        if self.part == 0 {
            let place = ctl::value(VIEW).unwrap_or(0);
            if let Some(e) = self.lib.entry_mut(self.open) {
                if e.place != place {
                    e.place = place;
                    self.save();
                }
            }
        }
        self.show_list();
    }

    fn link(&mut self, n: i32) {
        let Some(t) = ctl::link(VIEW, n) else { return };
        if let Some(p) = t.strip_prefix("p:").and_then(|p| p.parse().ok()) {
            self.part = p;
            let _ = ctl::set_long_text(VIEW, &self.doc.part_text(p));
            ctl::draw(VIEW);
        } else if let Some(u) = t.strip_prefix("l:").and_then(|i| i.parse::<usize>().ok()).and_then(|i| self.doc.links.get(i)).cloned() {
            self.open_page(&u);
        }
    }

    fn open_page(&mut self, u: &str) {
        match pda::handoff::open(u) {
            Ok(_) => {}
            Err(_) => dialog::status(Some("No app here opens web pages."), 2500),
        }
    }

    // ---- events ----

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::Setup, B_CONNECT) => self.connect(),
            (Screen::Setup, B_CANCEL) => self.show_list(),
            (Screen::List, B_SYNC) => self.sync(),
            (Screen::List, P_SHELF) => {
                if let Some(&s) = usize::try_from(value).ok().and_then(|v| Shelf::ALL.get(v)) {
                    self.shelf = s;
                    self.lib.shelf = s.name().to_string();
                    self.save();
                    self.fill_list();
                }
            }
            (Screen::List, LIST) => {
                if let Some(e) = self.row_entry(value) {
                    self.show_article(e);
                }
            }
            (Screen::Article, B_DONE) => self.close_article(),
            (Screen::Article, B_ARCHIVE) => {
                let on = !self.lib.entry(self.open).is_some_and(|e| e.archived);
                let id = self.open;
                self.close_article();
                self.change(Change::Archive(id, on), if on { "Archived." } else { "Back in Unread." });
                self.fill_list();
            }
            (Screen::Article, B_STAR) => {
                let on = !self.lib.entry(self.open).is_some_and(|e| e.starred);
                self.change(Change::Star(self.open, on), if on { "Starred." } else { "No longer starred." });
                let _ = ctl::set_text(B_STAR, if on { "Unstar" } else { "Star" });
                ctl::draw(B_STAR);
            }
            (Screen::Article, VIEW) => self.link(value),
            _ => {}
        }
    }

    fn row_menu(&mut self, row: i32, item: i32) {
        let Some(id) = self.row_entry(row) else { return };
        let Some(e) = self.lib.entry(id).cloned() else { return };
        match item {
            0 => self.show_article(id),
            1 => {
                self.change(Change::Archive(id, !e.archived), if e.archived { "Back in Unread." } else { "Archived." });
                self.fill_list();
            }
            2 => {
                self.change(Change::Star(id, !e.starred), if e.starred { "No longer starred." } else { "Starred." });
                self.fill_list();
            }
            _ => {
                if self.delete(id) {
                    self.fill_list();
                }
            }
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            MN_SYNC => {
                if self.screen == Screen::Article {
                    self.close_article();
                }
                self.sync();
            }
            MN_ADD => self.add_link(None),
            MN_SERVER => self.show_setup(),
            MN_ORIGINAL if self.screen == Screen::Article => {
                if let Some(u) = self.lib.entry(self.open).map(|e| e.url.clone()) {
                    self.open_page(&u);
                }
            }
            MN_DELETE if self.screen == Screen::Article => {
                let id = self.open;
                if self.delete(id) {
                    self.show_list();
                }
            }
            MN_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Read Later",
                    "Read Later 1.0\nFor wallabag servers: articles kept on the card to read without a network. Sync sends what you changed and brings what is new. Other apps send links with Send To. Not made or endorsed by wallabag's authors.",
                    "OK",
                );
            }
            _ => {}
        }
    }
}

impl App for ReadLater {
    fn start() -> Self {
        let lib = Library::parse(&pda::fs::read_to_string(FILE).unwrap_or_default());
        let aad = lib.aad();
        let secret = unseal(&aad, &lib.secret).unwrap_or_default();
        let refresh = unseal(&aad, &lib.refresh).unwrap_or_default();
        let shelf = Shelf::ALL.iter().copied().find(|s| s.name() == lib.shelf).unwrap_or(Shelf::Unread);
        let mut r = ReadLater {
            lib,
            screen: Screen::List,
            shelf,
            rows: Vec::new(),
            open: 0,
            doc: Doc::default(),
            part: 0,
            secret,
            refresh,
            access: String::new(),
            access_until: 0,
            asked: Vec::new(),
            syncing: None,
            renewed: false,
        };
        let shared = matches!(schedule::launch_reason(), Launch::Share | Launch::Open).then(pda::handoff::launch_text).flatten();
        if r.lib.server.is_empty() || (r.refresh.is_empty() && r.lib.entries.is_empty()) {
            if !r.lib.refresh.is_empty() {
                dialog::status(Some("The saved sign-in can't be opened here: sign in again."), 3000);
            }
            if let Some(u) = shared {
                r.add_link(Some(u));
            }
            r.show_setup();
        } else {
            r.show_list();
            match shared {
                Some(u) => r.add_link(Some(u)),
                None if r.signed_in() => r.sync(),
                None => {}
            }
        }
        r
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::RowMenu { id: LIST, row, item, .. } if self.screen == Screen::List => self.row_menu(row, item),
            Event::Menu(id) => self.menu(id),
            Event::Net { id, news: News::Done(_) } => self.net_done(id),
            _ => {}
        }
    }
}

pda::app!(ReadLater);
