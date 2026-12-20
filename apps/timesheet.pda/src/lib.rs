//! Time Sheet: hours worked on projects.
//!
//! Day: choose a project, Start and Stop, and the day's entries; Week: the hours by project
//! and by day; Projects: the list, with all their hours. The clock is never counted: an entry
//! keeps when it started, so it goes on with the app closed or the device off. The app's files
//! in `PDA/appdata/timesheet/`: `log.csv` (the format: `crates/timelog`), `projects.txt` (a
//! project a line, the one chosen last first), and the CSV files made for a week or a month.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, flags, style, Kind, Rect};
use pda::dialog::{self, Input};
use pda::fs;
use pda::{AlertKind, App, Event, Font};

use timelog::{civil, day_of, hours, iso, range_words, seconds, short_day, week_start, Entry, Log};

const TABS: u16 = 1;
const P_PROJECT: u16 = 2;
const B_GO: u16 = 3;
const TIME: u16 = 4;
const SINCE: u16 = 5;
const B_BACK: u16 = 6;
const B_ON: u16 = 7;
const WHEN: u16 = 8;
const LIST: u16 = 9;
const B_NEW: u16 = 10;
const STATUS: u16 = 11;
const INFO: u16 = 12;
// the form
const D_DAY: u16 = 20;
const T_FROM: u16 = 21;
const T_TO: u16 = 22;
const F_NOTE: u16 = 23;
const B_OK: u16 = 24;
const B_CANCEL: u16 = 25;
const B_DELETE: u16 = 26;
const LABELS: u16 = 30;

const M_TODAY: u16 = 1;
const M_PROJECT: u16 = 2;
const M_WEEK_CSV: u16 = 3;
const M_MONTH_CSV: u16 = 4;
const M_ABOUT: u16 = 5;

const DAY: i32 = 0;
const WEEK: i32 = 1;
const PROJECTS: i32 = 2;

const MAX_PROJECTS: usize = 60;
const NAME_MAX: usize = 40;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Main,
    /// An entry's form (none: a new one).
    Edit(Option<usize>),
}

struct TimeSheet {
    screen: Screen,
    tab: i32,
    log: Log,
    projects: Vec<String>,
    /// The day shown; the week shown is its week.
    day: i32,
    /// The entries in the day's list.
    rows: Vec<usize>,
    /// The project chosen in the form.
    chosen: String,
    /// `log.csv` is there but couldn't be read: nothing is written over it.
    locked: bool,
}

fn now() -> i64 {
    pda::time::now()
}

fn today() -> i32 {
    now().div_euclid(86_400) as i32
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

/// A line at the bottom, or a dialog for more than fits there.
fn say(text: &str) {
    if pda::text_width(Font::Std, text) < pda::screen().width - 10 {
        dialog::status(Some(text), 0);
    } else {
        pda::alert(AlertKind::Info, "Time Sheet", text, "OK");
    }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl TimeSheet {
    fn save(&self) -> bool {
        if self.locked {
            say("log.csv couldn't be read when Time Sheet was opened, so it isn't written over. Open Time Sheet again.");
            return false;
        }
        let ok = fs::write("saving.tmp", self.log.text()).is_ok() && {
            fs::rename("saving.tmp", "log.csv").is_ok() || (fs::remove("log.csv").is_ok() && fs::rename("saving.tmp", "log.csv").is_ok())
        };
        if !ok {
            say("Your hours couldn't be saved: is the card full?");
        }
        ok
    }

    fn save_projects(&self) {
        let _ = fs::write("projects.txt", self.projects.iter().map(|p| format!("{}\n", p)).collect::<String>());
    }

    /// The project to start, put first in the list.
    fn choose(&mut self, name: &str) {
        self.projects.retain(|p| p != name);
        self.projects.insert(0, name.to_string());
        self.save_projects();
    }

    fn new_project(&mut self) -> Option<String> {
        if self.projects.len() >= MAX_PROJECTS {
            say("60 projects: take one out first.");
            return None;
        }
        let name = one_line(&dialog::prompt("New Project", "", "", Input::Text, NAME_MAX)?);
        if name.is_empty() {
            return None;
        }
        // the same name in other letters is the same project
        Some(self.projects.iter().find(|p| p.to_lowercase() == name.to_lowercase()).cloned().unwrap_or(name))
    }

    // ---- The three tabs ----

    fn show(&mut self) {
        self.screen = Screen::Main;
        ctl::clear();
        let s = pda::screen();
        let fh = Font::Std.height();
        pda::title("Time Sheet");
        let _ = ctl::add(TABS, Kind::Tabs, Rect::new(2, 19, s.width - 4, fh + 5), "", 0);
        let _ = ctl::set_items(TABS, &["Day", "Week", "Projects"]);
        let _ = ctl::set_value(TABS, self.tab);
        let mut y = 19 + fh + 5 + 4;
        if self.tab == DAY {
            let w = s.width - 78;
            let _ = ctl::add(P_PROJECT, Kind::Popup, Rect::new(4, y + 1, w, fh + 2), "", 0);
            let _ = ctl::add(B_GO, Kind::Button, Rect::new(s.width - 68, y, 64, fh + 4), "Start", 0);
            y += fh + 8;
            let _ = ctl::add(SINCE, Kind::Label, Rect::new(6, y + 8, 130, fh), "", 0);
            let _ = ctl::add(TIME, Kind::Countdown, Rect::new(s.width - 106, y, 102, 26), "", flags::RIGHT);
            let _ = ctl::set_style(TIME, style::COUNTDOWN_UP | style::COUNTDOWN_DIGITS);
            y += 30;
        }
        if self.tab != PROJECTS {
            for (id, x, st) in [(B_BACK, 0, style::REPEAT_LEFT), (B_ON, s.width - 16, style::REPEAT_RIGHT)] {
                let _ = ctl::add(id, Kind::Repeat, Rect::new(x, y, 16, fh + 2), "", 0);
                let _ = ctl::set_style(id, st);
            }
            let _ = ctl::add(WHEN, Kind::Label, Rect::new(18, y + 1, s.width - 36, fh), "", flags::CENTER);
            let _ = ctl::set_font(WHEN, Font::Bold);
            y += fh + 4;
        }
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, y, s.width, bottom() - y - 2), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, y + 4, s.width - 16, bottom() - y - 8), "", 0);
        let mut x = 1;
        if self.tab != WEEK {
            x += button(B_NEW, 1, "New") + 4;
        }
        if self.tab == DAY {
            let _ = ctl::set_row_menu(LIST, &["Edit...", "Start Again", "Delete"]);
        } else if self.tab == PROJECTS {
            let _ = ctl::set_row_menu(LIST, &["Rename...", "Take Out"]);
        }
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, bottom() + 4, s.width - x - 3, fh), "", flags::RIGHT);
        pda::form_draw();
        self.fill();
    }

    fn fill_clock(&self) {
        let run = self.log.running().map(|i| &self.log.entries[i]);
        let mut items: Vec<String> = self.projects.clone();
        items.push("New Project...".to_string());
        let _ = ctl::set_items(P_PROJECT, &items);
        let at = run.and_then(|r| self.projects.iter().position(|p| *p == r.project)).unwrap_or(0);
        if self.projects.is_empty() {
            let _ = ctl::set_value(P_PROJECT, -1);
        } else {
            let _ = ctl::set_value(P_PROJECT, at as i32);
        }
        let _ = ctl::set_text(B_GO, if run.is_some() { "Stop" } else { "Start" });
        let t = match run {
            Some(r) if r.day() == today() => format!("Since {}", r.since()),
            Some(r) => format!("Since {} {}", short_day(r.day()), r.since()),
            None => "Not running".to_string(),
        };
        let _ = ctl::set_text(SINCE, &t);
        let secs = run.map_or(0, |r| (now() - r.start).clamp(0, ctl::DURATION_MAX as i64) as i32);
        let _ = ctl::set_running(TIME, false);
        let _ = ctl::set_value(TIME, secs);
        let _ = ctl::set_running(TIME, run.is_some());
        for id in [P_PROJECT, B_GO, SINCE, TIME] {
            ctl::draw(id);
        }
    }

    fn fill(&mut self) {
        let t = now();
        let mut info = "";
        let mut rows: Vec<String> = Vec::new();
        let status;
        match self.tab {
            DAY => {
                self.fill_clock();
                self.rows = self.log.on(self.day);
                let w = short_day(self.day);
                let _ = ctl::set_text(WHEN, &if self.day == today() { format!("Today, {}", w) } else { w });
                for i in &self.rows {
                    let e = &self.log.entries[*i];
                    let note = if e.note.is_empty() { String::new() } else { format!(": {}", e.note) };
                    rows.push(format!("{} {}{}\t{}", e.times(), e.project, note, hours(e.minutes(t))));
                }
                if self.log.entries.is_empty() {
                    info = "Choose a project and tap Start. Time Sheet goes on counting while it is closed.\n\nNew writes down hours worked earlier.";
                }
                status = format!("{} this day", hours(self.log.total(self.day, self.day, t)));
            }
            WEEK => {
                let m = week_start(self.day);
                let _ = ctl::set_text(WHEN, &range_words(m, m + 6));
                for (p, n) in self.log.by_project(m, m + 6, t) {
                    rows.push(format!("{}\t{}", p, hours(n)));
                }
                if rows.is_empty() {
                    info = "Nothing this week.";
                } else {
                    rows.push(String::new());
                    for d in m..m + 7 {
                        let n = self.log.total(d, d, t);
                        rows.push(format!("{}\t{}", short_day(d), if n > 0 { hours(n) } else { "-".to_string() }));
                    }
                }
                status = format!("{} this week", hours(self.log.total(m, m + 6, t)));
            }
            _ => {
                let all = self.log.by_project(i32::MIN, i32::MAX, t);
                for p in &self.projects {
                    let n = all.iter().find(|a| a.0 == *p).map_or(0, |a| a.1);
                    rows.push(format!("{}\t{}", p, if n > 0 { hours(n) } else { "-".to_string() }));
                }
                if rows.is_empty() {
                    info = "No projects yet. Choose New.";
                }
                status = "All their hours".to_string();
            }
        }
        let _ = ctl::set_items(LIST, &rows);
        let _ = ctl::show(LIST, info.is_empty());
        let _ = ctl::show(INFO, !info.is_empty());
        let _ = ctl::set_long_text(INFO, info);
        let _ = ctl::set_text(STATUS, if info.is_empty() { &status } else { "" });
        for id in [WHEN, LIST, INFO, STATUS] {
            ctl::draw(id);
        }
    }

    fn go(&mut self) {
        match self.log.running() {
            Some(_) => {
                let min = self.log.stop(now());
                if self.save() && min == Some(0) {
                    dialog::status(Some("Less than a minute: not kept."), 1500);
                }
            }
            None => {
                let name = match self.projects.first() {
                    Some(p) => p.clone(),
                    None => match self.new_project() {
                        Some(p) => {
                            self.choose(&p);
                            p
                        }
                        None => return,
                    },
                };
                self.begin(&name);
            }
        }
        self.fill();
    }

    fn begin(&mut self, project: &str) {
        self.log.start(project, now());
        self.day = today();
        self.save();
    }

    /// Another project in the popup: while the clock runs, it goes on with that one.
    fn project(&mut self, n: usize) {
        let name = match self.projects.get(n) {
            Some(p) => p.clone(),
            None => match self.new_project() {
                Some(p) => p,
                None => return self.fill(),
            },
        };
        self.choose(&name);
        if let Some(i) = self.log.running() {
            if self.log.entries[i].project != name {
                self.begin(&name);
            }
        }
        self.fill();
    }

    // ---- An entry's form ----

    fn label(&self, n: u16, y: i32, text: &str) {
        let _ = ctl::add(LABELS + n, Kind::Label, Rect::new(2, y, 58, Font::Bold.height()), text, flags::RIGHT);
        let _ = ctl::set_font(LABELS + n, Font::Bold);
    }

    fn show_edit(&mut self, n: Option<usize>) {
        if n.is_none() && self.projects.is_empty() {
            match self.new_project() {
                Some(p) => self.choose(&p),
                None => return,
            }
        }
        let t = now();
        let e = match n.and_then(|n| self.log.entries.get(n)) {
            Some(e) => e.clone(),
            None => {
                // the last hour, or 9 to 10 on another day
                let h = if self.day == today() { (t.rem_euclid(86_400) / 3600 - 1).max(0) as i32 } else { 9 };
                Entry { start: seconds(self.day, h * 60), end: Some(seconds(self.day, h * 60 + 60)), project: self.projects[0].clone(), note: String::new() }
            }
        };
        self.screen = Screen::Edit(n);
        self.chosen = e.project.clone();
        ctl::clear();
        let s = pda::screen();
        let fh = Font::Std.height() + 2;
        pda::title(if n.is_some() { "Edit Entry" } else { "New Entry" });
        self.label(0, 30, "Project:");
        let names = self.names();
        let _ = ctl::add(P_PROJECT, Kind::Popup, Rect::new(64, 30, s.width - 70, fh), "", 0);
        let _ = ctl::set_items(P_PROJECT, &names);
        let _ = ctl::set_value(P_PROJECT, names.iter().position(|p| *p == e.project).unwrap_or(0) as i32);
        self.label(1, 54, "Day:");
        let _ = ctl::add(D_DAY, Kind::Date, Rect::new(64, 54, 110, fh), "", 0);
        let (y, m, d) = civil(e.day());
        let _ = ctl::set_date(D_DAY, y, m as i32, d as i32);
        let min = |t: i64| (t.rem_euclid(86_400) / 60) as i32;
        self.label(2, 78, "From:");
        let _ = ctl::add(T_FROM, Kind::Time, Rect::new(64, 78, 80, fh), "", 0);
        let _ = ctl::set_value(T_FROM, min(e.start));
        self.label(3, 102, "To:");
        let _ = ctl::add(T_TO, Kind::Time, Rect::new(64, 102, 80, fh), "", if e.end.is_none() { flags::NO_TIME } else { 0 });
        let _ = ctl::set_value(T_TO, e.end.map_or(-1, min));
        self.label(4, 126, "Note:");
        let _ = ctl::field(F_NOTE, Rect::new(64, 126, s.width - 70, fh), 100, &e.note, 0);
        let mut x = 1 + button(B_OK, 1, "OK") + 4;
        let _ = ctl::set_style(B_OK, style::BUTTON_DEFAULT);
        x += button(B_CANCEL, x, "Cancel") + 4;
        if n.is_some() {
            button(B_DELETE, x, "Delete");
        }
        pda::form_draw();
    }

    /// The projects for the form's popup: an entry's own too, when it was taken out.
    fn names(&self) -> Vec<String> {
        let mut v = self.projects.clone();
        if !v.contains(&self.chosen) {
            v.push(self.chosen.clone());
        }
        v
    }

    fn finish_edit(&mut self, n: Option<usize>) {
        let day = ctl::date(D_DAY).map(|(y, m, d)| day_of(y, m as u32, d as u32)).unwrap_or(self.day);
        let from = ctl::value(T_FROM).unwrap_or(0).max(0);
        let to = ctl::value(T_TO).ok().filter(|t| *t >= 0);
        let note = one_line(&ctl::field_text(F_NOTE));
        let old = n.and_then(|n| self.log.entries.get(n)).cloned();
        let min = |t: i64| (t.rem_euclid(86_400) / 60) as i32;
        let mut e = Entry { start: seconds(day, from), end: None, project: self.chosen.clone(), note };
        match &old {
            // the times weren't touched: they stay to the second, and as long as they were
            Some(o) if o.day() == day && min(o.start) == from && o.end.map(min) == to => (e.start, e.end) = (o.start, o.end),
            _ => {
                if let Some(to) = to {
                    if to == from {
                        return say("From and To are the same.");
                    }
                    e.end = Some(seconds(day + (to < from) as i32, to)); // past midnight
                } else if e.start > now() {
                    return say("It can't have started later than now.");
                }
            }
        }
        match n.and_then(|n| self.log.entries.get_mut(n)) {
            Some(o) => *o = e,
            None => self.log.entries.push(e),
        }
        self.log.sort();
        self.day = day;
        self.save();
        self.show();
    }

    fn delete(&mut self, n: usize) -> bool {
        let Some(e) = self.log.entries.get(n) else { return false };
        let q = format!("Delete {} {}, {}?", short_day(e.day()), e.times(), e.project);
        if pda::alert(AlertKind::Confirm, "Delete Entry", &q, "Delete|Cancel") != Some(0) {
            return false;
        }
        self.log.entries.remove(n);
        self.save();
        true
    }

    // ---- Files for a spreadsheet ----

    fn csv(&self, from: i32, to: i32, name: &str) {
        let text = self.log.csv(from, to);
        if text.lines().count() < 2 {
            return say("There are no finished entries then.");
        }
        match fs::write(name, text) {
            Ok(()) => say(&format!("Saved as {} in the card's PDA/appdata/timesheet.", name)),
            Err(_) => say("The file couldn't be saved: is the card full?"),
        }
    }

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::Main, TABS) => {
                self.tab = value;
                self.show();
            }
            (Screen::Main, B_GO) => self.go(),
            (Screen::Main, P_PROJECT) if value >= 0 => self.project(value as usize),
            (Screen::Main, B_BACK | B_ON) => {
                let step = if self.tab == WEEK { 7 } else { 1 };
                self.day += if id == B_BACK { -step } else { step };
                self.fill();
            }
            (Screen::Main, LIST) if value >= 0 => match self.tab {
                DAY => {
                    if let Some(&n) = self.rows.get(value as usize) {
                        self.show_edit(Some(n));
                    }
                }
                WEEK => {
                    // a day's row opens that day
                    let m = week_start(self.day);
                    let p = self.log.by_project(m, m + 6, now()).len() as i32;
                    if value > p {
                        self.day = m + value - p - 1;
                        self.tab = DAY;
                        self.show();
                    }
                }
                _ => {}
            },
            (Screen::Main, B_NEW) if self.tab == PROJECTS => {
                if let Some(p) = self.new_project() {
                    self.choose(&p);
                    self.fill();
                }
            }
            (Screen::Main, B_NEW) => self.show_edit(None),
            (Screen::Edit(_), P_PROJECT) => {
                if let Some(p) = self.names().get(value.max(0) as usize) {
                    self.chosen = p.clone();
                }
            }
            (Screen::Edit(n), B_OK) => self.finish_edit(n),
            (Screen::Edit(_), B_CANCEL) => self.show(),
            (Screen::Edit(Some(n)), B_DELETE) => {
                if self.delete(n) {
                    self.show();
                }
            }
            _ => {}
        }
    }

    fn row_menu(&mut self, row: i32, item: i32) {
        if row < 0 || self.screen != Screen::Main {
            return;
        }
        let row = row as usize;
        if self.tab == DAY {
            let Some(&n) = self.rows.get(row) else { return };
            match item {
                0 => self.show_edit(Some(n)),
                1 => {
                    let p = self.log.entries[n].project.clone();
                    self.choose(&p);
                    self.begin(&p);
                    self.fill();
                }
                2 => {
                    if self.delete(n) {
                        self.fill();
                    }
                }
                _ => {}
            }
        } else if self.tab == PROJECTS {
            let Some(p) = self.projects.get(row).cloned() else { return };
            match item {
                0 => {
                    let Some(to) = dialog::prompt("Rename Project", "", &p, Input::Text, NAME_MAX).map(|t| one_line(&t)) else { return };
                    if to.is_empty() || to == p {
                        return;
                    }
                    if self.projects.contains(&to) {
                        let q = format!("There is a project \"{}\". Put the hours of \"{}\" with it?", to, p);
                        if pda::alert(AlertKind::Confirm, "Rename Project", &q, "Put Together|Cancel") != Some(0) {
                            return;
                        }
                        self.projects.remove(row);
                    } else {
                        self.projects[row] = to.clone();
                    }
                    self.log.rename(&p, &to);
                    self.save();
                    self.save_projects();
                    self.fill();
                }
                1 => {
                    if self.log.running().is_some_and(|i| self.log.entries[i].project == p) {
                        return say("Its clock is running: stop it first.");
                    }
                    let q = format!("Take \"{}\" out of the list? Its hours stay in the log.", p);
                    if pda::alert(AlertKind::Confirm, "Take Out", &q, "Take Out|Cancel") == Some(0) {
                        self.projects.remove(row);
                        self.save_projects();
                        self.fill();
                    }
                }
                _ => {}
            }
        }
    }

    fn menu(&mut self, id: u16) {
        if id == M_ABOUT {
            pda::alert(
                AlertKind::Info,
                "About Time Sheet",
                "Time Sheet 1.0\n\nThe clock goes on while the app is closed and the Almanac is off. Your hours are in log.csv in the card's PDA/appdata/timesheet, for any spreadsheet.",
                "OK",
            );
            return;
        }
        if self.screen != Screen::Main {
            return say("Finish this first: tap OK or Cancel.");
        }
        match id {
            M_TODAY => {
                self.day = today();
                self.tab = DAY;
                self.show();
            }
            M_PROJECT => {
                if let Some(p) = self.new_project() {
                    self.choose(&p);
                    self.fill();
                }
            }
            M_WEEK_CSV => {
                let m = week_start(self.day);
                self.csv(m, m + 6, &format!("week-{}.csv", iso(m)));
            }
            M_MONTH_CSV => {
                let (y, m, _) = civil(self.day);
                let next = if m == 12 { day_of(y + 1, 1, 1) } else { day_of(y, m + 1, 1) };
                self.csv(day_of(y, m, 1), next - 1, &format!("month-{:04}-{:02}.csv", y, m));
            }
            _ => {}
        }
    }
}

impl App for TimeSheet {
    fn start() -> Self {
        let s = pda::time::style();
        timelog::set_style(s.h24, s.order == pda::time::Order::MonthFirst, s.week_start);
        for (m, id, label, key) in [
            ("Time", M_TODAY, "Today", Some('T')),
            ("Time", M_PROJECT, "New Project...", Some('N')),
            ("Time", M_WEEK_CSV, "Week as CSV", Some('W')),
            ("Time", M_MONTH_CSV, "Month as CSV", Some('M')),
            ("Options", M_ABOUT, "About Time Sheet", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let read = fs::read("log.csv");
        let locked = !matches!(read, Ok(_) | Err(pda::Error::NotFound));
        let log = Log::parse(&read.map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default());
        let mut projects: Vec<String> = Vec::new();
        for p in fs::read_to_string("projects.txt").unwrap_or_default().lines().map(one_line).filter(|p| !p.is_empty()) {
            if !projects.contains(&p) && projects.len() < MAX_PROJECTS {
                projects.push(p);
            }
        }
        if projects.is_empty() {
            projects = log.by_project(i32::MIN, i32::MAX, now()).into_iter().take(MAX_PROJECTS).map(|p| p.0).collect();
        }
        if let Some(i) = log.running() {
            let p = &log.entries[i].project;
            if !projects.contains(p) {
                projects.insert(0, p.clone());
            }
        }
        let mut a = TimeSheet { screen: Screen::Main, tab: DAY, log, projects, day: today(), rows: Vec::new(), chosen: String::new(), locked };
        // opened from hours the Find button found: their day
        if let Some(t) = pda::find_target() {
            let b = fs::read(&t.file).unwrap_or_default();
            let at = (t.offset as usize).min(b.len());
            let from = b[..at].iter().rposition(|&c| c == b'\n').map_or(0, |i| i + 1);
            let line = String::from_utf8_lossy(&b[from..]);
            if let Some(d) = line.get(..10).and_then(timelog::parse_day) {
                a.day = d;
            }
        }
        a.show();
        a
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Menu(id) => self.menu(id),
            Event::RowMenu { row, item, .. } => self.row_menu(row, item),
            _ => {}
        }
    }
}

pda::app!(TimeSheet);
