//! Trips: a page for every journey.
//!
//! The list of trips, and a trip's four tabs: the plan by day (bookings, stays, things to
//! see; an entry can have its event in Date Book, through the records API, revision 31),
//! what to pack, what was spent, and notes. While a trip is on, its plan opens at today.
//! A trip is a Markdown file in `PDA/appdata/trips/` (the format: `crates/tripbook`); every
//! change is saved at once. `packing.txt` there is the list new trips start with, a thing a
//! line.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, flags, style, Kind, Rect};
use pda::dialog::{self, Input};
use pda::fs;
use pda::records::{self, Kind as RecKind};
use pda::{AlertKind, App, Event, Font};

use tripbook::{amount, civil, day_of, day_month, iso, one_line, parse_amount, range_words, short_day, Entry, Pack, Spend, Trip, When, KINDS, PACKING, SPEND_KINDS, STAY};
use webtext::doc::{fold, plain_into};

// the list, and shared by the screens
const LIST: u16 = 1;
const INFO: u16 = 2;
const STATUS: u16 = 3;
const B_NEW: u16 = 4;
// a trip
const TABS: u16 = 10;
const WHEN: u16 = 11;
const VIEW: u16 = 12;
const NOTES: u16 = 13;
const B_DONE: u16 = 14;
const B_DETAILS: u16 = 15;
// the forms
const F_NAME: u16 = 20;
const D_FROM: u16 = 21;
const D_TO: u16 = 22;
const F_CUR: u16 = 23;
const P_KIND: u16 = 24;
const T_FROM: u16 = 25;
const T_TO: u16 = 26;
const F_PLACE: u16 = 27;
const F_CODE: u16 = 28;
const F_NOTE: u16 = 29;
const C_EVENT: u16 = 30;
const C_PACK: u16 = 31;
const B_OK: u16 = 32;
const B_CANCEL: u16 = 33;
const B_DELETE: u16 = 34;
const L_TO: u16 = 35;
const LABELS: u16 = 40;

const M_NEW: u16 = 1;
const M_DETAILS: u16 = 2;
const M_DELETE: u16 = 3;
const M_COPY: u16 = 4;
const M_EVENTS: u16 = 5;
const M_TODO: u16 = 6;
const M_KEEP: u16 = 7;
const M_ADD: u16 = 8;
const M_CLEAR: u16 = 9;
const M_CSV: u16 = 10;
const M_ABOUT: u16 = 11;

const MAX_TRIPS: usize = 200;
const MAX_ITEMS: usize = 300;
const NOTES_MAX: usize = 8000;
const PACK_FILE: &str = "packing.txt";

const PLAN: i32 = 0;
const PACK: i32 = 1;
const MONEY: i32 = 2;
const NOTE: i32 = 3;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    List,
    Trip,
    /// The trip's name and dates (true: a new trip).
    Details(bool),
    /// A plan entry's form (none: a new one).
    Entry(Option<usize>),
    /// A spending's form.
    Spend(Option<usize>),
}

struct Item {
    file: String,
    trip: Trip,
}

struct Trips {
    screen: Screen,
    all: Vec<Item>,
    open: usize,
    tab: i32,
    /// The kind chosen in the entry's form.
    kind: String,
}

fn today() -> i32 {
    pda::time::now().div_euclid(86_400) as i32
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

fn set_day(id: u16, day: i32) {
    let (y, m, d) = civil(day);
    let _ = ctl::set_date(id, y, m as i32, d as i32);
}

fn get_day(id: u16) -> i32 {
    ctl::date(id).map(|(y, m, d)| day_of(y, m as u32, d as u32)).unwrap_or_else(|_| today())
}

fn get_time(id: u16) -> Option<i32> {
    ctl::value(id).ok().filter(|t| *t >= 0)
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            c if (c as u32) < 0x20 => o.push(' '),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// A file name for a trip: letters, digits, `-` and `_`, up to 31 with its ending.
fn file_for(name: &str, ext: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let mut p = String::new();
    for c in name.chars() {
        plain_into(&mut p, c);
    }
    let p: String = p.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(22).collect();
    let p = p.trim_matches(|c| c == '_' || c == '-');
    let p = if p.is_empty() { "Trip" } else { p };
    let mut f = format!("{}.{}", p, ext);
    let mut n = 2;
    while taken(&f) {
        f = format!("{}_{}.{}", p, n, ext);
        n += 1;
    }
    f
}

fn ask(title: &str, text: &str, yes: &str) -> bool {
    pda::alert(AlertKind::Confirm, title, text, &format!("{}|Cancel", yes)) == Some(0)
}

/// A line at the bottom, or a dialog for more than fits there.
fn say(text: &str) {
    if pda::text_width(Font::Std, text) < pda::screen().width - 10 {
        dialog::status(Some(text), 0);
    } else {
        pda::alert(AlertKind::Info, "Trips", text, "OK");
    }
}

const DENIED: &str = "Trips may not use your records: allow it in the launcher's Info.";

/// Saves an entry's event in Date Book. The ID is kept in the entry.
fn put_event(e: &mut Entry, trip: &str) -> pda::Result<()> {
    let old = if e.event.is_empty() {
        None
    } else {
        match records::get(RecKind::Event, &e.event) {
            Ok(t) => Some(t),
            Err(pda::Error::NotFound) => None, // deleted in Date Book: made again
            Err(x) => return Err(x),
        }
    };
    e.event = records::put(RecKind::Event, &e.event(trip, old.as_deref()))?;
    Ok(())
}

impl Trips {
    fn load(&mut self) {
        let mut files: Vec<String> = fs::list().into_iter().filter(|f| f.ends_with(".md")).collect();
        files.truncate(MAX_TRIPS);
        let t = today();
        self.all = files
            .into_iter()
            .filter_map(|file| {
                // a file that can't be read is left out, not shown empty and written over
                let b = fs::read(&file).ok()?;
                Some(Item { trip: Trip::parse(&String::from_utf8_lossy(&b), t), file })
            })
            .collect();
        self.sort();
    }

    /// Trips on or to come first, the soonest at the top, then the past ones, the latest first.
    fn sort(&mut self) {
        let t = today();
        self.all.sort_by_key(|i| match i.trip.when(t) {
            When::Past => (1, -i.trip.to),
            _ => (0, i.trip.from),
        });
    }

    fn trip(&self) -> Option<&Trip> {
        self.all.get(self.open).map(|i| &i.trip)
    }

    fn trip_mut(&mut self) -> Option<&mut Trip> {
        self.all.get_mut(self.open).map(|i| &mut i.trip)
    }

    fn save(&self) -> bool {
        let Some(i) = self.all.get(self.open) else { return false };
        // written beside and then put in its place, so a full card can't cut a trip short
        let ok = fs::write("saving.tmp", i.trip.text()).is_ok() && {
            let r = fs::rename("saving.tmp", &i.file);
            r.is_ok() || (fs::remove(&i.file).is_ok() && fs::rename("saving.tmp", &i.file).is_ok())
        };
        if !ok {
            say("The trip couldn't be saved: is the card full?");
        }
        ok
    }

    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    fn status_label(&self, x: i32) {
        let s = pda::screen();
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, bottom() + 4, s.width - x - 3, Font::Std.height()), "", flags::RIGHT);
    }

    // ---- The list ----

    fn show_list(&mut self) {
        self.screen = Screen::List;
        self.sort();
        ctl::clear();
        let s = pda::screen();
        pda::title("Trips");
        let empty = self.all.is_empty();
        if empty {
            let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, 24, s.width - 16, bottom() - 28), "", 0);
            let _ = ctl::set_long_text(
                INFO,
                "**No trips yet.**\n\nTap New to plan one: its days and bookings, what to pack, what it costs and your notes, on one page.",
            );
        } else {
            let t = today();
            let _ = ctl::add(LIST, Kind::List, Rect::new(0, 18, s.width, bottom() - 20), "", 0);
            let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
            let rows: Vec<String> = self.all.iter().map(|i| format!("{}\t{}", fold(&i.trip.name), range_words(i.trip.from, i.trip.to))).collect();
            let _ = ctl::set_items(LIST, &rows);
            let _ = ctl::set_row_menu(LIST, &["Open", "Details...", "Delete..."]);
            let x = 1 + pda::text_width(Font::Std, "New") + 14;
            self.status_label(x + 6);
            if let Some(i) = self.all.iter().find(|i| i.trip.when(t) != When::Past) {
                let _ = ctl::set_text(STATUS, &format!("{}: {}", fold(&i.trip.name), i.trip.when_words(t)));
            }
        }
        button(B_NEW, 1, "New");
        pda::form_draw();
    }

    // ---- A trip ----

    fn show_trip(&mut self) {
        let Some(t) = self.trip() else { return self.show_list() };
        let (name, when) = (fold(&t.name), t.when_words(today()));
        let dates = range_words(t.from, t.to);
        self.screen = Screen::Trip;
        ctl::clear();
        let s = pda::screen();
        pda::title(&name);
        let fh = Font::Std.height();
        let _ = ctl::add(TABS, Kind::Tabs, Rect::new(2, 19, s.width - 4, fh + 5), "", 0);
        let _ = ctl::set_items(TABS, &["Plan", "Packing", "Money", "Notes"]);
        let _ = ctl::set_value(TABS, self.tab);
        let top = 19 + fh + 5 + 3;
        match self.tab {
            PLAN => {
                let _ = ctl::add(WHEN, Kind::Label, Rect::new(5, top, s.width - 10, fh), &if when.is_empty() { dates } else { format!("{}: {}", dates, when) }, 0);
                let y = top + fh + 2;
                let _ = ctl::add(VIEW, Kind::TextView, Rect::new(4, y, s.width - 6, bottom() - y - 2), "", 0);
            }
            PACK | MONEY => {
                let _ = ctl::add(LIST, Kind::List, Rect::new(0, top, s.width, bottom() - top - 2), "", 0);
                let _ = ctl::set_style(LIST, if self.tab == PACK { style::LIST_CHECKS } else { style::LIST_COLUMNS });
                let _ = ctl::set_row_menu(LIST, if self.tab == PACK { &["Edit...", "Add to To Do", "Delete"][..] } else { &["Edit...", "Delete"][..] });
                let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, top + 2, s.width - 16, bottom() - top - 6), "", 0);
            }
            _ => {
                let notes = self.trip().map(|t| t.notes.clone()).unwrap_or_default();
                let long = notes.len() > NOTES_MAX;
                let f = flags::MULTILINE | if long { flags::READ_ONLY } else { 0 };
                let _ = ctl::field(NOTES, Rect::new(4, top, s.width - 8, bottom() - top - 2), notes.len().max(NOTES_MAX), &notes, f);
            }
        }
        let mut x = 1 + button(B_DONE, 1, "Done") + 4;
        if self.tab != NOTE {
            x += button(B_NEW, x, "New") + 4;
        }
        if self.tab == PLAN {
            x += button(B_DETAILS, x, "Details...") + 4;
        }
        self.status_label(x);
        pda::form_draw();
        self.fill();
    }

    fn fill(&mut self) {
        let Some(t) = self.trip() else { return };
        match self.tab {
            PLAN => {
                let text = if t.plan.is_empty() {
                    "Nothing is planned yet.\n\nTap New for a flight, a train, a place to stay or something to see. Each can be in Date Book too.".to_string()
                } else {
                    t.render(today())
                };
                let _ = ctl::set_long_text(VIEW, &text);
                ctl::draw(VIEW);
            }
            PACK => {
                let rows: Vec<String> = t.packing.iter().map(|p| fold(&p.text)).collect();
                let _ = ctl::set_items(LIST, &rows);
                for (i, p) in t.packing.iter().enumerate() {
                    let _ = ctl::set_checked(LIST, i as u32, p.done);
                }
                self.empty_or_list(rows.is_empty(), "Nothing to pack yet.\n\nTap New, or choose **Add My List** in the Packing menu.");
                self.count_packed();
            }
            MONEY => {
                let w = t.whole();
                let rows: Vec<String> = t
                    .spending
                    .iter()
                    .map(|s| {
                        let what = if s.text.is_empty() { &s.kind } else { &s.text };
                        format!("{}  {}\t{}", day_month(s.day), fold(what), amount(s.amount, w))
                    })
                    .collect();
                let total = amount(t.total(), w);
                let total = if t.currency.is_empty() { total } else { format!("{} {}", total, fold(&t.currency)) };
                // the totals by kind after the rows; tapping them does nothing
                let mut all = rows.clone();
                let kinds = t.by_kind();
                if kinds.len() > 1 {
                    all.push(String::new());
                    all.extend(kinds.iter().map(|(k, v)| format!("{} in all\t{}", fold(k), amount(*v, w))));
                }
                let _ = ctl::set_items(LIST, &all);
                self.empty_or_list(rows.is_empty(), "Nothing spent yet.\n\nTap New to write something down.");
                if !rows.is_empty() {
                    self.status(&format!("Total: {}", total));
                } else {
                    self.status("");
                }
            }
            _ => {}
        }
    }

    fn empty_or_list(&self, empty: bool, text: &str) {
        let _ = ctl::show(LIST, !empty);
        let _ = ctl::show(INFO, empty);
        if empty {
            let _ = ctl::set_long_text(INFO, text);
            ctl::draw(INFO);
        } else {
            ctl::draw(LIST);
        }
    }

    fn count_packed(&self) {
        let Some(t) = self.trip() else { return };
        let n = t.packing.len();
        self.status(&match (n, t.unpacked()) {
            (0, _) => String::new(),
            (_, 0) => "All packed".to_string(),
            (_, u) => format!("{} of {} packed", n - u, n),
        });
    }

    /// The notes are kept when the tab or the app is left.
    fn keep_notes(&mut self) {
        if self.screen != Screen::Trip || self.tab != NOTE {
            return;
        }
        let text = ctl::field_text(NOTES);
        let text = text.trim_matches('\n');
        let Some(t) = self.trip_mut() else { return };
        if t.notes.len() <= NOTES_MAX && t.notes != text {
            t.notes = text.to_string();
            self.save();
        }
    }

    // ---- The forms ----

    fn label(&self, n: u16, y: i32, text: &str) {
        let _ = ctl::add(LABELS + n, Kind::Label, Rect::new(2, y, 58, Font::Bold.height()), text, flags::RIGHT);
        let _ = ctl::set_font(LABELS + n, Font::Bold);
    }

    fn form_buttons(&self, delete: bool) {
        let mut x = 1 + button(B_OK, 1, "OK") + 4;
        let _ = ctl::set_style(B_OK, style::BUTTON_DEFAULT);
        x += button(B_CANCEL, x, "Cancel") + 4;
        if delete {
            button(B_DELETE, x, "Delete...");
        }
    }

    fn show_details(&mut self, new: bool) {
        if new && self.all.len() >= MAX_TRIPS {
            return say("200 trips: delete one first.");
        }
        let t = if new { Trip { from: today(), to: today(), ..Default::default() } } else { self.trip().cloned().unwrap_or_default() };
        self.screen = Screen::Details(new);
        ctl::clear();
        let s = pda::screen();
        let fh = Font::Std.height() + 2;
        pda::title(if new { "New Trip" } else { "Trip Details" });
        self.label(0, 30, "Name:");
        let _ = ctl::field(F_NAME, Rect::new(64, 30, s.width - 70, fh), 60, &t.name, 0);
        self.label(1, 54, "From:");
        let _ = ctl::add(D_FROM, Kind::Date, Rect::new(64, 54, 110, fh), "", 0);
        set_day(D_FROM, t.from);
        self.label(2, 78, "To:");
        let _ = ctl::add(D_TO, Kind::Date, Rect::new(64, 78, 110, fh), "", 0);
        set_day(D_TO, t.to);
        self.label(3, 102, "Pay in:");
        let _ = ctl::field(F_CUR, Rect::new(64, 102, 60, fh), 12, &t.currency, 0);
        let _ = ctl::set_hint(F_CUR, "EUR");
        let _ = ctl::set_words(F_CUR, false);
        if new {
            let _ = ctl::add(C_PACK, Kind::Check, Rect::new(64, 128, s.width - 70, fh + 2), "Start with my packing list", 0);
            let _ = ctl::set_value(C_PACK, 1);
        }
        self.form_buttons(!new);
        pda::form_draw();
        if new {
            let _ = ctl::focus(F_NAME);
        }
    }

    fn finish_details(&mut self, new: bool) {
        let name = one_line(&ctl::field_text(F_NAME));
        if name.is_empty() {
            return say("Where are you going? Give the trip a name.");
        }
        let (a, b) = (get_day(D_FROM), get_day(D_TO));
        let currency = one_line(&ctl::field_text(F_CUR));
        let file = if new {
            // the whole folder's names, so a file that couldn't be read isn't written over
            let names = fs::list();
            let file = file_for(&name, "md", &|n| names.iter().any(|f| f.eq_ignore_ascii_case(n)));
            let mut trip = Trip::default();
            if ctl::value(C_PACK).unwrap_or(0) != 0 {
                trip.add_packing(&packing_list());
            }
            self.all.push(Item { file: file.clone(), trip });
            self.open = self.all.len() - 1;
            self.tab = PLAN;
            file
        } else {
            match self.all.get(self.open) {
                Some(i) => i.file.clone(),
                None => return,
            }
        };
        if let Some(t) = self.trip_mut() {
            (t.name, t.from, t.to, t.currency) = (name, a.min(b), a.max(b), currency);
        }
        self.save();
        self.sort();
        self.open = self.all.iter().position(|i| i.file == file).unwrap_or(0);
        self.show_trip();
    }

    fn delete_trip(&mut self) -> bool {
        let Some(t) = self.trip() else { return false };
        let events: Vec<String> = t.plan.iter().filter(|e| !e.event.is_empty()).map(|e| e.event.clone()).collect();
        let q = format!("Delete \"{}\" with its plan, packing, spending and notes?", fold(&t.name));
        if !ask("Delete Trip", &q, "Delete") {
            return false;
        }
        if !events.is_empty() && ask("Delete Trip", "Delete its events in Date Book too?", "Delete") {
            for id in events {
                let _ = records::delete(RecKind::Event, &id);
            }
        }
        if fs::remove(&self.all[self.open].file).is_err() {
            say("The trip couldn't be deleted.");
            return false;
        }
        self.all.remove(self.open);
        self.open = 0;
        true
    }

    fn show_entry(&mut self, n: Option<usize>) {
        let Some(t) = self.trip() else { return };
        if n.is_none() && t.plan.len() >= MAX_ITEMS {
            return say("The plan is full.");
        }
        let e = match n.and_then(|n| t.plan.get(n)) {
            Some(e) => e.clone(),
            // a new entry is on the day the trip is at, else its first
            None => Entry { day: today().clamp(t.from, t.to), kind: KINDS[0].to_string(), ..Default::default() },
        };
        let last = t.to;
        self.screen = Screen::Entry(n);
        self.kind = e.kind.clone();
        ctl::clear();
        let s = pda::screen();
        let fh = Font::Std.height() + 2;
        let step = fh + 5;
        pda::title(if n.is_some() { "Plan" } else { "New in the Plan" });
        let mut y = 22;
        let w = s.width - 70;
        self.label(0, y, "Kind:");
        let mut kinds: Vec<&str> = KINDS.to_vec();
        if !kinds.contains(&e.kind.as_str()) {
            kinds.push(&e.kind); // a kind written on a computer
        }
        let _ = ctl::add(P_KIND, Kind::Popup, Rect::new(64, y, 90, fh), "", 0);
        let _ = ctl::set_items(P_KIND, &kinds);
        let _ = ctl::set_value(P_KIND, kinds.iter().position(|k| *k == e.kind).unwrap_or(0) as i32);
        y += step;
        self.label(1, y, "What:");
        let _ = ctl::field(F_NAME, Rect::new(64, y, w, fh), 100, &e.title, 0);
        y += step;
        self.label(2, y, "When:");
        let _ = ctl::add(D_FROM, Kind::Date, Rect::new(64, y, 86, fh), "", 0);
        set_day(D_FROM, e.day);
        let _ = ctl::add(T_FROM, Kind::Time, Rect::new(156, y, s.width - 160, fh), "", flags::NO_TIME);
        let _ = ctl::set_value(T_FROM, e.start.unwrap_or(-1));
        y += step;
        let _ = ctl::add(L_TO, Kind::Label, Rect::new(2, y, 58, Font::Bold.height()), "Until:", flags::RIGHT);
        let _ = ctl::set_font(L_TO, Font::Bold);
        let _ = ctl::add(D_TO, Kind::Date, Rect::new(64, y, 86, fh), "", 0);
        set_day(D_TO, e.until.unwrap_or_else(|| last.max(e.day)));
        let _ = ctl::add(T_TO, Kind::Time, Rect::new(156, y, s.width - 160, fh), "", flags::NO_TIME);
        let _ = ctl::set_value(T_TO, e.end.unwrap_or(-1));
        y += step;
        self.label(3, y, "Place:");
        let _ = ctl::field(F_PLACE, Rect::new(64, y, w, fh), 160, &e.place, 0);
        y += step;
        self.label(4, y, "Code:");
        let _ = ctl::field(F_CODE, Rect::new(64, y, w, fh), 40, &e.code, 0);
        let _ = ctl::set_hint(F_CODE, "Booking, seat, gate");
        let _ = ctl::set_words(F_CODE, false);
        y += step;
        self.label(5, y, "Note:");
        let _ = ctl::field(F_NOTE, Rect::new(64, y, w, fh), 200, &e.note, 0);
        y += step;
        let _ = ctl::add(C_EVENT, Kind::Check, Rect::new(64, y, w, fh + 2), "In Date Book", 0);
        let _ = ctl::set_value(C_EVENT, !e.event.is_empty() as i32);
        self.form_buttons(n.is_some());
        self.stay_fields(e.until.is_some());
        pda::form_draw();
        if n.is_none() {
            let _ = ctl::focus(F_NAME);
        }
    }

    /// Only a stay has a last day.
    fn stay_fields(&self, has_until: bool) {
        let _ = ctl::show(D_TO, self.kind == STAY || has_until);
    }

    fn finish_entry(&mut self, n: Option<usize>) {
        let mut e = match n.and_then(|n| self.trip().and_then(|t| t.plan.get(n))) {
            Some(e) => e.clone(),
            None => Entry::default(),
        };
        e.title = one_line(&ctl::field_text(F_NAME));
        if e.title.is_empty() {
            return say("What is it? Fill in What.");
        }
        let stays = self.kind == STAY || (e.until.is_some() && self.kind == e.kind);
        e.kind = self.kind.clone();
        e.day = get_day(D_FROM);
        e.start = get_time(T_FROM);
        e.end = get_time(T_TO);
        e.until = stays.then(|| get_day(D_TO));
        if e.until.is_some_and(|u| u < e.day) {
            return say("It ends before it starts.");
        }
        if e.until.is_none() && e.start.is_none() && e.end.is_some() {
            return say("Choose when it starts, too.");
        }
        e.place = one_line(&ctl::field_text(F_PLACE));
        e.code = one_line(&ctl::field_text(F_CODE));
        e.note = one_line(&ctl::field_text(F_NOTE));
        let want = ctl::value(C_EVENT).unwrap_or(0) != 0;
        let name = self.trip().map(|t| t.name.clone()).unwrap_or_default();
        let mut trouble = None;
        if want {
            trouble = put_event(&mut e, &name).err();
        } else if !e.event.is_empty() {
            match records::delete(RecKind::Event, &e.event) {
                Ok(()) | Err(pda::Error::NotFound) => e.event.clear(),
                Err(x) => trouble = Some(x),
            }
        }
        if let Some(t) = self.trip_mut() {
            match n.and_then(|n| t.plan.get_mut(n)) {
                Some(p) => *p = e,
                None => t.plan.push(e),
            }
            t.sort();
        }
        let saved = self.save();
        self.show_trip();
        match trouble {
            _ if !saved => say("The trip couldn't be saved: is the card full?"),
            Some(pda::Error::Denied) => say("Date Book wasn't changed: not allowed, or the event is private and hidden."),
            Some(_) => say("Date Book's event couldn't be changed."),
            None => {}
        }
    }

    fn delete_entry(&mut self, n: usize) {
        let Some(e) = self.trip().and_then(|t| t.plan.get(n)).cloned() else { return };
        let more = if e.event.is_empty() { "" } else { " Its event in Date Book is deleted too." };
        if !ask("Delete", &format!("Delete \"{}\" from the plan?{}", fold(&e.title), more), "Delete") {
            return;
        }
        if !e.event.is_empty() {
            let _ = records::delete(RecKind::Event, &e.event);
        }
        if let Some(t) = self.trip_mut() {
            t.plan.remove(n);
        }
        self.save();
        self.show_trip();
    }

    fn show_spend(&mut self, n: Option<usize>) {
        let Some(t) = self.trip() else { return };
        if n.is_none() && t.spending.len() >= MAX_ITEMS {
            return say("The list is full.");
        }
        let e = match n.and_then(|n| t.spending.get(n)) {
            Some(e) => e.clone(),
            None => Spend { day: today(), kind: "Food".to_string(), ..Default::default() },
        };
        let cur = fold(&t.currency);
        self.screen = Screen::Spend(n);
        self.kind = e.kind.clone();
        ctl::clear();
        let s = pda::screen();
        let fh = Font::Std.height() + 2;
        pda::title(if n.is_some() { "Spending" } else { "New Spending" });
        self.label(0, 30, "Amount:");
        let a = if n.is_some() { amount(e.amount, true) } else { String::new() };
        let _ = ctl::field(F_NAME, Rect::new(64, 30, 70, fh), 12, &a, flags::NUMBER);
        let _ = ctl::add(L_TO, Kind::Label, Rect::new(140, 30, s.width - 144, fh), &cur, 0);
        self.label(1, 54, "On:");
        let _ = ctl::add(D_FROM, Kind::Date, Rect::new(64, 54, 110, fh), "", 0);
        set_day(D_FROM, e.day);
        self.label(2, 78, "Kind:");
        let mut kinds: Vec<&str> = SPEND_KINDS.to_vec();
        if !kinds.contains(&e.kind.as_str()) {
            kinds.push(&e.kind);
        }
        let _ = ctl::add(P_KIND, Kind::Popup, Rect::new(64, 78, 90, fh), "", 0);
        let _ = ctl::set_items(P_KIND, &kinds);
        let _ = ctl::set_value(P_KIND, kinds.iter().position(|k| *k == e.kind).unwrap_or(0) as i32);
        self.label(3, 102, "For:");
        let _ = ctl::field(F_NOTE, Rect::new(64, 102, s.width - 70, fh), 80, &e.text, 0);
        self.form_buttons(n.is_some());
        pda::form_draw();
        if n.is_none() {
            let _ = ctl::focus(F_NAME);
        }
    }

    fn finish_spend(&mut self, n: Option<usize>) {
        let Some(a) = parse_amount(&ctl::field_text(F_NAME)) else { return say("How much? Write an amount such as 12.50.") };
        let e = Spend { day: get_day(D_FROM), amount: a, kind: self.kind.clone(), text: one_line(&ctl::field_text(F_NOTE)) };
        if let Some(t) = self.trip_mut() {
            match n.and_then(|n| t.spending.get_mut(n)) {
                Some(s) => *s = e,
                None => t.spending.push(e),
            }
            t.sort();
        }
        self.save();
        self.show_trip();
    }

    fn delete_spend(&mut self, n: usize) {
        let Some(s) = self.trip().and_then(|t| t.spending.get(n)) else { return };
        let q = format!("Delete {} {}?", amount(s.amount, false), fold(if s.text.is_empty() { &s.kind } else { &s.text }));
        if !ask("Delete", &q, "Delete") {
            return;
        }
        if let Some(t) = self.trip_mut() {
            t.spending.remove(n);
        }
        self.save();
        self.show_trip();
    }

    fn edit_pack(&mut self, n: Option<usize>) {
        let Some(t) = self.trip() else { return };
        if n.is_none() && t.packing.len() >= MAX_ITEMS {
            return say("The list is full.");
        }
        let text = n.and_then(|n| t.packing.get(n)).map(|p| p.text.clone()).unwrap_or_default();
        let title = if n.is_some() { "Packing" } else { "New to Pack" };
        let Some(a) = dialog::prompt(title, "", &text, Input::Text, 60) else { return };
        let a = one_line(&a);
        if a.is_empty() {
            return;
        }
        if let Some(t) = self.trip_mut() {
            match n.and_then(|n| t.packing.get_mut(n)) {
                Some(p) => p.text = a,
                None => t.packing.push(Pack { text: a, done: false }),
            }
        }
        self.save();
        self.fill();
    }

    // ---- To Do, Date Book, lists ----

    /// A to-do, due the day before the trip (or today when that has passed).
    fn todo(&self, text: &str, from: i32) {
        let due = (from - 1).max(today());
        let rec = format!("{{\"text\": {}, \"done\": false, \"due\": \"{}\"}}", json_str(text), iso(due));
        match records::put(RecKind::Todo, &rec) {
            Ok(_) => dialog::status(Some(&format!("In To Do, due {}.", short_day(due))), 1500),
            Err(pda::Error::Denied) => say(DENIED),
            Err(_) => say("It couldn't be added to To Do."),
        }
    }

    /// Every entry of the plan gets its event.
    fn all_events(&mut self) {
        let Some(t) = self.trip() else { return };
        let name = t.name.clone();
        let n = t.plan.iter().filter(|e| e.event.is_empty()).count();
        if n == 0 {
            return say("The whole plan is in Date Book already.");
        }
        if !ask("Date Book", &format!("Put {} from this plan in Date Book?", if n == 1 { "1 entry".to_string() } else { format!("{} entries", n) }), "Add") {
            return;
        }
        let mut added = 0;
        let mut trouble = None;
        if let Some(t) = self.trip_mut() {
            for e in t.plan.iter_mut().filter(|e| e.event.is_empty()) {
                match put_event(e, &name) {
                    Ok(()) => added += 1,
                    Err(x) => {
                        trouble = Some(x);
                        break;
                    }
                }
            }
        }
        if added > 0 {
            self.save();
        }
        match trouble {
            Some(pda::Error::Denied) => say(DENIED),
            Some(_) => say(&format!("Only {} of {} could be added.", added, n)),
            None => dialog::status(Some(&format!("{} added to Date Book.", added)), 1500),
        }
    }

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::List, LIST) if value >= 0 => {
                self.open = value as usize;
                self.tab = PLAN;
                self.show_trip();
            }
            (Screen::List, B_NEW) => self.show_details(true),
            (Screen::Trip, TABS) => {
                self.keep_notes();
                self.tab = value;
                self.show_trip();
            }
            (Screen::Trip, VIEW) if value > 0 => {
                if let Some(n) = ctl::link(VIEW, value).and_then(|l| l.strip_prefix("e:").and_then(|n| n.parse().ok())) {
                    self.show_entry(Some(n));
                }
            }
            (Screen::Trip, LIST) if value >= 0 => {
                let n = value as usize;
                if self.tab == PACK {
                    let on = ctl::checked(LIST, n as u32).unwrap_or(false);
                    if let Some(p) = self.trip_mut().and_then(|t| t.packing.get_mut(n)) {
                        p.done = on;
                        self.save();
                        self.count_packed();
                    }
                } else if self.trip().is_some_and(|t| n < t.spending.len()) {
                    self.show_spend(Some(n));
                }
            }
            (Screen::Trip, B_NEW) => match self.tab {
                PLAN => self.show_entry(None),
                PACK => self.edit_pack(None),
                _ => self.show_spend(None),
            },
            (Screen::Trip, B_DETAILS) => self.show_details(false),
            (Screen::Trip, B_DONE) => {
                self.keep_notes();
                self.show_list();
            }
            (Screen::Details(new), B_OK) => self.finish_details(new),
            (Screen::Details(true), B_CANCEL) => self.show_list(),
            (Screen::Details(false), B_DELETE) => {
                if self.delete_trip() {
                    self.show_list();
                }
            }
            (Screen::Details(_), D_FROM) => {
                if get_day(D_TO) < get_day(D_FROM) {
                    set_day(D_TO, get_day(D_FROM));
                    ctl::draw(D_TO);
                }
            }
            (Screen::Entry(n), P_KIND) => {
                let Some(old) = self.trip().map(|t| n.and_then(|n| t.plan.get(n)).cloned().unwrap_or_default()) else { return };
                self.kind = KINDS.get(value as usize).map_or(old.kind.clone(), |k| k.to_string());
                self.stay_fields(old.until.is_some() && self.kind == old.kind);
                pda::form_draw();
            }
            (Screen::Spend(n), P_KIND) => {
                let old = n.and_then(|n| self.trip().and_then(|t| t.spending.get(n))).map(|s| s.kind.clone()).unwrap_or_default();
                self.kind = SPEND_KINDS.get(value as usize).map_or(old, |k| k.to_string());
            }
            (Screen::Entry(n), B_OK) => self.finish_entry(n),
            (Screen::Entry(Some(n)), B_DELETE) => self.delete_entry(n),
            (Screen::Spend(n), B_OK) => self.finish_spend(n),
            (Screen::Spend(Some(n)), B_DELETE) => self.delete_spend(n),
            (_, B_CANCEL) => self.show_trip(),
            _ => {}
        }
    }

    fn row_menu(&mut self, row: i32, item: i32) {
        if row < 0 {
            return;
        }
        let n = row as usize;
        if self.screen == Screen::List {
            if n >= self.all.len() {
                return;
            }
            self.open = n;
            self.tab = PLAN;
            match item {
                0 => self.show_trip(),
                1 => self.show_details(false),
                2 => {
                    if self.delete_trip() {
                        self.show_list();
                    }
                }
                _ => {}
            }
            return;
        }
        if self.screen != Screen::Trip {
            return;
        }
        let Some(t) = self.trip() else { return };
        if self.tab == PACK {
            let Some(p) = t.packing.get(n) else { return };
            match item {
                0 => self.edit_pack(Some(n)),
                1 => self.todo(&format!("{} ({})", p.text, t.name), t.from),
                2 => {
                    if let Some(t) = self.trip_mut() {
                        t.packing.remove(n);
                    }
                    self.save();
                    self.fill();
                }
                _ => {}
            }
        } else if self.tab == MONEY && n < t.spending.len() {
            match item {
                0 => self.show_spend(Some(n)),
                1 => self.delete_spend(n),
                _ => {}
            }
        }
    }

    fn menu(&mut self, id: u16) {
        if id == M_ABOUT {
            pda::alert(
                AlertKind::Info,
                "About Trips",
                "Trips 1.0\n\nA page for every journey. Trips are Markdown files in the card's PDA/appdata/trips folder. Times are local to the place.",
                "OK",
            );
            return;
        }
        // a form half filled in isn't thrown away by a menu
        if !matches!(self.screen, Screen::List | Screen::Trip) {
            return say("Finish this first: tap OK or Cancel.");
        }
        self.keep_notes();
        if id == M_NEW {
            return self.show_details(true);
        }
        if self.screen == Screen::List {
            return say("Open a trip first.");
        }
        let Some(t) = self.trip() else { return };
        match id {
            M_DETAILS => self.show_details(false),
            M_DELETE => {
                if self.delete_trip() {
                    self.show_list();
                }
            }
            M_COPY => {
                dialog::clipboard_set(&t.plain());
                dialog::status(Some("The plan is on the clipboard."), 1500);
            }
            M_EVENTS => self.all_events(),
            M_TODO => {
                let n = t.unpacked();
                if n == 0 {
                    return say("Nothing is left to pack.");
                }
                self.todo(&format!("Pack for {}", t.name), t.from);
            }
            M_KEEP => {
                if t.packing.is_empty() {
                    return say("This trip has nothing to pack.");
                }
                if !ask("My Packing List", "Start new trips with this trip's packing list?", "Keep") {
                    return;
                }
                let list: String = t.packing.iter().map(|p| format!("{}\n", one_line(&p.text))).collect();
                match fs::write(PACK_FILE, list) {
                    Ok(()) => dialog::status(Some("Kept for new trips."), 1500),
                    Err(_) => say("The list couldn't be saved."),
                }
            }
            M_ADD => {
                let n = self.trip_mut().map_or(0, |t| t.add_packing(&packing_list()));
                if n > 0 {
                    self.save();
                }
                self.tab = PACK;
                self.show_trip();
                dialog::status(Some(&format!("{} added.", n)), 1500);
            }
            M_CLEAR => {
                if let Some(t) = self.trip_mut() {
                    t.packing.iter_mut().for_each(|p| p.done = false);
                }
                self.save();
                self.tab = PACK;
                self.show_trip();
            }
            M_CSV => {
                if t.spending.is_empty() {
                    return say("Nothing is spent yet.");
                }
                let file = file_for(&t.name, "csv", &|_| false);
                match fs::write(&file, t.csv()) {
                    Ok(()) => say(&format!("Saved as {} in the card's PDA/appdata/trips.", file)),
                    Err(_) => say("It couldn't be saved."),
                }
            }
            _ => {}
        }
    }
}

/// The page of a trip (plan, packing, spending, notes) that a place in its file is on: its
/// last "## " heading before it.
fn tab_at(f: &pda::FindTarget) -> i32 {
    let b = fs::read(&f.file).unwrap_or_default();
    let before = String::from_utf8_lossy(&b[..(f.offset as usize).min(b.len())]).into_owned();
    match before.lines().rev().find_map(|l| l.strip_prefix("## ")) {
        Some("Packing") => PACK,
        Some("Spending") => MONEY,
        Some("Notes") => NOTE,
        _ => PLAN,
    }
}

/// The list new trips start with: the user's, else a first one.
fn packing_list() -> String {
    fs::read(PACK_FILE).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_else(|_| PACKING.to_string())
}

impl App for Trips {
    fn start() -> Self {
        let s = pda::time::style();
        tripbook::set_style(s.h24, s.order == pda::time::Order::MonthFirst, s.week_start);
        for (m, id, label, key) in [
            ("Trip", M_NEW, "New Trip...", Some('N')),
            ("Trip", M_DETAILS, "Details...", Some('D')),
            ("Trip", M_EVENTS, "Plan to Date Book...", Some('B')),
            ("Trip", M_COPY, "Copy Plan", None),
            ("Trip", M_CSV, "Spending as CSV", None),
            ("Trip", M_DELETE, "Delete Trip...", None),
            ("Packing", M_ADD, "Add My List", None),
            ("Packing", M_KEEP, "Keep as My List...", None),
            ("Packing", M_CLEAR, "Untick All", None),
            ("Packing", M_TODO, "Remind Me in To Do", None),
            ("Options", M_ABOUT, "About Trips", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let mut a = Trips { screen: Screen::List, all: Vec::new(), open: 0, tab: PLAN, kind: String::new() };
        a.load();
        let t = today();
        // opened from a trip the Find button found: the page the match is on
        if let Some(f) = pda::find_target() {
            if let Some(i) = a.all.iter().position(|i| i.file == f.file) {
                a.open = i;
                a.tab = tab_at(&f);
                a.show_trip();
                return a;
            }
        }
        // during a trip, the app opens on it
        match a.all.iter().position(|i| matches!(i.trip.when(t), When::Day(..))) {
            Some(i) => {
                a.open = i;
                a.show_trip();
            }
            None => a.show_list(),
        }
        a
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Menu(id) => self.menu(id),
            Event::RowMenu { row, item, .. } => self.row_menu(row as i32, item as i32),
            _ => {}
        }
    }

    fn stop(&mut self) {
        self.keep_notes();
    }
}

pda::app!(Trips);
