//! Dictionary: a WordNet on the card, looked up on the Almanac (pda.h revision 32).
//!
//! The dictionary file is made on a computer by the Apps repo's `tools/mkdict.py` (from
//! Open English WordNet, for example) and copied to the card's `PDA/appdata/dictionary/`;
//! the app reads it in parts (`crates/dict`). Type in the search field: the list opens at
//! that place in the dictionary; Look Up (or Return) or a tap on a row shows the word, with its meanings by
//! part of speech, examples, and its other words and related words as links.
//!
//! The app's files: `*.dict` (dictionaries, copied in), `state.txt` (the dictionary in
//! use).
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, style, Kind, Rect};
use pda::dialog;
use pda::fs;
use pda::{AlertKind, App, Event, Font};

use dict::{Dict, Source};

const FIELD: u16 = 1;
const LIST: u16 = 2;
const VIEW: u16 = 3;
const B_BACK: u16 = 4;
const B_SEARCH: u16 = 5;
const STATUS: u16 = 6;
const INFO: u16 = 7;
const B_LOOKUP: u16 = 8;

const M_RANDOM: u16 = 1;
const M_FIND: u16 = 2;
const M_COPY: u16 = 3;
const M_CHOOSE: u16 = 4;
const M_ABOUT: u16 = 5;

const ROWS: usize = 40;
const HISTORY: usize = 30;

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
    List,
    Word,
}

struct Dictionary {
    screen: Screen,
    file: File,
    dict: Option<Dict>,
    /// The words listed (keys).
    rows: Vec<String>,
    /// The words shown, the last one on the screen.
    history: Vec<String>,
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

fn dict_files() -> Vec<String> {
    let mut l: Vec<String> = fs::list().into_iter().filter(|n| n.ends_with(".dict")).collect();
    l.sort();
    l
}

impl Dictionary {
    fn status_label(&self, x: i32) {
        let s = pda::screen();
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, bottom() + 4, s.width - x - 2, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
    }

    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    fn title(&self) -> &str {
        self.dict.as_ref().map_or("Dictionary", |d| if d.head.title.is_empty() { "Dictionary" } else { &d.head.title })
    }

    fn show_list(&mut self, text: &str) {
        self.screen = Screen::List;
        ctl::clear();
        let s = pda::screen();
        pda::title(self.title());
        let fh = Font::Std.height() + 4;
        let _ = ctl::field(FIELD, Rect::new(4, 21, s.width - 8, fh), 64, text, 0);
        let _ = ctl::set_style(FIELD, style::FIELD_SEARCH);
        let _ = ctl::set_hint(FIELD, "Look up a word");
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, 23 + fh, s.width, bottom() - 25 - fh), "", 0);
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, 40, s.width - 16, bottom() - 44), "", 0);
        let mut x = 1 + button(B_LOOKUP, 1, "Look Up") + 4;
        let _ = ctl::set_style(B_LOOKUP, style::BUTTON_DEFAULT); // Return presses it
        x += button(B_SEARCH, x, "Random") + 4;
        self.status_label(x);
        let _ = ctl::show(INFO, false);
        let _ = ctl::focus(FIELD);
        pda::form_draw();
        self.fill_list();
    }

    fn no_dict(&mut self, msg: &str) {
        let _ = ctl::show(FIELD, false);
        let _ = ctl::show(LIST, false);
        let _ = ctl::show(B_SEARCH, false);
        let _ = ctl::show(B_LOOKUP, false);
        let _ = ctl::set_long_text(INFO, msg); // longer than a label holds
        let _ = ctl::show(INFO, true);
        pda::form_draw();
    }

    /// The list opens at the field's text.
    fn fill_list(&mut self) {
        let Some(d) = self.dict.as_ref() else {
            return self.no_dict(
                "**No dictionary yet.**\n\nMake one on a computer from a WordNet, such as Open English WordNet, with the Almanac Apps' mkdict tool, and copy it to the card's PDA/appdata/dictionary folder.",
            );
        };
        let text = ctl::field_text(FIELD);
        let (words, starting) = d.words_from(&mut self.file, &text, ROWS);
        // each word as written ("café", "New York"), its key if its entry can't be read
        let file = &mut self.file;
        self.rows = words.into_iter().map(|w| d.entry(file, w.entry).map(|e| e.word).unwrap_or(w.key)).collect();
        let _ = ctl::set_items(LIST, &self.rows);
        let key = dict::key_of(&text);
        let _ = ctl::set_value(LIST, if !key.is_empty() && starting > 0 { 0 } else { -1 });
        ctl::draw(LIST);
        let n = d.head.words;
        self.status(&if key.is_empty() {
            format!("{} words", n)
        } else if starting == 0 {
            "Not in the dictionary".to_string()
        } else {
            String::new()
        });
    }

    fn show_word(&mut self, typed: &str, remember: bool) -> bool {
        let Some(d) = self.dict.as_ref() else { return false };
        let Some(found) = d.lookup(&mut self.file, typed) else {
            if self.screen == Screen::Word {
                self.status(&format!("\"{}\" is not in the dictionary", typed.trim()));
            } else {
                self.status("Not in the dictionary");
            }
            return false;
        };
        let text = dict::render(&found);
        if remember {
            if self.history.len() >= HISTORY {
                self.history.remove(0);
            }
            self.history.push(found.word.clone());
        }
        if self.screen != Screen::Word {
            self.screen = Screen::Word;
            ctl::clear();
            let s = pda::screen();
            pda::title(self.title());
            let _ = ctl::add(VIEW, Kind::TextView, Rect::new(0, 18, s.width, bottom() - 19), "", 0);
            let mut x = 1 + button(B_BACK, 1, "Back") + 4;
            x += button(B_SEARCH, x, "Search") + 4;
            self.status_label(x);
            pda::form_draw();
        }
        let _ = ctl::set_long_text(VIEW, &text);
        ctl::draw(VIEW);
        let n = found.senses.len();
        self.status(&format!("{} meaning{}", n, if n == 1 { "" } else { "s" }));
        true
    }

    fn back(&mut self) {
        self.history.pop();
        match self.history.last().cloned() {
            Some(w) => {
                self.show_word(&w, false);
            }
            None => {
                let t = ctl::field_text(FIELD);
                self.show_list(&t);
            }
        }
    }

    fn search(&mut self) {
        self.history.clear();
        self.show_list("");
    }

    fn random(&mut self) {
        let Some(d) = self.dict.as_ref() else { return };
        let mut b = [0u8; 4];
        if pda::crypto::random_bytes(&mut b).is_err() {
            b = (pda::time::now() as u32).to_le_bytes();
        }
        if let Some(w) = d.nth(&mut self.file, u32::from_le_bytes(b)) {
            self.show_word(&w.key, true);
        }
    }

    fn open(&mut self, name: &str) {
        self.file = File(name.to_string());
        self.dict = Dict::open(&mut self.file);
        if self.dict.is_none() {
            pda::alert(AlertKind::Error, "Dictionary", &format!("{} is not a dictionary file, or one made for a newer Dictionary.", name), "OK");
        } else {
            let _ = fs::write("state.txt", format!("{}\n", name));
        }
        self.history.clear();
    }

    fn menu(&mut self, id: u16) {
        match id {
            M_RANDOM => self.random(),
            M_FIND if self.screen == Screen::Word => {
                let _ = ctl::find_bar(VIEW);
            }
            M_FIND => dialog::status(Some("Open a word first."), 0),
            M_COPY => match self.history.last() {
                Some(w) if self.screen == Screen::Word => {
                    dialog::clipboard_set(w);
                    dialog::status(Some("Word copied"), 0);
                }
                _ => dialog::status(Some("Open a word first."), 0),
            },
            M_CHOOSE => {
                let l = dict_files();
                if l.is_empty() {
                    return dialog::status(Some("No dictionaries in PDA/appdata/dictionary."), 0);
                }
                let cur = l.iter().position(|n| *n == self.file.0);
                if let Some(i) = dialog::choose("Dictionaries", &l, cur) {
                    let name = l[i].clone();
                    self.open(&name);
                    self.show_list("");
                }
            }
            M_ABOUT => {
                let about = match self.dict.as_ref() {
                    Some(d) => {
                        let credit = d.credit(&mut self.file);
                        format!("Dictionary 1.0\n\n{}: {} words, {} meanings.\n\n{}", self.file.0, d.head.words, d.head.synsets, credit)
                    }
                    None => "Dictionary 1.0\n\nNo dictionary open.".to_string(),
                };
                pda::alert(AlertKind::Info, "About Dictionary", &about, "OK");
            }
            _ => {}
        }
    }

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::List, FIELD) => self.fill_list(),
            (Screen::List, LIST) if value >= 0 => {
                if let Some(w) = self.rows.get(value as usize).cloned() {
                    self.show_word(&w, true);
                }
            }
            (Screen::List, B_SEARCH) => self.random(),
            (Screen::List, B_LOOKUP) => {
                // the word typed, else the row the list opened at ("do": dog)
                let t = ctl::field_text(FIELD);
                let row = ctl::value(LIST).ok().filter(|v| *v >= 0).and_then(|v| self.rows.get(v as usize).cloned());
                if dict::key_of(&t).is_empty() {
                    self.status("Type a word first");
                } else if !self.show_word(&t, true) {
                    if let Some(r) = row {
                        self.show_word(&r, true);
                    }
                }
            }
            (Screen::Word, VIEW) if value > 0 => {
                if let Some(t) = ctl::link(VIEW, value) {
                    if let Some(w) = t.strip_prefix("w:") {
                        let w = w.to_string();
                        self.show_word(&w, true);
                    }
                }
            }
            (Screen::Word, B_BACK) => self.back(),
            (Screen::Word, B_SEARCH) => self.search(),
            _ => {}
        }
    }
}

impl App for Dictionary {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Word", M_RANDOM, "Random Word", Some('R')),
            ("Word", M_FIND, "Find in Entry...", Some('F')),
            ("Word", M_COPY, "Copy Word", None),
            ("Options", M_CHOOSE, "Dictionaries...", None),
            ("Options", M_ABOUT, "About Dictionary", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let mut d = Dictionary { screen: Screen::List, file: File(String::new()), dict: None, rows: Vec::new(), history: Vec::new() };
        if pda::api_version().1 < 32 {
            d.show_list("");
            d.no_dict("This system is too old for Dictionary: update it first.");
            return d;
        }
        let files = dict_files();
        let last = fs::read_to_string("state.txt").unwrap_or_default().trim().to_string();
        let pick = if files.contains(&last) { Some(last) } else { files.first().cloned() };
        if let Some(name) = pick {
            d.open(&name);
        }
        d.show_list("");
        d
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }
}

pda::app!(Dictionary);
