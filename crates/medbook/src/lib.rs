//! Medicines and the doses taken, for the Almanac's Medicines app: no device calls, so it is
//! tested on the PC (`cargo test` here).
//!
//! Days are whole days since 1970-01-01 in local time, times of day minutes after midnight,
//! weekdays from 0 = Sunday (the `days` crate's). A medicine has up to four times a day on some
//! weekdays, or none: taken as needed. The app's files, plain text a person can read:
//!
//! - `medicines.txt`: a medicine a line, tab-separated: its number, name, dose ("500 mg"),
//!   times ("08:00 20:00", "-" when as needed), weekdays (a 7-bit mask, bit 0 Sunday), the day
//!   it was started ("2026-12-01"), how many are left ("-" when not counted), how many a dose
//!   takes, notes, and "stopped" or "-".
//! - `taken.csv`: what was taken or skipped, a line each, oldest first:
//!   `date,scheduled,number,name,status,time` ("2026-12-18,08:00,1,Metformin,taken,08:12";
//!   scheduled is empty for a dose taken as needed). The name is written for the person reading
//!   the file (a doctor, say); the number is what counts.
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
pub use days::{civil, day_of, iso, parse_day, weekday};

pub const EVERY_DAY: u8 = 0x7F;
/// Times a day at most.
pub const TIMES: usize = 4;
/// A reminder's text at most (the system's), in bytes.
pub const REMINDER_TEXT: usize = 39;

#[derive(Clone, Debug, PartialEq)]
pub struct Medicine {
    pub id: u32,
    pub name: String,
    pub dose: String,
    /// Minutes after midnight, in order; empty: as needed.
    pub times: Vec<u16>,
    /// The weekdays it is due (bit 0 Sunday).
    pub days: u8,
    /// The day it was started: no doses are due before it.
    pub since: i32,
    /// How many are left, when counted.
    pub left: Option<i32>,
    /// How many a dose takes (at least 1).
    pub per_dose: i32,
    pub notes: String,
    pub stopped: bool,
}

impl Medicine {
    pub fn as_needed(&self) -> bool {
        self.times.is_empty()
    }

    pub fn due(&self, day: i32) -> bool {
        !self.stopped && !self.as_needed() && day >= self.since && self.days & (1 << weekday(day)) != 0
    }

    /// Doses a week, on average a day (0 when as needed).
    pub fn doses_a_day(&self) -> f64 {
        self.times.len() as f64 * self.days.count_ones() as f64 / 7.0
    }

    /// How many days what is left lasts, when counted and scheduled.
    pub fn days_left(&self) -> Option<i32> {
        let left = self.left?;
        let per_day = self.doses_a_day() * self.per_dose.max(1) as f64;
        (per_day > 0.0).then(|| (left as f64 / per_day) as i32)
    }

    /// "Every day", "Weekdays", "Mon, Wed, Fri", "As needed".
    pub fn days_text(&self) -> String {
        if self.as_needed() {
            return "As needed".to_string();
        }
        match self.days {
            EVERY_DAY => "Every day".to_string(),
            0x3E => "Weekdays".to_string(),
            0x41 => "Weekends".to_string(),
            m => {
                const SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
                let v: Vec<&str> = (0..7).filter(|i| m & (1 << i) != 0).map(|i| SHORT[i]).collect();
                v.join(", ")
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Taken,
    Skipped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub day: i32,
    /// The dose's time, or `None` for one taken as needed.
    pub scheduled: Option<u16>,
    pub med: u32,
    pub status: Status,
    /// When it was marked (minutes after midnight that day).
    pub at: u16,
}

/// A dose due: its day, time and medicine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dose {
    pub day: i32,
    pub minute: u16,
    pub med: u32,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Book {
    pub meds: Vec<Medicine>,
    pub log: Vec<Entry>,
}

/// "08:00" (the files' way; the screen uses the system's style).
pub fn hhmm(m: u16) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}

pub fn parse_hhmm(s: &str) -> Option<u16> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m) = (h.parse::<u16>().ok()?, m.parse::<u16>().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ").trim().to_string()
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// A CSV line's fields (quotes as written by `csv_field`).
fn csv_fields(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            ('"', _) => quoted = !quoted,
            (',', false) => out.push(core::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

impl Book {
    pub fn parse(meds: &str, taken: &str) -> Book {
        let mut b = Book::default();
        for line in meds.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 10 {
                continue;
            }
            let Ok(id) = f[0].parse::<u32>() else { continue };
            let mut times: Vec<u16> = f[3].split_whitespace().filter_map(parse_hhmm).collect();
            times.sort_unstable();
            times.dedup();
            times.truncate(TIMES);
            b.meds.push(Medicine {
                id,
                name: f[1].to_string(),
                dose: f[2].to_string(),
                times,
                days: f[4].parse::<u8>().unwrap_or(EVERY_DAY) & EVERY_DAY,
                since: parse_day(f[5]).unwrap_or(0),
                left: f[6].parse().ok(),
                per_dose: f[7].parse::<i32>().unwrap_or(1).max(1),
                notes: f[8].to_string(),
                stopped: f[9] == "stopped",
            });
        }
        for line in taken.lines().skip_while(|l| l.starts_with("date,")) {
            let f = csv_fields(line);
            if f.len() < 6 {
                continue;
            }
            let (Some(day), Ok(med)) = (parse_day(&f[0]), f[2].parse::<u32>()) else { continue };
            let status = match f[4].as_str() {
                "taken" => Status::Taken,
                "skipped" => Status::Skipped,
                _ => continue,
            };
            b.log.push(Entry { day, scheduled: parse_hhmm(&f[1]), med, status, at: parse_hhmm(&f[5]).unwrap_or(0) });
        }
        b
    }

    pub fn meds_text(&self) -> String {
        let mut out = String::new();
        for m in &self.meds {
            let times: Vec<String> = m.times.iter().map(|t| hhmm(*t)).collect();
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                m.id,
                clean(&m.name),
                clean(&m.dose),
                if times.is_empty() { "-".to_string() } else { times.join(" ") },
                m.days,
                iso(m.since),
                m.left.map_or("-".to_string(), |n| n.to_string()),
                m.per_dose,
                clean(&m.notes),
                if m.stopped { "stopped" } else { "-" }
            ));
        }
        out
    }

    pub fn taken_text(&self) -> String {
        let mut out = String::from("date,scheduled,number,name,status,time\n");
        for e in &self.log {
            let name = self.find(e.med).map_or("", |m| m.name.as_str());
            out.push_str(&format!(
                "{},{},{},{},{},{}\n",
                iso(e.day),
                e.scheduled.map_or(String::new(), hhmm),
                e.med,
                csv_field(name),
                if e.status == Status::Taken { "taken" } else { "skipped" },
                hhmm(e.at)
            ));
        }
        out
    }

    pub fn find(&self, id: u32) -> Option<&Medicine> {
        self.meds.iter().find(|m| m.id == id)
    }

    pub fn find_mut(&mut self, id: u32) -> Option<&mut Medicine> {
        self.meds.iter_mut().find(|m| m.id == id)
    }

    /// Adds a medicine (its number the next free one) and returns its number.
    pub fn add(&mut self, mut m: Medicine) -> u32 {
        m.id = self.meds.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        let id = m.id;
        self.meds.push(m);
        id
    }

    /// Deletes a medicine and what was taken of it.
    pub fn remove(&mut self, id: u32) {
        self.meds.retain(|m| m.id != id);
        self.log.retain(|e| e.med != id);
    }

    /// The doses due on a day, by time and then name.
    pub fn doses_on(&self, day: i32) -> Vec<Dose> {
        let mut v: Vec<(Dose, &str)> = self
            .meds
            .iter()
            .filter(|m| m.due(day))
            .flat_map(|m| m.times.iter().map(move |&t| (Dose { day, minute: t, med: m.id }, m.name.as_str())))
            .collect();
        v.sort_by(|a, b| a.0.minute.cmp(&b.0.minute).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
        v.into_iter().map(|d| d.0).collect()
    }

    /// What was marked for a dose.
    pub fn status(&self, d: &Dose) -> Option<&Entry> {
        self.log.iter().find(|e| e.day == d.day && e.scheduled == Some(d.minute) && e.med == d.med)
    }

    fn count(&mut self, med: u32, by: i32) {
        if let Some(m) = self.find_mut(med) {
            let per = m.per_dose.max(1);
            if let Some(n) = m.left.as_mut() {
                *n = (*n + by * per).max(0);
            }
        }
    }

    /// Marks a dose taken, skipped or neither (`None`), at `at`; what is left follows.
    pub fn mark(&mut self, d: &Dose, status: Option<Status>, at: u16) {
        let was = self.status(d).map(|e| e.status);
        if was == status {
            return;
        }
        self.log.retain(|e| !(e.day == d.day && e.scheduled == Some(d.minute) && e.med == d.med));
        if was == Some(Status::Taken) {
            self.count(d.med, 1);
        }
        if let Some(s) = status {
            self.log.push(Entry { day: d.day, scheduled: Some(d.minute), med: d.med, status: s, at });
            self.log.sort_by_key(|e| (e.day, e.scheduled.unwrap_or(e.at)));
            if s == Status::Taken {
                self.count(d.med, -1);
            }
        }
    }

    /// Notes a dose taken now, as needed or extra.
    pub fn take_now(&mut self, med: u32, day: i32, at: u16) {
        self.log.push(Entry { day, scheduled: None, med, status: Status::Taken, at });
        self.log.sort_by_key(|e| (e.day, e.scheduled.unwrap_or(e.at)));
        self.count(med, -1);
    }

    /// Takes back a dose taken as needed (the `i`th entry of the log).
    pub fn untake(&mut self, i: usize) {
        if i < self.log.len() && self.log[i].scheduled.is_none() {
            let med = self.log.remove(i).med;
            self.count(med, 1);
        }
    }

    /// The doses taken as needed on a day: (index in the log, entry).
    pub fn extra_on(&self, day: i32) -> Vec<(usize, &Entry)> {
        self.log.iter().enumerate().filter(|(_, e)| e.day == day && e.scheduled.is_none()).collect()
    }

    /// The next `n` times after (day, minute) with doses not yet marked, each with its
    /// medicines: what the reminders ring for. Looks a week ahead.
    pub fn next_times(&self, day: i32, minute: u16, n: usize) -> Vec<(i32, u16, Vec<u32>)> {
        let mut out: Vec<(i32, u16, Vec<u32>)> = Vec::new();
        for d in day..day + 8 {
            for dose in self.doses_on(d) {
                if (d == day && dose.minute <= minute) || self.status(&dose).is_some() {
                    continue;
                }
                match out.last_mut() {
                    Some(last) if last.0 == d && last.1 == dose.minute => last.2.push(dose.med),
                    _ => {
                        if out.len() == n {
                            return out;
                        }
                        out.push((d, dose.minute, alloc::vec![dose.med]));
                    }
                }
            }
        }
        out
    }

    /// A reminder's text: the medicines' names, cut to fit.
    pub fn reminder_text(&self, meds: &[u32]) -> String {
        let names: Vec<String> = meds.iter().filter_map(|id| self.find(*id)).map(|m| m.name.clone()).collect();
        let mut t = names.join(", ");
        if t.len() > REMINDER_TEXT {
            let mut cut = REMINDER_TEXT - 3;
            while !t.is_char_boundary(cut) {
                cut -= 1;
            }
            t.truncate(cut);
            t.push_str("...");
        }
        t
    }

    /// Doses due from `from` to `to` (days, both counted) that had come by (to, minute), or
    /// were marked already: (taken, skipped, due).
    pub fn adherence(&self, med: Option<u32>, from: i32, to: i32, minute: u16) -> (u32, u32, u32) {
        let (mut taken, mut skipped, mut due) = (0, 0, 0);
        for d in from..=to {
            for dose in self.doses_on(d) {
                // a dose still to come counts once it is marked (taken early, say)
                if med.is_some_and(|m| m != dose.med) || (d == to && dose.minute > minute && self.status(&dose).is_none()) {
                    continue;
                }
                due += 1;
                match self.status(&dose).map(|e| e.status) {
                    Some(Status::Taken) => taken += 1,
                    Some(Status::Skipped) => skipped += 1,
                    None => {}
                }
            }
        }
        (taken, skipped, due)
    }

    /// Medicines running low: counted ones with a week or less left, fewest days first.
    pub fn running_low(&self) -> Vec<(&Medicine, i32)> {
        let mut v: Vec<(&Medicine, i32)> = self.meds.iter().filter(|m| !m.stopped).filter_map(|m| m.days_left().map(|d| (m, d))).filter(|(_, d)| *d <= 7).collect();
        v.sort_by_key(|x| x.1);
        v
    }
}

#[cfg(test)]
mod tests;
