//! DAV Sync: Date Book, To Do and Address kept in step with a CalDAV / CardDAV server
//! (Nextcloud, Radicale, Fastmail, iCloud with an app password...), through the built-in
//! apps' records (pda.h revision 31) and the network (revision 29).
//!
//! Set Up asks for the server's address, a user name and a password, then finds the
//! account's calendars, task lists and address books (RFC 6764's well-known addresses,
//! the current principal, its homes); when there are several, the user picks one of each.
//! Sync Now syncs each chosen collection in turn: its resources and ETags (PROPFIND),
//! the new and changed ones read (GET), then what `dav::plan` decides: records sent
//! (PUT with If-Match or If-None-Match), received, deleted on either side, and both kept
//! when both sides changed. To-dos travel as VTODOs (`dav::ical`).
//!
//! The app's files:
//! - `account.txt`: lines: the server (`https://host[:port]`), the user name, the password,
//!   then for Calendar, To Do and Contacts: `on|off\t<collection path>\t<its name>`
//! - `s0.txt`, `s1.txt`, `s2.txt`: the last sync's state of each (`dav::plan`'s format)
//! - `last.txt`: the last sync's time and report
#![no_std]

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use dav::plan::{self, Action, Dev, Known, Srv};
use dav::{b64, ical, ms};
use pda::ctl::{self, Kind, Rect};
use pda::dialog;
use pda::fs;
use pda::net::{self, NetError, News, Request};
use pda::records::{self, Kind as RecKind};
use pda::{AlertKind, App, Event, Font};

const ACCOUNT: u16 = 1;
const CHECK0: u16 = 2; // 2, 3, 4
const REPORT: u16 = 5;
const B_SYNC: u16 = 6;
const B_SETUP: u16 = 7;
const STATUS: u16 = 8;

const M_SYNC: u16 = 1;
const M_SETUP: u16 = 2;
const M_CHOOSE: u16 = 3;
const M_FORGET: u16 = 4;
const M_ABOUT: u16 = 5;

const BODY_MAX: u32 = 1024 * 1024;

struct Coll {
    label: &'static str,
    kind: RecKind,
    comp: &'static str,
    ext: &'static str,
    mime: &'static str,
}

const COLLS: [Coll; 3] = [
    Coll { label: "Calendar", kind: RecKind::Event, comp: "VEVENT", ext: ".ics", mime: "text/calendar; charset=utf-8" },
    Coll { label: "To Do", kind: RecKind::Todo, comp: "VTODO", ext: ".ics", mime: "text/calendar; charset=utf-8" },
    Coll { label: "Contacts", kind: RecKind::Contact, comp: "VCARD", ext: ".vcf", mime: "text/vcard; charset=utf-8" },
];

#[derive(Clone, Default)]
struct Account {
    server: String,
    user: String,
    password: String,
    on: [bool; 3],
    path: [String; 3],
    name: [String; 3],
}

impl Account {
    fn load() -> Option<Account> {
        let text = fs::read_to_string("account.txt").ok()?;
        let mut l = text.lines();
        let mut a = Account { server: l.next()?.to_string(), user: l.next()?.to_string(), password: l.next()?.to_string(), ..Account::default() };
        for i in 0..3 {
            let mut f = l.next().unwrap_or("").splitn(3, '\t');
            a.on[i] = f.next() == Some("on");
            a.path[i] = f.next().unwrap_or("").to_string();
            a.name[i] = f.next().unwrap_or("").to_string();
        }
        Some(a)
    }

    fn save(&self) {
        let mut s = format!("{}\n{}\n{}\n", self.server, self.user, self.password);
        for i in 0..3 {
            s.push_str(&format!("{}\t{}\t{}\n", if self.on[i] { "on" } else { "off" }, self.path[i], self.name[i]));
        }
        let _ = fs::write("account.txt", s);
    }

    fn auth(&self) -> String {
        format!("Basic {}", b64::encode(format!("{}:{}", self.user, self.password).as_bytes()))
    }

    fn host(&self) -> &str {
        self.server.split("://").nth(1).unwrap_or(&self.server)
    }
}

/// The server and the path of an address the user typed ("dav.example.org",
/// "https://example.org/remote.php/dav").
fn typed_server(t: &str) -> Option<(String, String)> {
    let t = t.trim();
    let (scheme, rest) = match t.split_once("://") {
        Some((s, r)) => (s.to_ascii_lowercase(), r),
        None => ("https".to_string(), t),
    };
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let (host, path) = match rest.find('/') {
        Some(p) => (&rest[..p], &rest[p..]),
        None => (rest, "/"),
    };
    if host.is_empty() || host.contains(' ') {
        return None;
    }
    Some((format!("{}://{}", scheme, host.to_ascii_lowercase()), path.to_string()))
}

/// What the request on its way is for.
enum Wait {
    /// Discovery: the principal, asked at `paths[k]` (the typed path, then the
    /// well-known addresses).
    Principal(usize),
    Homes,
    CalHome,
    CardHome,
    /// Sync: the collection's members, a resource read, a record sent (action index), a
    /// resource deleted, the members again at the end.
    List,
    Fetch(String),
    Put(usize),
    Delete,
    Final,
}

/// One collection's sync on its way.
#[derive(Default)]
struct Pass {
    c: usize,
    known: Vec<Known>,
    srv: Vec<Srv>,
    texts: BTreeMap<String, String>,
    to_fetch: Vec<String>,
    actions: Vec<Action>,
    next: usize,
    /// Records and resources that belong together after this sync, and states kept as
    /// they were (locked records).
    pairs: Vec<(String, String)>,
    held: Vec<Known>,
    got: u32,
    sent: u32,
    del_here: u32,
    del_there: u32,
    both: u32,
    failed: u32,
}

struct Sync {
    acct: Option<Account>,
    loading: Option<(i32, Wait)>,
    /// Discovery's findings.
    paths: Vec<String>,
    principal: String,
    cal_home: String,
    card_home: String,
    cals: Vec<ms::Resource>,
    books: Vec<ms::Resource>,
    /// The sync: collections still to do, the one on its way, the report so far.
    queue: Vec<usize>,
    pass: Pass,
    report: Vec<String>,
}

fn net_words(e: NetError) -> &'static str {
    match e {
        NetError::Offline => "Wi-Fi is off or not connected. Turn it on in Settings, Wi-Fi.",
        NetError::Dns => "There is no server with that name.",
        NetError::Connect => "The server refused the connection or could not be reached.",
        NetError::Timeout => "The server did not answer in time.",
        NetError::Tls | NetError::Cert | NetError::CertName | NetError::CertDate | NetError::CertChanged => {
            "A secure connection to the server could not be made."
        }
        NetError::TooBig => "The server's answer is over 1 MB, too big.",
        NetError::NoMemory => "There is not enough memory.",
        _ => "The server's answer could not be read.",
    }
}

fn button(id: u16, x: i32, y: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 16;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, y, w, Font::Std.height() + 4), text, 0);
    w
}

fn now_basic() -> String {
    let d = pda::time::datetime(pda::time::now());
    format!("{:04}{:02}{:02}T{:02}{:02}{:02}Z", d.year, d.month, d.day, d.hour, d.min, d.sec)
}

fn when(t: i64) -> String {
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let d = pda::time::datetime(t);
    format!("{} {}, {:02}:{:02}", M[(d.month.clamp(1, 12) - 1) as usize], d.day, d.hour, d.min)
}

fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{} {}", n, if n == 1 { one } else { many })
}

impl Sync {
    // ---- The screen ------------------------------------------------------------------

    fn bottom(&self) -> i32 {
        pda::screen().height - 18
    }

    fn show(&mut self) {
        let s = pda::screen();
        ctl::clear();
        pda::title("DAV Sync");
        let h = Font::Std.height() + 2;
        let line = match &self.acct {
            Some(a) => format!("{} at {}", a.user, a.host()),
            None => "No account yet: tap Set Up.".to_string(),
        };
        let _ = ctl::add(ACCOUNT, Kind::Label, Rect::new(4, 20, s.width - 8, h), &line, 0);
        let _ = ctl::set_font(ACCOUNT, Font::Bold);
        let mut y = 20 + h + 2;
        if let Some(a) = &self.acct {
            for (i, c) in COLLS.iter().enumerate() {
                let (text, on) = if a.path[i].is_empty() {
                    (format!("{}: none on the server", c.label), false)
                } else {
                    (format!("{}: {}", c.label, a.name[i]), a.on[i])
                };
                // a kind the server lacks: a plain line, nothing to tick
                let kind = if a.path[i].is_empty() { Kind::Label } else { Kind::Check };
                let x = if a.path[i].is_empty() { 18 } else { 4 };
                let _ = ctl::add(CHECK0 + i as u16, kind, Rect::new(x, y, s.width - x - 4, h), &text, 0);
                if on {
                    let _ = ctl::set_value(CHECK0 + i as u16, 1);
                }
                y += h + 1;
            }
        }
        y += 3;
        let _ = ctl::add(REPORT, Kind::TextView, Rect::new(0, y, s.width, self.bottom() - y - 3), "", 0);
        let text = fs::read_to_string("last.txt").unwrap_or_else(|_| {
            if self.acct.is_some() {
                "Not synced yet: tap Sync Now.".to_string()
            } else {
                "DAV Sync keeps Date Book, To Do and Address in step with a calendar and contacts server (CalDAV and CardDAV), such as Nextcloud, Radicale or Fastmail.".to_string()
            }
        });
        let _ = ctl::set_long_text(REPORT, &text);
        let b = self.bottom();
        let w1 = button(B_SYNC, 4, b, "Sync Now");
        let w2 = button(B_SETUP, 8 + w1, b, "Set Up...");
        let x = 12 + w1 + w2;
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, b + 2, s.width - x - 2, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
        pda::form_draw();
    }

    fn status(&self, text: &str) {
        let _ = ctl::set_text(STATUS, text);
        ctl::draw(STATUS);
    }

    /// Stops what is on its way and tells the user why.
    fn fail(&mut self, title: &str, why: &str) {
        if let Some((id, _)) = self.loading.take() {
            net::close(id);
        }
        self.queue.clear();
        self.status("");
        pda::alert(AlertKind::Error, title, why, "OK");
    }

    // ---- Requests --------------------------------------------------------------------

    fn send(&mut self, method: &str, path: &str, depth: Option<&str>, headers: &[(&str, &str)], body: &[u8], wait: Wait) -> bool {
        let Some(a) = &self.acct else { return false };
        let url = format!("{}{}", a.server, path);
        let auth = a.auth();
        let mut r = Request::new(method, &url).header("Authorization", &auth).max_bytes(BODY_MAX).no_cookies();
        if let Some(d) = depth {
            r = r.header("Depth", d).header("Content-Type", "application/xml; charset=utf-8");
        }
        for (k, v) in headers {
            r = r.header(k, v);
        }
        if !body.is_empty() {
            r = r.body(body);
        }
        match r.send() {
            Ok(id) => {
                self.loading = Some((id, wait));
                true
            }
            Err(pda::Error::Denied) => {
                self.fail("DAV Sync", "DAV Sync is not allowed to use the network. Allow it from the launcher: hold its icon, then Info.");
                false
            }
            Err(_) => {
                self.fail("DAV Sync", "The server could not be asked.");
                false
            }
        }
    }

    fn propfind(&mut self, path: &str, depth: &str, body: &str, wait: Wait) -> bool {
        let body = body.as_bytes().to_vec();
        self.send("PROPFIND", path, Some(depth), &[], &body, wait)
    }

    // ---- Setting up ------------------------------------------------------------------

    fn setup(&mut self) {
        if self.loading.is_some() {
            return dialog::status(Some("Busy: wait a moment."), 0);
        }
        let old = self.acct.clone().unwrap_or_default();
        let shown = old.server.strip_prefix("https://").unwrap_or(&old.server).to_string();
        let Some(t) = dialog::prompt("Set Up", "Server:", &shown, dialog::Input::Text, 200) else { return };
        let Some((server, path)) = typed_server(&t) else {
            return dialog::status(Some("Type the server's address, such as dav.example.org"), 0);
        };
        let Some(user) = dialog::prompt("Set Up", "User name:", &old.user, dialog::Input::Text, 100) else { return };
        let Some(password) = dialog::prompt("Set Up", "Password:", "", dialog::Input::Password, 100) else { return };
        let user = user.trim().to_string();
        let changed = server != old.server || user != old.user;
        self.acct = Some(Account { server, user, password, ..old });
        if changed {
            // another account: the last sync's state means nothing there
            for i in 0..3 {
                let _ = fs::remove(&format!("s{}.txt", i));
            }
            let _ = fs::remove("last.txt");
        }
        self.paths.clear();
        if path != "/" {
            self.paths.push(path);
        }
        self.paths.push("/.well-known/caldav".to_string());
        self.paths.push("/.well-known/carddav".to_string());
        self.paths.push("/".to_string());
        self.principal.clear();
        self.cal_home.clear();
        self.card_home.clear();
        self.cals.clear();
        self.books.clear();
        self.status("Looking...");
        let p = self.paths[0].clone();
        self.propfind(&p, "0", ms::PROPFIND_PRINCIPAL, Wait::Principal(0));
    }

    fn found_principal(&mut self, k: usize, res: Option<Vec<ms::Resource>>) {
        let r = res.unwrap_or_default();
        let principal = r.iter().find_map(|x| x.href_prop("current-user-principal"));
        for x in &r {
            if let Some(h) = x.href_prop("calendar-home-set") {
                self.cal_home = h;
            }
            if let Some(h) = x.href_prop("addressbook-home-set") {
                self.card_home = h;
            }
        }
        match principal {
            Some(p) => {
                self.principal = p.clone();
                if self.cal_home.is_empty() && self.card_home.is_empty() {
                    self.propfind(&p, "0", ms::PROPFIND_PRINCIPAL, Wait::Homes);
                } else {
                    self.next_home();
                }
            }
            None if k + 1 < self.paths.len() => {
                let p = self.paths[k + 1].clone();
                self.propfind(&p, "0", ms::PROPFIND_PRINCIPAL, Wait::Principal(k + 1));
            }
            None => self.fail("Set Up", "No calendars or address books were found there. Check the address: some servers need their whole DAV address, such as example.org/remote.php/dav"),
        }
    }

    fn found_homes(&mut self, res: Option<Vec<ms::Resource>>) {
        for x in res.unwrap_or_default() {
            if let Some(h) = x.href_prop("calendar-home-set") {
                self.cal_home = h;
            }
            if let Some(h) = x.href_prop("addressbook-home-set") {
                self.card_home = h;
            }
        }
        self.next_home();
    }

    /// Asks the next home for its collections, or finishes.
    fn next_home(&mut self) {
        if !self.cal_home.is_empty() {
            let h = core::mem::take(&mut self.cal_home);
            self.propfind(&h, "1", ms::PROPFIND_COLLECTIONS, Wait::CalHome);
        } else if !self.card_home.is_empty() {
            let h = core::mem::take(&mut self.card_home);
            self.propfind(&h, "1", ms::PROPFIND_COLLECTIONS, Wait::CardHome);
        } else {
            self.set_up_done();
        }
    }

    /// Picks one collection of each kind (asking when there are several).
    fn set_up_done(&mut self) {
        self.status("");
        let cals = core::mem::take(&mut self.cals);
        let books = core::mem::take(&mut self.books);
        if cals.is_empty() && books.is_empty() {
            return self.fail("Set Up", "The account has no calendars or address books.");
        }
        let Some(mut a) = self.acct.clone() else { return };
        for (i, c) in COLLS.iter().enumerate() {
            let fits: Vec<&ms::Resource> = if i == 2 {
                books.iter().collect()
            } else {
                cals.iter().filter(|r| {
                    let comps = r.components();
                    comps.is_empty() || comps.iter().any(|x| x == c.comp)
                }).collect()
            };
            let keep = fits.iter().position(|r| r.href == a.path[i]);
            let pick = match fits.len() {
                0 => None,
                1 => Some(0),
                _ => {
                    let names: Vec<String> = fits.iter().map(|r| if r.name().is_empty() { r.href.clone() } else { r.name() }).collect();
                    dialog::choose(&format!("Sync {} with", c.label), &names, keep.or(Some(0))).or(keep).or(Some(0))
                }
            };
            match pick {
                Some(k) => {
                    if a.path[i] != fits[k].href {
                        let _ = fs::remove(&format!("s{}.txt", i));
                        a.on[i] = true;
                    }
                    a.path[i] = fits[k].href.clone();
                    a.name[i] = if fits[k].name().is_empty() { c.label.to_string() } else { fits[k].name() };
                }
                None => {
                    a.path[i].clear();
                    a.name[i].clear();
                    a.on[i] = false;
                }
            }
        }
        a.save();
        self.acct = Some(a);
        self.show();
        dialog::status(Some("Account set up: tap Sync Now."), 2000);
    }

    // ---- Syncing ---------------------------------------------------------------------

    fn sync(&mut self) {
        if self.loading.is_some() {
            return dialog::status(Some("Busy: wait a moment."), 0);
        }
        let Some(a) = &self.acct else {
            return dialog::status(Some("Set up an account first."), 0);
        };
        self.queue = (0..3).rev().filter(|i| a.on[*i] && !a.path[*i].is_empty()).collect();
        if self.queue.is_empty() {
            return dialog::status(Some("Nothing chosen to sync."), 0);
        }
        // the device's permission first (asked once), so it is not asked mid-sync
        match records::list(RecKind::Todo) {
            Err(pda::Error::Denied) => {
                self.queue.clear();
                pda::alert(AlertKind::Error, "DAV Sync", "DAV Sync is not allowed to read your calendar, contacts and to-dos. Allow it from the launcher: hold its icon, then Info.", "OK");
                return;
            }
            Err(pda::Error::Invalid) => {
                self.queue.clear();
                pda::alert(AlertKind::Error, "DAV Sync", "This system is too old for DAV Sync.", "OK");
                return;
            }
            _ => {}
        }
        self.report.clear();
        self.next_pass();
    }

    fn next_pass(&mut self) {
        let Some(c) = self.queue.pop() else {
            return self.finished();
        };
        let known = plan::state_from_text(&fs::read_to_string(&format!("s{}.txt", c)).unwrap_or_default());
        self.pass = Pass { c, known, ..Pass::default() };
        self.status(&format!("{}...", COLLS[c].label));
        let path = self.acct.as_ref().map(|a| a.path[c].clone()).unwrap_or_default();
        self.propfind(&path, "1", ms::PROPFIND_ETAGS, Wait::List);
    }

    fn coll_path(&self) -> String {
        self.acct.as_ref().map(|a| a.path[self.pass.c].clone()).unwrap_or_default()
    }

    fn members(&self, res: Vec<ms::Resource>) -> Vec<ms::Resource> {
        let coll = self.coll_path();
        res.into_iter().filter(|r| r.href != coll && !r.is_collection() && r.href.starts_with(&coll)).collect()
    }

    fn listed(&mut self, res: Vec<ms::Resource>) {
        let members = self.members(res);
        let p = &mut self.pass;
        for r in members {
            let k = p.known.iter().find(|k| k.href == r.href);
            let etag = r.etag().unwrap_or_default();
            if k.is_none_or(|k| k.etag != etag) {
                p.to_fetch.push(r.href.clone());
            }
            p.srv.push(Srv { uid: k.map(|k| k.uid.clone()), href: r.href, etag, changed: None });
        }
        p.to_fetch.reverse();
        self.next_fetch();
    }

    fn next_fetch(&mut self) {
        if let Some(h) = self.pass.to_fetch.pop() {
            self.send("GET", &h.clone(), None, &[], &[], Wait::Fetch(h));
            return;
        }
        let a = self.acct.as_ref().map(|a| a.path[self.pass.c].clone()).unwrap_or_default();
        let c = &COLLS[self.pass.c];
        let dev: Vec<Dev> = match records::list(c.kind) {
            Ok(l) => l.into_iter().map(|r| Dev { uid: r.id, sum: r.sum, changed: r.changed, locked: r.locked }).collect(),
            Err(pda::Error::NotFound) => return self.fail("DAV Sync", "There is no card: the records live on it."),
            Err(_) => return self.fail("DAV Sync", &format!("{}'s records could not be read.", c.label)),
        };
        self.pass.actions = plan::plan(&self.pass.known, &dev, &self.pass.srv, &a, c.ext);
        self.pass.next = 0;
        self.next_action();
    }

    fn fetched(&mut self, href: String, text: String) {
        let c = &COLLS[self.pass.c];
        let uid = ical::value(&text, c.comp, "UID");
        let changed = ical::value(&text, c.comp, if self.pass.c == 2 { "REV" } else { "LAST-MODIFIED" }).and_then(|v| ical::time_to_unix(&v));
        if let Some(s) = self.pass.srv.iter_mut().find(|s| s.href == href) {
            if s.uid.is_none() {
                s.uid = uid;
            }
            s.changed = changed;
        }
        self.pass.texts.insert(href, text);
        self.next_fetch();
    }

    /// The server's text as the device's record (`fresh`: without its UID, a new record).
    fn to_device(&self, text: &str, fresh: bool) -> Option<String> {
        let c = &COLLS[self.pass.c];
        if c.kind == RecKind::Todo {
            let mut t = ical::vtodo_to_todo(text)?;
            if fresh {
                t.id.clear();
            }
            return Some(ical::todo_to_json(&t));
        }
        Some(if fresh { ical::without(text, c.comp, "UID") } else { text.to_string() })
    }

    /// The device's record as the server's text.
    fn to_server(&self, uid: &str) -> Option<String> {
        let c = &COLLS[self.pass.c];
        let text = records::get(c.kind, uid).ok()?;
        if c.kind == RecKind::Todo {
            return Some(ical::todo_to_vtodo(&ical::todo_from_json(&text)?, &now_basic()));
        }
        Some(text)
    }

    fn save_here(&mut self, href: &str, fresh: bool) -> Option<String> {
        let kind = COLLS[self.pass.c].kind;
        let text = self.pass.texts.get(href)?.clone();
        let rec = self.to_device(&text, fresh)?;
        records::put(kind, &rec).ok()
    }

    fn next_action(&mut self) {
        let kind = COLLS[self.pass.c].kind;
        while self.pass.next < self.pass.actions.len() {
            let i = self.pass.next;
            self.pass.next += 1;
            match self.pass.actions[i].clone() {
                Action::Same(k) => self.pass.pairs.push((k.uid, k.href)),
                Action::Hold(k) => self.pass.held.push(k),
                Action::Forget { .. } => {}
                Action::Download { href, .. } => match self.save_here(&href, false) {
                    Some(id) => {
                        self.pass.got += 1;
                        self.pass.pairs.push((id, href));
                    }
                    None => self.pass.failed += 1,
                },
                Action::DeleteLocal { uid } => match records::delete(kind, &uid) {
                    Ok(()) | Err(pda::Error::NotFound) => self.pass.del_here += 1,
                    Err(_) => self.pass.failed += 1,
                },
                Action::DeleteRemote { href, etag } => {
                    self.send("DELETE", &href, None, &[("If-Match", &etag)], &[], Wait::Delete);
                    return;
                }
                act @ (Action::Upload { .. } | Action::Both { .. }) => {
                    let (uid, href, etag) = match act {
                        Action::Upload { uid, href, etag } => (uid, href, etag),
                        Action::Both { uid, href, etag } => {
                            // the server's copy stays on the device as a new record,
                            // and goes to the server under its new ID in this sync too
                            match self.save_here(&href, true) {
                                Some(id) => {
                                    self.pass.both += 1;
                                    let c = &COLLS[self.pass.c];
                                    let href = format!("{}{}{}", self.coll_path(), ms::encode_segment(&id), c.ext);
                                    self.pass.actions.push(Action::Upload { uid: id, href, etag: None });
                                }
                                None => self.pass.failed += 1,
                            }
                            (uid, href, Some(etag))
                        }
                        _ => unreachable!(),
                    };
                    let Some(text) = self.to_server(&uid) else {
                        self.pass.failed += 1;
                        continue;
                    };
                    let mime = COLLS[self.pass.c].mime;
                    let cond = match &etag {
                        Some(e) => ("If-Match", e.as_str()),
                        None => ("If-None-Match", "*"),
                    };
                    self.send("PUT", &href, None, &[("Content-Type", mime), cond], text.as_bytes(), Wait::Put(i));
                    return;
                }
            }
        }
        // everything done: the ETags as they are now, for the state
        let path = self.coll_path();
        self.status(&format!("{}: finishing...", COLLS[self.pass.c].label));
        self.propfind(&path, "1", ms::PROPFIND_ETAGS, Wait::Final);
    }

    fn put_done(&mut self, i: usize, status: u16) {
        let (uid, href) = match &self.pass.actions[i] {
            Action::Upload { uid, href, .. } | Action::Both { uid, href, .. } => (uid.clone(), href.clone()),
            _ => return self.next_action(),
        };
        if (200..300).contains(&status) {
            self.pass.sent += 1;
            self.pass.pairs.push((uid, href));
        } else {
            // 412: it changed on the server meanwhile; the next sync sees it again
            self.pass.failed += 1;
        }
        self.next_action();
    }

    fn final_list(&mut self, res: Vec<ms::Resource>) {
        let members = self.members(res);
        let etags: BTreeMap<String, String> = members.into_iter().map(|r| (r.href.clone(), r.etag().unwrap_or_default())).collect();
        let c = self.pass.c;
        let sums: BTreeMap<String, u32> = records::list(COLLS[c].kind).unwrap_or_default().into_iter().map(|r| (r.id, r.sum)).collect();
        let p = &mut self.pass;
        let mut state: Vec<Known> = core::mem::take(&mut p.held);
        for (uid, href) in &p.pairs {
            if let (Some(etag), Some(sum)) = (etags.get(href), sums.get(uid)) {
                state.push(Known { uid: uid.clone(), href: href.clone(), etag: etag.clone(), sum: *sum });
            }
        }
        let _ = fs::write(&format!("s{}.txt", c), plan::state_to_text(&state));
        let mut parts = Vec::new();
        if p.got > 0 {
            parts.push(format!("{} received", p.got));
        }
        if p.sent > 0 {
            parts.push(format!("{} sent", p.sent));
        }
        if p.del_here > 0 {
            parts.push(format!("{} deleted here", p.del_here));
        }
        if p.del_there > 0 {
            parts.push(format!("{} deleted on the server", p.del_there));
        }
        if p.both > 0 {
            parts.push(format!("{} changed on both sides, both copies kept", plural(p.both, "record", "records")));
        }
        if p.failed > 0 {
            parts.push(format!("{} not synced (tried again next time)", p.failed));
        }
        let name = self.acct.as_ref().map(|a| a.name[c].clone()).unwrap_or_default();
        let what = if parts.is_empty() { "nothing to do".to_string() } else { parts.join(", ") };
        self.report.push(format!("**{}** ({}): {}.", COLLS[c].label, name, what));
        self.next_pass();
    }

    fn finished(&mut self) {
        let text = format!("Synced {}.\n\n{}", when(pda::time::now()), self.report.join("\n\n"));
        let _ = fs::write("last.txt", &text);
        let _ = ctl::set_long_text(REPORT, &text);
        ctl::draw(REPORT);
        self.status("");
        dialog::status(Some("Synced"), 1500);
    }

    // ---- Answers ---------------------------------------------------------------------

    fn done(&mut self, id: i32) {
        let Some((lid, wait)) = self.loading.take() else {
            return net::close(id);
        };
        if lid != id {
            self.loading = Some((lid, wait));
            return net::close(id);
        }
        let a = net::answer(id);
        net::close(id);
        let (status, body) = match a {
            Ok(a) if a.error.is_some() => return self.fail("DAV Sync", net_words(a.error.unwrap())),
            Ok(a) => (a.status, String::from_utf8_lossy(&a.body).into_owned()),
            Err(_) => return self.fail("DAV Sync", "Something went wrong."),
        };
        if status == 401 || status == 403 {
            return self.fail("DAV Sync", "The server refused the user name or password. Tap Set Up to type them again.");
        }
        let multi = || if status == 207 { ms::parse(&body) } else { None };
        match wait {
            Wait::Principal(k) => {
                let r = multi();
                self.found_principal(k, r)
            }
            Wait::Homes => {
                let r = multi();
                self.found_homes(r)
            }
            Wait::CalHome => {
                let r = multi().unwrap_or_default();
                self.cals = r.into_iter().filter(|x| x.is_calendar()).collect();
                self.next_home();
            }
            Wait::CardHome => {
                let r = multi().unwrap_or_default();
                self.books = r.into_iter().filter(|x| x.is_addressbook()).collect();
                self.next_home();
            }
            Wait::List => match multi() {
                Some(r) => self.listed(r),
                None if status == 404 => self.fail("DAV Sync", "A collection is gone from the server: tap Set Up again."),
                None => self.fail("DAV Sync", "The server's answer could not be read."),
            },
            Wait::Fetch(href) => {
                if status == 200 {
                    self.fetched(href, body);
                } else {
                    self.next_fetch();
                }
            }
            Wait::Put(i) => self.put_done(i, status),
            Wait::Delete => {
                if (200..300).contains(&status) || status == 404 {
                    self.pass.del_there += 1;
                } else {
                    self.pass.failed += 1;
                }
                self.next_action();
            }
            Wait::Final => {
                let r = multi().unwrap_or_default();
                self.final_list(r);
            }
        }
    }

    // ---- Menus and controls ----------------------------------------------------------

    fn choose(&mut self) {
        if self.acct.is_none() {
            return dialog::status(Some("Set up an account first."), 0);
        }
        // the same as Set Up without retyping: discovery again with the saved account
        let Some(a) = self.acct.clone() else { return };
        self.paths = alloc::vec!["/.well-known/caldav".to_string(), "/.well-known/carddav".to_string(), "/".to_string()];
        self.acct = Some(a);
        self.status("Looking...");
        let p = self.paths[0].clone();
        self.propfind(&p, "0", ms::PROPFIND_PRINCIPAL, Wait::Principal(0));
    }

    fn forget(&mut self) {
        if self.acct.is_none() {
            return;
        }
        if pda::alert(AlertKind::Confirm, "Forget Account", "Forget the account and its password? Records on this device stay.", "Forget|Cancel") != Some(0) {
            return;
        }
        for f in ["account.txt", "last.txt", "s0.txt", "s1.txt", "s2.txt"] {
            let _ = fs::remove(f);
        }
        self.acct = None;
        self.show();
    }

    fn menu(&mut self, id: u16) {
        match id {
            M_SYNC => self.sync(),
            M_SETUP => self.setup(),
            M_CHOOSE => self.choose(),
            M_FORGET => self.forget(),
            M_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About DAV Sync",
                    "DAV Sync 1.0 syncs Date Book, To Do and Address with a CalDAV and CardDAV server. When a record changed on both sides, both copies are kept.",
                    "OK",
                );
            }
            _ => {}
        }
    }

    fn control(&mut self, id: u16, value: i32) {
        match id {
            B_SYNC => self.sync(),
            B_SETUP => self.setup(),
            _ if (CHECK0..CHECK0 + 3).contains(&id) => {
                if let Some(a) = &mut self.acct {
                    a.on[(id - CHECK0) as usize] = value != 0;
                    a.save();
                }
            }
            _ => {}
        }
    }
}

impl App for Sync {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Sync", M_SYNC, "Sync Now", Some('S')),
            ("Sync", M_SETUP, "Set Up Account...", None),
            ("Sync", M_CHOOSE, "Choose Collections...", None),
            ("Sync", M_FORGET, "Forget Account...", None),
            ("Options", M_ABOUT, "About DAV Sync", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let mut s = Sync {
            acct: Account::load(),
            loading: None,
            paths: Vec::new(),
            principal: String::new(),
            cal_home: String::new(),
            card_home: String::new(),
            cals: Vec::new(),
            books: Vec::new(),
            queue: Vec::new(),
            pass: Pass::default(),
            report: Vec::new(),
        };
        s.show();
        s
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Net { id, news: News::Done(_) } => self.done(id),
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }
}

pda::app!(Sync);
