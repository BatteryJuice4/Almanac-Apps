//! Wiki: offline wikis on the card, read on the Almanac (pda.h revision 32).
//!
//! A wiki is a ZIM file, the format of Kiwix's library (library.kiwix.org: Wikipedia and its
//! sister projects, Wikivoyage, Stack Exchange sites, ...), copied to the card's
//! `PDA/appdata/wiki/`. The app reads it in parts (`crates/zim`): titles found by typing,
//! articles shown as text by the Browser's HTML converter (`crates/webtext`), links followed
//! inside the file, outside ones handed to the app that opens them, PNG and JPEG pictures
//! shown when tapped (`crates/picview`).
//!
//! The app's files: `*.zim` (wikis, copied in), `state.txt` (the wiki in use, then the
//! article last read: its namespace letter and address).
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, style, Kind, Rect};
use pda::dialog;
use pda::fs;
use pda::{AlertKind, App, Event, Font};

use webtext::doc::Doc;
use zim::{Entry, Error, Zim};

const FIELD: u16 = 1;
const LIST: u16 = 2;
const VIEW: u16 = 3;
const B_BACK: u16 = 4;
const B_SEARCH: u16 = 5;
const STATUS: u16 = 6;
const INFO: u16 = 7;
const B_OPEN: u16 = 8;
const B_MAIN: u16 = 9;
const PIC_VIEW: u16 = 10;
const PIC_DONE: u16 = 11;

const M_MAIN: u16 = 1;
const M_RANDOM: u16 = 2;
const M_FIND: u16 = 3;
const M_COPY: u16 = 4;
const M_CHOOSE: u16 = 5;
const M_ABOUT: u16 = 6;
const M_SEARCH: u16 = 7;

const ROWS: usize = 40;
const HISTORY: usize = 30;
const VERSION: &str = "1.0";

struct File(String);

impl zim::Source for File {
    fn read(&mut self, off: u64, len: usize) -> Option<Vec<u8>> {
        // the system reads files of up to 2 GB in parts (32-bit offsets)
        let off: u32 = off.try_into().ok()?;
        let mut buf = alloc::vec![0u8; len];
        let mut got = 0;
        while got < len {
            match fs::read_at(&self.0, off.checked_add(got as u32)?, &mut buf[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(_) => return None,
            }
        }
        buf.truncate(got);
        Some(buf)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Search,
    Article,
}

/// An article read: where it is, and the part shown.
#[derive(Clone)]
struct Place {
    ns: u8,
    url: String,
    part: usize,
}

struct Wiki {
    screen: Screen,
    file: File,
    zim: Option<Zim>,
    title: String,
    rows: Vec<Entry>,
    /// The articles read, the one shown last.
    history: Vec<Place>,
    /// The article shown: its entry and page.
    entry: Option<Entry>,
    doc: Doc,
    pics: picview::Viewer,
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

fn wiki_files() -> Vec<String> {
    let mut l: Vec<String> = fs::list().into_iter().filter(|n| n.to_ascii_lowercase().ends_with(".zim")).collect();
    l.sort();
    l
}

fn random_u32() -> u32 {
    let mut b = [0u8; 4];
    if pda::crypto::random_bytes(&mut b).is_err() {
        b = (pda::time::now() as u32).to_le_bytes();
    }
    u32::from_le_bytes(b)
}

/// "zim:/C/Caf%C3%A9_Rose" (a link the converter resolved against the article's own
/// address) as (namespace, address).
fn zim_link(u: &str) -> Option<(u8, String)> {
    let p = u.strip_prefix("zim:/")?;
    let (ns, rest) = p.split_once('/')?;
    if ns.len() != 1 || rest.is_empty() {
        return None;
    }
    Some((ns.as_bytes()[0], zim::unescape(rest)))
}

fn why(e: Error) -> String {
    match e {
        Error::TooBig => "This article needs more memory than is free: its part of the wiki unpacks to more than the app can hold.".to_string(),
        Error::Packing(n) => format!("This wiki is packed in a way the app doesn't read (kind {}): get a newer copy from Kiwix's library.", n),
        Error::Unreadable => "The card could not be read.".to_string(),
        Error::Missing => "This article is not in the wiki.".to_string(),
        _ => "This part of the wiki is damaged.".to_string(),
    }
}

impl Wiki {
    fn status_label(&self, x: i32) {
        let s = pda::screen();
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, bottom() + 4, s.width - x - 2, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
    }

    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    fn set_room(&mut self) {
        // a zstd cluster is held whole while it is unpacked: leave room for the page
        if let (Some(z), Some(m)) = (self.zim.as_mut(), pda::memory()) {
            z.room = (m.largest as usize / 8) * 5;
        }
    }

    fn show_search(&mut self, text: &str) {
        self.screen = Screen::Search;
        self.pics.forget();
        ctl::clear();
        let s = pda::screen();
        pda::title(&self.title);
        let fh = Font::Std.height() + 4;
        let _ = ctl::field(FIELD, Rect::new(4, 21, s.width - 8, fh), 80, text, 0);
        let _ = ctl::set_style(FIELD, style::FIELD_SEARCH);
        let _ = ctl::set_hint(FIELD, "Find an article");
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, 23 + fh, s.width, bottom() - 25 - fh), "", 0);
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, 40, s.width - 16, bottom() - 44), "", 0);
        let mut x = 1 + button(B_OPEN, 1, "Open") + 4;
        let _ = ctl::set_style(B_OPEN, style::BUTTON_DEFAULT); // Return presses it
        x += button(B_MAIN, x, "Main Page") + 4;
        self.status_label(x);
        let _ = ctl::show(INFO, false);
        let _ = ctl::focus(FIELD);
        pda::form_draw();
        self.fill_list();
    }

    fn no_wiki(&mut self, msg: &str) {
        for id in [FIELD, LIST, B_OPEN, B_MAIN] {
            let _ = ctl::show(id, false);
        }
        let _ = ctl::set_long_text(INFO, msg);
        let _ = ctl::show(INFO, true);
        pda::form_draw();
    }

    fn fill_list(&mut self) {
        let Some(z) = self.zim.as_ref() else {
            return self.no_wiki(
                "**No wiki yet.**\n\nDownload one from Kiwix's library (library.kiwix.org on a computer): Wikipedia, Wiktionary, Wikivoyage and many more, as .zim files. Copy it to the card's PDA/appdata/wiki folder.\n\nFiles of up to 2 GB can be read.",
            );
        };
        let text = ctl::field_text(FIELD);
        if text.trim().is_empty() {
            self.rows.clear();
            let _ = ctl::set_items::<&str>(LIST, &[]);
            ctl::draw(LIST);
            let n = z.article_count(&mut self.file);
            return self.status(&n.map_or(String::new(), |n| format!("{} articles", n)));
        }
        self.rows = z.search(&mut self.file, &text, ROWS);
        let names: Vec<&str> = self.rows.iter().map(|e| e.title.as_str()).collect();
        let _ = ctl::set_items(LIST, &names);
        let _ = ctl::set_value(LIST, if self.rows.is_empty() { -1 } else { 0 });
        ctl::draw(LIST);
        self.status(if self.rows.is_empty() { "No title starts so" } else { "" });
    }

    fn article_screen(&mut self) {
        if self.screen == Screen::Article && !self.pics.is_shown() {
            return;
        }
        self.screen = Screen::Article;
        self.pics.forget();
        ctl::clear();
        let s = pda::screen();
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(0, 18, s.width, bottom() - 19), "", 0);
        let mut x = 1 + button(B_BACK, 1, "Back") + 4;
        x += button(B_SEARCH, x, "Search") + 4;
        self.status_label(x);
        pda::form_draw();
    }

    /// Shows the article at (ns, url), redirects followed; `remember` adds it to Back's list.
    fn show(&mut self, ns: u8, url: &str, part: usize, remember: bool) -> bool {
        let Some(z) = self.zim.as_ref() else { return false };
        let Some(e) = z.lookup(&mut self.file, ns, url) else {
            dialog::status(Some("Not in this wiki."), 0);
            return false;
        };
        let e = match z.resolve(&mut self.file, e) {
            Ok(e) => e,
            Err(err) => {
                pda::alert(AlertKind::Error, "Wiki", &why(err), "OK");
                return false;
            }
        };
        self.show_entry(e, part, remember)
    }

    fn show_entry(&mut self, e: Entry, part: usize, remember: bool) -> bool {
        let Some(z) = self.zim.as_ref() else { return false };
        let mime = z.mime_of(&e).to_string();
        if mime.starts_with("image/") {
            return self.picture(&e);
        }
        let body = match z.blob(&mut self.file, &e) {
            Ok(b) => b,
            Err(err) => {
                pda::alert(AlertKind::Error, "Wiki", &why(err), "OK");
                return false;
            }
        };
        let ns = [e.ns];
        let base = format!("zim:/{}/{}", core::str::from_utf8(&ns).unwrap_or("A"), e.url);
        let mut doc = if mime.starts_with("text/html") {
            webtext::html::to_doc(&base, &zim::tidy::tidy(&webtext::html::decode(&body, &mime)))
        } else if mime.starts_with("text/") {
            Doc::from_plain(String::new(), &String::from_utf8_lossy(&body))
        } else {
            dialog::status(Some("Not text: the app shows articles and pictures."), 0);
            return false;
        };
        drop(body);
        // the page's own h1 repeats the title
        if doc.blocks.first().is_some_and(|b| b.trim_start_matches("# ").trim() == webtext::doc::escape(&e.title)) {
            doc.blocks.remove(0);
        }
        if doc.blocks.is_empty() {
            doc.text("The article is empty.");
        }
        doc.title = e.title.clone();
        if remember {
            if self.history.len() >= HISTORY {
                self.history.remove(0);
            }
            self.history.push(Place { ns: e.ns, url: e.url.clone(), part });
        }
        let _ = fs::write("state.txt", format!("{}\n{}{}\n", self.file.0, e.ns as char, e.url));
        self.doc = doc;
        self.entry = Some(e);
        self.article_screen();
        pda::title(&self.doc.title);
        let parts = self.doc.parts().len();
        let part = part.min(parts - 1);
        if let Some(p) = self.history.last_mut() {
            p.part = part;
        }
        let _ = ctl::set_long_text(VIEW, &self.doc.part_text(part));
        ctl::draw(VIEW);
        self.status(&if parts > 1 { format!("Part {} of {}", part + 1, parts) } else { String::new() });
        true
    }

    fn picture(&mut self, e: &Entry) -> bool {
        let Some(z) = self.zim.as_ref() else { return false };
        let data = match z.blob(&mut self.file, e) {
            Ok(b) => b,
            Err(err) => {
                dialog::status(Some(&why(err)), 0);
                return false;
            }
        };
        if self.screen != Screen::Article {
            return false;
        }
        let title = self.doc.title.clone();
        let _ = ctl::set_text(STATUS, "");
        if let Err(w) = self.pics.show_bytes(&data, &[VIEW, B_BACK, B_SEARCH, STATUS], &title) {
            ctl::draw(STATUS);
            dialog::status(Some(&w), 0);
        }
        false
    }

    fn back(&mut self) {
        if self.pics.is_shown() {
            return self.pics.close();
        }
        self.history.pop();
        match self.history.last().cloned() {
            Some(p) => {
                self.show(p.ns, &p.url, p.part, false);
            }
            None => {
                self.show_search("");
            }
        }
    }

    fn main_page(&mut self) {
        let Some(z) = self.zim.as_ref() else { return };
        match z.main_page(&mut self.file) {
            Some(e) => {
                self.show_entry(e, 0, true);
            }
            None => dialog::status(Some("This wiki has no main page."), 0),
        }
    }

    fn random(&mut self) {
        let Some(z) = self.zim.as_ref() else { return };
        if let Some(e) = z.random(&mut self.file, random_u32()) {
            self.show_entry(e, 0, true);
        }
    }

    fn open(&mut self, name: &str) {
        self.file = File(name.to_string());
        self.history.clear();
        self.entry = None;
        self.zim = match Zim::open(&mut self.file) {
            Ok(z) => Some(z),
            Err(e) => {
                let msg = match e {
                    Error::NotZim => format!("{} is not a ZIM file.", name),
                    _ => format!("{} could not be read: {}", name, why(e)),
                };
                pda::alert(AlertKind::Error, "Wiki", &msg, "OK");
                None
            }
        };
        self.set_room();
        self.title = match self.zim.as_ref() {
            Some(z) => z.metadata(&mut self.file, "Title").filter(|t| !t.is_empty()).unwrap_or_else(|| name.trim_end_matches(".zim").to_string()),
            None => "Wiki".to_string(),
        };
        if self.zim.is_some() {
            let _ = fs::write("state.txt", format!("{}\n", name));
        }
    }

    fn link(&mut self, n: i32) {
        let Some(t) = ctl::link(VIEW, n) else { return };
        if let Some(p) = t.strip_prefix("p:").and_then(|p| p.parse::<usize>().ok()) {
            let parts = self.doc.parts().len();
            let _ = ctl::set_long_text(VIEW, &self.doc.part_text(p));
            ctl::draw(VIEW);
            if let Some(h) = self.history.last_mut() {
                h.part = p;
            }
            return self.status(&format!("Part {} of {}", p.min(parts - 1) + 1, parts));
        }
        let Some(u) = t.strip_prefix("l:").and_then(|i| i.parse::<usize>().ok()).and_then(|i| self.doc.links.get(i)).cloned() else {
            return;
        };
        let u = picview::target(&u).unwrap_or(&u).to_string();
        if let Some((ns, url)) = zim_link(&u) {
            self.show(ns, &url, 0, true);
        } else if u.starts_with("http:") || u.starts_with("https:") || u.starts_with("mailto:") || u.starts_with("geo:") {
            match pda::handoff::open(&u) {
                Ok(_) => {}
                Err(_) => dialog::status(Some("No app opens this link."), 0),
            }
        }
    }

    fn menu(&mut self, id: u16) {
        if self.pics.is_shown() {
            self.pics.close();
        }
        match id {
            M_MAIN => self.main_page(),
            M_RANDOM => self.random(),
            M_SEARCH => self.show_search(""),
            M_FIND if self.screen == Screen::Article => {
                let _ = ctl::find_bar(VIEW);
            }
            M_FIND => dialog::status(Some("Open an article first."), 0),
            M_COPY => match self.entry.as_ref() {
                Some(e) if self.screen == Screen::Article => {
                    dialog::clipboard_set(&e.title);
                    dialog::status(Some("Title copied"), 0);
                }
                _ => dialog::status(Some("Open an article first."), 0),
            },
            M_CHOOSE => {
                let l = wiki_files();
                if l.is_empty() {
                    return dialog::status(Some("No wikis in PDA/appdata/wiki."), 0);
                }
                let cur = l.iter().position(|n| *n == self.file.0);
                if let Some(i) = dialog::choose("Wikis", &l, cur) {
                    let name = l[i].clone();
                    self.open(&name);
                    self.show_search("");
                }
            }
            M_ABOUT => {
                let about = match self.zim.as_ref() {
                    Some(z) => {
                        let f = &mut self.file;
                        let mut t = format!("Wiki {}\n\n{}", VERSION, self.title);
                        if let Some(d) = z.metadata(f, "Description").filter(|d| !d.is_empty()) {
                            t.push_str(&format!(": {}", d));
                        }
                        if let Some(n) = z.article_count(f) {
                            t.push_str(&format!("\n{} articles", n));
                        }
                        if let Some(d) = z.metadata(f, "Date").filter(|d| !d.is_empty()) {
                            t.push_str(&format!(", {}", d));
                        }
                        if let Some(c) = z.metadata(f, "Creator").filter(|d| !d.is_empty()) {
                            t.push_str(&format!("\nBy {}", c));
                        }
                        t.push_str(&format!("\n\n{}\n\nReads Kiwix's ZIM files.", f.0));
                        t
                    }
                    None => format!("Wiki {}\n\nNo wiki open. Reads Kiwix's ZIM files.", VERSION),
                };
                pda::alert(AlertKind::Info, "About Wiki", &about, "OK");
            }
            _ => {}
        }
    }

    fn open_typed(&mut self) {
        let t = ctl::field_text(FIELD);
        if t.trim().is_empty() {
            return self.status("Type a title first");
        }
        let row = ctl::value(LIST).ok().filter(|v| *v >= 0).and_then(|v| self.rows.get(v as usize).cloned());
        // the title as typed if there is one, else the row chosen
        let exact = self.rows.iter().find(|e| e.title.eq_ignore_ascii_case(t.trim())).cloned();
        match exact.or(row) {
            Some(e) => self.open_row(e),
            None => self.status("No title starts so"),
        }
    }

    fn open_row(&mut self, e: Entry) {
        let Some(z) = self.zim.as_ref() else { return };
        match z.resolve(&mut self.file, e) {
            Ok(e) => {
                self.history.clear();
                self.show_entry(e, 0, true);
            }
            Err(err) => {
                pda::alert(AlertKind::Error, "Wiki", &why(err), "OK");
            }
        }
    }

    fn control(&mut self, id: u16, value: i32) {
        if self.pics.control(id) {
            return;
        }
        match (self.screen, id) {
            (Screen::Search, FIELD) => self.fill_list(),
            (Screen::Search, LIST) if value >= 0 => {
                if let Some(e) = self.rows.get(value as usize).cloned() {
                    self.open_row(e);
                }
            }
            (Screen::Search, B_OPEN) => self.open_typed(),
            (Screen::Search, B_MAIN) => {
                self.history.clear();
                self.main_page();
            }
            (Screen::Article, VIEW) if value > 0 => self.link(value),
            (Screen::Article, B_BACK) => self.back(),
            (Screen::Article, B_SEARCH) => self.show_search(""),
            _ => {}
        }
    }
}

impl App for Wiki {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Article", M_MAIN, "Main Page", Some('M')),
            ("Article", M_RANDOM, "Random Article", Some('R')),
            ("Article", M_SEARCH, "Search Titles", Some('S')),
            ("Article", M_FIND, "Find in Article...", Some('F')),
            ("Article", M_COPY, "Copy Title", None),
            ("Options", M_CHOOSE, "Wikis...", None),
            ("Options", M_ABOUT, "About Wiki", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let mut w = Wiki {
            screen: Screen::Search,
            file: File(String::new()),
            zim: None,
            title: "Wiki".to_string(),
            rows: Vec::new(),
            history: Vec::new(),
            entry: None,
            doc: Doc::default(),
            pics: picview::Viewer::new(PIC_VIEW, PIC_DONE),
        };
        if pda::api_version().1 < 46 {
            w.show_search("");
            w.no_wiki("This system is too old for Wiki: update it first.");
            return w;
        }
        let files = wiki_files();
        let state = fs::read_to_string("state.txt").unwrap_or_default();
        let mut lines = state.lines();
        let last = lines.next().unwrap_or("").trim().to_string();
        let place = lines.next().unwrap_or("").to_string();
        let pick = if files.contains(&last) { Some(last.clone()) } else { files.first().cloned() };
        if let Some(name) = pick {
            w.open(&name);
        }
        // back at the article last read
        let mut c = place.chars();
        if let (true, Some(ns), Some(_)) = (w.zim.is_some() && w.file.0 == last, c.next(), place.get(1..)) {
            let url = c.as_str().to_string();
            if !url.is_empty() && w.show(ns as u8, &url, 0, true) {
                return w;
            }
        }
        // else the main page, as Kiwix opens a wiki
        if w.zim.is_some() {
            w.main_page();
            if w.screen == Screen::Article {
                return w;
            }
        }
        w.show_search("");
        w
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }
}

pda::app!(Wiki);
