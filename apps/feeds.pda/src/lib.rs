//! Feeds: RSS and Atom feeds read on the Almanac (pda.h revisions 29 and 30).
//!
//! Three screens: the feeds (with their new items), a feed's items, and an item, shown
//! as text by the Apps repo's `crates/webtext` (the same converter as the Browser). An
//! item's own page can be opened as text too, and saved for Reader. Feeds are checked
//! one at a time when asked (or when the app opens, a setting).
//!
//! The app's files:
//! - `feeds.txt`: a feed a line: its number, a tab, its address, a tab, its title
//! - `f<number>.txt`: the items last fetched, each a header line
//!   `<date> <body length>\t<id>\t<link>\t<title>` (date in seconds, UTC; -1 none), then
//!   the body (HTML) and a new line
//! - `read.txt`: the items read, a line each: the feed's number, a tab, a hash of the
//!   item's id (16 hex digits)
#![no_std]

extern crate alloc;

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, style, Kind, Rect};
use pda::dialog;
use pda::fs::{self, DocKind};
use pda::net::{self, NetError, News, Request};
use pda::{settings, AlertKind, App, Event, Font};

use webtext::doc::{escape, Doc};
use webtext::feed::{self, Item};
use pda::time::Form;
use webtext::{date, html, url};

const LIST: u16 = 1;
const VIEW: u16 = 2;
const B_ADD: u16 = 3;
const B_CHECK: u16 = 4;
const B_DONE: u16 = 5;
const B_READ: u16 = 6;
const B_PAGE: u16 = 7;
const B_NEXT: u16 = 8;
const STATUS: u16 = 9;
const INFO: u16 = 10;
const PIC_VIEW: u16 = 11;
const PIC_DONE: u16 = 12;

const M_ADD: u16 = 1;
const M_CHECK_ALL: u16 = 2;
const M_ALL_READ: u16 = 3;
const M_FIND: u16 = 4;
const M_SAVE: u16 = 5;
const M_COPY: u16 = 6;
const M_PREFS: u16 = 7;
const M_ABOUT: u16 = 8;

const BODY_MAX: u32 = 512 * 1024;
const FEEDS_MAX: usize = 100;
const KEEP: [usize; 3] = [25, 50, 100];

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Feeds,
    Items,
    Item,
}

struct FeedInfo {
    n: u32,
    url: String,
    title: String,
}

/// What the request on its way is for.
enum Job {
    /// Adding a feed from an address the user typed (`discovered`: the address came from a
    /// web page's link).
    Add { discovered: bool },
    /// Checking feed number n.
    Check(u32),
    /// Opening a page as text (the item's own, or a link in it).
    Page,
}

struct Feeds {
    screen: Screen,
    feeds: Vec<FeedInfo>,
    read: BTreeSet<(u32, u64)>,
    /// The feed open (an index into `feeds`), its items, and the rows shown (indexes
    /// into `items`).
    cur: usize,
    items: Vec<Item>,
    rows: Vec<usize>,
    /// The item open (an index into `items`), and the text shown for it.
    item: usize,
    doc: Doc,
    part: usize,
    page_url: Option<String>,
    loading: Option<(i32, Job, String)>,
    /// Feeds still to check (numbers), and how many items were new.
    queue: Vec<u32>,
    found: usize,
    /// An item's picture, fetched when asked for and shown over it.
    pics: picview::Viewer,
}

fn hash(s: &str) -> u64 {
    // FNV-1a
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn net_words(e: NetError) -> &'static str {
    match e {
        NetError::Offline => "Wi-Fi is off or not connected. Turn it on in Settings, Wi-Fi.",
        NetError::Dns => "There is no site with that name.",
        NetError::Connect => "The site refused the connection or could not be reached.",
        NetError::Timeout => "The site did not answer in time.",
        NetError::Tls | NetError::Cert | NetError::CertName | NetError::CertDate | NetError::CertChanged => {
            "A secure connection to the site could not be made."
        }
        NetError::TooBig => "It is over 512 KB, too big.",
        NetError::Redirects => "The site sent Feeds round in circles.",
        NetError::NoMemory => "There is not enough memory.",
        _ => "The site's answer could not be read.",
    }
}

fn button(id: u16, x: i32, y: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 16;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, y, w, Font::Std.height() + 4), text, 0);
    w
}

fn one_line(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

fn load_items(n: u32) -> Vec<Item> {
    let mut out = Vec::new();
    let Ok(data) = fs::read(&format!("f{}.txt", n)) else {
        return out;
    };
    let s = String::from_utf8_lossy(&data);
    let mut rest: &str = &s;
    while let Some((head, after)) = rest.split_once('\n') {
        let mut f = head.splitn(4, '\t');
        let (Some(dl), Some(id), Some(link), Some(title)) = (f.next(), f.next(), f.next(), f.next()) else {
            break;
        };
        let Some((d, len)) = dl.split_once(' ') else { break };
        let len: usize = len.parse().unwrap_or(0);
        let Some(body) = after.get(..len) else { break };
        let d: i64 = d.parse().unwrap_or(-1);
        out.push(Item {
            id: id.to_string(),
            title: title.to_string(),
            link: link.to_string(),
            date: if d < 0 { None } else { Some(d) },
            html: body.to_string(),
            ..Item::default()
        });
        rest = after.get(len + 1..).unwrap_or("");
    }
    out
}

fn save_items(n: u32, items: &[Item]) {
    let mut s = String::new();
    for it in items {
        s.push_str(&format!(
            "{} {}\t{}\t{}\t{}\n",
            it.date.unwrap_or(-1),
            it.html.len(),
            one_line(&it.id),
            one_line(&it.link),
            one_line(&it.title)
        ));
        s.push_str(&it.html);
        s.push('\n');
    }
    let _ = fs::write(&format!("f{}.txt", n), s);
}

/// "Dec 9" or "9 Dec", with the year when it is not `this_year`.
fn short_date(t: i64, this_year: i64) -> String {
    let own = date::civil_from_days(t.div_euclid(86400)).0 == this_year;
    pda::time::format(if own { Form::MonthDay } else { Form::Long }, t)
}

impl Feeds {
    fn save_feeds(&self) {
        let mut s = String::new();
        for f in &self.feeds {
            s.push_str(&format!("{}\t{}\t{}\n", f.n, f.url, one_line(&f.title)));
        }
        let _ = fs::write("feeds.txt", s);
    }

    fn save_read(&self) {
        let mut s = String::new();
        for (n, h) in &self.read {
            s.push_str(&format!("{}\t{:016x}\n", n, h));
        }
        let _ = fs::write("read.txt", s);
    }

    fn is_read(&self, n: u32, it: &Item) -> bool {
        self.read.contains(&(n, hash(&it.id)))
    }

    fn unread(&self, n: u32) -> usize {
        load_items(n).iter().filter(|it| !self.is_read(n, it)).count()
    }

    fn status(&self, text: &str) {
        let _ = ctl::set_text(STATUS, text);
        ctl::draw(STATUS);
    }

    fn bottom(&self) -> i32 {
        pda::screen().height - 18
    }

    fn base_controls(&mut self, title: &str) {
        self.pics.forget();
        ctl::clear();
        pda::title(title);
    }

    fn status_label(&self, x: i32) {
        let s = pda::screen();
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, self.bottom() + 2, s.width - x - 2, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
    }

    // ---- The feeds -------------------------------------------------------------------

    fn show_feeds(&mut self, sel: Option<usize>) {
        self.screen = Screen::Feeds;
        let s = pda::screen();
        self.base_controls("Feeds");
        let rows: Vec<String> = self
            .feeds
            .iter()
            .map(|f| match self.unread(f.n) {
                0 => format!("{}\t", f.title),
                k => format!("{}\t{} new", f.title, k),
            })
            .collect();
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, 18, s.width, self.bottom() - 22), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let _ = ctl::set_items(LIST, &rows);
        let _ = ctl::set_row_menu(LIST, &["Open", "Check", "Rename...", "Delete..."]);
        if let Some(i) = sel.filter(|i| *i < rows.len()) {
            let _ = ctl::set_value(LIST, i as i32);
        }
        if self.feeds.is_empty() {
            let _ = ctl::add(INFO, Kind::Label, Rect::new(12, 70, s.width - 24, 90), "No feeds yet. Choose Add and type a feed's or a site's address.", 0);
            let _ = ctl::set_style(INFO, style::LABEL_WRAP);
        }
        let y = self.bottom();
        let wa = button(B_ADD, 4, y, "Add...");
        let wc = button(B_CHECK, 8 + wa, y, "Check All");
        self.status_label(12 + wa + wc);
        pda::form_draw();
    }

    fn rename(&mut self, i: usize) {
        let old = self.feeds[i].title.clone();
        if let Some(t) = dialog::prompt("Rename Feed", "Name:", &old, dialog::Input::Text, 60) {
            let t = one_line(t.trim());
            if !t.is_empty() {
                self.feeds[i].title = t;
                self.save_feeds();
            }
        }
        self.show_feeds(Some(i));
    }

    fn delete(&mut self, i: usize) {
        let q = format!("Delete the feed \"{}\" and its items?", self.feeds[i].title);
        if pda::alert(AlertKind::Confirm, "Delete Feed", &q, "Delete|Cancel") != Some(0) {
            return;
        }
        let f = self.feeds.remove(i);
        let _ = fs::remove(&format!("f{}.txt", f.n));
        self.read.retain(|(n, _)| *n != f.n);
        self.save_feeds();
        self.save_read();
        self.show_feeds(Some(i.saturating_sub(1)));
    }

    // ---- A feed's items --------------------------------------------------------------

    fn show_items(&mut self, i: usize, sel: Option<usize>) {
        self.screen = Screen::Items;
        self.cur = i;
        let n = self.feeds[i].n;
        self.items = load_items(n);
        let hide = settings::switch("hide_read");
        self.rows = (0..self.items.len()).filter(|k| !hide || !self.is_read(n, &self.items[*k])).collect();
        let s = pda::screen();
        let title = self.feeds[i].title.clone();
        self.base_controls(&title);
        let year = date::civil_from_days(pda::time::now().div_euclid(86400)).0;
        let rows: Vec<String> = self
            .rows
            .iter()
            .map(|k| {
                let it = &self.items[*k];
                let icon = if self.is_read(n, it) { "" } else { "mail" };
                let t = if it.title.is_empty() { "(no title)" } else { &it.title };
                let d = it.date.map(|d| short_date(d, year)).unwrap_or_default();
                format!("{}\t{}\t{}", icon, t, d)
            })
            .collect();
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, 18, s.width, self.bottom() - 22), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_ICONS | style::LIST_COLUMNS);
        let _ = ctl::set_items(LIST, &rows);
        let _ = ctl::set_row_menu(LIST, &["Open", "Mark Read", "Mark Unread"]);
        if let Some(r) = sel.filter(|r| *r < rows.len()) {
            let _ = ctl::set_value(LIST, r as i32);
        }
        if rows.is_empty() {
            let msg = if self.items.is_empty() { "No items yet: tap Check." } else { "Every item has been read." };
            let _ = ctl::add(INFO, Kind::Label, Rect::new(12, 70, s.width - 24, 40), msg, 0);
            let _ = ctl::set_style(INFO, style::LABEL_WRAP);
        }
        let y = self.bottom();
        let wd = button(B_DONE, 4, y, "Done");
        let wc = button(B_CHECK, 8 + wd, y, "Check");
        let wr = button(B_READ, 12 + wd + wc, y, "All Read");
        self.status_label(16 + wd + wc + wr);
        pda::form_draw();
    }

    fn mark(&mut self, k: usize, read: bool) {
        let key = (self.feeds[self.cur].n, hash(&self.items[k].id));
        let changed = if read { self.read.insert(key) } else { self.read.remove(&key) };
        if changed {
            self.save_read();
        }
    }

    fn all_read(&mut self, i: usize) {
        let n = self.feeds[i].n;
        for it in load_items(n) {
            self.read.insert((n, hash(&it.id)));
        }
        self.save_read();
    }

    // ---- An item ---------------------------------------------------------------------

    fn item_doc(&self, k: usize) -> Doc {
        let it = &self.items[k];
        let mut d = html::to_doc(&it.link, &it.html);
        let mut head = Vec::new();
        head.push(format!("# {}", escape(if it.title.is_empty() { "(no title)" } else { &it.title })));
        let year = date::civil_from_days(pda::time::now().div_euclid(86400)).0;
        let mut line = escape(&self.feeds[self.cur].title);
        if let Some(t) = it.date {
            line.push_str(&format!(", {}", short_date(t, year)));
        }
        head.push(line);
        d.blocks.splice(0..0, head);
        d.title = it.title.clone();
        if d.blocks.len() == 2 {
            d.text("This item has no text: tap Open Page for its page.");
        }
        d
    }

    fn show_item(&mut self, k: usize) {
        self.screen = Screen::Item;
        self.item = k;
        self.page_url = None;
        self.mark(k, true);
        let s = pda::screen();
        let title = self.feeds[self.cur].title.clone();
        self.base_controls(&title);
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(0, 18, s.width, self.bottom() - 20), "", 0);
        let y = self.bottom();
        let wd = button(B_DONE, 4, y, "Done");
        let wp = button(B_PAGE, 8 + wd, y, "Open Page");
        let wn = button(B_NEXT, 12 + wd + wp, y, "Next");
        self.status_label(16 + wd + wp + wn);
        self.doc = self.item_doc(k);
        self.show_doc();
    }

    fn show_doc(&mut self) {
        self.part = 0;
        let _ = ctl::set_long_text(VIEW, &self.doc.part_text(0));
        let label = if self.page_url.is_some() { "Back" } else { "Open Page" };
        let _ = ctl::set_text(B_PAGE, label);
        let _ = ctl::show(B_PAGE, self.page_url.is_some() || !self.items[self.item].link.is_empty());
        let pos = self.rows.iter().position(|r| *r == self.item);
        let _ = ctl::show(B_NEXT, pos.is_some_and(|p| p + 1 < self.rows.len()));
        let _ = ctl::set_text(STATUS, "");
        pda::form_draw();
    }

    fn open_page(&mut self, u: &str) {
        self.stop();
        match url::scheme(u).as_deref() {
            Some("http" | "https") => {}
            _ => return dialog::status(Some("Feeds opens web pages only."), 0),
        }
        match Request::get(u).max_bytes(BODY_MAX).send() {
            Ok(id) => {
                self.loading = Some((id, Job::Page, u.to_string()));
                self.status("Loading...");
            }
            Err(_) => dialog::status(Some("The page could not be asked for."), 0),
        }
    }

    fn link(&mut self, n: i32) {
        let Some(t) = ctl::link(VIEW, n) else { return };
        if let Some(p) = t.strip_prefix("p:").and_then(|p| p.parse().ok()) {
            self.part = p;
            let _ = ctl::set_long_text(VIEW, &self.doc.part_text(p));
            ctl::draw(VIEW);
        } else if let Some(u) = t.strip_prefix("l:").and_then(|i| i.parse::<usize>().ok()).and_then(|i| self.doc.links.get(i)).cloned() {
            if let Some(p) = picview::target(&u) {
                match self.pics.fetch(p) {
                    Ok(()) => self.status("Loading picture..."),
                    Err(why) => dialog::status(Some(&why), 0),
                }
                return;
            }
            self.open_page(&u);
        }
    }

    /// The item's picture came (or not).
    fn picture_done(&mut self, id: i32) {
        let mut hide = alloc::vec![VIEW, B_DONE, STATUS];
        if self.page_url.is_some() || !self.items[self.item].link.is_empty() {
            hide.push(B_PAGE);
        }
        let pos = self.rows.iter().position(|r| *r == self.item);
        if pos.is_some_and(|p| p + 1 < self.rows.len()) {
            hide.push(B_NEXT);
        }
        let title = self.feeds[self.cur].title.clone();
        let _ = ctl::set_text(STATUS, "");
        if let Some(Err(why)) = self.pics.net_done(id, &hide, &title) {
            ctl::draw(STATUS);
            dialog::status(Some(&why), 0);
        }
    }

    // ---- The network -----------------------------------------------------------------

    fn stop(&mut self) {
        self.pics.stop();
        if let Some((id, ..)) = self.loading.take() {
            net::close(id);
        }
        self.queue.clear();
    }

    fn add(&mut self) {
        if self.feeds.len() >= FEEDS_MAX {
            return dialog::status(Some("100 feeds: delete one first."), 0);
        }
        let Some(t) = dialog::prompt("Add Feed", "Address:", "", dialog::Input::Text, 400) else {
            return;
        };
        let Some(u) = url::from_typed(t.trim()) else {
            return dialog::status(Some("Type an address, such as example.org/feed.xml"), 0);
        };
        self.request(&u, Job::Add { discovered: false });
    }

    fn request(&mut self, u: &str, job: Job) {
        match Request::get(u).max_bytes(BODY_MAX).send() {
            Ok(id) => {
                self.loading = Some((id, job, u.to_string()));
                self.status("Checking...");
            }
            Err(pda::Error::Denied) => {
                self.queue.clear();
                pda::alert(AlertKind::Error, "Feeds", "Feeds is not allowed to use the network. Allow it from the launcher: hold its icon, then Info.", "OK");
            }
            Err(_) => {
                self.queue.clear();
                dialog::status(Some("The feed could not be asked for."), 0);
            }
        }
    }

    fn check(&mut self, which: Vec<u32>) {
        if self.loading.is_some() {
            return dialog::status(Some("Already checking."), 0);
        }
        if which.is_empty() {
            return dialog::status(Some("No feeds yet: tap Add."), 0);
        }
        self.queue = which;
        self.queue.reverse();
        self.found = 0;
        self.next_check();
    }

    fn next_check(&mut self) {
        while let Some(n) = self.queue.pop() {
            if let Some(f) = self.feeds.iter().find(|f| f.n == n) {
                let u = f.url.clone();
                return self.request(&u, Job::Check(n));
            }
        }
        let msg = match self.found {
            0 => "Nothing new".to_string(),
            1 => "1 new item".to_string(),
            k => format!("{} new items", k),
        };
        self.refresh();
        dialog::status(Some(&msg), 2000);
    }

    /// The screen shown again after items changed.
    fn refresh(&mut self) {
        match self.screen {
            Screen::Feeds => {
                let sel = ctl::value(LIST).ok().filter(|v| *v >= 0).map(|v| v as usize);
                self.show_feeds(sel);
            }
            Screen::Items => {
                let sel = ctl::value(LIST).ok().filter(|v| *v >= 0).map(|v| v as usize);
                self.show_items(self.cur, sel);
            }
            Screen::Item => self.status(""),
        }
    }

    /// Keeps the newest items (the feed's order, or by date when every item has one);
    /// returns how many were not there before.
    fn store(&mut self, n: u32, mut items: Vec<Item>) -> usize {
        let old: BTreeSet<u64> = load_items(n).iter().map(|it| hash(&it.id)).collect();
        if items.iter().all(|it| it.date.is_some()) {
            items.sort_by(|a, b| b.date.cmp(&a.date));
        }
        items.truncate(KEEP[(settings::int("keep").clamp(0, 2)) as usize]);
        let new = items.iter().filter(|it| !old.contains(&hash(&it.id))).count();
        let ids: BTreeSet<u64> = items.iter().map(|it| hash(&it.id)).collect();
        let before = self.read.len();
        self.read.retain(|(fn_, h)| *fn_ != n || ids.contains(h));
        if self.read.len() != before {
            self.save_read();
        }
        save_items(n, &items);
        new
    }

    fn done(&mut self, id: i32) {
        let Some((lid, job, u)) = self.loading.take() else {
            return net::close(id);
        };
        if lid != id {
            self.loading = Some((lid, job, u));
            return net::close(id);
        }
        let a = net::answer(id);
        let final_url = net::url(id);
        net::close(id);
        let u = if final_url.is_empty() { u } else { final_url };
        let err = match &a {
            Err(_) => Some("Something went wrong."),
            Ok(a) if a.error.is_some() => Some(net_words(a.error.unwrap())),
            Ok(a) if a.status >= 400 => Some("The site has no such page."),
            _ => None,
        };
        let text = a.as_ref().map(|a| html::decode(&a.body, &a.content_type)).unwrap_or_default();
        match job {
            Job::Page => {
                self.status("");
                if let Some(e) = err {
                    return dialog::status(Some(e), 3000);
                }
                self.doc = html::to_doc(&u, &text);
                if self.doc.blocks.is_empty() {
                    self.doc.text("The page is empty.");
                }
                self.page_url = Some(u);
                self.show_doc();
            }
            Job::Check(n) => {
                match err.map(|e| e.to_string()).or_else(|| match feed::parse(&text, &u) {
                    Some(f) => {
                        self.found += self.store(n, f.items);
                        None
                    }
                    None => Some("It is not a feed any more.".to_string()),
                }) {
                    Some(e) => {
                        let t = self.feeds.iter().find(|f| f.n == n).map(|f| f.title.clone()).unwrap_or_default();
                        self.status("");
                        dialog::status(Some(&format!("{}: {}", t, e)), 3000);
                    }
                    None => self.status(""),
                }
                self.next_check();
            }
            Job::Add { discovered } => {
                self.status("");
                if let Some(e) = err {
                    return dialog::status(Some(e), 3000);
                }
                let Some(f) = feed::parse(&text, &u) else {
                    if !discovered {
                        if let Some(fu) = feed::discover(&text, &u) {
                            return self.request(&fu, Job::Add { discovered: true });
                        }
                    }
                    return pda::alert(AlertKind::Error, "Add Feed", "No feed was found at that address.", "OK").map_or((), |_| ());
                };
                if self.feeds.iter().any(|x| x.url == u) {
                    return dialog::status(Some("That feed is already here."), 0);
                }
                let n = self.feeds.iter().map(|x| x.n).max().unwrap_or(0) + 1;
                let title = if f.title.is_empty() { url::short(&u).to_string() } else { one_line(&f.title) };
                self.feeds.push(FeedInfo { n, url: u, title });
                self.save_feeds();
                let new = self.store(n, f.items);
                self.show_feeds(Some(self.feeds.len() - 1));
                dialog::status(Some(&format!("Added, {} item{}", new, if new == 1 { "" } else { "s" })), 2000);
            }
        }
    }

    // ---- Menus and controls ----------------------------------------------------------

    fn menu(&mut self, id: u16) {
        self.pics.close();
        match id {
            M_ADD => self.add(),
            M_CHECK_ALL => {
                let all = self.feeds.iter().map(|f| f.n).collect();
                self.check(all);
            }
            M_ALL_READ => match self.screen {
                Screen::Feeds => {
                    if pda::alert(AlertKind::Confirm, "Mark All Read", "Mark every feed's items read?", "Mark|Cancel") == Some(0) {
                        for i in 0..self.feeds.len() {
                            self.all_read(i);
                        }
                        self.refresh();
                    }
                }
                _ => {
                    self.all_read(self.cur);
                    self.show_items(self.cur, None);
                }
            },
            M_FIND => {
                if self.screen == Screen::Item {
                    let _ = ctl::find_bar(VIEW);
                } else {
                    dialog::status(Some("Open an item first."), 0);
                }
            }
            M_SAVE | M_COPY if self.screen != Screen::Item => dialog::status(Some("Open an item first."), 0),
            M_SAVE => {
                let link = self.page_url.clone().unwrap_or_else(|| self.items[self.item].link.clone());
                let t = if self.doc.title.is_empty() { url::short(&link).to_string() } else { self.doc.title.clone() };
                let msg = match fs::save_document(DocKind::Book, &t, ".md", self.doc.plain_text(&link)) {
                    Ok(name) => format!("Saved for Reader as {}", name),
                    Err(pda::Error::NotFound) => "Not saved: there is no card.".to_string(),
                    Err(pda::Error::Invalid) => "Not saved: this system is too old.".to_string(),
                    Err(_) => "Not saved: the card may be full.".to_string(),
                };
                dialog::status(Some(&msg), 3000);
            }
            M_COPY => {
                let link = self.page_url.clone().unwrap_or_else(|| self.items[self.item].link.clone());
                if link.is_empty() {
                    return dialog::status(Some("This item has no address."), 0);
                }
                dialog::clipboard_set(&link);
                dialog::status(Some("Address copied"), 0);
            }
            M_PREFS => {
                settings::open();
                self.refresh();
            }
            M_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Feeds",
                    "Feeds 1.0 reads RSS and Atom feeds as text, without pictures. Add a feed's address, or a web site's.",
                    "OK",
                );
            }
            _ => {}
        }
    }

    fn row_menu(&mut self, row: usize, item: i32) {
        match (self.screen, item) {
            (Screen::Feeds, 0) => self.show_items(row, None),
            (Screen::Feeds, 1) => {
                let n = self.feeds[row].n;
                self.check(alloc::vec![n]);
            }
            (Screen::Feeds, 2) => self.rename(row),
            (Screen::Feeds, 3) => self.delete(row),
            (Screen::Items, 0) => {
                let k = self.rows[row];
                self.show_item(k);
            }
            (Screen::Items, 1 | 2) => {
                let k = self.rows[row];
                self.mark(k, item == 1);
                self.show_items(self.cur, Some(row));
            }
            _ => {}
        }
    }

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::Feeds, LIST) if value >= 0 => self.show_items(value as usize, None),
            (Screen::Feeds, B_ADD) => self.add(),
            (Screen::Feeds, B_CHECK) => self.menu(M_CHECK_ALL),
            (Screen::Items, LIST) if value >= 0 => {
                if let Some(k) = self.rows.get(value as usize).copied() {
                    self.show_item(k);
                }
            }
            (Screen::Items, B_DONE) => {
                self.stop();
                self.show_feeds(Some(self.cur));
            }
            (Screen::Items, B_CHECK) => {
                let n = self.feeds[self.cur].n;
                self.check(alloc::vec![n]);
            }
            (Screen::Items, B_READ) => self.menu(M_ALL_READ),
            (Screen::Item, VIEW) => self.link(value),
            (Screen::Item, B_DONE) => {
                self.stop();
                let row = self.rows.iter().position(|r| *r == self.item);
                self.show_items(self.cur, row);
            }
            (Screen::Item, B_PAGE) => {
                if self.page_url.is_some() {
                    self.stop();
                    self.page_url = None;
                    self.doc = self.item_doc(self.item);
                    self.show_doc();
                } else {
                    let u = self.items[self.item].link.clone();
                    self.open_page(&u);
                }
            }
            (Screen::Item, B_NEXT) => {
                self.stop();
                if let Some(p) = self.rows.iter().position(|r| *r == self.item) {
                    if let Some(k) = self.rows.get(p + 1).copied() {
                        self.show_item(k);
                    }
                }
            }
            _ => {}
        }
    }
}

impl App for Feeds {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Feeds", M_ADD, "Add Feed...", Some('A')),
            ("Feeds", M_CHECK_ALL, "Check All", Some('R')),
            ("Feeds", M_ALL_READ, "Mark All Read", None),
            ("Item", M_FIND, "Find...", Some('F')),
            ("Item", M_COPY, "Copy Address", None),
            ("Item", M_SAVE, "Save for Reader", None),
            ("Options", M_PREFS, "Preferences...", None),
            ("Options", M_ABOUT, "About Feeds", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let feeds = fs::read_to_string("feeds.txt")
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let mut f = l.splitn(3, '\t');
                Some(FeedInfo { n: f.next()?.parse().ok()?, url: f.next()?.to_string(), title: f.next()?.to_string() })
            })
            .collect();
        let read = fs::read_to_string("read.txt")
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let (n, h) = l.split_once('\t')?;
                Some((n.parse().ok()?, u64::from_str_radix(h, 16).ok()?))
            })
            .collect();
        let mut f = Feeds {
            screen: Screen::Feeds,
            feeds,
            read,
            cur: 0,
            items: Vec::new(),
            rows: Vec::new(),
            item: 0,
            doc: Doc::default(),
            part: 0,
            page_url: None,
            loading: None,
            queue: Vec::new(),
            found: 0,
            pics: picview::Viewer::new(PIC_VIEW, PIC_DONE),
        };
        f.show_feeds(Some(0));
        if settings::switch("check_open") && !f.feeds.is_empty() {
            f.menu(M_CHECK_ALL);
        }
        f
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Net { id, news: News::Done(_) } if self.pics.fetching() == Some(id) => self.picture_done(id),
            Event::Net { id, news: News::Done(_) } => self.done(id),
            Event::Control { id, .. } if self.pics.control(id) => {}
            Event::Control { id, value, .. } => self.control(id, value),
            Event::RowMenu { row, item, .. } if row >= 0 => self.row_menu(row as usize, item),
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }
}

pda::app!(Feeds);
