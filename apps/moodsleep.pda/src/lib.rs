//! Mood and Sleep: how the day was, how the night was, and what goes with what.
//!
//! Three screens: a day (a week strip to choose it, five faces, the night's times and how well
//! one slept, things the day had, a note), Trends (mood and sleep over two weeks to a year,
//! averages, and the mood on days with something beside the days without it) and the list of
//! things offered. The log and the sums are `crates/moodlog`'s; its file is `log.csv`.
//! `remind.txt` has the hour of the daily reminder: the app's four reminders hold the next four
//! days, set again whenever it opens.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use days::{civil, day_of, weekday};
use moodlog::{clean_tag, parse_tags, Book, Entry, Pattern, MAX_TAGS};
use pda::ctl::{self, flags, style, Kind, Rect};
use pda::time::{format as format_time, Form, Order};
use pda::spots::{self, Spot};
use pda::{dialog, fs, schedule, AlertKind, App, Color, Event, Font};

// the day
const WEEK: u16 = 1;
const DAY: u16 = 2;
const L_BED: u16 = 3;
const T_BED: u16 = 4;
const L_TO: u16 = 5;
const T_UP: u16 = 6;
const L_SLEPT: u16 = 7;
const L_WELL: u16 = 8;
const S_WELL: u16 = 9;
const F_NOTE: u16 = 10;
const B_TRENDS: u16 = 11;
const B_THINGS: u16 = 12;
const STATUS: u16 = 13;
const B_USUAL: u16 = 14;
// trends
const SPAN: u16 = 20;
const VIEW: u16 = 21;
const B_DONE: u16 = 22;
// the things
const LIST: u16 = 30;
const B_NEW: u16 = 31;

const M_TODAY: u16 = 1;
const M_TRENDS: u16 = 2;
const M_THINGS: u16 = 3;
const M_CLEAR: u16 = 4;
const M_REMIND: u16 = 5;
const M_ABOUT: u16 = 6;

const LOG: &str = "log.csv";
const THINGS: &str = "tags.txt";
const REMIND: &str = "remind.txt";
const MOODS: [&str; 6] = ["", "Bad", "Poor", "All right", "Good", "Very good"];
const SPANS: [(&str, i32); 4] = [("14 Days", 14), ("30 Days", 30), ("90 Days", 90), ("Year", 364)];
const FACES: i32 = 80;
const FACE_R: i32 = 12;
const CHIPS: i32 = 145;
const CHIP_H: i32 = 15;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Day,
    Trends,
    Things,
}

struct Log {
    screen: Screen,
    book: Book,
    things: Vec<String>,
    day: i32,
    /// The day shown, as it is being changed.
    e: Entry,
    /// What Clear Day took away, for its Undo.
    cleared: Option<(i32, Entry, u16)>,
    changed: bool,
    /// The log could not be read: it must not be written over.
    unreadable: bool,
    span: usize,
}

fn today() -> i32 {
    pda::time::now().div_euclid(86_400) as i32
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn inside(r: Rect, x: i32, y: i32) -> bool {
    x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, bottom() + 1, w, 16), text, 0);
    x + w + 4
}

fn label(id: u16, r: Rect, text: &str, font: Font) {
    let _ = ctl::add(id, Kind::Label, r, text, 0);
    let _ = ctl::set_font(id, font);
}

/// "7 h 35 min"
fn length(m: i32) -> String {
    match (m / 60, m % 60) {
        (h, 0) => format!("{} h", h),
        (0, m) => format!("{} min", m),
        (h, m) => format!("{} h {} min", h, m),
    }
}

/// "3.4" for 34.
fn tenth(n: i32) -> String {
    format!("{}.{}", n / 10, n % 10)
}

fn day_words(day: i32) -> String {
    const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (_, m, d) = civil(day);
    let rel = match day - today() {
        0 => "Today, ",
        -1 => "Yesterday, ",
        _ => "",
    };
    let (w, m) = (WEEKDAYS[weekday(day)], MONTHS[m as usize - 1]);
    if pda::time::style().order == Order::MonthFirst { format!("{}{}, {} {}", rel, w, m, d) } else { format!("{}{} {} {}", rel, w, d, m) }
}

fn time_of_day(m: i32) -> String {
    format_time(Form::Time, m as i64 * 60)
}

/// A face for a mood, 1 to 5; the chosen one is dark.
fn face(cx: i32, cy: i32, mood: i32, on: bool) {
    let r = FACE_R;
    let (ink, paper) = if on { (Color::WHITE, Color::BLACK) } else { (Color::BLACK, Color::WHITE) };
    pda::fill_rect(cx - r - 1, cy - r - 1, 2 * r + 3, 2 * r + 3, Color::BG);
    pda::fill_circle(cx, cy, r, Color::BLACK);
    if !on {
        pda::fill_circle(cx, cy, r - 1, paper);
    }
    for k in [-1, 1] {
        pda::fill_rect(cx + k * 4 - if k < 0 { 1 } else { 0 }, cy - 5, 2, 4, ink);
    }
    // the mouth: how far its corners are above its middle
    let up = (mood - 3) * 2;
    for x in -6..=6i32 {
        let y = cy + 5 + up / 2 - up * x * x / 36;
        pda::fill_rect(cx + x, y, 1, 2, ink);
    }
}

fn face_at(k: i32) -> (i32, i32) {
    (20 + k * 32, FACES + FACE_R + 1)
}

impl Log {
    fn save(&mut self) {
        if self.screen == Screen::Day {
            self.take_note();
        }
        if !self.changed {
            return;
        }
        if self.unreadable {
            return dialog::status(Some("The log on the card can't be read, so nothing is saved."), 3000);
        }
        self.book.set(self.day, self.e.clone());
        match fs::write(LOG, self.book.text()) {
            Ok(_) => self.changed = false,
            Err(_) => dialog::status(Some("The log could not be saved."), 2500),
        }
    }

    fn take_note(&mut self) {
        let n = ctl::field_text(F_NOTE).replace(['\n', '\r', '\t'], " ").trim().to_string();
        if n != self.e.note {
            self.e.note = n;
            self.changed = true;
        }
    }

    fn touched(&mut self) {
        self.changed = true;
        pda::set_timer(Some(1500)); // changes close together are written once
        self.mark_week();
    }

    fn go_to(&mut self, day: i32) {
        self.save();
        self.day = day.min(today());
        self.e = self.book.get(self.day);
        self.changed = false;
    }

    // ---- The day ----

    fn show_day(&mut self) {
        self.screen = Screen::Day;
        ctl::clear();
        let s = pda::screen();
        pda::title("Mood and Sleep");
        let _ = ctl::add(WEEK, Kind::Month, Rect::new(2, 17, s.width - 4, 43), "", 0);
        let _ = ctl::set_style(WEEK, style::MONTH_WEEK);
        let _ = ctl::add(DAY, Kind::Label, Rect::new(4, 61, s.width - 8, Font::Bold.height() + 2), "", 0);
        let _ = ctl::set_style(DAY, style::LABEL_HEADING);
        let y = FACES + 2 * FACE_R + 5;
        let h = Font::Std.height() + 2;
        label(L_BED, Rect::new(4, y, 32, h), "Bed", Font::Bold);
        let _ = ctl::add(T_BED, Kind::Time, Rect::new(38, y, 58, h), "", flags::NO_TIME);
        label(L_TO, Rect::new(100, y, 20, h), "Up", Font::Bold);
        let _ = ctl::add(T_UP, Kind::Time, Rect::new(122, y, 58, h), "", flags::NO_TIME);
        label(L_SLEPT, Rect::new(184, y + 2, s.width - 186, h), "", Font::Small);
        let uw = pda::text_width(Font::Small, "Usual") + 12;
        let _ = ctl::add(B_USUAL, Kind::Button, Rect::new(184, y + 1, uw, Font::Small.height() + 3), "Usual", 0);
        let _ = ctl::set_style(B_USUAL, style::BUTTON_SMALL);
        label(L_WELL, Rect::new(4, y + 18, 64, h), "Slept well", Font::Bold);
        let _ = ctl::add(S_WELL, Kind::Slider, Rect::new(74, y + 17, 90, 18), "", 0);
        let _ = ctl::set_range(S_WELL, 0, 5, 1);
        let _ = ctl::set_style(S_WELL, style::SLIDER_ROUND);
        let ny = bottom() - 2 * Font::Std.height() - 4;
        let _ = ctl::field(F_NOTE, Rect::new(4, ny, s.width - 8, 2 * Font::Std.height() + 2), 200, "", flags::MULTILINE);
        let _ = ctl::set_hint(F_NOTE, "A note about the day");
        let x = button(B_TRENDS, 1, "Trends");
        let x = button(B_THINGS, x, "Things...");
        label(STATUS, Rect::new(x + 2, bottom() + 4, s.width - x - 4, Font::Small.height() + 1), "", Font::Small);
        self.fill_day();
        self.paint();
        let _ = spots::go(0, (self.e.mood as usize).saturating_sub(1)); // the keys begin at the faces
    }

    fn fill_day(&self) {
        let (y, m, d) = civil(self.day);
        let _ = ctl::set_date(WEEK, y, m as i32, d as i32);
        let _ = ctl::set_text(DAY, &day_words(self.day));
        let _ = ctl::set_value(T_BED, self.e.bed.unwrap_or(-1));
        let _ = ctl::set_value(T_UP, self.e.up.unwrap_or(-1));
        let _ = ctl::set_value(S_WELL, self.e.quality as i32);
        let _ = ctl::set_text(F_NOTE, &self.e.note);
        self.fill_slept();
        self.mark_week();
    }

    fn fill_slept(&self) {
        let _ = ctl::set_text(L_SLEPT, &self.e.slept().map(|m| format!("{} h", days::hours(m))).unwrap_or_default());
        let none = self.e.bed.is_none() && self.e.up.is_none();
        let _ = ctl::show(B_USUAL, none);
        let _ = ctl::show(L_SLEPT, !none);
        ctl::draw(L_SLEPT);
    }

    /// The times of the last four weeks' nights, to start from: the picker would begin at 9:00.
    fn usual(&mut self) {
        let s = self.book.summary(self.day - 28, self.day - 1);
        let near = |t: i32| (t + 2) / 5 * 5 % 1440;
        self.e.bed = Some(near(s.bed.unwrap_or(23 * 60)));
        self.e.up = Some(near(s.up.unwrap_or(7 * 60)));
        self.take_note();
        self.touched();
        self.fill_day();
        self.paint();
    }

    /// The days of the week shown with anything noted.
    fn mark_week(&self) {
        let start = self.day - weekday(self.day) as i32;
        for k in 0..7 {
            let d = start + k;
            let on = if d == self.day { !self.e.is_empty() } else { !self.book.get(d).is_empty() };
            let _ = ctl::set_checked(WEEK, k as u32, on);
        }
        ctl::draw(WEEK);
    }

    fn paint(&self) {
        pda::form_draw();
        match self.screen {
            Screen::Day => {
                self.draw_faces();
                self.draw_chips();
                self.places();
            }
            Screen::Trends => {
                self.draw_trends();
                self.places();
            }
            Screen::Things => {}
        }
    }

    /// What the keys can choose: the faces and the things, or the charts' days.
    fn places(&self) {
        let mut v: Vec<Spot> = Vec::new();
        if self.screen == Screen::Day {
            let (x, y) = face_at(0);
            v.push(Spot::new(x - 16, y - FACE_R - 2, 160, 2 * FACE_R + 5).grid(5, 1));
            v.extend(self.chips().iter().map(|c| Spot::new(c.0.x, c.0.y, c.0.w, c.0.h)));
        } else if SPANS[self.span].1 <= 90 {
            let r = self.charts().0;
            v.push(Spot::new(r.x, r.y, r.w, 2 * r.h + 8).grid(SPANS[self.span].1 as usize, 1));
        }
        spots::show(&v);
    }

    fn draw_faces(&self) {
        for k in 0..5 {
            let (x, y) = face_at(k);
            face(x, y, k + 1, self.e.mood as i32 == k + 1);
        }
        let x = 20 + 4 * 32 + FACE_R + 8;
        let w = pda::screen().width - x;
        pda::fill_rect(x, FACES, w, 2 * FACE_R + 3, Color::BG);
        let t = if self.e.mood > 0 { MOODS[self.e.mood as usize] } else { "How was it?" };
        let font = if self.e.mood > 0 { Font::Bold } else { Font::Small };
        pda::text(font, x, FACES + FACE_R + 1 - font.height() / 2, t, Color::TEXT);
    }

    /// The things shown as chips: their places, the day's own kept even when not offered any more.
    /// The last one, `None`, stands for those there is no room for.
    fn chips(&self) -> Vec<(Rect, Option<String>)> {
        let right = pda::screen().width - 3;
        let top = CHIPS;
        let rows = ((bottom() - 2 * Font::Std.height() - 5 - top) / (CHIP_H + 2)).max(1);
        let mut v: Vec<(Rect, Option<String>)> = Vec::new();
        let (mut x, mut row) = (4, 0);
        let gone: Vec<&String> = self.e.tags.iter().filter(|t| !self.things.contains(t)).collect();
        let all: Vec<&String> = gone.into_iter().chain(&self.things).collect();
        let more = pda::text_width(Font::Small, "More") + 10;
        for (k, t) in all.iter().enumerate() {
            let w = (pda::text_width(Font::Small, t) + 10).min(right - 4);
            // the last row keeps room for More, unless this is the last thing
            let keep = if row + 1 == rows && k + 1 < all.len() { more + 3 } else { 0 };
            if x + w + keep > right && x > 4 {
                if row + 1 == rows {
                    v.push((Rect::new(x, top + row * (CHIP_H + 2), more, CHIP_H), None));
                    break;
                }
                row += 1;
                x = 4;
            }
            v.push((Rect::new(x, top + row * (CHIP_H + 2), w, CHIP_H), Some(t.to_string())));
            x += w + 3;
        }
        v
    }

    fn draw_chips(&self) {
        let y = self.chips().first().map_or(CHIPS, |c| c.0.y);
        pda::fill_rect(0, y, pda::screen().width, bottom() - 2 * Font::Std.height() - 6 - y, Color::BG);
        let chips = self.chips();
        for (r, t) in &chips {
            let on = match t {
                Some(t) => self.e.has(t),
                // something chosen among those not shown
                None => self.e.tags.iter().any(|t| !chips.iter().any(|c| c.1.as_ref() == Some(t))),
            };
            if on {
                pda::fill_round_rect(r.x, r.y, r.w, r.h, 4, Color::ACCENT);
            } else {
                pda::round_rect(r.x, r.y, r.w, r.h, 4, Color::FRAME);
            }
            let ink = if on { Color::WHITE } else { Color::TEXT };
            pda::text(Font::Small, r.x + 5, r.y + (r.h - Font::Small.height() + 1) / 2, t.as_deref().unwrap_or("More"), ink);
        }
    }

    fn pen(&mut self, x: i32, y: i32) {
        match self.screen {
            Screen::Day => {
                if let Some(k) = (0..5).find(|k| {
                    let (cx, cy) = face_at(*k);
                    (x - cx).abs() <= 16 && (y - cy).abs() <= FACE_R + 2
                }) {
                    // the same face again takes it back
                    self.e.mood = if self.e.mood as i32 == k + 1 { 0 } else { k as u8 + 1 };
                    self.touched();
                    return self.draw_faces();
                }
                if let Some((_, t)) = self.chips().into_iter().find(|c| inside(c.0, x, y)) {
                    match t {
                        Some(t) => {
                            self.e.toggle(&t);
                            self.touched();
                            self.draw_chips();
                        }
                        None => self.more(),
                    }
                }
            }
            Screen::Trends => {
                let (r, _) = self.charts();
                let days = SPANS[self.span].1;
                if days <= 90 && x >= r.x && x < r.x + r.w && y >= r.y - 2 && y < r.y + 2 * r.h + 12 {
                    let day = today() - days + 1 + (x - r.x) * days / r.w;
                    self.go_to(day);
                    self.show_day();
                }
            }
            Screen::Things => {}
        }
    }

    /// The things there is no room for, chosen from a list.
    fn more(&mut self) {
        let items: Vec<String> = self.things.iter().map(|t| if self.e.has(t) { format!("\u{2022} {}", t) } else { t.clone() }).collect();
        if let Some(k) = dialog::choose("What the Day Had", &items, None) {
            let t = self.things[k].clone();
            self.e.toggle(&t);
            self.touched();
        }
        self.paint();
    }

    fn choose_day(&mut self) {
        let Ok((y, m, d)) = ctl::date(WEEK) else { return };
        let day = day_of(y, m as u32, d as u32);
        let late = day > today();
        self.go_to(day);
        self.show_day();
        if late {
            self.status("That day hasn't come yet");
        }
    }

    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    fn clear_day(&mut self) {
        if self.screen != Screen::Day {
            return;
        }
        self.take_note();
        if self.e.is_empty() {
            return self.status("Nothing noted");
        }
        let was = core::mem::take(&mut self.e);
        self.changed = true;
        self.fill_day();
        self.save();
        self.paint();
        self.cleared = dialog::toast("Day cleared", Some("Undo"), 0).map(|id| (self.day, was, id));
    }

    fn toast(&mut self, id: u16, used: bool) {
        let Some((day, e, _)) = self.cleared.take_if(|c| c.2 == id) else { return };
        if used {
            self.go_to(day);
            self.e = e;
            self.changed = true;
            self.show_day();
            self.save();
        }
    }

    // ---- Trends ----

    fn show_trends(&mut self) {
        self.save();
        self.screen = Screen::Trends;
        ctl::clear();
        let s = pda::screen();
        pda::title("Trends");
        let _ = ctl::add(SPAN, Kind::Tabs, Rect::new(3, 19, s.width - 6, 16), "", 0);
        let names: Vec<&str> = SPANS.iter().map(|s| s.0).collect();
        let _ = ctl::set_items(SPAN, &names);
        let _ = ctl::set_style(SPAN, style::TABS_SEGMENT);
        let _ = ctl::set_value(SPAN, self.span as i32);
        let (_, r) = self.charts();
        let top = r.y + r.h + Font::Small.height() + 4;
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(2, top, s.width - 4, bottom() - top - 1), "", 0);
        button(B_DONE, 1, "Done");
        self.fill_trends();
        self.paint();
    }

    /// The places of the mood's and the sleep's charts.
    fn charts(&self) -> (Rect, Rect) {
        let s = pda::screen();
        let h = (bottom() - 40) / 5;
        let r = Rect::new(22, 41, s.width - 28, h);
        (r, Rect::new(r.x, r.y + h + 8, r.w, h))
    }

    fn fill_trends(&self) {
        let (to, from) = (today(), today() - SPANS[self.span].1 + 1);
        let s = self.book.summary(from, to);
        if s.days == 0 {
            let _ = ctl::set_long_text(VIEW, "**Nothing noted yet.**\n\nChoose a face for a day, or the times of a night: they show here.");
            return;
        }
        let mut t = String::new();
        if let Some(m) = s.mood10 {
            t.push_str(&format!("Mood **{}** of 5", tenth(m)));
        }
        if let Some(m) = s.slept {
            t.push_str(&format!("{}night **{}**", if t.is_empty() { "Average " } else { ", " }, length(m)));
        }
        if let (Some(b), Some(u)) = (s.bed, s.up) {
            t.push_str(&format!("\\\nBed about {}, up {}", time_of_day(b), time_of_day(u)));
        }
        if let Some(q) = s.quality10 {
            t.push_str(&format!("\\\nSlept well: {} of 5", tenth(q)));
        }
        t.push_str("\n\n**Mood on days with...**\n\n");
        let p = self.book.patterns(from, to);
        if p.is_empty() {
            t.push_str("Nothing stands out. It takes five days with something and five without.");
        }
        for Pattern { tag, with10, with_days, without10, without_days } in &p {
            let name = tag.as_deref().unwrap_or("7 hours of sleep or more");
            t.push_str(&format!("- {}: **{}** ({} days), without: {} ({})\n", name, tenth(*with10), with_days, tenth(*without10), without_days));
        }
        if !p.is_empty() {
            t.push_str("\nThey came together; that doesn't say which caused which.");
        }
        let _ = ctl::set_long_text(VIEW, &t);
    }

    fn draw_trends(&self) {
        let days = SPANS[self.span].1;
        let (to, from) = (today(), today() - days + 1);
        // a year shows weeks
        let n = if days > 90 { days / 7 } else { days };
        let points = self.book.points(from, to, n);
        let (mood, sleep) = self.charts();
        let small = Font::Small.height();
        pda::fill_rect(0, mood.y - 5, pda::screen().width, 2 * mood.h + 13 + small + 3, Color::BG);
        let left = |r: &Rect, k: i32| r.x + r.w * k / n;
        let dotted = |r: &Rect, y: i32| (r.x..r.x + r.w).step_by(3).for_each(|x| pda::pixel(x, y, Color::FRAME));
        // mood: a dot for each point, a line between neighbors
        let y_of = |m: i32| mood.y + mood.h - 4 - (m - 10) * (mood.h - 8) / 40;
        for m in [10, 30, 50] {
            dotted(&mood, y_of(m));
            let t = (m / 10).to_string();
            pda::text(Font::Small, mood.x - 5 - pda::text_width(Font::Small, &t), y_of(m) - small / 2, &t, Color::TEXT);
        }
        let mut last: Option<(i32, i32)> = None;
        for (k, p) in points.iter().enumerate() {
            let at = p.0.map(|m| ((left(&mood, k as i32) + left(&mood, k as i32 + 1)) / 2, y_of(m)));
            if let Some((x, y)) = at {
                if let Some((lx, ly)) = last {
                    pda::line(lx, ly, x, y, Color::BLACK);
                }
                let r = if mood.w / n > 5 { 2 } else { 1 };
                pda::fill_circle(x, y, r, Color::ACCENT);
            }
            last = at;
        }
        // sleep: a bar each, from 0 to 12 hours; dotted at 8
        let high = |m: i32| m.min(720) * (sleep.h - 2) / 720;
        let base = sleep.y + sleep.h;
        for h in [0, 8] {
            let t = h.to_string();
            let y = base - high(h * 60);
            pda::text(Font::Small, sleep.x - 5 - pda::text_width(Font::Small, &t), y - small / 2 - if h == 0 { 2 } else { 0 }, &t, Color::TEXT);
            dotted(&sleep, y);
        }
        for (k, p) in points.iter().enumerate() {
            if let Some(m) = p.1 {
                let (a, b) = (left(&sleep, k as i32), left(&sleep, k as i32 + 1));
                let h = high(m);
                pda::fill_rect(a, base - h, (b - a - 1).max(1), h, if pda::color_mode() { Color::BLUE } else { Color::BLACK });
            }
        }
        pda::line(sleep.x, base, sleep.x + sleep.w - 1, base, Color::BLACK);
        let word = |d: i32| format_time(Form::MonthDay, d as i64 * 86_400);
        pda::text(Font::Small, sleep.x, base + 2, &word(from), Color::TEXT);
        let mid = if n < days { "weeks: mood, hours of sleep" } else { "mood, hours of sleep" };
        pda::text(Font::Small, sleep.x + (sleep.w - pda::text_width(Font::Small, mid)) / 2, base + 2, mid, Color::TEXT);
        let end = word(to);
        pda::text(Font::Small, sleep.x + sleep.w - pda::text_width(Font::Small, &end), base + 2, &end, Color::TEXT);
    }

    // ---- The things ----

    fn show_things(&mut self) {
        self.save();
        self.screen = Screen::Things;
        ctl::clear();
        let s = pda::screen();
        pda::title("What a Day Had");
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, 18, s.width, bottom() - 20), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_REORDER);
        let _ = ctl::set_row_menu(LIST, &["Rename...", "Remove..."]);
        let x = button(B_DONE, 1, "Done");
        let x = button(B_NEW, x, "New...");
        label(STATUS, Rect::new(x + 2, bottom() + 4, s.width - x - 4, Font::Small.height() + 1), "Hold one for more", Font::Small);
        let _ = ctl::set_items(LIST, &self.things);
        self.paint();
    }

    fn save_things(&mut self) {
        let mut t = self.things.join("\n");
        t.push('\n');
        if fs::write(THINGS, t).is_err() {
            dialog::status(Some("The list could not be saved."), 2500);
        }
        self.show_things();
    }

    fn name_thing(&mut self, row: Option<usize>) {
        if row.is_none() && self.things.len() >= MAX_TAGS {
            return dialog::status(Some("That is as many as there can be."), 2000);
        }
        let was = row.and_then(|r| self.things.get(r).cloned());
        let title = if was.is_some() { "Rename" } else { "New Thing" };
        let Some(t) = dialog::prompt(title, "Name:", was.as_deref().unwrap_or(""), dialog::Input::Text, 24) else { return self.paint() };
        let t = clean_tag(&t);
        if t.is_empty() || was.as_ref() == Some(&t) {
            return self.paint();
        }
        if self.things.contains(&t) {
            self.paint();
            return dialog::status(Some("That one is there already."), 2000);
        }
        match (row, was) {
            (Some(r), Some(was)) => {
                // the days that had it keep it, under its new name
                self.book.rename_tag(&was, &t);
                self.e = self.book.get(self.day);
                self.things[r] = t;
                self.changed = true;
                self.save();
            }
            _ => self.things.push(t),
        }
        self.save_things();
    }

    fn remove_thing(&mut self, row: usize) {
        let Some(t) = self.things.get(row) else { return };
        let q = format!("Stop offering \"{}\"? Days that had it keep it.", t);
        if pda::alert(AlertKind::Confirm, "Remove", &q, "Remove|Cancel") == Some(0) {
            self.things.remove(row);
            return self.save_things();
        }
        self.paint();
    }

    // ---- The reminder ----

    fn hour() -> Option<i32> {
        fs::read_to_string(REMIND).ok()?.trim().parse().ok().filter(|h| (0..24).contains(h))
    }

    /// The next four days' reminders; a day with a mood already needs none.
    fn set_reminders(&self) {
        let hour = Log::hour();
        let now = pda::time::now();
        let mut slot = 0;
        if let Some(h) = hour {
            for day in today()..today() + 6 {
                let when = day as i64 * 86_400 + h as i64 * 3600;
                let mood = if day == self.day { self.e.mood } else { self.book.get(day).mood };
                if slot < schedule::REMINDERS && when > now && mood == 0 {
                    if schedule::reminder(slot) != Some(when) {
                        let _ = schedule::remind(slot, when, "How was the day?");
                    }
                    slot += 1;
                }
            }
        }
        for k in slot..schedule::REMINDERS {
            if schedule::reminder(k).is_some() {
                schedule::clear(k);
            }
        }
    }

    fn reminder(&mut self) {
        const HOURS: [i32; 9] = [7, 8, 9, 18, 19, 20, 21, 22, 23];
        let mut items: Vec<String> = [String::from("None")].into();
        items.extend(HOURS.iter().map(|h| format_time(Form::Time, *h as i64 * 3600)));
        let was = Log::hour().and_then(|h| HOURS.iter().position(|x| *x == h)).map_or(0, |k| k + 1);
        if let Some(k) = dialog::choose("Daily Reminder", &items, Some(was)) {
            let _ = if k == 0 { fs::remove(REMIND) } else { fs::write(REMIND, HOURS[k - 1].to_string()) };
            self.set_reminders();
        }
        self.paint();
    }

    // ---- Events ----

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::Day, WEEK) => self.choose_day(),
            (Screen::Day, T_BED | T_UP) => {
                let t = (value >= 0).then_some(value);
                if id == T_BED {
                    self.e.bed = t;
                } else {
                    self.e.up = t;
                }
                self.touched();
                self.fill_slept();
                self.paint();
            }
            (Screen::Day, S_WELL) => {
                self.e.quality = value.clamp(0, 5) as u8;
                self.touched();
            }
            (Screen::Day, F_NOTE) => {
                pda::set_timer(Some(1500));
            }
            (Screen::Day, B_USUAL) => self.usual(),
            (Screen::Day, B_TRENDS) => self.show_trends(),
            (Screen::Day, B_THINGS) => self.show_things(),
            (Screen::Trends, SPAN) if (0..4).contains(&value) => {
                self.span = value as usize;
                self.fill_trends();
                self.paint();
            }
            (Screen::Things, B_NEW) => self.name_thing(None),
            (Screen::Things, LIST) if value >= 0 => self.name_thing(Some(value as usize)),
            (Screen::Trends | Screen::Things, B_DONE) => self.show_day(),
            _ => {}
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            M_TODAY => {
                self.go_to(today());
                self.show_day();
            }
            M_TRENDS => self.show_trends(),
            M_THINGS => self.show_things(),
            M_CLEAR => self.clear_day(),
            M_REMIND => self.reminder(),
            M_ABOUT => {
                pda::alert(AlertKind::Info, "About Mood and Sleep", "Mood and Sleep 1.0\n\nA night belongs to the day you get up. The log is a plain file on the card (log.csv), which anyone with the card can read.\n\nA notebook, not medical advice.", "OK");
                self.paint();
            }
            _ => {}
        }
    }
}

impl App for Log {
    fn start() -> Self {
        for (m, id, l, s) in [
            ("Log", M_TODAY, "Go to Today", Some('T')),
            ("Log", M_TRENDS, "Trends", Some('R')),
            ("Log", M_CLEAR, "Clear Day", None),
            ("Options", M_THINGS, "What a Day Had...", None),
            ("Options", M_REMIND, "Daily Reminder...", Some('D')),
            ("Options", M_ABOUT, "About Mood and Sleep", None),
        ] {
            let _ = pda::menu::add(m, id, l, s);
        }
        let there = fs::size(LOG).is_ok();
        let text = fs::read_to_string(LOG);
        let unreadable = there && text.is_err();
        let book = Book::parse(&text.unwrap_or_default());
        let things = parse_tags(fs::read_to_string(THINGS).ok().as_deref());
        let day = today();
        let e = book.get(day);
        let mut l = Log { screen: Screen::Day, book, things, day, e, cleared: None, changed: false, unreadable, span: 0 };
        l.set_reminders();
        l.show_day();
        l
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Redraw => self.paint(),
            Event::Timer => {
                self.save();
                self.set_reminders();
            }
            Event::PenDown { x, y } => self.pen(x, y),
            Event::Control { id, value, .. } => self.control(id, value),
            Event::RowMenu { row, item, .. } if row >= 0 => match item {
                0 => self.name_thing(Some(row as usize)),
                _ => self.remove_thing(row as usize),
            },
            Event::RowMoved { from, to, .. } => {
                let (from, to) = (from as usize, to as usize);
                if from < self.things.len() && to < self.things.len() {
                    let t = self.things.remove(from);
                    self.things.insert(to, t);
                    self.save_things();
                }
            }
            Event::Toast { id, used } => self.toast(id, used),
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }

    fn stop(&mut self) {
        self.save();
        self.set_reminders();
    }
}

pda::app!(Log);
