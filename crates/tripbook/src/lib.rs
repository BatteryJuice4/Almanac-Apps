//! Journeys for the Almanac's Trips app, without device calls, so it is tested on the PC
//! (`cargo test` here; tests/run.sh runs it).
//!
//! A trip is a Markdown file, readable and editable on a computer:
//!
//! ```text
//! # Lisbon
//! Dates: 2027-03-12 to 2027-03-18
//! Currency: EUR
//!
//! ## Plan
//! - 2027-03-12 09:40-12:20 Flight: TP 1363 to Lisbon
//!   Place: Heathrow, Terminal 2
//!   Code: ABC123
//!   Note: Online check-in from the 10th
//!   Event: 5f0c...            (the booking's event in Date Book, if it has one)
//! - 2027-03-12 15:00 to 2027-03-18 11:00 Stay: Casa do Rio
//! - 2027-03-14 See: The castle
//!
//! ## Packing
//! - [x] Passport
//! - [ ] Charger
//!
//! ## Spending
//! - 2027-03-12 12.50 Food: Lunch at the station
//!
//! ## Notes
//! Anything, to the end of the file.
//! ```
//!
//! A stay has the day and time it ends ("to ..."); anything else may have an end time, which
//! is on the next day when it is before the start. Times are the local times of the place.
//! Lines the app can't read are never lost: they are put at the end of the notes.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use webtext::doc::{escape, fold};

pub const KINDS: [&str; 9] = ["Flight", "Train", "Bus", "Boat", "Car", "Stay", "Eat", "See", "Other"];
pub const STAY: &str = "Stay";
pub const SPEND_KINDS: [&str; 6] = ["Travel", "Stay", "Food", "Fun", "Shopping", "Other"];
const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/// The most an amount may be, in hundredths.
pub const AMOUNT_MAX: i64 = 99_999_999_999;

// ---- Days ----

/// The weekday of a day since 1970-01-01 (0 = Sunday).
pub fn weekday(day: i32) -> usize {
    (day as i64 + 4).rem_euclid(7) as usize
}

/// (year, month, day of the month) of a day (Howard Hinnant's civil_from_days).
pub fn civil(day: i32) -> (i32, u32, u32) {
    let z = day as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400 + if m <= 2 { 1 } else { 0 }) as i32, m, d)
}

/// The day of a date (days_from_civil).
pub fn day_of(y: i32, m: u32, d: u32) -> i32 {
    let y = y as i64 - if m <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468) as i32
}

/// "2027-03-12"
pub fn iso(day: i32) -> String {
    let (y, m, d) = civil(day);
    format!("{:04}-{:02}-{:02}", y, m, d)
}

/// A whole date, "2027-03-12"; nothing for a day that doesn't exist.
pub fn parse_day(s: &str) -> Option<i32> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || !b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit()) {
        return None;
    }
    let (y, m, d) = (s[..4].parse().ok()?, s[5..7].parse().ok()?, s[8..].parse().ok()?);
    if !(1..=12).contains(&m) || d == 0 {
        return None;
    }
    let day = day_of(y, m, d);
    (civil(day) == (y, m, d)).then_some(day)
}

/// "9:40" or "09:40" in minutes after midnight.
pub fn parse_time(s: &str) -> Option<i32> {
    let (h, m) = s.split_once(':')?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 || !h.bytes().chain(m.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (h, m): (i32, i32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

pub fn clock(min: i32) -> String {
    format!("{:02}:{:02}", min / 60 % 24, min % 60)
}

/// "12 Mar"
pub fn day_month(day: i32) -> String {
    let (_, m, d) = civil(day);
    format!("{} {}", d, MONTHS[m as usize - 1])
}

/// "Fri 12 Mar"
pub fn short_day(day: i32) -> String {
    format!("{} {}", WEEKDAYS[weekday(day)], day_month(day))
}

/// "12-18 Mar 2027", "28 Feb-3 Mar 2027", "30 Dec 2026-2 Jan 2027", "12 Mar 2027"
pub fn range_words(from: i32, to: i32) -> String {
    let (y, m, d) = civil(from);
    let (y2, m2, d2) = civil(to.max(from));
    let (mn, mn2) = (MONTHS[m as usize - 1], MONTHS[m2 as usize - 1]);
    if (y, m, d) == (y2, m2, d2) {
        format!("{} {} {}", d, mn, y)
    } else if (y, m) == (y2, m2) {
        format!("{}-{} {} {}", d, d2, mn, y)
    } else if y == y2 {
        format!("{} {}-{} {} {}", d, mn, d2, mn2, y)
    } else {
        format!("{} {} {}-{} {} {}", d, mn, y, d2, mn2, y2)
    }
}

// ---- Amounts ----

/// "12.50", "12,5", "1200" or "-3.20" in hundredths.
pub fn parse_amount(s: &str) -> Option<i64> {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let (w, f) = s.split_once(['.', ',']).unwrap_or((s, ""));
    if (w.is_empty() && f.is_empty()) || w.len() > 9 || f.len() > 2 || !w.bytes().chain(f.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let whole: i64 = if w.is_empty() { 0 } else { w.parse().ok()? };
    let frac: i64 = match f.len() {
        0 => 0,
        1 => f.parse::<i64>().ok()? * 10,
        _ => f.parse().ok()?,
    };
    let v = whole * 100 + frac;
    Some(if neg { -v } else { v })
}

/// "12.50", or "12" without hundredths when `whole`.
pub fn amount(v: i64, whole: bool) -> String {
    let (sign, a) = (if v < 0 { "-" } else { "" }, v.abs());
    if whole && a % 100 == 0 {
        format!("{}{}", sign, a / 100)
    } else {
        format!("{}{}.{:02}", sign, a / 100, a % 100)
    }
}

// ---- The trip ----

/// A booking or anything else planned.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub day: i32,
    /// Minutes after midnight.
    pub start: Option<i32>,
    pub end: Option<i32>,
    /// A stay's last day.
    pub until: Option<i32>,
    pub kind: String,
    pub title: String,
    pub place: String,
    pub code: String,
    pub note: String,
    /// The ID of its event in Date Book ("": none).
    pub event: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pack {
    pub text: String,
    pub done: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spend {
    pub day: i32,
    /// In hundredths.
    pub amount: i64,
    pub kind: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trip {
    pub name: String,
    pub from: i32,
    pub to: i32,
    pub currency: String,
    pub plan: Vec<Entry>,
    pub packing: Vec<Pack>,
    pub spending: Vec<Spend>,
    pub notes: String,
}

/// When a trip is, seen from a day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    /// Days until it starts.
    In(i32),
    /// The day of the trip, and how many it has.
    Day(i32, i32),
    Past,
}

/// Text on one line.
pub fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "Flight: TP 1363" in its two halves; "Other" when there is no kind.
fn kind_of(s: &str) -> (String, String) {
    match s.split_once(':') {
        Some((k, t)) if !k.is_empty() && k.len() <= 20 && k.chars().all(|c| c.is_alphabetic()) => (k.to_string(), t.trim().to_string()),
        _ => ("Other".to_string(), s.trim().to_string()),
    }
}

/// The first word and the rest.
fn word(s: &str) -> (&str, &str) {
    let s = s.trim_start();
    match s.find(' ') {
        Some(i) => (&s[..i], s[i..].trim_start()),
        None => (s, ""),
    }
}

fn parse_entry(s: &str) -> Option<Entry> {
    let (w, rest) = word(s);
    let mut e = Entry { day: parse_day(w)?, ..Default::default() };
    let mut rest = rest;
    let (w, r) = word(rest);
    if let Some((a, b)) = w.split_once('-') {
        if let (Some(a), Some(b)) = (parse_time(a), parse_time(b)) {
            (e.start, e.end, rest) = (Some(a), Some(b), r);
        }
    } else if let Some(t) = parse_time(w) {
        (e.start, rest) = (Some(t), r);
    }
    let (w, r) = word(rest);
    if w == "to" && e.end.is_none() {
        let (d, r) = word(r);
        if let Some(d) = parse_day(d) {
            (e.until, rest) = (Some(d), r);
            let (t, r) = word(rest);
            if let Some(t) = parse_time(t) {
                (e.end, rest) = (Some(t), r);
            }
        }
    }
    (e.kind, e.title) = kind_of(rest);
    Some(e)
}

fn parse_spend(s: &str) -> Option<Spend> {
    let (d, r) = word(s);
    let (a, r) = word(r);
    let (kind, text) = kind_of(r);
    Some(Spend { day: parse_day(d)?, amount: parse_amount(a)?, kind, text })
}

#[derive(PartialEq)]
enum Part {
    Head,
    Plan,
    Packing,
    Spending,
    Notes,
    Unknown,
}

impl Trip {
    /// A trip's file. `today` is its day when it has no dates.
    pub fn parse(text: &str, today: i32) -> Trip {
        let mut t = Trip { from: today, to: today, ..Default::default() };
        let mut part = Part::Head;
        let mut lost: Vec<String> = Vec::new();
        let mut notes: Vec<&str> = Vec::new();
        let mut in_entry = false; // the last line was an entry of the plan, or one of its details
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim_end();
            if part == Part::Notes {
                notes.push(line);
                continue;
            }
            if let Some(h) = line.strip_prefix("## ") {
                in_entry = false;
                part = match h.trim().to_ascii_lowercase().as_str() {
                    "plan" => Part::Plan,
                    "packing" => Part::Packing,
                    "spending" => Part::Spending,
                    "notes" => Part::Notes,
                    _ => {
                        lost.push(line.to_string());
                        Part::Unknown
                    }
                };
                continue;
            }
            if line.is_empty() {
                continue;
            }
            let item = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "));
            let known = match part {
                Part::Head => {
                    if let Some(n) = line.strip_prefix("# ").filter(|_| t.name.is_empty()) {
                        t.name = one_line(n);
                        true
                    } else if let Some(d) = line.strip_prefix("Dates:") {
                        let mut w = d.split_whitespace().filter(|w| *w != "to");
                        match (w.next().and_then(parse_day), w.next()) {
                            (Some(a), None) => {
                                (t.from, t.to) = (a, a);
                                true
                            }
                            (Some(a), Some(b)) => match parse_day(b) {
                                Some(b) => {
                                    (t.from, t.to) = (a.min(b), a.max(b));
                                    true
                                }
                                None => false,
                            },
                            _ => false,
                        }
                    } else if let Some(c) = line.strip_prefix("Currency:") {
                        t.currency = one_line(c);
                        true
                    } else {
                        false
                    }
                }
                Part::Plan => match item.map(parse_entry) {
                    Some(Some(e)) => {
                        t.plan.push(e);
                        in_entry = true;
                        true
                    }
                    Some(None) => {
                        in_entry = false;
                        false
                    }
                    None => match (t.plan.last_mut().filter(|_| in_entry && line.starts_with(' ')), line.trim().split_once(':')) {
                        (Some(e), Some((k, v))) => {
                            let v = v.trim().to_string();
                            let slot = match k {
                                "Place" => Some(&mut e.place),
                                "Code" => Some(&mut e.code),
                                "Note" => Some(&mut e.note),
                                "Event" => Some(&mut e.event),
                                _ => None,
                            };
                            match slot {
                                Some(s) if s.is_empty() => {
                                    *s = v;
                                    true
                                }
                                _ => false,
                            }
                        }
                        _ => false,
                    },
                },
                Part::Packing => match item {
                    Some(i) => {
                        let (done, text) = match i.get(..3) {
                            Some("[x]") | Some("[X]") => (true, &i[3..]),
                            Some("[ ]") => (false, &i[3..]),
                            _ => (false, i),
                        };
                        t.packing.push(Pack { text: one_line(text), done });
                        true
                    }
                    None => false,
                },
                Part::Spending => match item.and_then(parse_spend) {
                    Some(s) => {
                        t.spending.push(s);
                        true
                    }
                    None => false,
                },
                Part::Notes | Part::Unknown => false,
            };
            if !known {
                lost.push(line.to_string());
            }
        }
        t.notes = notes.join("\n").trim_matches('\n').to_string();
        if !lost.is_empty() {
            if !t.notes.is_empty() {
                t.notes += "\n\n";
            }
            t.notes += &lost.join("\n");
        }
        if t.name.is_empty() {
            t.name = "Trip".to_string();
        }
        t.sort();
        t
    }

    pub fn text(&self) -> String {
        let mut s = format!("# {}\nDates: {} to {}\n", one_line(&self.name), iso(self.from), iso(self.to));
        if !self.currency.is_empty() {
            s += &format!("Currency: {}\n", one_line(&self.currency));
        }
        if !self.plan.is_empty() {
            s += "\n## Plan\n";
        }
        for e in &self.plan {
            s += &format!("- {}", iso(e.day));
            if let Some(t) = e.start {
                s += &format!(" {}", clock(t));
            }
            match (e.until, e.start, e.end) {
                (Some(d), _, Some(t)) => s += &format!(" to {} {}", iso(d), clock(t)),
                (Some(d), _, None) => s += &format!(" to {}", iso(d)),
                (None, Some(_), Some(t)) => s += &format!("-{}", clock(t)),
                _ => {}
            }
            s += &format!(" {}: {}\n", e.kind, one_line(&e.title));
            for (k, v) in [("Place", &e.place), ("Code", &e.code), ("Note", &e.note), ("Event", &e.event)] {
                if !v.trim().is_empty() {
                    s += &format!("  {}: {}\n", k, one_line(v));
                }
            }
        }
        if !self.packing.is_empty() {
            s += "\n## Packing\n";
        }
        for p in &self.packing {
            s += &format!("- [{}] {}\n", if p.done { 'x' } else { ' ' }, one_line(&p.text));
        }
        if !self.spending.is_empty() {
            s += "\n## Spending\n";
        }
        for p in &self.spending {
            s += &format!("- {} {} {}: {}\n", iso(p.day), amount(p.amount, false), p.kind, one_line(&p.text));
        }
        if !self.notes.trim().is_empty() {
            s += &format!("\n## Notes\n{}\n", self.notes.trim_matches('\n'));
        }
        s
    }

    /// The plan by day and time (things without a time first), the spending by day. Equal
    /// ones keep their order.
    pub fn sort(&mut self) {
        self.plan.sort_by_key(|e| (e.day, e.start.unwrap_or(-1)));
        self.spending.sort_by_key(|s| s.day);
    }

    pub fn when(&self, today: i32) -> When {
        if today < self.from {
            When::In(self.from - today)
        } else if today <= self.to {
            When::Day(today - self.from + 1, self.to - self.from + 1)
        } else {
            When::Past
        }
    }

    /// "In 12 days", "Day 3 of 7", "" when it is over.
    pub fn when_words(&self, today: i32) -> String {
        match self.when(today) {
            When::In(1) => "Tomorrow".to_string(),
            When::In(n) => format!("In {} days", n),
            When::Day(_, 1) => "Today".to_string(),
            When::Day(d, n) => format!("Day {} of {}", d, n),
            When::Past => String::new(),
        }
    }

    pub fn unpacked(&self) -> usize {
        self.packing.iter().filter(|p| !p.done).count()
    }

    /// Adds what a packing list has and this one doesn't; how many were added.
    pub fn add_packing(&mut self, list: &str) -> usize {
        let before = self.packing.len();
        for l in list.lines().map(one_line).filter(|l| !l.is_empty()) {
            let key = webtext::doc::search_key(&l);
            if !self.packing.iter().any(|p| webtext::doc::search_key(&p.text) == key) {
                self.packing.push(Pack { text: l, done: false });
            }
        }
        self.packing.len() - before
    }

    /// Whether every amount is whole, so hundredths needn't be shown.
    pub fn whole(&self) -> bool {
        self.spending.iter().all(|s| s.amount % 100 == 0)
    }

    pub fn total(&self) -> i64 {
        self.spending.iter().map(|s| s.amount).sum()
    }

    /// The spending of each kind, the biggest first.
    pub fn by_kind(&self) -> Vec<(String, i64)> {
        let mut v: Vec<(String, i64)> = Vec::new();
        for s in &self.spending {
            match v.iter_mut().find(|k| k.0 == s.kind) {
                Some(k) => k.1 += s.amount,
                None => v.push((s.kind.clone(), s.amount)),
            }
        }
        v.sort_by_key(|k| -k.1);
        v
    }

    /// The spending as a table for a spreadsheet (RFC 4180).
    pub fn csv(&self) -> String {
        let q = |s: &str| {
            if s.contains([',', '"']) {
                format!("\"{}\"", s.replace('"', "\"\""))
            } else {
                s.to_string()
            }
        };
        let mut o = String::from("Date,Amount,Currency,Category,Description\r\n");
        for s in &self.spending {
            o += &format!("{},{},{},{},{}\r\n", iso(s.day), amount(s.amount, false), q(&self.currency), q(&s.kind), q(&s.text));
        }
        o
    }

    /// The plan's lines by day: an entry's number and whether the line is a stay's end.
    fn days(&self) -> Vec<(i32, Vec<(usize, bool)>)> {
        let mut all: Vec<(i32, i32, usize, bool)> = Vec::new();
        for (i, e) in self.plan.iter().enumerate() {
            all.push((e.day, e.start.unwrap_or(-1), i, false));
            if let Some(u) = e.until.filter(|u| *u > e.day) {
                all.push((u, e.end.unwrap_or(-1), i, true));
            }
        }
        all.sort();
        let mut days: Vec<(i32, Vec<(usize, bool)>)> = Vec::new();
        for (day, _, i, leave) in all {
            match days.last_mut() {
                Some(d) if d.0 == day => d.1.push((i, leave)),
                _ => days.push((day, alloc::vec![(i, leave)])),
            }
        }
        days
    }

    fn day_head(&self, day: i32, today: i32) -> String {
        let mut h = short_day(day);
        if day >= self.from && day <= self.to {
            h += &format!(", day {}", day - self.from + 1);
        }
        match day - today {
            0 => format!("Today: {}", h),
            1 => format!("Tomorrow: {}", h),
            _ => h,
        }
    }

    /// The plan as text-view Markdown, entries as links `e:N`. While the trip is on, today
    /// comes first and the days gone are at the end.
    pub fn render(&self, today: i32) -> String {
        let mut now = String::new();
        let mut gone = String::new();
        let on = matches!(self.when(today), When::Day(..));
        for (day, lines) in self.days() {
            let out = if on && day < today { &mut gone } else { &mut now };
            *out += &format!("## {}\n\n", self.day_head(day, today));
            for (i, leave) in lines {
                let e = &self.plan[i];
                let mut l = String::from("- ");
                if leave {
                    if let Some(t) = e.end {
                        l += &format!("**{}** ", clock(t));
                    }
                    *out += &format!("{}Leave [{}](e:{})\n", l, escape(&e.title), i);
                    continue;
                }
                match (e.start, e.end.filter(|_| e.until.is_none())) {
                    (Some(a), Some(b)) => l += &format!("**{}-{}**{} ", clock(a), clock(b), if b < a { " (+1)" } else { "" }),
                    (Some(a), None) => l += &format!("**{}** ", clock(a)),
                    _ => {}
                }
                if e.kind != "Other" {
                    l += &format!("{}: ", escape(&e.kind));
                }
                l += &format!("[{}](e:{})", escape(&e.title), i);
                if let Some(n) = e.until.map(|u| u - e.day).filter(|n| *n > 0) {
                    l += &format!(", {} night{}", n, if n == 1 { "" } else { "s" });
                }
                for (k, v) in [("", &e.place), ("Code: ", &e.code), ("", &e.note)] {
                    if !v.is_empty() {
                        l += &format!("\\\n  {}{}", k, escape(v));
                    }
                }
                *out += &l;
                out.push('\n');
            }
            out.push('\n');
        }
        if on && now.is_empty() && !gone.is_empty() {
            now += "Nothing more is planned.\n\n";
        }
        if !gone.is_empty() {
            now += "# Earlier\n\n";
            now += &gone;
        }
        now
    }

    /// The plan as plain text, to paste into a memo or a message.
    pub fn plain(&self) -> String {
        let mut s = format!("{}, {}\n", self.name, range_words(self.from, self.to));
        for (day, lines) in self.days() {
            s += &format!("\n{}\n", short_day(day));
            for (i, leave) in lines {
                let e = &self.plan[i];
                let t = match (leave, e.start, e.end) {
                    (true, _, Some(t)) => format!("{} ", clock(t)),
                    (false, Some(a), Some(b)) if e.until.is_none() => format!("{}-{} ", clock(a), clock(b)),
                    (false, Some(a), _) => format!("{} ", clock(a)),
                    _ => String::new(),
                };
                let mut l = match (leave, e.kind.as_str()) {
                    (true, _) => format!("{}Leave {}", t, e.title),
                    (_, "Other") => format!("{}{}", t, e.title),
                    (_, k) => format!("{}{}: {}", t, k, e.title),
                };
                if !leave {
                    for v in [&e.place, &e.code, &e.note] {
                        if !v.is_empty() {
                            l += &format!(", {}", v);
                        }
                    }
                }
                s += &format!("{}\n", l);
            }
        }
        fold_lines(&s)
    }
}

fn fold_lines(s: &str) -> String {
    let mut o = String::new();
    for l in s.lines() {
        o += &fold(l);
        o.push('\n');
    }
    o
}

// ---- Date Book ----

fn ics_text(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\\' | ';' | ',' => {
                o.push('\\');
                o.push(c);
            }
            '\n' => o += "\\n",
            '\r' => {}
            c => o.push(c),
        }
    }
    o
}

fn ics_day(day: i32) -> String {
    iso(day).replace('-', "")
}

fn ics_when(day: i32, min: i32) -> String {
    format!("{}T{:02}{:02}00", ics_day(day), min / 60, min % 60)
}

impl Entry {
    /// The entry as an event for the records API. Its times have no zone, so Date Book
    /// shows them as the local times they are, wherever the device is. A stay's event is
    /// its arrival. `old` is the event it replaces: the alarm set on it and the lines this
    /// app doesn't know are kept.
    pub fn event(&self, trip: &str, old: Option<&str>) -> String {
        let mut v: Vec<String> = Vec::new();
        if !self.event.is_empty() {
            v.push(format!("UID:{}", self.event));
        }
        match self.start {
            Some(a) => {
                v.push(format!("DTSTART:{}", ics_when(self.day, a)));
                let (d, b) = match (self.until, self.end) {
                    (None, Some(b)) if b < a => (self.day + 1, b),
                    (None, Some(b)) => (self.day, b),
                    _ => (self.day, a),
                };
                v.push(format!("DTEND:{}", ics_when(d, b)));
            }
            None => {
                v.push(format!("DTSTART;VALUE=DATE:{}", ics_day(self.day)));
                v.push(format!("DTEND;VALUE=DATE:{}", ics_day(self.day + 1)));
            }
        }
        let title = if self.kind == "Other" { self.title.clone() } else { format!("{}: {}", self.kind, self.title) };
        v.push(format!("SUMMARY:{}", ics_text(&title)));
        if !self.place.is_empty() {
            v.push(format!("LOCATION:{}", ics_text(&self.place)));
        }
        let mut note: Vec<String> = Vec::new();
        if !self.place.is_empty() {
            note.push(self.place.clone()); // Date Book doesn't show LOCATION
        }
        if !self.code.is_empty() {
            note.push(format!("Code: {}", self.code));
        }
        if !self.note.is_empty() {
            note.push(self.note.clone());
        }
        note.push(format!("Trip: {}", trip));
        v.push(format!("DESCRIPTION:{}", ics_text(&note.join("\n"))));
        if let Some(old) = old {
            kept_lines(old, &mut v);
        }
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\n{}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n", v.join("\r\n"))
    }
}

/// The lines of the old event that Trips doesn't write itself: alarms whole, the rest by
/// name. Folded lines stay folded.
fn kept_lines(old: &str, out: &mut Vec<String>) {
    const OURS: [&str; 11] =
        ["BEGIN", "END", "UID", "DTSTART", "DTEND", "DURATION", "SUMMARY", "LOCATION", "DESCRIPTION", "DTSTAMP", "LAST-MODIFIED"];
    let (mut depth, mut keep, mut done) = (0, false, false);
    for l in old.lines() {
        if l.starts_with([' ', '\t']) {
            if keep {
                out.push(l.to_string());
            }
            continue;
        }
        keep = false;
        if depth == 0 {
            depth = (l == "BEGIN:VEVENT" && !done) as i32;
            continue;
        }
        if depth == 1 && l == "END:VEVENT" {
            (depth, done) = (0, true);
            continue;
        }
        let name = l.split([':', ';']).next().unwrap_or("");
        keep = depth > 1 || name == "BEGIN" || !OURS.contains(&name);
        match name {
            "BEGIN" => depth += 1,
            "END" => depth -= 1,
            _ => {}
        }
        if keep {
            out.push(l.to_string());
        }
    }
}

/// A packing list to begin with.
pub const PACKING: &str = "Passport or ID\nTickets\nWallet and cards\nKeys\nAlmanac\nPhone\nCharger and cable\nPlug adapter\nMedicine\nToothbrush\nGlasses\nUmbrella\nClothes\nSomething to read\n";

#[cfg(test)]
mod tests;
