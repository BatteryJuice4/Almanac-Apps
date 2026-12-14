//! Habits: things to do every day, or on some days of the week, ticked off and counted.
//!
//! Three screens: a day (a week strip to choose it, the habits due that day as a check
//! list, each with its streak), a habit's details (a month calendar of the days it was
//! done, its streak, best run and counts) and the habit editor (name and days). Hold a row
//! for Details, Edit or Delete. The logic and the files are in `crates/habitbook`.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, style, Kind, Rect};
use pda::dialog;
use pda::fs;
use pda::{AlertKind, App, Event, Font};

use pda::time::{format as format_time, style, Form, Order};
use habitbook::{civil, day_of, weekday, Book, EVERY_DAY};

// the day
const WEEK: u16 = 1;
const DAY: u16 = 2;
const LIST: u16 = 3;
const B_NEW: u16 = 4;
const STATUS: u16 = 5;
const INFO: u16 = 6;
// details
const MONTH: u16 = 10;
const S_LINE1: u16 = 11;
const S_LINE2: u16 = 12;
const S_LINE3: u16 = 13;
const S_LINE4: u16 = 16;
const B_DONE: u16 = 14;
const B_EDIT: u16 = 15;
// the editor
const L_NAME: u16 = 20;
const F_NAME: u16 = 21;
const L_DAYS: u16 = 22;
const C_DAY0: u16 = 23; // .. 29, Sunday first
const B_OK: u16 = 30;
const B_CANCEL: u16 = 31;
const B_DELETE: u16 = 32;
const B_EVERY: u16 = 33;
const B_WEEKDAYS: u16 = 34;

const M_NEW: u16 = 1;
const M_TODAY: u16 = 2;
const M_ABOUT: u16 = 3;

const MAX_HABITS: usize = 50;
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Day,
    Details(u32),
    /// Editing a habit (None: a new one).
    Edit(Option<u32>),
}

struct Habits {
    screen: Screen,
    book: Book,
    /// The day shown.
    day: i32,
    /// The habits listed (ids, in the rows' order).
    rows: Vec<u32>,
}

fn today() -> i32 {
    pda::time::now().div_euclid(86400) as i32
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

fn day_words(day: i32) -> String {
    let (_, m, d) = civil(day);
    let t = today();
    let rel = match day - t {
        0 => "Today, ",
        -1 => "Yesterday, ",
        1 => "Tomorrow, ",
        _ => "",
    };
    let (wday, month) = (WEEKDAYS[weekday(day) as usize], MONTHS[m as usize - 1]);
    if style().order == Order::MonthFirst {
        format!("{}{}, {} {}", rel, wday, month, d)
    } else {
        format!("{}{} {} {}", rel, wday, d, month)
    }
}

fn plural(n: u32, one: &str) -> String {
    format!("{} {}{}", n, one, if n == 1 { "" } else { "s" })
}

impl Habits {
    fn save(&self) {
        let _ = fs::write("habits.txt", self.book.habits_text());
        let _ = fs::write("done.txt", self.book.done_text());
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

    // ---- The day ----

    fn show_day(&mut self) {
        self.screen = Screen::Day;
        ctl::clear();
        let s = pda::screen();
        pda::title("Habits");
        let _ = ctl::add(WEEK, Kind::Month, Rect::new(2, 18, s.width - 4, 40), "", 0);
        let _ = ctl::set_style(WEEK, style::MONTH_WEEK);
        let (y, m, d) = civil(self.day);
        let _ = ctl::set_date(WEEK, y, m as i32, d as i32);
        let _ = ctl::add(DAY, Kind::Label, Rect::new(4, 60, s.width - 8, Font::Bold.height() + 4), "", 0);
        let _ = ctl::set_style(DAY, style::LABEL_HEADING);
        let top = 62 + Font::Bold.height() + 6;
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, top, s.width, bottom() - top - 2), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_CHECKS | style::LIST_COLUMNS);
        let _ = ctl::set_row_menu(LIST, &["Details", "Edit...", "Delete..."]);
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, top + 4, s.width - 16, bottom() - top - 8), "", 0);
        let x = button(B_NEW, 1, "New");
        self.status_label(x + 6);
        pda::form_draw();
        self.fill_day();
    }

    /// The week strip's marks: the days every habit due was done.
    fn mark_week(&self) {
        let start = self.day - weekday(self.day) as i32;
        for i in 0..7 {
            let d = start + i;
            let due = self.book.due_on(d);
            let all = !due.is_empty() && due.iter().all(|h| self.book.is_done(h.id, d));
            let _ = ctl::set_checked(WEEK, i as u32, all);
        }
        ctl::draw(WEEK);
    }

    fn fill_day(&mut self) {
        let _ = ctl::set_text(DAY, &day_words(self.day));
        ctl::draw(DAY);
        let due: Vec<(u32, String)> = self
            .book
            .due_on(self.day)
            .iter()
            .map(|h| {
                let st = self.book.stats(h, self.day.min(today()));
                let detail = if st.streak > 0 { format!("{}-day streak", st.streak) } else { h.days_text() };
                (h.id, format!("{}\t{}", h.name, detail))
            })
            .collect();
        self.rows = due.iter().map(|r| r.0).collect();
        let items: Vec<&str> = due.iter().map(|r| r.1.as_str()).collect();
        let _ = ctl::set_items(LIST, &items);
        for (i, id) in self.rows.iter().enumerate() {
            let _ = ctl::set_checked(LIST, i as u32, self.book.is_done(*id, self.day));
        }
        let empty = self.book.habits.is_empty();
        let _ = ctl::show(LIST, !empty);
        let _ = ctl::show(INFO, empty);
        if empty {
            let _ = ctl::set_long_text(INFO, "**No habits yet.**\n\nTap New to add one: something to do every day, or on some days of the week. Tick it off each day it's done.");
        }
        ctl::draw(LIST);
        ctl::draw(INFO);
        self.mark_week();
        let done = self.rows.iter().filter(|id| self.book.is_done(**id, self.day)).count();
        self.status(&if empty {
            String::new()
        } else if self.rows.is_empty() {
            "Nothing due this day".to_string()
        } else {
            format!("{} of {} done", done, self.rows.len())
        });
    }

    fn tick(&mut self, row: usize) {
        let Some(&id) = self.rows.get(row) else { return };
        if self.day > today() {
            let _ = ctl::set_checked(LIST, row as u32, false);
            ctl::draw(LIST);
            return self.status("That day hasn't come yet");
        }
        let on = ctl::checked(LIST, row as u32).unwrap_or(false);
        if on != self.book.is_done(id, self.day) {
            self.book.toggle(id, self.day);
            self.save();
        }
        self.fill_day();
    }

    fn choose_day(&mut self) {
        if let Ok((y, m, d)) = ctl::date(WEEK) {
            self.day = day_of(y, m as u32, d as u32);
        }
        self.fill_day();
    }

    fn delete(&mut self, id: u32) -> bool {
        let Some(h) = self.book.find(id) else { return false };
        let q = format!("Delete \"{}\" and every day it was done?", h.name);
        if pda::alert(AlertKind::Confirm, "Delete Habit", &q, "Delete|Cancel") != Some(0) {
            return false;
        }
        self.book.remove(id);
        self.save();
        true
    }

    // ---- Details ----

    fn show_details(&mut self, id: u32) {
        let Some(h) = self.book.find(id).cloned() else { return self.show_day() };
        self.screen = Screen::Details(id);
        ctl::clear();
        let s = pda::screen();
        pda::title(&h.name);
        let mh = (bottom() - 18 - 4 * (Font::Std.height() + 2) - 8).min(150);
        let _ = ctl::add(MONTH, Kind::Month, Rect::new(2, 18, s.width - 4, mh), "", 0);
        let (y, m, d) = civil(self.day.min(today()));
        let _ = ctl::set_date(MONTH, y, m as i32, d as i32);
        let mut ly = 18 + mh + 4;
        for id in [S_LINE1, S_LINE2, S_LINE3, S_LINE4] {
            let _ = ctl::add(id, Kind::Label, Rect::new(6, ly, s.width - 12, Font::Std.height()), "", 0);
            ly += Font::Std.height() + 2;
        }
        let mut x = 1 + button(B_DONE, 1, "Done") + 4;
        x += button(B_EDIT, x, "Edit...") + 4;
        self.status_label(x);
        pda::form_draw();
        self.fill_details(id);
    }

    fn fill_details(&mut self, id: u32) {
        let Some(h) = self.book.find(id).cloned() else { return };
        let (y, m, _) = ctl::date(MONTH).map(|(y, m, d)| (y, m as u32, d)).unwrap_or((2026, 1, 1));
        for d in 0..31 {
            let _ = ctl::set_checked(MONTH, d, false);
        }
        for d in self.book.month_marks(id, y, m) {
            let _ = ctl::set_checked(MONTH, d - 1, true);
        }
        ctl::draw(MONTH);
        // the numbers as of today, or the month's last day for a past month
        let t = today();
        let last = day_of(y, m, habitbook::days_in_month(y, m));
        let st = self.book.stats(&h, last.min(t));
        let _ = ctl::set_text(S_LINE1, &format!("Streak: {}   Best: {}", plural(st.streak, "day"), plural(st.best, "day")));
        let month = if st.month_due > 0 {
            format!("{}: {} of {} days ({}%)", MONTHS[m as usize - 1], st.month_done, st.month_due, st.month_done * 100 / st.month_due)
        } else {
            format!("{}: not due", MONTHS[m as usize - 1])
        };
        let _ = ctl::set_text(S_LINE2, &month);
        let _ = ctl::set_text(S_LINE3, &format!("Due: {}", h.days_text()));
        let _ = ctl::set_text(S_LINE4, &format!("Done {} since {}", plural(st.total, "time"), format_time(Form::Long, h.since as i64 * 86400)));
        for id in [S_LINE1, S_LINE2, S_LINE3, S_LINE4] {
            ctl::draw(id);
        }
    }

    // ---- The editor ----

    fn show_edit(&mut self, id: Option<u32>) {
        if id.is_none() && self.book.habits.len() >= MAX_HABITS {
            return dialog::status(Some("50 habits: delete one first."), 0);
        }
        let h = id.and_then(|i| self.book.find(i).cloned());
        self.screen = Screen::Edit(id);
        ctl::clear();
        let s = pda::screen();
        pda::title(if id.is_some() { "Edit Habit" } else { "New Habit" });
        let lw = pda::text_width(Font::Bold, "Name:") + 8;
        let _ = ctl::add(L_NAME, Kind::Label, Rect::new(4, 30, lw, Font::Std.height() + 2), "Name:", 0);
        let _ = ctl::set_font(L_NAME, Font::Bold);
        let name = h.as_ref().map_or("", |h| h.name.as_str());
        let _ = ctl::field(F_NAME, Rect::new(4 + lw, 30, s.width - 8 - lw, Font::Std.height() + 2), 48, name, 0);
        let _ = ctl::add(L_DAYS, Kind::Label, Rect::new(4, 60, lw, Font::Std.height() + 2), "Days:", 0);
        let _ = ctl::set_font(L_DAYS, Font::Bold);
        let days = h.as_ref().map_or(EVERY_DAY, |h| h.days);
        let cw = (s.width - 8 - lw) / 4;
        for i in 0..7u16 {
            let (cx, cy) = (4 + lw + (i as i32 % 4) * cw, 60 + (i as i32 / 4) * (Font::Std.height() + 8));
            let _ = ctl::add(C_DAY0 + i, Kind::Check, Rect::new(cx, cy, cw, Font::Std.height() + 4), &WEEKDAYS[i as usize][..3], 0);
            let _ = ctl::set_value(C_DAY0 + i, (days >> i) as i32 & 1);
        }
        let qy = 60 + 2 * (Font::Std.height() + 8) + 4;
        let mut qx = 4 + lw;
        for (id, t) in [(B_EVERY, "Every Day"), (B_WEEKDAYS, "Weekdays")] {
            let w = pda::text_width(Font::Std, t) + 14;
            let _ = ctl::add(id, Kind::Button, Rect::new(qx, qy, w, Font::Std.height() + 4), t, 0);
            let _ = ctl::set_style(id, style::BUTTON_SMALL);
            qx += w + 6;
        }
        let mut x = 1 + button(B_OK, 1, "OK") + 4;
        x += button(B_CANCEL, x, "Cancel") + 4;
        if id.is_some() {
            button(B_DELETE, x, "Delete...");
        }
        let _ = ctl::set_style(B_OK, style::BUTTON_DEFAULT);
        pda::form_draw();
        let _ = ctl::focus(F_NAME);
    }

    fn set_days(&self, mask: u8) {
        for i in 0..7u16 {
            let _ = ctl::set_value(C_DAY0 + i, (mask >> i) as i32 & 1);
            ctl::draw(C_DAY0 + i);
        }
    }

    fn finish_edit(&mut self, id: Option<u32>) {
        let name = ctl::field_text(F_NAME);
        let name = name.trim();
        let mut days = 0u8;
        for i in 0..7u16 {
            if ctl::value(C_DAY0 + i).unwrap_or(0) != 0 {
                days |= 1 << i;
            }
        }
        if name.is_empty() {
            return dialog::status(Some("Give the habit a name."), 0);
        }
        if days == 0 {
            return dialog::status(Some("Choose at least one day."), 0);
        }
        match id.and_then(|i| self.book.habits.iter_mut().find(|h| h.id == i)) {
            Some(h) => {
                h.name = name.to_string();
                h.days = days;
            }
            None => {
                self.book.add(name, days, today());
                self.day = today(); // it counts from today
            }
        }
        self.save();
        match id {
            Some(i) => self.show_details(i),
            None => self.show_day(),
        }
    }

    fn row_id(&self, row: i32) -> Option<u32> {
        (row >= 0).then(|| self.rows.get(row as usize).copied()).flatten()
    }

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::Day, WEEK) => self.choose_day(),
            (Screen::Day, LIST) if value >= 0 => self.tick(value as usize),
            (Screen::Day, B_NEW) => self.show_edit(None),
            (Screen::Details(h), MONTH) => self.fill_details(h),
            (Screen::Details(_), B_DONE) => self.show_day(),
            (Screen::Details(h), B_EDIT) => self.show_edit(Some(h)),
            (Screen::Edit(_), B_EVERY) => self.set_days(EVERY_DAY),
            (Screen::Edit(_), B_WEEKDAYS) => self.set_days(0x3E),
            (Screen::Edit(h), B_OK) => self.finish_edit(h),
            (Screen::Edit(Some(h)), B_CANCEL) => self.show_details(h),
            (Screen::Edit(None), B_CANCEL) => self.show_day(),
            (Screen::Edit(Some(h)), B_DELETE) => {
                if self.delete(h) {
                    self.show_day();
                }
            }
            _ => {}
        }
    }

    fn row_menu(&mut self, row: i32, item: i32) {
        let Some(id) = self.row_id(row) else { return };
        match item {
            0 => self.show_details(id),
            1 => self.show_edit(Some(id)),
            2 => {
                if self.delete(id) {
                    self.fill_day();
                }
            }
            _ => {}
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            M_NEW => self.show_edit(None),
            M_TODAY => {
                self.day = today();
                self.show_day();
            }
            M_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Habits",
                    "Habits 1.0\n\nTick off what you do each day. A streak counts the due days done in a row; days a habit isn't due don't break it.",
                    "OK",
                );
            }
            _ => {}
        }
    }
}

impl App for Habits {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Habits", M_NEW, "New Habit...", Some('N')),
            ("Habits", M_TODAY, "Go to Today", Some('T')),
            ("Options", M_ABOUT, "About Habits", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let book = Book::parse(&fs::read_to_string("habits.txt").unwrap_or_default(), &fs::read_to_string("done.txt").unwrap_or_default());
        let mut h = Habits { screen: Screen::Day, book, day: today(), rows: Vec::new() };
        h.show_day();
        h
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::RowMenu { row, item, .. } => self.row_menu(row, item),
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }
}

pda::app!(Habits);
