//! Transit: a town's buses, trains and ferries, without a connection.
//!
//! A timetable is made on a computer by the Apps repo's `tools/mktransit.py` from the GTFS
//! feed its agency publishes, and copied to the card's `PDA/appdata/transit/`; the app reads
//! it in parts (`crates/timetable`, which also plans the journeys). Stops are found by name or
//! by the GPS; a stop shows what leaves next, a departure the whole run's stops. Journeys are
//! planned from one stop to another with up to five rides and short walks.
//!
//! The app's files: `*.transit` (timetables, copied in), and `state.txt`: `file NAME`, then
//! `stop`, `from` and `to` lines, each a stop as "latitude longitude name" (millionths of a
//! degree), found again by name in a newer timetable.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, flags, style, Kind, Rect};
use pda::dialog;
use pda::fs;
use pda::{feature, AlertKind, App, Event, Feature, Font, Location};

use days::{civil, day_of, range_words, set_style, short_day, time_range, time_words};
use timetable::plan::{Failed, Journey, Leg};
use timetable::{Departure, Line, Source, Timetable, DAY};

const TABS: u16 = 1;
const FIELD: u16 = 2;
const LIST: u16 = 3;
const INFO: u16 = 4;
const STATUS: u16 = 5;
const D_DAY: u16 = 6;
const T_TIME: u16 = 7;
const B_NOW: u16 = 8;
const B_BACK: u16 = 9;
const B_NEAR: u16 = 10;
const B_SAVE: u16 = 11;
const B_FROM: u16 = 12;
const B_TO: u16 = 13;
const B_FIND: u16 = 14;
const B_SWAP: u16 = 15;
const VIEW: u16 = 16;
const L_FROM: u16 = 17;
const L_TO: u16 = 18;

const M_FROM: u16 = 1;
const M_TO: u16 = 2;
const M_SAVE: u16 = 3;
const M_CHOOSE: u16 = 4;
const M_ABOUT: u16 = 5;

const ROWS: usize = 40;
const SAVED_MAX: usize = 60;
const JOURNEYS: usize = 4;

struct File(String);

impl Source for File {
    fn read(&mut self, off: u32, len: usize) -> Option<Vec<u8>> {
        let mut buf = Vec::new();
        buf.try_reserve_exact(len).ok()?;
        buf.resize(len, 0u8);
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

/// A stop in `state.txt`.
#[derive(Clone, PartialEq)]
struct Saved {
    lat: i32,
    lon: i32,
    name: String,
}

impl Saved {
    fn parse(s: &str) -> Option<Saved> {
        let mut p = s.splitn(3, ' ');
        Some(Saved { lat: p.next()?.parse().ok()?, lon: p.next()?.parse().ok()?, name: p.next()?.trim().to_string() })
    }

    fn line(&self, what: &str) -> String {
        format!("{} {} {} {}\n", what, self.lat, self.lon, self.name)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum End {
    From,
    To,
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Main,
    /// A stop chosen for a journey.
    Pick(End),
    Board(u32),
    /// A run's stops; `at` is the one it was opened from.
    Run { pattern: u32, run: u16, base: i32, at: u16 },
    /// A journey found.
    Way(usize),
}

struct Transit {
    screen: Screen,
    /// The screens under it.
    under: Vec<Screen>,
    tab: i32,
    file: String,
    table: Option<Timetable<File>>,
    saved: Vec<Saved>,
    from: Option<Saved>,
    to: Option<Saved>,
    /// The day and time asked about; `live`: now, and going on with the clock.
    day: i32,
    min: i32,
    live: bool,
    /// Looking for the position.
    near: bool,
    /// The stops, or the run's, in the list.
    rows: Vec<u32>,
    board: Vec<Departure>,
    ways: Vec<Journey>,
    /// The day the journeys were asked for.
    ways_day: i32,
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

fn files() -> Vec<String> {
    let mut l: Vec<String> = fs::list().into_iter().filter(|n| n.ends_with(".transit")).collect();
    l.sort();
    l
}

fn clock(min: i32) -> String {
    time_words(min.rem_euclid(DAY))
}

/// A time with its day when it isn't the one asked about: "Sat 00:30".
fn clock_on(day: i32, min: i32) -> String {
    match min.div_euclid(DAY) {
        0 => clock(min),
        n => {
            let d = short_day(day + n);
            format!("{} {}", d.get(..3).unwrap_or(&d), clock(min))
        }
    }
}

fn long(min: i32) -> String {
    if min < 60 {
        format!("{} min", min)
    } else {
        format!("{} h {:02}", min / 60, min % 60)
    }
}

/// A line's name in a row: one with only a long name ("Wend Valley Line") would push out
/// where it goes.
fn short(l: &Line) -> String {
    if l.name.chars().count() > 8 {
        l.kind_word().to_string()
    } else {
        l.name.clone()
    }
}

/// Text for a text view: the characters its Markdown would take as marks.
fn plain(s: &str) -> String {
    s.chars().map(|c| if matches!(c, '*' | '[' | ']' | '`' | '{' | '}' | '\\') { ' ' } else { c }).collect()
}

impl Transit {
    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    fn status_label(&self, x: i32) {
        let s = pda::screen();
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, bottom() + 5, s.width - x - 3, Font::Small.height()), "", flags::RIGHT);
        let _ = ctl::set_font(STATUS, Font::Small);
    }

    fn bad_file(&self) {
        pda::alert(AlertKind::Error, "Transit", "The timetable can't be read. Copy it to the card again.", "OK");
    }

    fn save(&self) {
        let mut t = format!("file {}\n", self.file);
        for s in &self.saved {
            t += &s.line("stop");
        }
        for (what, s) in [("from", &self.from), ("to", &self.to)] {
            if let Some(s) = s {
                t += &s.line(what);
            }
        }
        if fs::write("state.txt", t).is_err() {
            dialog::status(Some("Couldn't be saved: is the card full?"), 0);
        }
    }

    fn now(&mut self) {
        let t = pda::time::now();
        self.day = t.div_euclid(86_400) as i32;
        self.min = (t.rem_euclid(86_400) / 60) as i32;
    }

    fn as_saved(&mut self, place: u32) -> Option<Saved> {
        let t = self.table.as_mut()?;
        let (lat, lon) = t.position(place)?;
        Some(Saved { lat, lon, name: t.name(place)? })
    }

    fn id_of(&mut self, s: &Saved) -> Option<u32> {
        self.table.as_mut()?.locate(&s.name, s.lat, s.lon)
    }

    fn go(&mut self, to: Screen) {
        self.near = false;
        if self.under.len() < 20 {
            self.under.push(self.screen);
        }
        self.screen = to;
        self.show();
    }

    fn back(&mut self) {
        self.near = false;
        self.screen = self.under.pop().unwrap_or(Screen::Main);
        self.show();
    }

    fn show(&mut self) {
        if self.live {
            self.now();
        }
        ctl::clear();
        match self.screen {
            Screen::Main if self.tab == 1 => self.show_journey(),
            Screen::Main | Screen::Pick(_) => self.show_stops(),
            Screen::Board(p) => self.show_board(p),
            Screen::Run { pattern, run, base, at } => self.show_run(pattern, run, base, at),
            Screen::Way(i) => self.show_way(i),
        }
    }

    fn tabs(&self) -> i32 {
        let s = pda::screen();
        let h = Font::Std.height() + 5;
        let _ = ctl::add(TABS, Kind::Tabs, Rect::new(2, 19, s.width - 4, h), "", 0);
        let _ = ctl::set_items(TABS, &["Stops", "Journey"]);
        let _ = ctl::set_value(TABS, self.tab);
        19 + h + 4
    }

    // ---- Stops ----

    fn show_stops(&mut self) {
        let s = pda::screen();
        let fh = Font::Std.height() + 4;
        let mut y = 21;
        match self.screen {
            Screen::Pick(End::From) => pda::title("From"),
            Screen::Pick(End::To) => pda::title("To"),
            _ => {
                pda::title("Transit");
                y = self.tabs();
            }
        }
        let _ = ctl::field(FIELD, Rect::new(4, y, s.width - 8, fh), 48, "", 0);
        let _ = ctl::set_style(FIELD, style::FIELD_SEARCH);
        let _ = ctl::set_hint(FIELD, "Part of a stop's name");
        let _ = ctl::set_words(FIELD, false);
        y += fh + 2;
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, y, s.width, bottom() - y - 2), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, y + 4, s.width - 16, bottom() - y - 8), "", 0);
        let mut x = 1;
        if self.screen != Screen::Main {
            x += button(B_BACK, x, "Cancel") + 4;
        }
        if self.table.is_some() && feature(Feature::Location).is_some() {
            x += button(B_NEAR, x, "Near Me") + 4;
        }
        self.status_label(x);
        if self.table.is_some() {
            let _ = ctl::focus(FIELD);
        } else {
            let _ = ctl::show(FIELD, false);
        }
        pda::form_draw();
        self.fill_stops();
    }

    fn info(&self, text: &str) {
        let _ = ctl::show(LIST, text.is_empty());
        let _ = ctl::show(INFO, !text.is_empty());
        let _ = ctl::set_long_text(INFO, text);
        ctl::draw(INFO);
        ctl::draw(LIST);
    }

    /// The stops found, or the saved ones while nothing is typed.
    fn fill_stops(&mut self) {
        let typed = ctl::field_text(FIELD);
        let blank = typed.trim().is_empty();
        let Some(t) = self.table.as_mut() else {
            return self.info(
                "**No timetable yet.**\n\nMake one on a computer from the GTFS file your buses or trains publish, with the Almanac Apps' mktransit tool, and copy it to the card's PDA/appdata/transit folder.",
            );
        };
        self.near = false;
        if blank {
            self.rows = self.saved.iter().filter_map(|s| t.locate(&s.name, s.lat, s.lon)).collect();
        } else {
            match t.search(&typed, ROWS) {
                Some(r) => self.rows = r,
                None => return self.bad_file(),
            }
        }
        let more = if self.rows.len() >= ROWS { "+" } else { "" };
        let n = self.rows.len();
        let what = if blank { "saved" } else { "found" };
        self.list_stops(&[]);
        let _ = ctl::set_row_menu(LIST, if blank { &["Take Out"][..] } else { &[] });
        self.info(match (n, blank) {
            (0, true) => "Write part of a stop's name above, then tap the stop to see what leaves there. The stops you save are listed here.",
            (0, false) => "No stop has that in its name.",
            _ => "",
        });
        self.status(&if n > 0 { format!("{}{} {}", n, more, what) } else { String::new() });
    }

    /// `rows` in the list: each stop and its lines, or how far it is.
    fn list_stops(&mut self, far: &[String]) {
        let Some(t) = self.table.as_mut() else { return };
        let mut items = Vec::new();
        for (i, id) in self.rows.iter().enumerate() {
            let Some(p) = t.place(*id) else { continue };
            let right = match far.get(i) {
                Some(f) => f.clone(),
                None => {
                    let l: Vec<&str> = p.lines.iter().take(4).map(|l| t.lines[*l as usize].name.as_str()).filter(|n| n.chars().count() < 9).collect();
                    format!("{}{}", l.join(", "), if p.lines.len() > l.len() && !l.is_empty() { "..." } else { "" })
                }
            };
            items.push(format!("{}\t{}", p.name, right));
        }
        let _ = ctl::set_items(LIST, &items);
        let _ = ctl::set_value(LIST, -1);
        ctl::draw(LIST);
    }

    fn start_near(&mut self) {
        self.near = true;
        self.tick();
    }

    fn tick_near(&mut self) {
        match pda::location() {
            Location::NoModule => {
                self.near = false;
                self.status("No GPS");
            }
            Location::Searching { heard } => self.status(&format!("Satellites: {}", heard)),
            Location::Fix(f) => {
                self.near = false;
                let Some(found) = self.table.as_mut().and_then(|t| t.nearest(f.lat_e7 / 10, f.lon_e7 / 10, 12)) else { return self.bad_file() };
                self.rows = found.iter().map(|f| f.0).collect();
                let far: Vec<String> = found.iter().map(|f| if f.1 < 1000 { format!("{} m", f.1 / 10 * 10) } else { format!("{}.{} km", f.1 / 1000, f.1 % 1000 / 100) }).collect();
                self.info("");
                let _ = ctl::set_row_menu::<&str>(LIST, &[]);
                self.list_stops(&far);
                self.status("Nearest stops");
            }
        }
    }

    fn picked(&mut self, place: u32) {
        match self.screen {
            Screen::Pick(end) => {
                let s = self.as_saved(place);
                self.set_end(end, s);
                self.back();
            }
            _ => self.go(Screen::Board(place)),
        }
    }

    fn set_end(&mut self, end: End, s: Option<Saved>) {
        match end {
            End::From => self.from = s,
            End::To => self.to = s,
        }
        self.ways.clear();
        self.save();
    }

    // ---- The day and time asked about ----

    fn when(&self, y: i32) {
        let fh = Font::Std.height() + 2;
        let (yy, m, d) = civil(self.day);
        let _ = ctl::add(D_DAY, Kind::Date, Rect::new(4, y, 104, fh), "", 0);
        let _ = ctl::set_date(D_DAY, yy, m as i32, d as i32);
        let _ = ctl::add(T_TIME, Kind::Time, Rect::new(112, y, 70, fh), "", 0);
        let _ = ctl::set_value(T_TIME, self.min);
        let _ = ctl::add(B_NOW, Kind::Button, Rect::new(pda::screen().width - 46, y - 1, 42, fh + 2), "Now", 0);
        let _ = ctl::set_style(B_NOW, style::BUTTON_SQUARE);
    }

    fn show_when(&self) {
        let (y, m, d) = civil(self.day);
        let _ = ctl::set_date(D_DAY, y, m as i32, d as i32);
        let _ = ctl::set_value(T_TIME, self.min);
        ctl::draw(D_DAY);
        ctl::draw(T_TIME);
    }

    fn when_changed(&mut self, id: u16, value: i32) {
        match id {
            B_NOW => {
                self.live = true;
                self.now();
            }
            D_DAY => {
                if let Ok((y, m, d)) = ctl::date(D_DAY) {
                    self.day = day_of(y, m as u32, d as u32);
                    self.live = false;
                }
            }
            _ => {
                if value >= 0 {
                    self.min = value;
                    self.live = false;
                }
            }
        }
        self.show_when();
        match self.screen {
            Screen::Board(p) => self.fill_board(p),
            _ => {
                self.ways.clear();
                self.fill_ways();
            }
        }
    }

    /// Why there is nothing on a day the timetable doesn't have.
    fn no_day(&self) -> Option<String> {
        let t = self.table.as_ref()?;
        (self.day < t.first || self.day > t.last).then(|| {
            format!("This timetable is for {}.{}", range_words(t.first, t.last), if self.day > t.last { "\n\nMake a new one on a computer from the newest GTFS file." } else { "" })
        })
    }

    // ---- A stop ----

    fn show_board(&mut self, place: u32) {
        let Some(me) = self.as_saved(place) else { return self.bad_file() };
        let s = pda::screen();
        pda::title(&me.name);
        self.when(21);
        let y = 21 + Font::Std.height() + 7;
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, y, s.width, bottom() - y - 2), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, y + 4, s.width - 16, bottom() - y - 8), "", 0);
        let mut x = 1 + button(B_BACK, 1, "Back") + 4;
        x += button(B_SAVE, x, if self.saved.contains(&me) { "Take Out" } else { "Save" }) + 4;
        self.status_label(x);
        pda::form_draw();
        self.fill_board(place);
    }

    fn fill_board(&mut self, place: u32) {
        let Some(t) = self.table.as_mut() else { return };
        let Some(board) = t.departures(place, self.day, self.min, ROWS) else { return self.bad_file() };
        self.board = board;
        let mut items = Vec::new();
        for d in &self.board {
            let Some(p) = t.pattern(d.pattern) else { break };
            let wait = d.time - self.min;
            let platform = &p.stops[d.stop as usize].platform;
            let right = if self.live && wait == 0 {
                "now".to_string()
            } else if self.live && wait < 60 {
                long(wait)
            } else if !platform.is_empty() {
                format!("Pl. {}", platform)
            } else {
                String::new()
            };
            items.push(format!("{}  {}  {}\t{}", clock_on(self.day, d.time), short(&t.lines[d.line as usize]), p.to, right));
        }
        let _ = ctl::set_items(LIST, &items);
        let _ = ctl::set_value(LIST, -1);
        let none = if items.is_empty() { self.no_day().unwrap_or("Nothing leaves here in the next 24 hours.".to_string()) } else { String::new() };
        self.info(&none);
        self.status(&if items.is_empty() { String::new() } else if self.live { "From now on".to_string() } else { short_day(self.day) });
    }

    fn save_stop(&mut self, place: u32) {
        let Some(me) = self.as_saved(place) else { return self.bad_file() };
        if self.saved.contains(&me) {
            self.saved.retain(|s| *s != me);
        } else if self.saved.len() >= SAVED_MAX {
            return dialog::status(Some("60 stops: take one out first."), 0);
        } else {
            self.saved.push(me);
            self.saved.sort_by(|a, b| a.name.cmp(&b.name));
        }
        self.save();
        self.show();
    }

    // ---- A run ----

    /// `base`: the midnight its times count from, in minutes after the day asked about's.
    fn show_run(&mut self, pattern: u32, run: u16, base: i32, at: u16) {
        let Some((t, p)) = self.table.as_mut().and_then(|t| t.pattern(pattern).map(|p| (t, p))) else { return self.bad_file() };
        let run = run as usize;
        if run >= p.runs.len() {
            return;
        }
        let line = &t.lines[p.line as usize];
        let title = format!("{} {}", short(line), p.to);
        let what = if line.long.is_empty() { line.name.clone() } else { line.long.clone() };
        let mut items = Vec::new();
        self.rows.clear();
        for (k, s) in p.stops.iter().enumerate() {
            let name = t.name(s.place).unwrap_or_default();
            let min = base + if k + 1 == p.stops.len() { p.arrive(run, k) } else { p.leave(run, k) };
            let right = if s.platform.is_empty() { String::new() } else { format!("Pl. {}", s.platform) };
            items.push(format!("{}  {}\t{}", clock_on(self.day, min), name, right));
            self.rows.push(s.place);
        }
        let s = pda::screen();
        pda::title(&title);
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, 20, s.width, bottom() - 22), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let _ = ctl::set_items(LIST, &items);
        let _ = ctl::set_value(LIST, at as i32);
        let x = 1 + button(B_BACK, 1, "Back") + 4;
        self.status_label(x);
        let _ = ctl::set_text(STATUS, &what);
        pda::form_draw();
    }

    // ---- Journeys ----

    fn show_journey(&mut self) {
        let s = pda::screen();
        let fh = Font::Std.height();
        pda::title("Transit");
        let mut y = self.tabs();
        for (id, label, text, end) in [(B_FROM, L_FROM, "From:", &self.from), (B_TO, L_TO, "To:", &self.to)] {
            let _ = ctl::add(label, Kind::Label, Rect::new(4, y + 2, 38, fh), text, 0);
            let _ = ctl::set_font(label, Font::Bold);
            let name = end.as_ref().map_or("Choose a stop...", |s| s.name.as_str());
            let _ = ctl::add(id, Kind::Button, Rect::new(44, y, s.width - 48, fh + 4), name, 0);
            let _ = ctl::set_style(id, style::BUTTON_SQUARE);
            y += fh + 7;
        }
        self.when(y + 1);
        y += fh + 8;
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, y, s.width, bottom() - y - 2), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, y + 4, s.width - 16, bottom() - y - 8), "", 0);
        let mut x = 1 + button(B_FIND, 1, "Find") + 4;
        let _ = ctl::set_style(B_FIND, style::BUTTON_DEFAULT);
        x += button(B_SWAP, x, "Swap") + 4;
        self.status_label(x);
        pda::form_draw();
        self.fill_ways();
    }

    fn fill_ways(&mut self) {
        let Some(t) = self.table.as_mut() else {
            let _ = ctl::show(B_FIND, false);
            return self.info("No timetable yet: see Stops.");
        };
        let mut items = Vec::new();
        for j in &self.ways {
            let took = long(j.arrive() - j.leave());
            if j.rides() == 0 {
                items.push(format!("Walk\t{}", took));
                continue;
            }
            let mut lines: Vec<String> = Vec::new();
            for l in &j.legs {
                if let Leg::Ride { pattern, .. } = l {
                    let Some(p) = t.pattern(*pattern) else { continue };
                    lines.push(short(&t.lines[p.line as usize]));
                }
            }
            let when = if j.leave() < DAY { time_range(j.leave(), j.arrive().rem_euclid(DAY)) } else { format!("{}-{}", clock_on(self.ways_day, j.leave()), clock(j.arrive())) };
            items.push(format!("{}  {}\t{}", when, lines.join(", "), took));
        }
        let _ = ctl::set_items(LIST, &items);
        let _ = ctl::set_value(LIST, -1);
        self.info(if items.is_empty() { "Choose the two stops and tap Find. Journeys leave at the time above or later." } else { "" });
        self.status("");
    }

    fn find(&mut self) {
        let (Some(a), Some(b)) = (self.from.clone(), self.to.clone()) else {
            return dialog::status(Some("Choose both stops first."), 0);
        };
        let (Some(from), Some(to)) = (self.id_of(&a), self.id_of(&b)) else {
            return dialog::status(Some("This timetable doesn't have those stops."), 0);
        };
        if from == to {
            return dialog::status(Some("That's the same stop twice."), 0);
        }
        if self.live {
            self.now();
            self.show_when();
        }
        if let Some(why) = self.no_day() {
            self.ways.clear();
            return self.info(&why);
        }
        let (day, min) = (self.day, self.min);
        let Some(t) = self.table.as_mut() else { return };
        dialog::progress_open("Journeys", "Looking...");
        let found = t.journeys(from, to, day, min, JOURNEYS, &mut |p| dialog::progress_set(p, None));
        dialog::progress_close();
        match found {
            Ok(w) => {
                let none = w.is_empty();
                self.ways = w;
                self.ways_day = day;
                self.fill_ways();
                if none {
                    self.info("No way found within 24 hours and five rides.");
                }
            }
            Err(Failed::Stopped) => {}
            Err(Failed::TooBig) => {
                pda::alert(AlertKind::Error, "Transit", "This timetable is too big to plan journeys with. One of fewer lines can be made (mktransit's --bbox and --lines).", "OK");
            }
            Err(Failed::File) => self.bad_file(),
        }
    }

    fn show_way(&mut self, i: usize) {
        let (Some(j), Some(t)) = (self.ways.get(i), self.table.as_mut()) else { return };
        let mut s = String::new();
        let mut last = i32::MIN; // when the leg before ended
        for (n, l) in j.legs.iter().enumerate() {
            let (a, b) = match l {
                Leg::Walk { from, to, .. } | Leg::Ride { from, to, .. } => (*from, *to),
            };
            let (a, b) = (t.name(a).unwrap_or_default(), t.name(b).unwrap_or_default());
            if n > 0 {
                let wait = l.leave() - last;
                s += &if wait > 0 { format!("Wait {}\n\n", long(wait)) } else { String::new() };
            }
            last = l.arrive();
            match l {
                Leg::Walk { leave, arrive, .. } => {
                    s += &format!("**{}** {}\\\nWalk {} to {}\n\n", clock_on(self.ways_day, *leave), plain(&a), long(arrive - leave), plain(&b));
                }
                Leg::Ride { pattern, on, off, leave, arrive, .. } => {
                    let Some(p) = t.pattern(*pattern) else { continue };
                    let line = &t.lines[p.line as usize];
                    let platform = |k: u16| {
                        let x = &p.stops[k as usize].platform;
                        if x.is_empty() { String::new() } else { format!(", platform {}", plain(x)) }
                    };
                    let name = if line.name.contains(line.kind_word()) || line.name.chars().count() > 8 { plain(&line.name) } else { format!("{} {}", line.kind_word(), plain(&line.name)) };
                    s += &format!(
                        "**{}** {}{}\\\n[{} to {}](r:{})\\\n**{}** {}{}\n\n",
                        clock_on(self.ways_day, *leave), plain(&a), platform(*on), name, plain(&p.to), n, clock_on(self.ways_day, *arrive), plain(&b), platform(*off)
                    );
                }
            }
        }
        let scr = pda::screen();
        let changes = j.rides().saturating_sub(1);
        pda::title(&short_day(self.ways_day + j.leave().div_euclid(DAY)));
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(4, 20, scr.width - 4, bottom() - 22), "", 0);
        let _ = ctl::set_long_text(VIEW, &s);
        let x = 1 + button(B_BACK, 1, "Back") + 4;
        self.status_label(x);
        let _ = ctl::set_text(STATUS, &format!("{}, {}", long(j.arrive() - j.leave()), match changes {
            0 => "no changes".to_string(),
            1 => "1 change".to_string(),
            n => format!("{} changes", n),
        }));
        pda::form_draw();
    }

    fn open_leg(&mut self, i: usize, n: usize) {
        if let Some(Leg::Ride { pattern, run, day, on, .. }) = self.ways.get(i).and_then(|j| j.legs.get(n)) {
            let to = Screen::Run { pattern: *pattern, run: *run, base: *day as i32 * DAY + (self.ways_day - self.day) * DAY, at: *on };
            self.go(to);
        }
    }

    // ---- What was tapped ----

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::Main, TABS) => {
                if value != self.tab {
                    self.near = false;
                    self.tab = value;
                    self.show();
                }
            }
            (_, B_BACK) => self.back(),
            (_, D_DAY | T_TIME | B_NOW) => self.when_changed(id, value),
            (Screen::Main | Screen::Pick(_), FIELD) => self.fill_stops(),
            (Screen::Main | Screen::Pick(_), B_NEAR) => self.start_near(),
            (Screen::Main, B_FROM) => self.go(Screen::Pick(End::From)),
            (Screen::Main, B_TO) => self.go(Screen::Pick(End::To)),
            (Screen::Main, B_FIND) => self.find(),
            (Screen::Main, B_SWAP) => {
                core::mem::swap(&mut self.from, &mut self.to);
                self.ways.clear();
                self.save();
                self.show();
            }
            (Screen::Main, LIST) if self.tab == 1 => {
                if value >= 0 && (value as usize) < self.ways.len() {
                    self.go(Screen::Way(value as usize));
                }
            }
            (Screen::Main | Screen::Pick(_), LIST) if value >= 0 => {
                if let Some(p) = self.rows.get(value as usize).copied() {
                    self.picked(p);
                }
            }
            (Screen::Board(_), LIST) if value >= 0 => {
                if let Some(d) = self.board.get(value as usize).copied() {
                    self.go(Screen::Run { pattern: d.pattern, run: d.run, base: d.day as i32 * DAY, at: d.stop });
                }
            }
            (Screen::Board(p), B_SAVE) => self.save_stop(p),
            (Screen::Run { .. }, LIST) if value >= 0 => {
                if let Some(p) = self.rows.get(value as usize).copied() {
                    self.go(Screen::Board(p));
                }
            }
            (Screen::Way(i), VIEW) if value > 0 => {
                if let Some(n) = ctl::link(VIEW, value).and_then(|t| t.strip_prefix("r:").and_then(|n| n.parse().ok())) {
                    self.open_leg(i, n);
                }
            }
            _ => {}
        }
    }

    fn open(&mut self, name: &str) {
        self.file = name.to_string();
        self.ways.clear();
        self.under.clear();
        self.screen = Screen::Main;
        self.table = None; // its memory first
        self.table = Timetable::open(File(name.to_string()));
        if self.table.is_none() {
            pda::alert(AlertKind::Error, "Transit", &format!("{} is not a timetable, or one made for a newer Transit.", name), "OK");
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            M_FROM | M_TO | M_SAVE => {
                let Screen::Board(p) = self.screen else {
                    return dialog::status(Some("Open a stop first."), 0);
                };
                if id == M_SAVE {
                    return self.save_stop(p);
                }
                let s = self.as_saved(p);
                self.set_end(if id == M_FROM { End::From } else { End::To }, s);
                self.under.clear();
                self.screen = Screen::Main;
                self.tab = 1;
                self.show();
            }
            M_CHOOSE => {
                let l = files();
                if l.is_empty() {
                    return dialog::status(Some("No timetables in PDA/appdata/transit."), 0);
                }
                let cur = l.iter().position(|n| *n == self.file);
                if let Some(i) = dialog::choose("Timetables", &l, cur) {
                    let name = l[i].clone();
                    self.open(&name);
                    self.save();
                    self.show();
                }
            }
            M_ABOUT => {
                let about = match self.table.as_ref() {
                    Some(t) => format!(
                        "Transit 1.0\n\n{}: {} stops, {} lines, {}.\n\n{}\n\nWithout a connection it can't know about delays.",
                        t.title, t.places, t.lines.len(), range_words(t.first, t.last), t.credit
                    ),
                    None => "Transit 1.0\n\nNo timetable open.".to_string(),
                };
                pda::alert(AlertKind::Info, "About Transit", &about, "OK");
            }
            _ => {}
        }
    }

    /// Once a second while the position is looked for, else now and then for the board's clock.
    fn tick(&mut self) {
        if self.near {
            self.tick_near();
        } else if self.live {
            let was = self.min;
            self.now();
            if let (Screen::Board(p), true) = (self.screen, was != self.min) {
                self.show_when();
                self.fill_board(p);
            }
        }
        pda::set_timer(Some(if self.near { 1000 } else { 10_000 }));
    }
}

impl App for Transit {
    fn start() -> Self {
        let s = pda::time::style();
        set_style(s.h24, s.order == pda::time::Order::MonthFirst, s.week_start);
        for (m, id, label, key) in [
            ("Stop", M_FROM, "Journey From Here", Some('F')),
            ("Stop", M_TO, "Journey To Here", Some('T')),
            ("Stop", M_SAVE, "Save or Take Out", Some('S')),
            ("Options", M_CHOOSE, "Timetables...", None),
            ("Options", M_ABOUT, "About Transit", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let mut t = Transit {
            screen: Screen::Main,
            under: Vec::new(),
            tab: 0,
            file: String::new(),
            table: None,
            saved: Vec::new(),
            from: None,
            to: None,
            day: 0,
            min: 0,
            live: true,
            near: false,
            rows: Vec::new(),
            board: Vec::new(),
            ways: Vec::new(),
            ways_day: 0,
        };
        let state = fs::read_to_string("state.txt").unwrap_or_default();
        let mut last = String::new();
        for l in state.lines() {
            match l.split_once(' ') {
                Some(("file", v)) => last = v.trim().to_string(),
                Some(("stop", v)) if t.saved.len() < SAVED_MAX => t.saved.extend(Saved::parse(v)),
                Some(("from", v)) => t.from = Saved::parse(v),
                Some(("to", v)) => t.to = Saved::parse(v),
                _ => {}
            }
        }
        let l = files();
        if let Some(name) = if l.contains(&last) { Some(last) } else { l.first().cloned() } {
            t.open(&name);
        }
        t.show();
        pda::set_timer(Some(10_000));
        t
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Menu(id) => self.menu(id),
            Event::Timer => self.tick(),
            Event::RowMenu { id: LIST, row, .. } if self.screen == Screen::Main && self.tab == 0 => {
                if let Some(me) = self.rows.get(row as usize).copied().and_then(|p| self.as_saved(p)) {
                    self.saved.retain(|s| s.name != me.name || s.lat.abs_diff(me.lat) > 20_000 || s.lon.abs_diff(me.lon) > 20_000);
                    self.save();
                    self.fill_stops();
                }
            }
            Event::Feature { feature: Feature::Location, .. } if matches!(self.screen, Screen::Main | Screen::Pick(_)) && self.tab == 0 => self.show(),
            _ => {}
        }
    }
}

pda::app!(Transit);
