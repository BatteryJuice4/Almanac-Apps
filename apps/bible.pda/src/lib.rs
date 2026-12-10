//! Bible: translations on the card, read a chapter at a time (`docs/bible.md`).
//!
//! Translations are `.bible` files (`crates/bible`) in the card's `PDA/appdata/bible/`,
//! made on a computer by the Apps repo's `tools/mkbible` (`tools/getbibles.sh` makes the
//! KJV, WEB and BSB). The app reads them in parts with `fs::read_at` (revision 32).
//!
//! Screens: the chapter (Prev/Next, Go To, Search, the translation's popup), Go To (a
//! typed reference, or the books, then a book's chapters) and Search (words or a "quoted
//! phrase" in the whole Bible, a testament or the book being read).
//!
//! The app's files: `*.bible` (translations, copied in), `state.txt` (`key=value` lines:
//! `bible` the file in use, `place` a book's code and a chapter, `search` the last
//! search, `scope` its scope).
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, style, Kind, Rect};
use pda::dialog;
use pda::fs;
use pda::{AlertKind, App, Event, Font, Key};

use bible::books::Group;
use bible::markup::{notes, verse_text};
use bible::search::{self, Index, Query};
use bible::{refs, render, Bible, Source};

const VIEW: u16 = 1;
const B_GOTO: u16 = 2;
const B_PREV: u16 = 3;
const B_NEXT: u16 = 4;
const B_SEARCH: u16 = 5;
const P_BIBLE: u16 = 6;
const FIELD: u16 = 7;
const B_GO: u16 = 8;
const B_CANCEL: u16 = 9;
const P_SCOPE: u16 = 10;
const STATUS: u16 = 11;
const INFO: u16 = 12;

const M_GOTO: u16 = 1;
const M_SEARCH: u16 = 2;
const M_FIND: u16 = 3;
const M_COPY: u16 = 4;
const M_ABOUT: u16 = 5;

const RESULTS: usize = 100;
const GROUPS: [&str; 4] = ["Old Testament", "Deuterocanon", "New Testament", "Other Books"];
const SCOPES: [&str; 4] = ["Whole Bible", "Old Testament", "New Testament", "This Book"];

struct File(String);

impl Source for File {
    fn read(&mut self, off: u32, len: usize) -> Option<Vec<u8>> {
        let mut buf = alloc::vec![0u8; len];
        let mut got = 0;
        while got < len {
            match fs::read_at(&self.0, off + got as u32, &mut buf[got..]) {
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
    Read,
    Books,
    Chapters,
    Search,
}

struct BibleApp {
    screen: Screen,
    files: Vec<String>,
    file: File,
    bible: Option<Bible>,
    index: Option<Index>,
    /// The chapter shown (its index in the file).
    chapter: usize,
    /// The chapter's text, for its footnotes and verses.
    text: Vec<u8>,
    /// Search results: verse numbers across the file.
    results: Vec<u32>,
    last_search: String,
    scope: usize,
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 12;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

fn bible_files() -> Vec<String> {
    let mut l: Vec<String> = fs::list().into_iter().filter(|n| n.ends_with(".bible")).collect();
    l.sort();
    l
}

fn state() -> Vec<(String, String)> {
    fs::read_to_string("state.txt")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('=').map(|(k, v)| (k.to_string(), v.to_string())))
        .collect()
}

fn state_get(s: &[(String, String)], k: &str) -> String {
    s.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone()).unwrap_or_default()
}

impl BibleApp {
    fn bible(&self) -> Option<&Bible> {
        self.bible.as_ref()
    }

    fn abbr(&self, name: &str) -> String {
        name.trim_end_matches(".bible").to_uppercase()
    }

    fn save(&self) {
        let Some(b) = self.bible() else { return };
        let book = &b.books[b.book_of(self.chapter)];
        let place = format!("{} {}", book.code, b.chapters[self.chapter].number);
        let _ = fs::write(
            "state.txt",
            format!("bible={}\nplace={}\nsearch={}\nscope={}\n", self.file.0, place, self.last_search, self.scope),
        );
    }

    /// The reference of a chapter ("John 3"), or of a verse.
    fn reference(&self, chapter: usize, verse: Option<&str>) -> String {
        let Some(b) = self.bible() else { return String::new() };
        let book = &b.books[b.book_of(chapter)];
        let n = b.chapters[chapter].number;
        match verse {
            Some(v) => format!("{} {}:{}", book.short, n, v),
            None if book.chapters == 1 && n == 1 => book.short.clone(),
            None => format!("{} {}", book.short, n),
        }
    }

    /// Opens a translation, keeping the place by its book and chapter.
    fn open(&mut self, name: &str, place: &str) -> bool {
        self.file = File(name.to_string());
        self.bible = Bible::open(&mut self.file);
        self.index = None;
        let Some(b) = self.bible.as_ref() else {
            pda::alert(AlertKind::Error, "Bible", &format!("{} is not a Bible file, or one made for a newer Bible app.", name), "OK");
            return false;
        };
        self.index = Index::open(b, &mut self.file);
        let mut it = place.split_whitespace();
        let (code, num) = (it.next().unwrap_or(""), it.next().and_then(|n| n.parse::<u16>().ok()).unwrap_or(1));
        self.chapter = match b.book(code) {
            Some(bk) => b.chapter(bk, num).unwrap_or(b.books[bk].first as usize),
            None => b.book("JHN").and_then(|bk| b.chapter(bk, 1)).unwrap_or(0),
        };
        true
    }

    fn status_label(&self, x: i32) {
        let s = pda::screen();
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, bottom() + 4, s.width - x - 2, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
    }

    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    /// A screen with only a message (no translations, or a system too old).
    fn message(&mut self, msg: &str) {
        ctl::clear();
        let s = pda::screen();
        pda::title("Bible");
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, 26, s.width - 16, bottom() - 30), "", 0);
        let _ = ctl::set_long_text(INFO, msg);
        pda::form_draw();
    }

    // ---- reading ----

    fn show_read(&mut self) {
        self.screen = Screen::Read;
        ctl::clear();
        let s = pda::screen();
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(0, 18, s.width, bottom() - 19), "", 0);
        let mut x = 1;
        x += button(B_GOTO, x, "Go To") + 3;
        x += button(B_PREV, x, "<") + 3;
        x += button(B_NEXT, x, ">") + 3;
        button(B_SEARCH, x, "Search");
        let names: Vec<String> = self.files.iter().map(|f| self.abbr(f)).collect();
        let cur = self.files.iter().position(|f| *f == self.file.0).unwrap_or(0);
        let w = names.iter().map(|n| pda::text_width(Font::Std, n)).max().unwrap_or(20) + 18;
        let _ = ctl::add(P_BIBLE, Kind::Popup, Rect::new(s.width - w - 1, bottom() + 3, w, Font::Std.height() + 2), &names[cur], 0);
        let _ = ctl::set_items(P_BIBLE, &names);
        let _ = ctl::set_value(P_BIBLE, cur as i32);
        self.load_chapter();
        pda::form_draw();
    }

    fn load_chapter(&mut self) {
        let Some(b) = self.bible.as_ref() else { return };
        self.text = b.text(&mut self.file, self.chapter).unwrap_or_default();
        let title = self.reference(self.chapter, None);
        pda::title(&title);
        let md = render::chapter(&self.text, "");
        let _ = ctl::set_long_text(VIEW, &md);
        let last = b.chapters.len() - 1;
        let _ = ctl::show(B_PREV, self.chapter > 0);
        let _ = ctl::show(B_NEXT, self.chapter < last);
        self.save();
    }

    fn go(&mut self, chapter: usize, verse: Option<u16>) {
        self.chapter = chapter;
        if self.screen != Screen::Read {
            self.show_read();
        } else {
            self.load_chapter();
            pda::form_draw();
        }
        if let Some(v) = verse {
            self.show_verse(v);
        }
    }

    /// Scrolls to a verse and highlights its first words.
    fn show_verse(&mut self, n: u16) {
        let Some(b) = self.bible.as_ref() else { return };
        let vs = b.verses(&mut self.file, self.chapter);
        let Some(v) = vs.iter().find(|v| v.label.has(n)) else { return };
        let t = verse_text(&self.text, v.offset as usize);
        // its first words: enough to be found, a whole word at the end
        let mut end = t.len();
        if end > 40 {
            end = t[..40].rfind(' ').unwrap_or(40);
            while !t.is_char_boundary(end) {
                end -= 1;
            }
        }
        if end > 0 {
            let _ = ctl::find(VIEW, &t[..end], ctl::Find::Here);
            ctl::draw(VIEW);
        }
    }

    fn step(&mut self, d: i32) {
        let Some(b) = self.bible.as_ref() else { return };
        let n = self.chapter as i32 + d;
        if n >= 0 && (n as usize) < b.chapters.len() {
            self.go(n as usize, None);
        }
    }

    fn scroll(&mut self, pages: i32) {
        let h = bottom() - 19 - Font::Std.height();
        let top = ctl::value(VIEW).unwrap_or(0);
        let _ = ctl::set_value(VIEW, (top + pages * h).max(0));
        ctl::draw(VIEW);
    }

    fn verse_link(&mut self, label: &str) {
        let r = self.reference(self.chapter, Some(label));
        let Some(n) = bible::markup::Label::parse(label) else { return };
        let Some(b) = self.bible.as_ref() else { return };
        let vs = b.verses(&mut self.file, self.chapter);
        let Some(v) = vs.iter().find(|v| v.label == n) else { return };
        let text = verse_text(&self.text, v.offset as usize);
        let items = ["Copy", "Compare"];
        match dialog::choose(&r, &items, None) {
            Some(0) => {
                let abbr = self.abbr(&self.file.0);
                dialog::clipboard_set(&format!("{} {} ({})", text, r, abbr));
                dialog::status(Some("Verse copied"), 0);
            }
            Some(1) => self.compare(n.num),
            _ => {}
        }
    }

    /// This verse in every translation on the card.
    fn compare(&mut self, verse: u16) {
        let Some(b) = self.bible.as_ref() else { return };
        let book = b.books[b.book_of(self.chapter)].code.clone();
        let num = b.chapters[self.chapter].number;
        let mut out = String::new();
        for f in self.files.clone() {
            let mut src = File(f.clone());
            let Some(o) = Bible::open(&mut src) else { continue };
            let found = o.book(&book).and_then(|bk| o.chapter(bk, num)).and_then(|ch| {
                let t = o.text(&mut src, ch)?;
                let v = o.verses(&mut src, ch).into_iter().find(|v| v.label.has(verse))?;
                Some(verse_text(&t, v.offset as usize))
            });
            out.push_str("**");
            render::escape(&mut out, &self.abbr(&f));
            out.push_str("** ");
            render::escape(&mut out, found.as_deref().unwrap_or("(not in this translation)"));
            out.push_str("\n\n");
        }
        let r = self.reference(self.chapter, Some(&verse.to_string()));
        pda::alert(AlertKind::Info, &r, &strip_marks(&out), "OK");
    }

    fn note_link(&mut self, n: &str) {
        let Ok(i) = n.parse::<usize>() else { return };
        let ns = notes(&self.text);
        if let Some(t) = ns.get(i.wrapping_sub(1)) {
            pda::alert(AlertKind::Info, "Note", &String::from_utf8_lossy(t), "OK");
        }
    }

    // ---- Go To ----

    fn show_books(&mut self) {
        let Some(b) = self.bible.as_ref() else { return };
        let md = render::book_list(b, &GROUPS);
        self.screen = Screen::Books;
        ctl::clear();
        let s = pda::screen();
        pda::title("Go To");
        let fh = Font::Std.height() + 4;
        let _ = ctl::field(FIELD, Rect::new(4, 21, s.width - 8, fh), 40, "", 0);
        let _ = ctl::set_hint(FIELD, "A reference: jn 3:16");
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(0, 23 + fh, s.width, bottom() - 24 - fh), "", 0);
        let _ = ctl::set_long_text(VIEW, &md);
        let mut x = 1;
        x += button(B_GO, x, "Go") + 3;
        let _ = ctl::set_style(B_GO, style::BUTTON_DEFAULT);
        x += button(B_CANCEL, x, "Cancel") + 4;
        self.status_label(x);
        let _ = ctl::focus(FIELD);
        pda::form_draw();
    }

    fn show_chapters(&mut self, book: usize) {
        let Some(b) = self.bible.as_ref() else { return };
        if b.books[book].chapters == 1 {
            return self.go(b.books[book].first as usize, None);
        }
        let md = render::chapter_grid(b, book, &b.books[book].short);
        self.screen = Screen::Chapters;
        let _ = ctl::set_long_text(VIEW, &md);
        ctl::draw(VIEW);
        self.status("Choose a chapter");
    }

    fn go_typed(&mut self) {
        let t = ctl::field_text(FIELD);
        let Some(b) = self.bible.as_ref() else { return };
        if t.trim().is_empty() {
            return self.status("Type a reference or choose a book");
        }
        let Some(r) = refs::parse(&b.books, &t) else {
            return self.status("No such book");
        };
        let Some(ch) = b.chapter(r.book, r.chapter) else {
            return self.status(&format!("{} has {} chapters", b.books[r.book].short, b.books[r.book].chapters));
        };
        self.go(ch, (r.verse > 0).then_some(r.verse));
    }

    // ---- Search ----

    fn show_search(&mut self) {
        self.screen = Screen::Search;
        ctl::clear();
        let s = pda::screen();
        pda::title("Search");
        let fh = Font::Std.height() + 4;
        let _ = ctl::field(FIELD, Rect::new(4, 21, s.width - 8, fh), 60, &self.last_search, 0);
        let _ = ctl::set_style(FIELD, style::FIELD_SEARCH);
        let _ = ctl::set_hint(FIELD, "Words, or a \"phrase\"");
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(0, 23 + fh, s.width, bottom() - 24 - fh), "", 0);
        let mut x = 1;
        x += button(B_GO, x, "Search") + 3;
        let _ = ctl::set_style(B_GO, style::BUTTON_DEFAULT);
        x += button(B_CANCEL, x, "Back") + 3;
        let w = SCOPES.iter().map(|n| pda::text_width(Font::Std, n)).max().unwrap_or(40) + 18;
        let _ = ctl::add(P_SCOPE, Kind::Popup, Rect::new(x, bottom() + 3, w, Font::Std.height() + 2), SCOPES[self.scope], 0);
        let _ = ctl::set_items(P_SCOPE, &SCOPES);
        let _ = ctl::set_value(P_SCOPE, self.scope as i32);
        self.status_label(x + w + 2);
        let _ = ctl::focus(FIELD);
        pda::form_draw();
        if self.index.is_none() {
            let _ = ctl::set_long_text(VIEW, "This translation has no search index: convert it again with a newer mkbible.");
            ctl::draw(VIEW);
        } else if !self.last_search.is_empty() {
            self.run_search();
        }
    }

    /// The verses (numbered across the file) the scope covers.
    fn scope_range(&self) -> (u32, u32) {
        let Some(b) = self.bible() else { return (0, 0) };
        let range = |pick: &dyn Fn(Group) -> bool| {
            let mut lo = u32::MAX;
            let mut hi = 0;
            for bk in b.books.iter().filter(|bk| pick(bk.group)) {
                let first = &b.chapters[bk.first as usize];
                let last = &b.chapters[(bk.first + bk.chapters as u32 - 1) as usize];
                lo = lo.min(first.first_verse);
                hi = hi.max(last.first_verse + last.verses as u32);
            }
            if lo == u32::MAX { (1, 0) } else { (lo, hi.saturating_sub(1)) }
        };
        match self.scope {
            1 => range(&|g| g == Group::Old),
            2 => range(&|g| g == Group::New),
            3 => {
                let bk = &b.books[b.book_of(self.chapter)];
                let first = &b.chapters[bk.first as usize];
                let last = &b.chapters[(bk.first + bk.chapters as u32 - 1) as usize];
                (first.first_verse, (last.first_verse + last.verses as u32).saturating_sub(1))
            }
            _ => (0, u32::MAX),
        }
    }

    fn run_search(&mut self) {
        let q = ctl::field_text(FIELD);
        let query = Query::parse(&q);
        if query.is_empty() {
            return self.status("Type words to find");
        }
        self.last_search = q.trim().to_string();
        let (from, to) = self.scope_range();
        let (Some(b), Some(ix)) = (self.bible.as_ref(), self.index.as_ref()) else { return };
        let (hits, more) = search::search(b, ix, &mut self.file, &query, from, to, RESULTS);
        let mut md = String::new();
        let mut cached: Option<(usize, Vec<u8>)> = None;
        for &v in &hits {
            let Some((ch, verse)) = b.verse_at(&mut self.file, v) else { continue };
            if cached.as_ref().map(|c| c.0) != Some(ch) {
                cached = b.text(&mut self.file, ch).map(|t| (ch, t));
            }
            let text = cached.as_ref().map(|c| verse_text(&c.1, verse.offset as usize)).unwrap_or_default();
            let bk = &b.books[b.book_of(ch)];
            let r = format!("{} {}:{}", bk.short, b.chapters[ch].number, verse.label);
            render::result(&mut md, &r, v, &text);
            if md.len() > 30_000 {
                break; // a text view holds 32 KB
            }
        }
        let n = hits.len();
        let head = if n == 0 {
            "Nothing found.".to_string()
        } else if more {
            format!("The first {} verses:", n)
        } else {
            format!("{} verse{}:", n, if n == 1 { "" } else { "s" })
        };
        md.insert_str(0, &format!("{}\n\n", head));
        self.results = hits;
        let _ = ctl::set_long_text(VIEW, &md);
        ctl::draw(VIEW);
        self.status("");
        self.save();
    }

    fn open_result(&mut self, v: u32) {
        let Some(b) = self.bible.as_ref() else { return };
        let Some((ch, verse)) = b.verse_at(&mut self.file, v) else { return };
        self.go(ch, Some(verse.label.num));
    }

    // ---- events ----

    fn link(&mut self, value: i32) {
        let Some(t) = ctl::link(VIEW, value) else { return };
        let (kind, arg) = t.split_once(':').unwrap_or(("", ""));
        let arg = arg.to_string();
        match (self.screen, kind) {
            (Screen::Read, "v") => self.verse_link(&arg),
            (Screen::Read, "n") => self.note_link(&arg),
            (Screen::Books, "b") => {
                if let Ok(i) = arg.parse() {
                    self.show_chapters(i);
                }
            }
            (Screen::Chapters, "c") => {
                if let Ok(i) = arg.parse() {
                    self.go(i, None);
                }
            }
            (Screen::Search, "r") => {
                if let Ok(v) = arg.parse() {
                    self.open_result(v);
                }
            }
            _ => {}
        }
    }

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (_, VIEW) if value > 0 => self.link(value),
            (Screen::Read, B_GOTO) => self.show_books(),
            (Screen::Read, B_PREV) => self.step(-1),
            (Screen::Read, B_NEXT) => self.step(1),
            (Screen::Read, B_SEARCH) => self.show_search(),
            (Screen::Read, P_BIBLE) if value >= 0 => self.switch(value as usize),
            (Screen::Books | Screen::Chapters, B_GO) => self.go_typed(),
            (Screen::Books, B_CANCEL) => self.show_read(),
            (Screen::Chapters, B_CANCEL) => self.show_books(),
            (Screen::Search, B_GO) => self.run_search(),
            (Screen::Search, B_CANCEL) => self.show_read(),
            (Screen::Search, P_SCOPE) if value >= 0 => {
                self.scope = value as usize;
                if !ctl::field_text(FIELD).trim().is_empty() {
                    self.run_search();
                }
            }
            _ => {}
        }
    }

    fn switch(&mut self, i: usize) {
        let Some(name) = self.files.get(i).cloned() else { return };
        if name == self.file.0 {
            return;
        }
        let place = self.bible().map(|b| format!("{} {}", b.books[b.book_of(self.chapter)].code, b.chapters[self.chapter].number)).unwrap_or_default();
        let top = ctl::value(VIEW).unwrap_or(0);
        if self.open(&name, &place) {
            self.load_chapter();
            ctl::draw(VIEW);
            let _ = ctl::set_value(VIEW, top); // about the same place in the chapter
            ctl::draw(VIEW);
        }
    }

    fn menu(&mut self, id: u16) {
        if self.bible.is_none() && id != M_ABOUT {
            return;
        }
        match id {
            M_GOTO => self.show_books(),
            M_SEARCH => self.show_search(),
            M_FIND if self.screen == Screen::Read => {
                let _ = ctl::find_bar(VIEW);
            }
            M_FIND => dialog::status(Some("Open a chapter first."), 0),
            M_COPY if self.screen == Screen::Read => {
                let Some(b) = self.bible.as_ref() else { return };
                let mut out = String::new();
                for v in b.verses(&mut self.file, self.chapter) {
                    out.push_str(&format!("{} {}\n", v.label, verse_text(&self.text, v.offset as usize)));
                }
                out.push_str(&format!("({} {})\n", self.reference(self.chapter, None), self.abbr(&self.file.0)));
                dialog::clipboard_set(&out);
                dialog::status(Some("Chapter copied"), 0);
            }
            M_COPY => dialog::status(Some("Open a chapter first."), 0),
            M_ABOUT => {
                let about = match self.bible() {
                    Some(b) => {
                        let mut t = format!("Bible 1.0\n\n{}", b.about("title"));
                        for k in ["copyright", "source"] {
                            if !b.about(k).is_empty() {
                                t.push_str("\n\n");
                                t.push_str(b.about(k));
                            }
                        }
                        t
                    }
                    None => "Bible 1.0".to_string(),
                };
                pda::alert(AlertKind::Info, "About Bible", &about, "OK");
            }
            _ => {}
        }
    }
}

/// An alert's text is plain: the Markdown's marks off.
fn strip_marks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut esc = false;
    for c in s.chars() {
        if esc {
            out.push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c != '*' {
            out.push(c);
        }
    }
    out.trim().to_string()
}

impl App for BibleApp {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Bible", M_GOTO, "Go To...", Some('G')),
            ("Bible", M_SEARCH, "Search...", Some('S')),
            ("Bible", M_FIND, "Find in Chapter...", Some('F')),
            ("Bible", M_COPY, "Copy Chapter", None),
            ("Options", M_ABOUT, "About Bible", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let mut a = BibleApp {
            screen: Screen::Read,
            files: Vec::new(),
            file: File(String::new()),
            bible: None,
            index: None,
            chapter: 0,
            text: Vec::new(),
            results: Vec::new(),
            last_search: String::new(),
            scope: 0,
        };
        if pda::api_version().1 < 32 {
            a.message("This system is too old for Bible: update it first.");
            return a;
        }
        a.files = bible_files();
        let st = state();
        a.last_search = state_get(&st, "search");
        a.scope = state_get(&st, "scope").parse().unwrap_or(0).min(SCOPES.len() - 1);
        let last = state_get(&st, "bible");
        let pick = if a.files.contains(&last) { Some(last) } else { a.files.first().cloned() };
        match pick {
            Some(name) if a.open(&name, &state_get(&st, "place")) => a.show_read(),
            _ => a.message(
                "**No Bible yet.**\n\nCopy a translation (a .bible file) to the card's PDA/appdata/bible folder. The Almanac Apps' getbibles tool makes the King James Version, the World English Bible and the Berean Standard Bible.",
            ),
        }
        a
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Menu(id) => self.menu(id),
            Event::KeyDown(Key::Up) if self.screen == Screen::Read => self.scroll(-1),
            Event::KeyDown(Key::Down) if self.screen == Screen::Read => self.scroll(1),
            Event::KeyDown(Key::Left) if self.screen == Screen::Read => self.step(-1),
            Event::KeyDown(Key::Right) if self.screen == Screen::Read => self.step(1),
            _ => {}
        }
    }
}

pda::app!(BibleApp);
