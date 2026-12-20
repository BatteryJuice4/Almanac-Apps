//! Bible: translations on the card, read a chapter at a time (`docs/bible.md`).
//!
//! Translations are `.bible` files (`crates/bible`) in the card's `PDA/appdata/bible/`,
//! made on a computer by the Apps repo's `tools/mkbible` (`tools/getbibles.sh` makes the
//! KJV, WEB and BSB). The app reads them in parts with `fs::read_at` (revision 32).
//!
//! Screens: the chapter (Prev/Next, Go To, Search, the translation's popup), Go To (a
//! typed reference, or the books, then a book's chapters), Search (words or a "quoted
//! phrase" in the whole Bible, a testament or the book being read), a note, and
//! Bookmarks (bookmarks, highlights and notes). A tap on a verse number opens its menu:
//! Bookmark, Highlight, Note, Copy, Compare. On systems from revision 35 verse numbers are
//! small and raised, poetry is indented, the words of Jesus are red on colour screens and
//! highlights show (`render::chapter_styled`).
//!
//! Listen plays a recording of the chapter and those after it (pda.h revision 53's player):
//! recordings are folders of `PDA/music/Bible/`, a file a chapter, matched by their names
//! (`crates/bible/src/audio.rs`; `tools/getaudio.sh` fetches public-domain ones). The page
//! follows the recording while the chapter screen shows.
//!
//! The app's files: `*.bible` (translations, copied in), `state.txt` (`key=value` lines:
//! `bible` the file in use, `place` a book's code and a chapter, `search` the last
//! search, `scope` its scope, `audio` the recording chosen), `marks.txt` (bookmarks and highlights) and `notes-BOOK.md`
//! (notes), both in `crates/bible/src/marks.rs`'s formats.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use pda::ctl::{self, style, Kind, Rect};
use pda::dialog;
use pda::fs;
use pda::{AlertKind, App, Event, Font, Key};

use bible::books::Group;
use bible::markup::{notes, verse_text};
use bible::marks::{self, Kind as MarkKind, Marks, Place};
use bible::plans::{self, Day, Progress, Reading};
use bible::xref::{XRef, Xrefs};
use bible::search::{self, Index, Query};
use bible::convert::{self, Import, Step, Store};
use bible::audio::{self, Recording};
use bible::{refs, render, Bible, Source};
use pda::media::{self, News as MediaNews};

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
const B_DELETE: u16 = 13;

const M_GOTO: u16 = 1;
const M_SEARCH: u16 = 2;
const M_FIND: u16 = 3;
const M_COPY: u16 = 4;
const M_ABOUT: u16 = 5;
const M_MARKS: u16 = 6;
const M_IMPORT: u16 = 7;
const M_DELETE: u16 = 8;
const M_TODAY: u16 = 9;
const B_PLAN: u16 = 15;
const B_DONE: u16 = 16;
const VIEW2: u16 = 17;
const M_SIDE: u16 = 10;
const M_LISTEN: u16 = 11;
const M_STOP: u16 = 12;
const M_RECORDING: u16 = 13;
const B_IMPORT: u16 = 14;
/// Heap for the search index's lists while importing (`convert.rs`): the app heap is
/// 1.5 MB on the smallest device, and an import peaks at about this plus 160 KB.
const IMPORT_BUDGET: u32 = 640 * 1024;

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
    Note,
    Marks,
    Message,
    Today,
    Xrefs,
}

/// The app's folder as the importer's store (`pda.h` revision 36's calls).
struct Folder;

impl Store for Folder {
    fn size(&mut self, name: &str) -> Option<u32> {
        fs::size(name).ok().map(|n| n as u32)
    }
    fn read(&mut self, name: &str, off: u32, len: usize) -> Option<Vec<u8>> {
        File(name.to_string()).read(off, len)
    }
    fn write(&mut self, name: &str, data: &[u8]) -> bool {
        fs::write(name, data).is_ok()
    }
    fn append(&mut self, name: &str, data: &[u8]) -> bool {
        fs::append(name, data).is_ok()
    }
    fn rename(&mut self, from: &str, to: &str) -> bool {
        let _ = fs::remove(to);
        fs::rename(from, to).is_ok()
    }
    fn remove(&mut self, name: &str) {
        let _ = fs::remove(name);
    }
}

/// A name for a translation's file from its abbreviation: "web.bible".
fn file_name(abbr: &str) -> String {
    let stem: String = abbr.chars().filter(|c| c.is_ascii_alphanumeric()).take(20).collect::<String>().to_ascii_lowercase();
    format!("{}.bible", if stem.is_empty() { "imported" } else { &stem })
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
    marks: Marks,
    /// The notes of the book being read: (chapter, verse, text).
    notes: Vec<(u16, u16, String)>,
    notes_book: String,
    /// The verse a note is being written for.
    note_at: Option<Place>,
    /// Marks listed on the Bookmarks screen, by link number.
    listed: Vec<Place>,
    /// The reading plan followed, its days, and the day shown on Today.
    progress: Progress,
    plan: Vec<Day>,
    plan_day: u32,
    /// Readings listed on Today, by link number.
    readings: Vec<Reading>,
    /// The translation shown beside this one (side by side), if any.
    file2: File,
    bible2: Option<Bible>,
    /// The text view whose link was tapped.
    link_view: u16,
    /// Cross-references (xref.bin), opened when first wanted; those listed.
    xrefs: Option<Xrefs>,
    xref_list: Vec<XRef>,
    /// The verse to go back to from Cross-References.
    back_verse: u16,
    /// Listening: the recording chosen (its folder name), and the chapters playing, in
    /// the order queued (book code, chapter).
    recording: String,
    playing: Vec<(&'static str, u16)>,
}

/// Two text views fit side by side from this width; narrower, verses are interleaved.
const WIDE: i32 = 320;

fn today() -> String {
    let d = pda::time::datetime(pda::time::now());
    format!("{:04}-{:02}-{:02}", d.year, d.month, d.day)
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
            format!(
                "bible={}\nplace={}\nsearch={}\nscope={}\nsecond={}\naudio={}\n",
                self.file.0, place, self.last_search, self.scope, self.file2.0, self.recording
            ),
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
        self.load_plan();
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
        self.screen = Screen::Message;
        ctl::clear();
        let s = pda::screen();
        pda::title("Bible");
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, 26, s.width - 16, bottom() - 30), "", 0);
        let _ = ctl::set_long_text(INFO, msg);
        if pda::api_version().1 >= 36 && !convert::sources(&mut Folder, &fs::list()).is_empty() {
            button(B_IMPORT, 1, "Import...");
        }
        pda::form_draw();
    }

    fn no_bible(&mut self) {
        self.message(
            "**No Bible yet.**\n\nCopy a translation to the card's PDA/appdata/bible folder: a .bible file (the Almanac Apps' getbibles tool makes the King James Version, the World English Bible and the Berean Standard Bible), or a translation in USFM, USX, OSIS, Zefania or VPL, or a zip of it (such as eBible.org's), then choose Import.",
        );
    }

    // ---- importing ----

    fn import(&mut self) {
        if pda::api_version().1 < 36 {
            pda::alert(AlertKind::Error, "Import", "Importing needs a newer system (revision 36): update it first.", "OK");
            return;
        }
        let names = fs::list();
        let srcs = convert::sources(&mut Folder, &names);
        if srcs.is_empty() {
            pda::alert(
                AlertKind::Info,
                "Import",
                "Copy a translation to the card's PDA/appdata/bible folder first: USFM files (.usfm or .sfm), USX files, an OSIS or Zefania XML file, a VPL text (one verse a line), or a zip of any of them such as eBible.org's.",
                "OK",
            );
            return;
        }
        let used: Vec<String> = {
            let mut v: Vec<String> = srcs.iter().map(|s| s.file().to_string()).collect();
            v.dedup();
            v
        };
        // what the files say about themselves (OSIS and Zefania headers, a USX bundle's
        // metadata.xml); else the file's name ("engwebp_usfm.zip": "engwebp")
        let found = convert::describe(&mut Folder, &names, &srcs);
        let guess = if !found.title.is_empty() {
            found.title.clone()
        } else if srcs[0].kind.is_usfm() && !used[0].to_ascii_lowercase().ends_with(".zip") {
            String::new()
        } else {
            let n = used[0].as_str();
            let stem = n.rsplit_once('.').map(|(a, _)| a).unwrap_or(n);
            ["_usfm", "_usx", "_vpl", "_osis", ".osis", "_zefania", ".zefania"].iter().fold(stem.to_string(), |s, t| s.trim_end_matches(t).to_string())
        };
        let Some(title) = dialog::prompt("Import", "Title:", &guess, dialog::Input::Text, 60) else { return };
        let title = title.trim().to_string();
        if title.is_empty() {
            return;
        }
        let first: String = title.split_whitespace().filter_map(|w| w.chars().next()).filter(|c| c.is_alphanumeric()).collect::<String>().to_uppercase();
        let abbr0 = if !found.abbr.is_empty() && title == found.title {
            found.abbr.chars().take(8).collect()
        } else if first.len() >= 2 {
            first.chars().take(5).collect()
        } else {
            title.chars().filter(|c| c.is_ascii_alphanumeric()).take(5).collect::<String>().to_uppercase()
        };
        let Some(abbr) = dialog::prompt("Import", "Abbreviation:", &abbr0, dialog::Input::Text, 8) else { return };
        let abbr = abbr.trim().to_string();
        let out = file_name(&abbr);
        if fs::size(&out).is_ok() && pda::alert(AlertKind::Confirm, "Import", &format!("Replace {}?", out), "Replace|Cancel") != Some(0) {
            return;
        }
        let date = today();
        let src_names = used.join(", ");
        let mut about = vec![("title", title.as_str()), ("abbr", abbr.as_str()), ("source", src_names.as_str()), ("converted", date.as_str())];
        if !found.lang.is_empty() {
            about.push(("lang", found.lang.as_str()));
        }
        if !found.copyright.is_empty() {
            about.push(("copyright", found.copyright.as_str()));
        }
        let mut imp = Import::new(&mut Folder, srcs, &about, &out);
        dialog::progress_open("Import", "Looking at the files");
        let mut shown = (u32::MAX, String::new());
        let result = loop {
            match imp.step(&mut Folder, IMPORT_BUDGET) {
                Step::Working(p, what) => {
                    let msg = if what != shown.1 { Some(what.as_str()) } else { None };
                    if (p != shown.0 || msg.is_some()) && !dialog::progress_set(p, msg) {
                        convert::clean(&mut Folder);
                        break None;
                    }
                    shown = (p, what);
                }
                Step::Done => break Some(Ok(())),
                Step::Failed(why) => break Some(Err(why)),
            }
        };
        dialog::progress_close();
        match result {
            None => dialog::status(Some("Import cancelled"), 0),
            Some(Err(why)) => {
                pda::alert(AlertKind::Error, "Import", &why, "OK");
            }
            Some(Ok(())) => {
                let mut msg = format!("{}: {} books, {} verses.", title, imp.books(), imp.verses());
                if !imp.skipped.is_empty() {
                    msg.push_str(&format!(" {} files weren't books and were left out.", imp.skipped.len()));
                }
                msg.push_str(" Remove the files it was made from?");
                if pda::alert(AlertKind::Confirm, "Imported", &msg, "Remove|Keep") == Some(0) {
                    for n in &used {
                        let _ = fs::remove(n);
                    }
                }
                self.files = bible_files();
                let place = self.bible().map(|b| format!("{} {}", b.books[b.book_of(self.chapter)].code, b.chapters[self.chapter].number)).unwrap_or_default();
                if self.open(&out, &place) {
                    self.show_read();
                }
            }
        }
    }

    fn delete_translation(&mut self) {
        let name = self.file.0.clone();
        let title = self.bible().map(|b| b.about("title").to_string()).unwrap_or_default();
        if pda::alert(AlertKind::Warning, "Delete Translation", &format!("Delete {} ({}) from the card? Bookmarks, highlights and notes stay.", title, name), "Delete|Cancel") != Some(0) {
            return;
        }
        let _ = fs::remove(&name);
        self.files = bible_files();
        self.bible = None;
        self.index = None;
        match self.files.first().cloned() {
            Some(n) if self.open(&n, "") => self.show_read(),
            _ => {
                self.file = File(String::new());
                self.no_bible();
            }
        }
    }

    // ---- reading ----

    fn show_read(&mut self) {
        self.screen = Screen::Read;
        ctl::clear();
        let s = pda::screen();
        if self.bible2.is_some() && s.width >= WIDE {
            let half = s.width / 2;
            let _ = ctl::add(VIEW, Kind::TextView, Rect::new(0, 18, half - 2, bottom() - 19), "", 0);
            let _ = ctl::add(VIEW2, Kind::TextView, Rect::new(half + 2, 18, s.width - half - 2, bottom() - 19), "", 0);
        } else {
            let _ = ctl::add(VIEW, Kind::TextView, Rect::new(0, 18, s.width, bottom() - 19), "", 0);
        }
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
        let last = b.chapters.len() - 1;
        let title = self.reference(self.chapter, None);
        pda::title(&title);
        let md = match self.second_chapter() {
            Some(t2) if pda::screen().width >= WIDE => {
                let md2 = if pda::api_version().1 >= 35 {
                    render::chapter_styled(&t2.1, "", render::Style { red: true, italic: true, marks: &[], notes: &[] })
                } else {
                    render::chapter(&t2.1, "")
                };
                let mut head = String::from("**");
                render::escape(&mut head, &self.abbr(&self.file2.0));
                head.push_str("**\n\n");
                let _ = ctl::set_long_text(VIEW2, &(head + &md2));
                let mut first = String::from("**");
                render::escape(&mut first, &self.abbr(&self.file.0));
                first.push_str("**\n\n");
                first + &self.chapter_markdown()
            }
            Some((v2, t2)) => {
                let Some(b) = self.bible.as_ref() else { return };
                let va = b.verses(&mut self.file, self.chapter);
                render::parallel(&self.text, &va, &t2, &v2, &self.abbr(&self.file2.0), pda::api_version().1 >= 35)
            }
            None => self.chapter_markdown(),
        };
        let _ = ctl::set_long_text(VIEW, &md);
        let _ = ctl::show(B_PREV, self.chapter > 0);
        let _ = ctl::show(B_NEXT, self.chapter < last);
        self.save();
    }

    /// The same chapter in the translation beside this one: its verses and text.
    fn second_chapter(&mut self) -> Option<(Vec<bible::markup::Verse>, Vec<u8>)> {
        let (book, num) = self.here();
        let b2 = self.bible2.as_ref()?;
        let ch = b2.book(&book).and_then(|bk| b2.chapter(bk, num))?;
        let t = b2.text(&mut self.file2, ch)?;
        Some((b2.verses(&mut self.file2, ch), t))
    }

    fn open_second(&mut self, name: &str) {
        self.file2 = File(name.to_string());
        self.bible2 = if name.is_empty() || name == self.file.0 { None } else { Bible::open(&mut self.file2) };
        if self.bible2.is_none() {
            self.file2 = File(String::new());
        }
    }

    fn choose_second(&mut self) {
        let others: Vec<String> = self.files.iter().filter(|f| **f != self.file.0).cloned().collect();
        if others.is_empty() {
            pda::alert(AlertKind::Info, "Side by Side", "Side by side needs a second translation on the card.", "OK");
            return;
        }
        let mut names: Vec<String> = others.iter().map(|f| self.abbr(f)).collect();
        names.push("Off".to_string());
        let cur = others.iter().position(|f| *f == self.file2.0).unwrap_or(others.len());
        let Some(i) = dialog::choose("Side by Side", &names, Some(cur)) else { return };
        let name = others.get(i).cloned().unwrap_or_default();
        self.open_second(&name);
        self.save();
        if self.screen == Screen::Read {
            self.show_read();
        }
    }

    /// The book code and chapter number of the chapter shown.
    fn here(&self) -> (String, u16) {
        match self.bible() {
            Some(b) => (b.books[b.book_of(self.chapter)].code.clone(), b.chapters[self.chapter].number),
            None => (String::new(), 0),
        }
    }

    fn load_notes(&mut self, book: &str) {
        if self.notes_book != book {
            self.notes = marks::parse_notes(&fs::read_to_string(&marks::notes_file(book)).unwrap_or_default());
            self.notes_book = book.to_string();
        }
    }

    fn chapter_markdown(&mut self) -> String {
        if pda::api_version().1 < 35 {
            return render::chapter(&self.text, "");
        }
        let (book, ch) = self.here();
        self.load_notes(&book);
        let hl = self.marks.chapter_marks(&book, ch);
        let noted: Vec<u16> = self.notes.iter().filter(|n| n.0 == ch).map(|n| n.1).collect();
        render::chapter_styled(&self.text, "", render::Style { red: true, italic: true, marks: &hl, notes: &noted })
    }

    /// Shows the chapter again (marks or notes changed), keeping the scroll.
    fn refresh(&mut self) {
        let top = ctl::value(VIEW).unwrap_or(0);
        let md = self.chapter_markdown();
        let _ = ctl::set_long_text(VIEW, &md);
        let _ = ctl::set_value(VIEW, top);
        ctl::draw(VIEW);
    }

    /// The recordings on the card (`PDA/music/Bible/`).
    fn recordings(&self) -> Vec<Recording> {
        let music = fs::documents(fs::DocKind::Music).unwrap_or_default();
        audio::recordings(&music)
    }

    fn no_recordings(&self) {
        pda::alert(
            AlertKind::Info,
            "Listen",
            "No recordings yet. Copy one into a folder of PDA/music/Bible on the card (Genesis 1.mp3, ...). The Almanac Apps' getaudio tool fetches free ones.",
            "OK",
        );
    }

    /// Listen ▸ Recording...: which folder plays.
    fn choose_recording(&mut self) -> bool {
        let recs = self.recordings();
        if recs.is_empty() {
            self.no_recordings();
            return false;
        }
        let rows: Vec<String> = recs
            .iter()
            .map(|r| {
                let n = r.files.len();
                format!("{} ({} chapter{})", if r.name.is_empty() { "Bible" } else { &r.name }, n, if n == 1 { "" } else { "s" })
            })
            .collect();
        let cur = recs.iter().position(|r| r.name == self.recording);
        let Some(i) = dialog::choose("Recording", &rows, cur.or(Some(0))) else { return false };
        self.recording = recs[i].name.clone();
        self.save();
        true
    }

    /// Listen ▸ Play This Chapter: the chapter and those after it in the recording.
    fn listen(&mut self) {
        if pda::api_version().1 < 53 {
            return dialog::status(Some("This system is too old to play recordings."), 0);
        }
        let mut recs = self.recordings();
        if recs.is_empty() {
            return self.no_recordings();
        }
        if !recs.iter().any(|r| r.name == self.recording) {
            if recs.len() > 1 {
                if !self.choose_recording() {
                    return;
                }
                recs = self.recordings();
            } else {
                self.recording = recs[0].name.clone();
            }
        }
        let Some(rec) = recs.into_iter().find(|r| r.name == self.recording) else { return };
        let Some(b) = self.bible() else { return };
        let book = b.books[b.book_of(self.chapter)].code.clone();
        let num = b.chapters[self.chapter].number;
        let here = self.reference(self.chapter, None);
        let Some(start) = rec.find(&book, num) else {
            return dialog::status(Some(&format!("This recording has no {}.", here)), 0);
        };
        let end = rec.files.len().min(start + media::QUEUE_MAX);
        let names: Vec<&str> = rec.files[start..end].iter().map(|(_, _, n)| n.as_str()).collect();
        match media::play(media::Kind::Music, &names, 0, 0) {
            Ok(()) => {
                self.playing = rec.files[start..end].iter().map(|(b, c, _)| (*b, *c)).collect();
                self.save();
                dialog::status(Some(&format!("Playing {}", here)), 0);
            }
            Err(_) => dialog::status(Some("That recording could not be played."), 0),
        }
    }

    /// The player moved on: the page follows while the chapter screen shows.
    fn media_news(&mut self, n: MediaNews) {
        match n {
            MediaNews::Track(i) => {
                let Some(&(book, ch)) = self.playing.get(i) else { return };
                if self.screen != Screen::Read {
                    return;
                }
                let Some(b) = self.bible() else { return };
                if let Some(c) = b.book(book).and_then(|bk| b.chapter(bk, ch)) {
                    if c != self.chapter {
                        self.go(c, None);
                        self.save();
                    }
                }
            }
            MediaNews::Ended => self.playing.clear(),
            _ => {}
        }
    }

    fn save_marks(&self) {
        let _ = fs::write("marks.txt", self.marks.to_text());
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
        let (snip, before) = bible::markup::verse_snippet(&self.text, v.offset as usize, 40);
        if snip.is_empty() {
            return;
        }
        if ctl::find(VIEW, &snip, ctl::Find::Here).is_some() {
            for _ in 0..before {
                let _ = ctl::find(VIEW, &snip, ctl::Find::Next);
            }
        }
        ctl::draw(VIEW);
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
        let (book, ch) = self.here();
        let place = Place::new(&book, ch, n.num);
        let marked = self.marks.is_bookmarked(&place);
        let items = [if marked { "Remove Bookmark" } else { "Bookmark" }, "Highlight...", "Note...", "Copy", "Compare", "Cross-References"];
        match dialog::choose(&r, &items, None) {
            Some(0) => {
                self.marks.set_bookmark(&place, !marked, &today());
                self.save_marks();
                dialog::status(Some(if marked { "Bookmark removed" } else { "Bookmarked" }), 0);
            }
            Some(1) => {
                let names = if pda::color_mode() { ["Yellow", "Green", "Blue", "None"] } else { ["Underline", "Box", "Dotted", "None"] };
                let cur = self.marks.highlight(&place);
                let sel = if cur > 0 { Some(cur as usize - 1) } else { None };
                if let Some(i) = dialog::choose("Highlight", &names, sel) {
                    self.marks.set_highlight(&place, if i < 3 { i as u8 + 1 } else { 0 }, &today());
                    self.save_marks();
                    self.refresh();
                }
            }
            Some(2) => self.show_note(place),
            Some(3) => {
                let Some(b) = self.bible.as_ref() else { return };
                let vs = b.verses(&mut self.file, self.chapter);
                let Some(v) = vs.iter().find(|v| v.label == n) else { return };
                let text = verse_text(&self.text, v.offset as usize);
                let abbr = self.abbr(&self.file.0);
                dialog::clipboard_set(&format!("{} {} ({})", text, r, abbr));
                dialog::status(Some("Verse copied"), 0);
            }
            Some(4) => self.compare(n.num),
            Some(5) => self.show_xrefs(n.num),
            _ => {}
        }
    }

    // ---- notes ----

    fn show_note(&mut self, place: Place) {
        self.load_notes(&place.book);
        let text = self.notes.iter().find(|n| n.0 == place.chapter && n.1 == place.verse).map(|n| n.2.clone()).unwrap_or_default();
        let title = self.place_name(&place);
        self.note_at = Some(place);
        self.screen = Screen::Note;
        ctl::clear();
        let s = pda::screen();
        pda::title(&format!("Note: {}", title));
        let _ = ctl::field(FIELD, Rect::new(4, 22, s.width - 8, bottom() - 26), 4000, &text, ctl::flags::MULTILINE);
        let mut x = 1;
        x += button(B_GO, x, "Save") + 3;
        x += button(B_CANCEL, x, "Cancel") + 3;
        button(B_DELETE, x, "Delete");
        let _ = ctl::show(B_DELETE, !text.is_empty());
        let _ = ctl::focus(FIELD);
        pda::form_draw();
    }

    fn save_note(&mut self, text: &str) {
        let Some(p) = self.note_at.take() else { return };
        self.load_notes(&p.book);
        marks::set_note(&mut self.notes, p.chapter, p.verse, text);
        let name = marks::notes_file(&p.book);
        if self.notes.is_empty() {
            let _ = fs::remove(&name);
        } else {
            let _ = fs::write(&name, marks::notes_text(&self.notes));
        }
    }

    fn note_link(&mut self, n: &str) {
        let Ok(v) = n.parse::<u16>() else { return };
        let (book, ch) = self.here();
        self.load_notes(&book);
        if let Some(t) = self.notes.iter().find(|x| x.0 == ch && x.1 == v).map(|x| x.2.clone()) {
            let r = self.reference(self.chapter, Some(n));
            if pda::alert(AlertKind::Info, &r, &t, "OK|Edit") == Some(1) {
                self.show_note(Place::new(&book, ch, v));
            }
        }
    }

    /// "John 3:16" in this translation, or "JHN 3:16" for a book it hasn't.
    fn place_name(&self, p: &Place) -> String {
        match self.bible().and_then(|b| b.book(&p.book).map(|i| b.books[i].short.clone())) {
            Some(name) => format!("{} {}:{}", name, p.chapter, p.verse),
            None => p.to_string(),
        }
    }

    // ---- Bookmarks ----

    /// The verse's words in this translation, cut to about a line.
    fn verse_words(&mut self, p: &Place) -> String {
        self.verse_cut(p, 60)
    }

    /// The verse's words, cut at a space to about `max` bytes.
    fn verse_cut(&mut self, p: &Place, max: usize) -> String {
        let Some(b) = self.bible.as_ref() else { return String::new() };
        let Some(ch) = b.book(&p.book).and_then(|bk| b.chapter(bk, p.chapter)) else { return String::new() };
        let Some(t) = b.text(&mut self.file, ch) else { return String::new() };
        let Some(v) = b.verses(&mut self.file, ch).into_iter().find(|v| v.label.has(p.verse)) else { return String::new() };
        let mut w = verse_text(&t, v.offset as usize);
        if w.len() > max {
            let mut e = w[..max].rfind(' ').unwrap_or(max);
            while !w.is_char_boundary(e) {
                e -= 1;
            }
            w.truncate(e);
            w.push_str("...");
        }
        w
    }

    fn show_marks(&mut self) {
        self.screen = Screen::Marks;
        ctl::clear();
        let s = pda::screen();
        pda::title("Bookmarks");
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(0, 18, s.width, bottom() - 19), "", 0);
        let x = 1 + button(B_CANCEL, 1, "Back") + 4;
        self.status_label(x);
        self.listed.clear();
        let mut md = String::new();
        let mut entries: Vec<(&str, Vec<(Place, String)>)> = Vec::new();
        // bookmarks and highlights, newest first
        let mut bm = Vec::new();
        let mut hl = Vec::new();
        for m in self.marks.list.iter().rev() {
            match m.kind {
                MarkKind::Bookmark => bm.push((m.place.clone(), String::new())),
                MarkKind::Highlight(_) => hl.push((m.place.clone(), String::new())),
            }
        }
        // notes, in the books' order
        let mut nt = Vec::new();
        let mut files: Vec<String> = fs::list().into_iter().filter(|f| f.starts_with("notes-") && f.ends_with(".md")).collect();
        files.sort_by_key(|f| bible::books::order(f.trim_start_matches("notes-").trim_end_matches(".md")));
        for f in files {
            let code = f.trim_start_matches("notes-").trim_end_matches(".md").to_string();
            for (c, v, t) in marks::parse_notes(&fs::read_to_string(&f).unwrap_or_default()) {
                let first = t.lines().next().unwrap_or("").to_string();
                nt.push((Place::new(&code, c, v), first));
            }
        }
        entries.push(("Bookmarks", bm));
        entries.push(("Highlights", hl));
        entries.push(("Notes", nt));
        let mut count = 0;
        for (head, list) in entries {
            if list.is_empty() {
                continue;
            }
            md.push_str(&format!("## {}\n\n", head));
            for (p, note) in list.into_iter().take(100) {
                let words = if note.is_empty() { self.verse_words(&p) } else { note };
                self.listed.push(p.clone());
                let name = self.place_name(&p);
                md.push_str("[**");
                render::escape(&mut md, &name);
                md.push_str(&format!("**](k:{}) ", self.listed.len() - 1));
                render::escape(&mut md, &words);
                md.push_str("\n\n");
                count += 1;
            }
        }
        if count == 0 {
            md.push_str("No bookmarks, highlights or notes yet. Choose a verse number for its menu.");
        }
        let _ = ctl::set_long_text(VIEW, &md);
        pda::form_draw();
    }

    // ---- Cross-references ----

    fn show_xrefs(&mut self, verse: u16) {
        if self.xrefs.is_none() {
            self.xrefs = Xrefs::open(&mut File("xref.bin".to_string()));
        }
        let (book, ch) = self.here();
        let title = self.reference(self.chapter, Some(&verse.to_string()));
        let list = match self.xrefs.as_ref() {
            Some(x) => x.lookup(&mut File("xref.bin".to_string()), &book, ch, verse),
            None => {
                pda::alert(
                    AlertKind::Info,
                    "Cross-References",
                    "Copy xref.bin to the card's PDA/appdata/bible folder first: the Almanac Apps' getxrefs tool makes it from OpenBible.info's cross-references.",
                    "OK",
                );
                return;
            }
        };
        self.back_verse = verse;
        self.screen = Screen::Xrefs;
        ctl::clear();
        let s = pda::screen();
        pda::title(&title);
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(0, 18, s.width, bottom() - 19), "", 0);
        let x = 1 + button(B_CANCEL, 1, "Back") + 4;
        self.status_label(x);
        let mut md = String::new();
        for (i, r) in list.iter().enumerate() {
            let p = Place::new(&r.book, r.chapter, r.verse);
            let mut name = self.place_name(&p);
            if r.to_chapter != r.chapter {
                name.push_str(&format!("-{}:{}", r.to_chapter, r.to_verse));
            } else if r.to_verse != r.verse {
                name.push_str(&format!("-{}", r.to_verse));
            }
            md.push_str("[**");
            render::escape(&mut md, &name);
            md.push_str(&format!("**](x:{}) ", i));
            let words = self.verse_cut(&p, 90);
            render::escape(&mut md, if words.is_empty() { "(not in this translation)" } else { &words });
            md.push_str("\n\n");
        }
        if list.is_empty() {
            md.push_str("No cross-references for this verse.");
        } else if let Some(x) = self.xrefs.as_ref() {
            md.push_str("{s|");
            render::escape(&mut md, x.about("source"));
            md.push_str(", ");
            render::escape(&mut md, x.about("licence"));
            md.push('}');
        }
        self.xref_list = list;
        let _ = ctl::set_long_text(VIEW, &md);
        pda::form_draw();
        let n = self.xref_list.len();
        self.status(&format!("{} reference{}", n, if n == 1 { "" } else { "s" }));
    }

    // ---- Today: the verse of the day and the reading plan ----

    fn plan_name(id: &str) -> String {
        match plans::BUILT_IN.iter().find(|(k, _)| *k == id) {
            Some((_, n)) => n.to_string(),
            None => plans::title(&fs::read_to_string(id).unwrap_or_default())
                .unwrap_or_else(|| id.trim_start_matches("plan-").trim_end_matches(".txt").replace(['-', '_'], " ")),
        }
    }

    /// The plan's days: a built-in one made from this translation, or the user's file.
    fn load_plan(&mut self) {
        self.plan = match (self.progress.plan.as_str(), self.bible.as_ref()) {
            ("", _) => Vec::new(),
            (id, Some(b)) if plans::BUILT_IN.iter().any(|(k, _)| *k == id) => plans::built_in(id, b),
            (id, _) => plans::parse(&fs::read_to_string(id).unwrap_or_default()),
        };
    }

    /// Today's verse, or the next in the list this translation has.
    fn votd(&mut self) -> Place {
        let date = today();
        let first = plans::verse_of_the_day(&date, 0);
        for k in 0..plans::VOTD_LEN {
            let (book, c, v) = plans::verse_of_the_day(&date, k);
            let has = self.bible().is_some_and(|b| b.book(&book).and_then(|bk| b.chapter(bk, c)).is_some());
            if has {
                return Place::new(&book, c, v);
            }
        }
        Place::new(&first.0, first.1, first.2)
    }

    fn show_today(&mut self) {
        self.screen = Screen::Today;
        ctl::clear();
        let s = pda::screen();
        pda::title("Today");
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(0, 18, s.width, bottom() - 19), "", 0);
        let mut x = 1;
        x += button(B_CANCEL, x, "Back") + 3;
        x += button(B_PLAN, x, "Plan...") + 6;
        x += button(B_PREV, x, "<") + 2;
        x += button(B_NEXT, x, ">") + 3;
        button(B_DONE, x, "Done");
        let date = today();
        if !self.progress.plan.is_empty() && self.plan_day == 0 {
            self.plan_day = self.progress.day_on(&date, self.plan.len() as u32);
        }
        self.today_text();
        pda::form_draw();
    }

    fn today_text(&mut self) {
        let mut md = String::from("## Verse of the Day\n\n");
        let p = self.votd();
        let words = self.verse_cut(&p, 400);
        md.push_str("[**");
        render::escape(&mut md, &self.place_name(&p));
        md.push_str("**](d:0) ");
        if words.is_empty() {
            md.push_str("(not in this translation)");
        } else {
            render::escape(&mut md, &words);
        }
        md.push_str("\n\n");
        self.readings.clear();
        let days = self.plan.len() as u32;
        if self.progress.plan.is_empty() {
            md.push_str("## Reading Plan\n\nNo plan yet: tap Plan... to start one.");
        } else if days == 0 {
            md.push_str("## Reading Plan\n\nThis translation has none of the plan's books.");
        } else {
            let d = self.plan_day.clamp(1, days);
            md.push_str("## ");
            render::escape(&mut md, &Self::plan_name(&self.progress.plan));
            let done = self.progress.done.iter().filter(|&&x| x <= days).count();
            md.push_str(&format!("\n\nDay {} of {}{} ({} done)\n\n", d, days, if self.progress.is_done(d) { ", read" } else { "" }, done));
            let readings = self.plan[d as usize - 1].clone();
            if readings.is_empty() {
                md.push_str("Nothing to read today.");
            }
            for (i, r) in readings.into_iter().enumerate() {
                if i > 0 {
                    md.push_str(" \u{b7} ");
                }
                let name = match self.bible().and_then(|b| b.book(&r.book).map(|k| b.books[k].short.clone())) {
                    Some(n) => format!("{} {}", n, if r.to > r.from { format!("{}-{}", r.from, r.to) } else { r.from.to_string() }),
                    None => r.to_string(),
                };
                md.push('[');
                render::escape(&mut md, &name);
                md.push_str(&format!("](p:{})", self.readings.len()));
                self.readings.push(r);
            }
        }
        let _ = ctl::set_long_text(VIEW, &md);
        let has = !self.plan.is_empty();
        let _ = ctl::show(B_PREV, has && self.plan_day > 1);
        let _ = ctl::show(B_NEXT, has && self.plan_day < days);
        let _ = ctl::show(B_DONE, has);
        if has {
            let _ = ctl::set_text(B_DONE, if self.progress.is_done(self.plan_day) { "Undo" } else { "Done" });
        }
        pda::form_draw();
    }

    fn choose_plan(&mut self) {
        let mut ids: Vec<String> = plans::BUILT_IN.iter().map(|(k, _)| k.to_string()).collect();
        let mut own: Vec<String> = fs::list().into_iter().filter(|f| f.starts_with("plan-") && f.ends_with(".txt")).collect();
        own.sort();
        ids.extend(own);
        let mut names: Vec<String> = ids.iter().map(|i| Self::plan_name(i)).collect();
        if !self.progress.plan.is_empty() {
            names.push("Stop the Plan".to_string());
        }
        let cur = ids.iter().position(|i| *i == self.progress.plan);
        let Some(i) = dialog::choose("Reading Plan", &names, cur) else { return };
        if !self.progress.done.is_empty()
            && pda::alert(AlertKind::Confirm, "Reading Plan", "Start again? The days ticked off so far are forgotten.", "Start|Cancel") != Some(0)
        {
            return;
        }
        if i >= ids.len() {
            self.progress = Progress::default();
            let _ = fs::remove("plan.txt");
        } else {
            self.progress = Progress { plan: ids[i].clone(), start: today(), done: Vec::new() };
            let _ = fs::write("plan.txt", self.progress.to_text());
        }
        self.load_plan();
        self.plan_day = if self.plan.is_empty() { 0 } else { 1 };
        self.today_text();
    }

    fn open_reading(&mut self, i: usize) {
        let Some(r) = self.readings.get(i).cloned() else { return };
        let Some(b) = self.bible.as_ref() else { return };
        match b.book(&r.book).and_then(|bk| b.chapter(bk, r.from)) {
            Some(ch) => self.go(ch, None),
            None => self.status(&format!("{} is not in this translation", r)),
        }
    }

    fn open_place(&mut self, p: &Place) {
        let Some(b) = self.bible.as_ref() else { return };
        match b.book(&p.book).and_then(|bk| b.chapter(bk, p.chapter)) {
            Some(ch) => self.go(ch, Some(p.verse)),
            None => self.status(&format!("{} is not in this translation", p)),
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

    fn note_link_foot(&mut self, n: &str) {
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
            return self.status(&format!("No {} {} here", b.books[r.book].short, r.chapter));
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
        let Some(t) = ctl::link(self.link_view, value) else { return };
        let (kind, arg) = t.split_once(':').unwrap_or(("", ""));
        let arg = arg.to_string();
        match (self.screen, kind) {
            (Screen::Read, "v") => self.verse_link(&arg),
            (Screen::Read, "n") => self.note_link_foot(&arg),
            (Screen::Read, "m") => self.note_link(&arg),
            (Screen::Marks, "k") => {
                if let Some(p) = arg.parse::<usize>().ok().and_then(|i| self.listed.get(i).cloned()) {
                    self.open_place(&p);
                }
            }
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
            (Screen::Xrefs, "x") => {
                if let Some(r) = arg.parse::<usize>().ok().and_then(|i| self.xref_list.get(i).cloned()) {
                    self.open_place(&Place::new(&r.book, r.chapter, r.verse));
                }
            }
            (Screen::Today, "p") => {
                if let Ok(i) = arg.parse() {
                    self.open_reading(i);
                }
            }
            (Screen::Today, "d") => {
                let p = self.votd();
                self.open_place(&p);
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
            (_, VIEW) if value > 0 => {
                self.link_view = VIEW;
                self.link(value);
            }
            (Screen::Read, VIEW2) if value > 0 => {
                self.link_view = VIEW2;
                self.link(value);
            }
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
            (Screen::Note, B_GO) => {
                let t = ctl::field_text(FIELD);
                self.save_note(&t);
                self.show_read();
            }
            (Screen::Note, B_CANCEL) => {
                self.note_at = None;
                self.show_read();
            }
            (Screen::Note, B_DELETE) => {
                if pda::alert(AlertKind::Confirm, "Delete Note", "Delete this note?", "Delete|Cancel") == Some(0) {
                    self.save_note("");
                    self.show_read();
                }
            }
            (Screen::Marks, B_CANCEL) => self.show_read(),
            (Screen::Message, B_IMPORT) => self.import(),
            (Screen::Today, B_CANCEL) => self.show_read(),
            (Screen::Xrefs, B_CANCEL) => {
                let v = self.back_verse;
                self.show_read();
                self.show_verse(v);
            }
            (Screen::Today, B_PREV) => {
                self.plan_day = self.plan_day.saturating_sub(1).max(1);
                self.today_text();
            }
            (Screen::Today, B_NEXT) => {
                self.plan_day = (self.plan_day + 1).min(self.plan.len() as u32);
                self.today_text();
            }
            (Screen::Today, B_DONE) => {
                let d = self.plan_day;
                let on = !self.progress.is_done(d);
                self.progress.set_done(d, on);
                let _ = fs::write("plan.txt", self.progress.to_text());
                // on to the next day not yet read
                if on && (d as usize) < self.plan.len() && !self.progress.is_done(d + 1) && d < self.progress.day_on(&today(), self.plan.len() as u32) {
                    self.plan_day = d + 1;
                }
                self.today_text();
            }
            (Screen::Today, B_PLAN) => self.choose_plan(),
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
        let old = self.file.0.clone();
        if self.open(&name, &place) {
            if self.file2.0 == name {
                self.open_second(&old); // the two change places
            }
            self.load_chapter();
            ctl::draw(VIEW);
            let _ = ctl::set_value(VIEW, top); // about the same place in the chapter
            ctl::draw(VIEW);
        }
    }

    fn menu(&mut self, id: u16) {
        if self.bible.is_none() && id != M_ABOUT && id != M_IMPORT {
            return;
        }
        match id {
            M_IMPORT => self.import(),
            M_LISTEN => self.listen(),
            M_RECORDING => {
                self.choose_recording();
            }
            M_STOP => {
                media::stop();
                self.playing.clear();
            }
            M_SIDE => self.choose_second(),
            M_DELETE => self.delete_translation(),
            M_GOTO => self.show_books(),
            M_SEARCH => self.show_search(),
            M_MARKS => self.show_marks(),
            M_TODAY => {
                self.plan_day = 0;
                self.show_today();
            }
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
                        let mut t = format!("Bible 1.2\n\n{}", b.about("title"));
                        for k in ["copyright", "source"] {
                            if !b.about(k).is_empty() {
                                t.push_str("\n\n");
                                t.push_str(b.about(k));
                            }
                        }
                        t
                    }
                    None => "Bible 1.2".to_string(),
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
            ("Bible", M_MARKS, "Bookmarks...", Some('B')),
            ("Bible", M_TODAY, "Today...", Some('T')),
            ("Bible", M_FIND, "Find in Chapter...", Some('F')),
            ("Bible", M_COPY, "Copy Chapter", None),
            ("Listen", M_LISTEN, "Play This Chapter", Some('P')),
            ("Listen", M_STOP, "Stop Playing", None),
            ("Listen", M_RECORDING, "Recording...", None),
            ("Options", M_SIDE, "Side by Side...", None),
            ("Options", M_IMPORT, "Import Translation...", None),
            ("Options", M_DELETE, "Delete Translation...", None),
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
            marks: Marks::parse(&fs::read_to_string("marks.txt").unwrap_or_default()),
            notes: Vec::new(),
            notes_book: String::new(),
            note_at: None,
            listed: Vec::new(),
            progress: Progress::parse(&fs::read_to_string("plan.txt").unwrap_or_default()),
            plan: Vec::new(),
            plan_day: 0,
            readings: Vec::new(),
            file2: File(String::new()),
            bible2: None,
            link_view: VIEW,
            xrefs: None,
            xref_list: Vec::new(),
            back_verse: 0,
            recording: String::new(),
            playing: Vec::new(),
        };
        if pda::api_version().1 < 32 {
            a.message("This system is too old for Bible: update it first.");
            return a;
        }
        a.files = bible_files();
        let st = state();
        a.last_search = state_get(&st, "search");
        a.recording = state_get(&st, "audio");
        a.scope = state_get(&st, "scope").parse().unwrap_or(0).min(SCOPES.len() - 1);
        let last = state_get(&st, "bible");
        let pick = if a.files.contains(&last) { Some(last) } else { a.files.first().cloned() };
        match pick {
            Some(name) if a.open(&name, &state_get(&st, "place")) => {
                a.open_second(&state_get(&st, "second"));
                a.show_read()
            }
            _ => a.no_bible(),
        }
        a
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Menu(id) => self.menu(id),
            Event::Media(n) => self.media_news(n),
            Event::KeyDown(Key::Up) if self.screen == Screen::Read => self.scroll(-1),
            Event::KeyDown(Key::Down) if self.screen == Screen::Read => self.scroll(1),
            Event::KeyDown(Key::Left) if self.screen == Screen::Read => self.step(-1),
            Event::KeyDown(Key::Right) if self.screen == Screen::Read => self.step(1),
            _ => {}
        }
    }
}

pda::app!(BibleApp);
