//! Medicines: what to take when, ticked off, with reminders that ring even while the device
//! is off.
//!
//! Four screens: a day (the doses due, a check list by time, and what was taken as needed;
//! hold a dose for Taken, Skipped or Not Yet), the medicines (with how many days what is left
//! lasts), a medicine's editor (name, dose, up to four times, weekdays, how many are left and
//! how many a dose takes, notes) and a medicine's history (how many doses were taken in the
//! last week and month, and the last ones marked).
//!
//! Reminders: the system gives each app four, so the next four times with doses still to take
//! are kept set, again whenever the app opens, a dose is marked or a reminder rings, and by a
//! background run every hour while the device is off. The logic and files are in
//! `crates/medbook`.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use medbook::{civil, day_of, Book, Dose, Medicine, Status, EVERY_DAY, TIMES};
use pda::ctl::{self, flags, style, Kind, Rect};
use pda::dialog;
use pda::fs;
use pda::schedule::{self, Launch};
use pda::time::{format as format_time, Form};
use pda::{AlertKind, App, Event, Font};

// the day
const B_PREV: u16 = 1;
const D_DAY: u16 = 2;
const B_NEXT: u16 = 3;
const LIST: u16 = 4;
const B_NEEDED: u16 = 5;
const B_MEDS: u16 = 6;
const STATUS: u16 = 7;
const INFO: u16 = 8;
// the medicines
const M_LIST: u16 = 20;
const B_DONE: u16 = 21;
const B_NEW: u16 = 22;
// the editor
const L_NAME: u16 = 30;
const F_NAME: u16 = 31;
const L_DOSE: u16 = 32;
const F_DOSE: u16 = 33;
const L_TIMES: u16 = 34;
const T_TIME0: u16 = 35; // .. 38
const L_DAYS: u16 = 40;
const C_DAY0: u16 = 41; // .. 47, Sunday first
const L_LEFT: u16 = 50;
const F_LEFT: u16 = 51;
const L_PER: u16 = 52;
const F_PER: u16 = 53;
const L_NOTES: u16 = 54;
const F_NOTES: u16 = 55;
const C_STOPPED: u16 = 56;
const B_OK: u16 = 57;
const B_CANCEL: u16 = 58;
const B_DELETE: u16 = 59;
// the history
const VIEW: u16 = 60;
const B_BACK: u16 = 61;
const B_EDIT: u16 = 62;

const MN_TODAY: u16 = 1;
const MN_MEDS: u16 = 2;
const MN_NEW: u16 = 3;
const MN_HISTORY: u16 = 4;
const MN_ABOUT: u16 = 5;

const MAX_MEDS: usize = 40;
const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Day,
    Meds,
    Edit(Option<u32>),
    /// A medicine's history, or every medicine's (None).
    History(Option<u32>),
}

/// A row of the day's list.
#[derive(Clone, Copy)]
enum Row {
    Dose(Dose),
    /// A dose taken as needed: its place in the log.
    Extra(usize),
}

struct Medicines {
    screen: Screen,
    book: Book,
    day: i32,
    rows: Vec<Row>,
    /// The medicines listed, in the rows' order.
    med_rows: Vec<u32>,
}

fn now_local() -> i64 {
    pda::time::now()
}

fn today() -> i32 {
    now_local().div_euclid(86400) as i32
}

fn minute_now() -> u16 {
    (now_local().rem_euclid(86400) / 60) as u16
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

fn label(id: u16, x: i32, y: i32, w: i32, text: &str) {
    let _ = ctl::add(id, Kind::Label, Rect::new(x, y, w, Font::Bold.height() + 2), text, flags::RIGHT);
    let _ = ctl::set_font(id, Font::Bold);
}

fn clock(m: u16) -> String {
    format_time(Form::Time, m as i64 * 60)
}

fn plural(n: i32, one: &str) -> String {
    format!("{} {}{}", n, one, if n == 1 { "" } else { "s" })
}

impl Medicines {
    fn save(&self) {
        let _ = fs::write("medicines.txt", self.book.meds_text());
        let _ = fs::write("taken.csv", self.book.taken_text());
    }

    /// Keeps the four reminders on the next four times with doses to take.
    fn arm(&self) {
        let next = self.book.next_times(today(), minute_now(), schedule::REMINDERS as usize);
        for slot in 0..schedule::REMINDERS {
            match next.get(slot as usize) {
                Some((day, minute, meds)) => {
                    let when = *day as i64 * 86400 + *minute as i64 * 60;
                    if schedule::reminder(slot) != Some(when) {
                        let _ = schedule::remind(slot, when, &self.book.reminder_text(meds));
                    }
                }
                None => schedule::clear(slot),
            }
        }
    }

    fn changed(&self) {
        self.save();
        self.arm();
    }

    fn name(&self, id: u32) -> String {
        self.book.find(id).map_or_else(|| "?".to_string(), |m| m.name.clone())
    }

    // ---- The day ----

    fn status_label(&self, x: i32) {
        let s = pda::screen();
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, bottom() + 4, s.width - x - 2, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
        let _ = ctl::set_style(STATUS, style::LABEL_MIDDLE);
    }

    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    fn show_day(&mut self) {
        self.screen = Screen::Day;
        ctl::clear();
        let s = pda::screen();
        pda::title("Medicines");
        let fh = Font::Std.height() + 2;
        let _ = ctl::add(B_PREV, Kind::Repeat, Rect::new(2, 17, 14, fh), "", 0);
        let _ = ctl::set_style(B_PREV, style::REPEAT_LEFT);
        let _ = ctl::add(D_DAY, Kind::Date, Rect::new(20, 17, s.width - 40, fh), "", 0);
        let _ = ctl::add(B_NEXT, Kind::Repeat, Rect::new(s.width - 16, 17, 14, fh), "", 0);
        let _ = ctl::set_style(B_NEXT, style::REPEAT_RIGHT);
        let top = 18 + fh + 2;
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, top, s.width, bottom() - top - 2), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_CHECKS | style::LIST_COLUMNS);
        let _ = ctl::set_row_menu(LIST, &["Taken", "Skipped", "Not Yet", "History"]);
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, top + 4, s.width - 16, bottom() - top - 8), "", 0);
        let mut x = button(B_NEEDED, 1, "Take Now") + 5;
        x += button(B_MEDS, x, "List");
        self.status_label(x + 6);
        pda::form_draw();
        self.fill_day();
    }

    fn fill_day(&mut self) {
        let (y, m, d) = civil(self.day);
        let _ = ctl::set_date(D_DAY, y, m as i32, d as i32);
        ctl::draw(D_DAY);
        let (t, now) = (today(), minute_now());
        let mut rows = Vec::new();
        let mut items = Vec::new();
        let mut checks = Vec::new();
        for dose in self.book.doses_on(self.day) {
            let med = self.book.find(dose.med).cloned();
            let Some(med) = med else { continue };
            let st = self.book.status(&dose).map(|e| (e.status, e.at));
            let right = match st {
                Some((Status::Taken, at)) => format!("taken {}", clock(at)),
                Some((Status::Skipped, _)) => "skipped".to_string(),
                None if self.day < t || (self.day == t && dose.minute + 60 < now) => "missed".to_string(),
                None => med.dose.clone(),
            };
            items.push(format!("{}  {}\t{}", clock(dose.minute), med.name, right));
            checks.push(matches!(st, Some((Status::Taken, _))));
            rows.push(Row::Dose(dose));
        }
        for (i, e) in self.book.extra_on(self.day) {
            items.push(format!("{}  {}\tas needed", clock(e.at), self.name(e.med)));
            checks.push(true);
            rows.push(Row::Extra(i));
        }
        self.rows = rows;
        let _ = ctl::set_items(LIST, &items);
        for (i, c) in checks.iter().enumerate() {
            let _ = ctl::set_checked(LIST, i as u32, *c);
        }
        let empty = self.book.meds.is_empty();
        let _ = ctl::show(LIST, !empty);
        let _ = ctl::show(INFO, empty);
        if empty {
            let _ = ctl::set_long_text(
                INFO,
                "**No medicines yet.**\n\nTap List, then New, to add one: its dose, the times to take it and on which days, or none for one taken only as needed.\n\nTick a dose when it's taken. A reminder rings at each time, even while the device is off.",
            );
        }
        ctl::draw(LIST);
        ctl::draw(INFO);
        self.day_status();
    }

    fn day_status(&self) {
        if self.book.meds.is_empty() {
            return self.status("");
        }
        let low = self.book.running_low();
        if let Some((m, d)) = low.first() {
            let t = if *d <= 0 { format!("{}: none left", m.name) } else { format!("{}: {} left", m.name, plural(*d, "day")) };
            return self.status(&t);
        }
        let doses = self.book.doses_on(self.day);
        if doses.is_empty() {
            return self.status("Nothing due this day");
        }
        let taken = doses.iter().filter(|d| self.book.status(d).is_some_and(|e| e.status == Status::Taken)).count();
        self.status(&format!("{} of {} taken", taken, doses.len()));
    }

    fn tick(&mut self, row: usize) {
        let Some(&r) = self.rows.get(row) else { return };
        match r {
            Row::Dose(d) => {
                if self.day > today() {
                    let _ = ctl::set_checked(LIST, row as u32, false);
                    ctl::draw(LIST);
                    return self.status("That day hasn't come yet");
                }
                let on = ctl::checked(LIST, row as u32).unwrap_or(false);
                let st = if on { Some(Status::Taken) } else { None };
                self.book.mark(&d, st, self.mark_time(&d));
                self.changed();
            }
            Row::Extra(i) => {
                let name = self.book.log.get(i).map(|e| self.name(e.med)).unwrap_or_default();
                let q = format!("Take back the {} taken as needed?", name);
                if pda::alert(AlertKind::Confirm, "Medicines", &q, "Take Back|Cancel") == Some(0) {
                    self.book.untake(i);
                    self.changed();
                }
            }
        }
        self.fill_day();
    }

    /// When a dose marked now counts as taken: now today, else its own time.
    fn mark_time(&self, d: &Dose) -> u16 {
        if d.day == today() {
            minute_now()
        } else {
            d.minute
        }
    }

    fn dose_menu(&mut self, row: usize, item: i32) {
        let Some(&r) = self.rows.get(row) else { return };
        match (r, item) {
            (Row::Dose(d), 0..=2) => {
                if self.day > today() && item != 2 {
                    return self.status("That day hasn't come yet");
                }
                let st = match item {
                    0 => Some(Status::Taken),
                    1 => Some(Status::Skipped),
                    _ => None,
                };
                self.book.mark(&d, st, self.mark_time(&d));
                self.changed();
                self.fill_day();
            }
            (Row::Dose(d), _) => self.show_history(Some(d.med)),
            (Row::Extra(i), 3) => {
                if let Some(e) = self.book.log.get(i) {
                    let id = e.med;
                    self.show_history(Some(id));
                }
            }
            (Row::Extra(_), _) => self.tick(row),
        }
    }

    fn take_now(&mut self) {
        let meds: Vec<&Medicine> = self.book.meds.iter().filter(|m| !m.stopped).collect();
        if meds.is_empty() {
            return self.status("Add a medicine first");
        }
        let names: Vec<String> = meds.iter().map(|m| format!("{}  {}", m.name, m.dose)).collect();
        let ids: Vec<u32> = meds.iter().map(|m| m.id).collect();
        let Some(i) = dialog::choose("Take Now", &names, None) else { return };
        let id = ids[i];
        let (t, now) = (today(), minute_now());
        // a scheduled dose within two hours counts as that dose
        let near = self.book.doses_on(t).into_iter().find(|d| d.med == id && self.book.status(d).is_none() && (d.minute as i32 - now as i32).abs() <= 120);
        match near {
            Some(d) => self.book.mark(&d, Some(Status::Taken), now),
            None => self.book.take_now(id, t, now),
        }
        self.changed();
        self.day = t;
        self.fill_day();
    }

    // ---- The medicines ----

    fn show_meds(&mut self) {
        self.screen = Screen::Meds;
        ctl::clear();
        let s = pda::screen();
        pda::title("Medicines");
        let _ = ctl::add(M_LIST, Kind::List, Rect::new(0, 18, s.width, bottom() - 20), "", 0);
        let _ = ctl::set_style(M_LIST, style::LIST_COLUMNS);
        let _ = ctl::set_row_menu(M_LIST, &["Edit...", "History", "Delete..."]);
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, 22, s.width - 16, bottom() - 26), "", 0);
        let mut x = button(B_DONE, 1, "Done") + 5;
        x += button(B_NEW, x, "New");
        self.status_label(x + 6);
        pda::form_draw();
        self.fill_meds();
    }

    fn fill_meds(&mut self) {
        let mut meds: Vec<&Medicine> = self.book.meds.iter().collect();
        meds.sort_by(|a, b| a.stopped.cmp(&b.stopped).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        self.med_rows = meds.iter().map(|m| m.id).collect();
        let items: Vec<String> = meds
            .iter()
            .map(|m| {
                let right = if m.stopped {
                    "stopped".to_string()
                } else if let Some(d) = m.days_left() {
                    format!("{} left", plural(d, "day"))
                } else if let Some(n) = m.left {
                    format!("{} left", n)
                } else if m.as_needed() {
                    "as needed".to_string()
                } else {
                    let times: Vec<String> = m.times.iter().map(|t| clock(*t)).collect();
                    times.join(", ")
                };
                format!("{}\t{}", m.name, right)
            })
            .collect();
        let _ = ctl::set_items(M_LIST, &items);
        let empty = items.is_empty();
        let _ = ctl::show(M_LIST, !empty);
        let _ = ctl::show(INFO, empty);
        if empty {
            let _ = ctl::set_long_text(INFO, "**No medicines yet.**\n\nTap New to add one.");
        }
        ctl::draw(M_LIST);
        ctl::draw(INFO);
        self.status("");
    }

    fn delete(&mut self, id: u32) -> bool {
        let q = format!("Delete {} and the record of its doses?", self.name(id));
        if pda::alert(AlertKind::Confirm, "Delete Medicine", &q, "Delete|Cancel") != Some(0) {
            return false;
        }
        self.book.remove(id);
        self.changed();
        true
    }

    // ---- The editor ----

    fn show_edit(&mut self, id: Option<u32>) {
        if id.is_none() && self.book.meds.len() >= MAX_MEDS {
            return dialog::status(Some("40 medicines: delete one first."), 0);
        }
        let m = id.and_then(|i| self.book.find(i).cloned());
        self.screen = Screen::Edit(id);
        ctl::clear();
        let s = pda::screen();
        pda::title(if id.is_some() { "Edit Medicine" } else { "New Medicine" });
        let fh = Font::Std.height() + 2;
        let lw = pda::text_width(Font::Bold, "Times:") + 6;
        let (fx, fw) = (6 + lw, s.width - 10 - lw);
        let step = fh + 5;
        let mut y = 20;
        label(L_NAME, 2, y, lw, "Name:");
        let _ = ctl::field(F_NAME, Rect::new(fx, y, fw, fh), 40, m.as_ref().map_or("", |m| m.name.as_str()), 0);
        y += step;
        label(L_DOSE, 2, y, lw, "Dose:");
        let _ = ctl::field(F_DOSE, Rect::new(fx, y, fw, fh), 30, m.as_ref().map_or("", |m| m.dose.as_str()), 0);
        y += step;
        label(L_TIMES, 2, y, lw, "Times:");
        let tw = fw / 2 - 2;
        for i in 0..TIMES as u16 {
            let (tx, ty) = (fx + (i as i32 % 2) * (tw + 4), y + (i as i32 / 2) * (fh + 3));
            let _ = ctl::add(T_TIME0 + i, Kind::Time, Rect::new(tx, ty, tw, fh), "", flags::NO_TIME);
            let t = m.as_ref().and_then(|m| m.times.get(i as usize)).map_or(-1, |t| *t as i32);
            let t = if m.is_none() && i == 0 { 8 * 60 } else { t };
            let _ = ctl::set_value(T_TIME0 + i, t);
        }
        y += 2 * (fh + 3) + 2;
        label(L_DAYS, 2, y, lw, "Days:");
        let days = m.as_ref().map_or(EVERY_DAY, |m| m.days);
        let cw = fw / 4;
        for i in 0..7u16 {
            let (cx, cy) = (fx + (i as i32 % 4) * cw, y + (i as i32 / 4) * (fh + 2));
            let _ = ctl::add(C_DAY0 + i, Kind::Check, Rect::new(cx, cy, cw, fh), WEEKDAYS[i as usize], 0);
            let _ = ctl::set_value(C_DAY0 + i, (days >> i) as i32 & 1);
        }
        y += 2 * (fh + 2) + 3;
        label(L_LEFT, 2, y, lw, "Left:");
        let left = m.as_ref().and_then(|m| m.left).map_or(String::new(), |n| n.to_string());
        let _ = ctl::field(F_LEFT, Rect::new(fx, y, 36, fh), 5, &left, flags::NUMBER);
        let pw = pda::text_width(Font::Bold, "A dose takes:") + 4;
        label(L_PER, fx + 40, y, pw, "A dose takes:");
        let per = m.as_ref().map_or(1, |m| m.per_dose).to_string();
        let _ = ctl::field(F_PER, Rect::new(fx + 44 + pw, y, 24, fh), 2, &per, flags::NUMBER);
        y += step;
        label(L_NOTES, 2, y, lw, "Notes:");
        let _ = ctl::field(F_NOTES, Rect::new(fx, y, fw, fh), 80, m.as_ref().map_or("", |m| m.notes.as_str()), 0);
        let mut x = 1 + button(B_OK, 1, "OK") + 4;
        x += button(B_CANCEL, x, "Cancel") + 4;
        if id.is_some() {
            x += button(B_DELETE, x, "Delete...") + 4;
            let _ = ctl::add(C_STOPPED, Kind::Check, Rect::new(x, bottom() + 2, s.width - x - 1, fh + 2), "Stopped", 0);
            let _ = ctl::set_value(C_STOPPED, m.as_ref().is_some_and(|m| m.stopped) as i32);
        }
        let _ = ctl::set_style(B_OK, style::BUTTON_DEFAULT);
        pda::form_draw();
        let _ = ctl::focus(F_NAME);
    }

    fn finish_edit(&mut self, id: Option<u32>) {
        let name = ctl::field_text(F_NAME).trim().to_string();
        if name.is_empty() {
            return dialog::status(Some("Give the medicine a name."), 0);
        }
        let mut times: Vec<u16> = (0..TIMES as u16).filter_map(|i| ctl::value(T_TIME0 + i).ok()).filter(|t| (0..1440).contains(t)).map(|t| t as u16).collect();
        times.sort_unstable();
        times.dedup();
        let mut days = 0u8;
        for i in 0..7u16 {
            if ctl::value(C_DAY0 + i).unwrap_or(0) != 0 {
                days |= 1 << i;
            }
        }
        if !times.is_empty() && days == 0 {
            return dialog::status(Some("Choose at least one day, or no times for one taken as needed."), 0);
        }
        let left = ctl::field_text(F_LEFT).trim().parse::<i32>().ok();
        let per = ctl::field_text(F_PER).trim().parse::<i32>().unwrap_or(1).max(1);
        let m = Medicine {
            id: id.unwrap_or(0),
            name,
            dose: ctl::field_text(F_DOSE).trim().to_string(),
            times,
            days: if days == 0 { EVERY_DAY } else { days },
            since: id.and_then(|i| self.book.find(i)).map_or(today(), |m| m.since),
            left,
            per_dose: per,
            notes: ctl::field_text(F_NOTES).trim().to_string(),
            stopped: id.is_some() && ctl::value(C_STOPPED).unwrap_or(0) != 0,
        };
        match id.and_then(|i| self.book.find_mut(i)) {
            Some(old) => *old = m,
            None => {
                self.book.add(m);
                // reminders keep themselves set while the device is off (asked once)
                let _ = schedule::background_every(60);
            }
        }
        self.changed();
        self.show_meds();
    }

    // ---- The history ----

    fn show_history(&mut self, id: Option<u32>) {
        self.screen = Screen::History(id);
        ctl::clear();
        let s = pda::screen();
        let title = id.map_or_else(|| "History".to_string(), |i| self.name(i));
        pda::title(&title);
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(4, 20, s.width - 8, bottom() - 22), "", 0);
        let x = button(B_BACK, 1, "Done") + 5;
        if id.is_some() {
            button(B_EDIT, x, "Edit...");
        }
        pda::form_draw();
        let _ = ctl::set_long_text(VIEW, &self.history_text(id));
        ctl::draw(VIEW);
    }

    fn history_text(&self, id: Option<u32>) -> String {
        let (t, now) = (today(), minute_now());
        // a paragraph's lines end with a lone backslash (the text view's line break)
        let para = |lines: &[String]| -> String { format!("{}\n\n", lines.join("\\\n")) };
        let mut out = String::new();
        if let Some(m) = id.and_then(|i| self.book.find(i)) {
            let mut lines = alloc::vec![format!("**{}**", m.name)];
            let mut what = m.days_text();
            if !m.times.is_empty() {
                let times: Vec<String> = m.times.iter().map(|x| clock(*x)).collect();
                what = format!("{} at {}", what, times.join(", "));
            }
            lines.push(if m.dose.is_empty() { what } else { format!("{}, {}", m.dose, what) });
            if let Some(n) = m.left {
                let more = m.days_left().map_or(String::new(), |d| format!(", {}", plural(d, "day")));
                lines.push(format!("{} left{}", n, more));
            }
            if !m.notes.is_empty() {
                lines.push(m.notes.clone());
            }
            out.push_str(&para(&lines));
        }
        let mut lines = Vec::new();
        for (days, what) in [(7, "Last 7 days"), (30, "Last 30 days")] {
            let (taken, skipped, due) = self.book.adherence(id, t - days + 1, t, now);
            if due > 0 {
                let more = if skipped > 0 { format!(", {} skipped", skipped) } else { String::new() };
                lines.push(format!("{}: {} of {} taken ({}%){}", what, taken, due, taken * 100 / due, more));
            }
        }
        if !lines.is_empty() {
            out.push_str(&para(&lines));
        }
        let mut lines = alloc::vec!["**Marked**".to_string()];
        for e in self.book.log.iter().rev().filter(|e| id.is_none_or(|i| e.med == i)).take(30) {
            let when = format_time(Form::MonthDay, e.day as i64 * 86400);
            let what = match (e.status, e.scheduled) {
                (Status::Skipped, Some(s)) => format!("{} skipped", clock(s)),
                (Status::Taken, Some(s)) => format!("{} taken at {}", clock(s), clock(e.at)),
                (_, None) => format!("as needed at {}", clock(e.at)),
            };
            let who = if id.is_none() { format!("{}, ", self.name(e.med)) } else { String::new() };
            lines.push(format!("{}: {}{}", when, who, what));
        }
        if lines.len() == 1 {
            lines.push("Nothing yet.".to_string());
        }
        out.push_str(&para(&lines));
        out
    }

    // ---- Events ----

    fn go_day(&mut self, day: i32) {
        self.day = day.clamp(day_of(1971, 1, 1), day_of(2098, 12, 31));
        self.fill_day();
    }

    fn med_row(&self, row: i32) -> Option<u32> {
        usize::try_from(row).ok().and_then(|r| self.med_rows.get(r).copied())
    }

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::Day, B_PREV) => self.go_day(self.day - 1),
            (Screen::Day, B_NEXT) => self.go_day(self.day + 1),
            (Screen::Day, D_DAY) => {
                if let Ok((y, m, d)) = ctl::date(D_DAY) {
                    self.go_day(day_of(y, m as u32, d as u32));
                }
            }
            (Screen::Day, LIST) if value >= 0 => self.tick(value as usize),
            (Screen::Day, B_NEEDED) => self.take_now(),
            (Screen::Day, B_MEDS) => self.show_meds(),
            (Screen::Meds, B_DONE) => self.show_day(),
            (Screen::Meds, B_NEW) => self.show_edit(None),
            (Screen::Meds, M_LIST) => {
                if let Some(i) = self.med_row(value) {
                    self.show_edit(Some(i));
                }
            }
            (Screen::Edit(m), B_OK) => self.finish_edit(m),
            (Screen::Edit(_), B_CANCEL) => self.show_meds(),
            (Screen::Edit(Some(m)), B_DELETE) => {
                if self.delete(m) {
                    self.show_meds();
                }
            }
            (Screen::History(_), B_BACK) => self.show_day(),
            (Screen::History(Some(m)), B_EDIT) => self.show_edit(Some(m)),
            _ => {}
        }
    }

    fn row_menu(&mut self, list: u16, row: i32, item: i32) {
        match (self.screen, list) {
            (Screen::Day, LIST) if row >= 0 => self.dose_menu(row as usize, item),
            (Screen::Meds, M_LIST) => {
                let Some(id) = self.med_row(row) else { return };
                match item {
                    0 => self.show_edit(Some(id)),
                    1 => self.show_history(Some(id)),
                    _ => {
                        if self.delete(id) {
                            self.fill_meds();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            MN_TODAY => {
                self.day = today();
                self.show_day();
            }
            MN_MEDS => self.show_meds(),
            MN_NEW => self.show_edit(None),
            MN_HISTORY => self.show_history(None),
            MN_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Medicines",
                    "Medicines 1.0\nTick off each dose. Reminders ring at the next four times with doses to take, even while the device is off; open the app now and then so they stay set.\nAn aid to memory, not medical advice.",
                    "OK",
                );
            }
            _ => {}
        }
    }
}

impl App for Medicines {
    fn start() -> Self {
        let book = Book::parse(&fs::read_to_string("medicines.txt").unwrap_or_default(), &fs::read_to_string("taken.csv").unwrap_or_default());
        let mut m = Medicines { screen: Screen::Day, book, day: today(), rows: Vec::new(), med_rows: Vec::new() };
        if schedule::launch_reason() == Launch::Background {
            // only to set the reminders again while the device is off
            m.arm();
            pda::exit();
            return m;
        }
        for (menu, id, label, key) in [
            ("Medicines", MN_TODAY, "Go to Today", Some('T')),
            ("Medicines", MN_MEDS, "Medicines List", Some('L')),
            ("Medicines", MN_NEW, "New Medicine...", Some('N')),
            ("Medicines", MN_HISTORY, "History", Some('H')),
            ("Options", MN_ABOUT, "About Medicines", None),
        ] {
            let _ = pda::menu::add(menu, id, label, key);
        }
        m.arm();
        m.show_day();
        if !m.book.meds.is_empty() {
            // reminders keep themselves set while the device is off (asked once)
            let _ = schedule::background_every(60);
        }
        m
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::RowMenu { id, row, item, .. } => self.row_menu(id, row, item),
            Event::Menu(id) => self.menu(id),
            Event::Reminder(_) => {
                self.arm();
                self.day = today();
                if self.screen == Screen::Day {
                    self.fill_day();
                }
            }
            _ => {}
        }
    }
}

pda::app!(Medicines);
