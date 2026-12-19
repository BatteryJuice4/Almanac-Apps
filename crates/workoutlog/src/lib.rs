//! Workouts: a training log, routines and each exercise's progress, in plain text.
//!
//! `workouts.txt` holds the log, a workout a block, the newest last:
//!
//! ```text
//! == 2026-12-18 07:30 Push Day
//! time 52
//! note Felt strong
//! Bench press: 60x8 60x8 62.5x6
//! Push-ups: x20 x18
//! Plank: 1:00 0:45
//! Run: 3.2km/18:40
//! ```
//!
//! A set is weight × reps (`60x8`, the weight in the user's unit), reps alone (`x20`), a time
//! (`45s`, `1:30`) or a distance, with its time when known (`3.2km`, `2mi/21:05`). `time` is
//! how long the workout took, in minutes. `routines.txt` is the same, a routine a block
//! (`== Push Day`) whose sets are the targets. Lines this version doesn't know are kept.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub use days::{civil, day_of};

#[cfg(test)]
mod tests;

/// What a set measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Weight,
    Reps,
    Time,
    Distance,
}

pub const KINDS: [(Kind, &str); 4] =
    [(Kind::Weight, "Weight × reps"), (Kind::Reps, "Reps"), (Kind::Time, "Time"), (Kind::Distance, "Distance")];

/// One set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Set {
    /// Tenths of the user's unit.
    pub weight: Option<i32>,
    pub reps: Option<u32>,
    pub secs: Option<u32>,
    /// Hundredths of a kilometre or mile.
    pub dist: Option<u32>,
    /// The distance in miles (else kilometres).
    pub miles: bool,
}

/// "62.5" from 625; "60" from 600.
pub fn tenths(v: i32) -> String {
    if v % 10 == 0 {
        format!("{}", v / 10)
    } else {
        format!("{}{}.{}", if v < 0 { "-" } else { "" }, (v / 10).abs(), (v % 10).abs())
    }
}

/// "62.5" -> 625: tenths, or None.
pub fn parse_tenths(s: &str) -> Option<i32> {
    let s = s.trim().replace(',', ".");
    let (w, f) = s.split_once('.').unwrap_or((&s, ""));
    if w.is_empty() && f.is_empty() || f.len() > 1 || !w.bytes().all(|b| b.is_ascii_digit()) || !f.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole: i32 = if w.is_empty() { 0 } else { w.parse().ok()? };
    let frac: i32 = if f.is_empty() { 0 } else { f.parse().ok()? };
    whole.checked_mul(10)?.checked_add(frac).filter(|v| *v < 100_000)
}

/// "1:30" or "90s" or "90" -> seconds.
pub fn parse_secs(s: &str) -> Option<u32> {
    let s = s.trim();
    if let Some(n) = s.strip_suffix('s') {
        return n.parse().ok().filter(|v| *v > 0);
    }
    let parts: Vec<&str> = s.split(':').collect();
    let mut t: u32 = 0;
    for (i, p) in parts.iter().enumerate() {
        let v: u32 = p.parse().ok()?;
        if i > 0 && (v >= 60 || p.len() != 2) {
            return None;
        }
        t = t.checked_mul(60)?.checked_add(v)?;
    }
    (parts.len() <= 3 && t > 0).then_some(t)
}

/// "0:45", "1:30", "1:02:03".
pub fn clock(secs: u32) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

impl Set {
    pub fn kind(&self) -> Kind {
        if self.dist.is_some() {
            Kind::Distance
        } else if self.weight.is_some() {
            Kind::Weight
        } else if self.secs.is_some() && self.reps.is_none() {
            Kind::Time
        } else {
            Kind::Reps
        }
    }

    /// One set as written in the files.
    pub fn parse(t: &str) -> Option<Set> {
        let t = t.trim();
        if t.is_empty() {
            return None;
        }
        let lower = t.to_ascii_lowercase();
        // a distance: "3.2km", "2mi/21:05"
        let (d, time) = lower.split_once('/').unwrap_or((&lower, ""));
        for (unit, miles) in [("km", false), ("mi", true)] {
            if let Some(n) = d.strip_suffix(unit) {
                let v = parse_tenths_hundredths(n)?;
                let secs = if time.is_empty() { None } else { Some(parse_secs(time)?) };
                return Some(Set { dist: Some(v), secs, miles, ..Set::default() });
            }
        }
        if let Some((w, r)) = lower.split_once(['x', '×']) {
            let reps: u32 = r.trim().parse().ok().filter(|v| *v > 0 && *v < 10_000)?;
            let weight = if w.trim().is_empty() { None } else { Some(parse_tenths(w)?) };
            return Some(Set { weight, reps: Some(reps), ..Set::default() });
        }
        if lower.contains(':') || lower.ends_with('s') {
            return Some(Set { secs: Some(parse_secs(&lower)?), ..Set::default() });
        }
        let reps: u32 = lower.parse().ok().filter(|v| *v > 0 && *v < 10_000)?;
        Some(Set { reps: Some(reps), ..Set::default() })
    }

    /// As the files keep it: `60x8`, `x20`, `1:30`, `3.2km/18:40`.
    pub fn to_text(&self) -> String {
        match self.kind() {
            Kind::Distance => {
                let d = format!("{}{}", hundredths(self.dist.unwrap_or(0)), if self.miles { "mi" } else { "km" });
                match self.secs {
                    Some(s) => format!("{}/{}", d, clock(s)),
                    None => d,
                }
            }
            Kind::Weight => format!("{}x{}", tenths(self.weight.unwrap_or(0)), self.reps.unwrap_or(0)),
            Kind::Time => clock(self.secs.unwrap_or(0)),
            Kind::Reps => format!("x{}", self.reps.unwrap_or(0)),
        }
    }

    /// For the screen: `60×8`, `×20`, `1:30`, `3.2 km in 18:40`.
    pub fn show(&self) -> String {
        match self.kind() {
            Kind::Distance => {
                let d = format!("{} {}", hundredths(self.dist.unwrap_or(0)), if self.miles { "mi" } else { "km" });
                match self.secs {
                    Some(s) => format!("{} in {}", d, clock(s)),
                    None => d,
                }
            }
            _ => self.to_text().replace('x', "×"),
        }
    }

    /// The figure progress follows: an estimated best single lift (Epley: weight × (1 +
    /// reps/30), in tenths), reps, seconds, or hundredths of distance.
    pub fn score(&self) -> i64 {
        match self.kind() {
            Kind::Weight => {
                let (w, r) = (self.weight.unwrap_or(0) as i64, self.reps.unwrap_or(0) as i64);
                if r <= 1 {
                    w
                } else {
                    w * (30 + r) / 30
                }
            }
            Kind::Reps => self.reps.unwrap_or(0) as i64,
            Kind::Time => self.secs.unwrap_or(0) as i64,
            Kind::Distance => self.dist.unwrap_or(0) as i64,
        }
    }
}

/// "3.25" -> 325.
fn parse_tenths_hundredths(s: &str) -> Option<u32> {
    let s = s.trim().replace(',', ".");
    let (w, f) = s.split_once('.').unwrap_or((&s, ""));
    if (w.is_empty() && f.is_empty()) || f.len() > 2 || !w.bytes().all(|b| b.is_ascii_digit()) || !f.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole: u32 = if w.is_empty() { 0 } else { w.parse().ok()? };
    let mut frac: u32 = if f.is_empty() { 0 } else { f.parse().ok()? };
    if f.len() == 1 {
        frac *= 10;
    }
    whole.checked_mul(100)?.checked_add(frac).filter(|v| *v > 0 && *v < 10_000_000)
}

/// "3.2" from 320, "5" from 500, "3.25" from 325.
pub fn hundredths(v: u32) -> String {
    match v % 100 {
        0 => format!("{}", v / 100),
        f if f % 10 == 0 => format!("{}.{}", v / 100, f / 10),
        f => format!("{}.{:02}", v / 100, f),
    }
}

/// An exercise in a workout or a routine, and its sets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub exercise: String,
    pub sets: Vec<Set>,
}

impl Entry {
    fn parse(line: &str) -> Option<Entry> {
        let (name, sets) = line.split_once(':')?;
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        // a set that can't be read drops the line (kept as it is)
        let sets: Option<Vec<Set>> = sets.split_whitespace().map(Set::parse).collect();
        Some(Entry { exercise: name.to_string(), sets: sets? })
    }

    fn to_line(&self) -> String {
        let sets: Vec<String> = self.sets.iter().map(|s| s.to_text()).collect();
        let name = self.exercise.replace([':', '\n'], " ");
        if sets.is_empty() {
            format!("{}:", name)
        } else {
            format!("{}: {}", name, sets.join(" "))
        }
    }

    /// The kind of its sets (the last's), Weight when it has none.
    pub fn kind(&self) -> Option<Kind> {
        self.sets.last().map(|s| s.kind())
    }

    /// `60×8, 60×8, 62.5×6`.
    pub fn show(&self) -> String {
        let s: Vec<String> = self.sets.iter().map(|s| s.show()).collect();
        s.join(", ")
    }

    pub fn best(&self) -> Option<Set> {
        self.sets.iter().copied().max_by_key(|s| s.score())
    }
}

/// One workout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Workout {
    pub day: i32,
    /// Its start, minutes after midnight.
    pub minute: u16,
    pub name: String,
    /// How long it took.
    pub minutes: Option<u32>,
    pub note: String,
    pub entries: Vec<Entry>,
    pub other: Vec<String>,
}

impl Workout {
    pub fn sets(&self) -> usize {
        self.entries.iter().map(|e| e.sets.len()).sum()
    }

    pub fn entry(&self, exercise: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.exercise.eq_ignore_ascii_case(exercise))
    }

    /// Weight lifted in all: weight × reps summed, tenths.
    pub fn volume(&self) -> i64 {
        self.entries
            .iter()
            .flat_map(|e| e.sets.iter())
            .map(|s| s.weight.unwrap_or(0) as i64 * s.reps.unwrap_or(0) as i64)
            .sum()
    }
}

/// A routine: the exercises and target sets of a kind of workout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Routine {
    pub name: String,
    pub entries: Vec<Entry>,
}

impl Routine {
    /// The routine as the editor shows it: an exercise a line.
    pub fn body(&self) -> String {
        let l: Vec<String> = self.entries.iter().map(|e| e.to_line()).collect();
        l.join("\n")
    }

    /// From the editor's text: the lines that can't be read, by number (from 1).
    pub fn set_body(&mut self, text: &str) -> Vec<usize> {
        let mut bad = Vec::new();
        let mut entries = Vec::new();
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let line = if line.contains(':') { String::from(line) } else { format!("{}:", line) };
            match Entry::parse(&line) {
                Some(e) => entries.push(e),
                None => bad.push(i + 1),
            }
        }
        if bad.is_empty() {
            self.entries = entries;
        }
        bad
    }
}

/// Blocks of a file: (the header after `== `, its lines).
fn blocks(text: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(h) = line.strip_prefix("== ") {
            out.push((h.trim().to_string(), Vec::new()));
        } else if let Some(b) = out.last_mut() {
            if !line.trim().is_empty() {
                b.1.push(line.to_string());
            }
        }
    }
    out
}

/// The log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Log {
    /// Oldest first.
    pub workouts: Vec<Workout>,
}

impl Log {
    pub fn parse(text: &str) -> Log {
        let mut log = Log::default();
        for (head, lines) in blocks(text) {
            let mut it = head.splitn(3, ' ');
            let (Some(d), Some(t)) = (it.next(), it.next()) else { continue };
            let (Some(day), Some(min)) = (days::parse_day(d), days::parse_time(t)) else { continue };
            let mut w = Workout { day, minute: min as u16, name: it.next().unwrap_or("").trim().to_string(), ..Workout::default() };
            for l in lines {
                if let Some(m) = l.strip_prefix("time ") {
                    w.minutes = m.trim().parse().ok();
                } else if let Some(n) = l.strip_prefix("note ") {
                    w.note = n.trim().to_string();
                } else if let Some(e) = Entry::parse(&l) {
                    w.entries.push(e);
                } else {
                    w.other.push(l);
                }
            }
            log.workouts.push(w);
        }
        log.sort();
        log
    }

    pub fn sort(&mut self) {
        self.workouts.sort_by(|a, b| (a.day, a.minute).cmp(&(b.day, b.minute)));
    }

    pub fn to_text(&self) -> String {
        let mut s = String::from("# Workouts (Almanac)\n");
        for w in &self.workouts {
            s.push_str(&format!("\n== {} {} {}\n", days::iso(w.day), days::clock(w.minute as i32), w.name.replace('\n', " ")));
            if let Some(m) = w.minutes {
                s.push_str(&format!("time {}\n", m));
            }
            if !w.note.is_empty() {
                s.push_str(&format!("note {}\n", w.note.replace('\n', " ")));
            }
            for e in &w.entries {
                s.push_str(&e.to_line());
                s.push('\n');
            }
            for l in &w.other {
                s.push_str(l);
                s.push('\n');
            }
        }
        s
    }

    /// The last time an exercise was done before workout `before` (its place), with sets.
    pub fn last_for(&self, exercise: &str, before: usize) -> Option<&Entry> {
        self.workouts[..before.min(self.workouts.len())].iter().rev().find_map(|w| w.entry(exercise).filter(|e| !e.sets.is_empty()))
    }

    /// Every exercise done, the most recent first.
    pub fn exercises(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for w in self.workouts.iter().rev() {
            for e in &w.entries {
                if !out.iter().any(|o| o.eq_ignore_ascii_case(&e.exercise)) {
                    out.push(e.exercise.clone());
                }
            }
        }
        out
    }

    /// An exercise's best set in each workout that has it: (day, the set), oldest first.
    pub fn progress(&self, exercise: &str) -> Vec<(i32, Set)> {
        self.workouts.iter().filter_map(|w| w.entry(exercise).and_then(|e| e.best()).map(|s| (w.day, s))).collect()
    }

    /// Workouts in the seven days to `today`.
    pub fn this_week(&self, today: i32) -> usize {
        self.workouts.iter().filter(|w| w.day > today - 7 && w.day <= today).count()
    }

    /// How many weeks in a row (seven days back from today, then the seven before...) had at
    /// least one workout.
    pub fn week_streak(&self, today: i32) -> usize {
        let mut n = 0;
        loop {
            let (from, to) = (today - 7 * (n as i32 + 1) + 1, today - 7 * n as i32);
            if !self.workouts.iter().any(|w| w.day >= from && w.day <= to) {
                return n;
            }
            n += 1;
        }
    }
}

/// The routines file.
pub fn parse_routines(text: &str) -> Vec<Routine> {
    blocks(text)
        .into_iter()
        .filter(|(h, _)| !h.is_empty())
        .map(|(name, lines)| Routine { name, entries: lines.iter().filter_map(|l| Entry::parse(l)).collect() })
        .collect()
}

pub fn routines_text(list: &[Routine]) -> String {
    let mut s = String::from("# Workout routines (Almanac): each exercise's target sets\n");
    for r in list {
        s.push_str(&format!("\n== {}\n", r.name.replace('\n', " ")));
        for e in &r.entries {
            s.push_str(&e.to_line());
            s.push('\n');
        }
    }
    s
}

/// The set to offer next: the routine's target at this place, else last time's, else the
/// set just done.
pub fn next_set(done: &[Set], target: Option<&Entry>, last: Option<&Entry>) -> Option<Set> {
    let i = done.len();
    target
        .and_then(|t| t.sets.get(i).copied())
        .or_else(|| last.and_then(|l| l.sets.get(i).copied()))
        .or_else(|| done.last().copied())
        .or_else(|| last.and_then(|l| l.sets.last().copied()))
}
