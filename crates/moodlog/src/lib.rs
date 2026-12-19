//! Mood and sleep, for the Almanac's Mood and Sleep, without device calls, so it is tested on
//! the PC (`cargo test` here; tests/run.sh runs it).
//!
//! A night belongs to the day of getting up. The app's file, `log.csv`, has a line a day, oldest
//! first, so any spreadsheet opens it:
//!
//! `date,mood,bed,up,quality,tags,note`, such as
//! `2026-12-19,4,23:10,06:45,3,Exercise; Friends,"Snow, at last"`
//!
//! Mood and quality are 1 to 5; what was not noted is left empty. Lines that are not understood
//! are kept, at the end. `tags.txt` has the things offered for a day, one a line.
#![no_std]

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[cfg(test)]
mod tests;

const HEAD: &str = "date,mood,bed,up,quality,tags,note";
pub const TAGS: [&str; 8] = ["Exercise", "Outdoors", "Friends", "Work", "Stress", "Late coffee", "Alcohol", "Ill"];
pub const MAX_TAGS: usize = 30;

/// Nights at least this long count as long ones (minutes).
pub const LONG_NIGHT: i32 = 7 * 60;
/// Days needed on each side before two groups are compared.
const ENOUGH: usize = 5;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// 1 (bad) to 5 (very good), 0 for none.
    pub mood: u8,
    /// Minutes after midnight.
    pub bed: Option<i32>,
    pub up: Option<i32>,
    /// How well one slept, 1 to 5, 0 for none.
    pub quality: u8,
    pub tags: Vec<String>,
    pub note: String,
}

impl Entry {
    pub fn is_empty(&self) -> bool {
        *self == Entry::default()
    }

    /// The night's minutes, when both times are known and differ.
    pub fn slept(&self) -> Option<i32> {
        let m = (self.up? - self.bed?).rem_euclid(1440);
        (m > 0).then_some(m)
    }

    pub fn has(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t == tag)
    }

    pub fn toggle(&mut self, tag: &str) {
        if self.has(tag) {
            self.tags.retain(|t| t != tag);
        } else {
            self.tags.push(tag.to_string());
        }
    }
}

/// A tag or note as it can be kept: one line, no separators of ours in a tag.
pub fn clean_tag(t: &str) -> String {
    t.replace([';', '\t', '\n', '\r'], " ").trim().to_string()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    pub days: BTreeMap<i32, Entry>,
    /// Lines not understood.
    odd: Vec<String>,
}

/// Averages over some days; None where nothing was noted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    /// Days with anything noted.
    pub days: usize,
    /// Times ten.
    pub mood10: Option<i32>,
    pub slept: Option<i32>,
    pub quality10: Option<i32>,
    pub bed: Option<i32>,
    pub up: Option<i32>,
}

/// The mood on days with something beside the days without it.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    /// The tag; None for long nights.
    pub tag: Option<String>,
    pub with10: i32,
    pub with_days: usize,
    pub without10: i32,
    pub without_days: usize,
}

fn mean(v: &[i32], times: i32) -> Option<i32> {
    let n = v.len() as i32;
    (n > 0).then(|| (v.iter().sum::<i32>() * times * 2 + n).div_euclid(2 * n))
}

/// The mean of times of day that may lie on both sides of midnight: counted from the hour
/// opposite the middle of them.
fn mean_time(v: &[i32], from: i32) -> Option<i32> {
    let v: Vec<i32> = v.iter().map(|t| (t - from).rem_euclid(1440)).collect();
    mean(&v, 1).map(|m| (m + from).rem_euclid(1440))
}

impl Book {
    pub fn parse(text: &str) -> Book {
        let mut b = Book::default();
        for l in text.lines().filter(|l| !l.trim().is_empty() && *l != HEAD) {
            match line(l) {
                // a day twice: the later line stands
                Some((day, e)) => {
                    b.days.insert(day, e);
                }
                None => b.odd.push(l.to_string()),
            }
        }
        b
    }

    pub fn text(&self) -> String {
        let mut t = format!("{}\n", HEAD);
        let time = |m: Option<i32>| m.map(days::clock).unwrap_or_default();
        let rate = |n: u8| if n > 0 { n.to_string() } else { String::new() };
        for (day, e) in self.days.iter().filter(|d| !d.1.is_empty()) {
            let tags = days::csv_field(&e.tags.join("; "));
            t.push_str(&format!("{},{},{},{},{},{},{}\n", days::iso(*day), rate(e.mood), time(e.bed), time(e.up), rate(e.quality), tags, days::csv_field(&e.note)));
        }
        for l in &self.odd {
            t.push_str(l);
            t.push('\n');
        }
        t
    }

    pub fn get(&self, day: i32) -> Entry {
        self.days.get(&day).cloned().unwrap_or_default()
    }

    /// Keeps a day, or forgets it when nothing is noted.
    pub fn set(&mut self, day: i32, mut e: Entry) {
        e.note = e.note.replace(['\n', '\r', '\t'], " ").trim().to_string();
        if e.is_empty() {
            self.days.remove(&day);
        } else {
            self.days.insert(day, e);
        }
    }

    /// A tag renamed in every day.
    pub fn rename_tag(&mut self, from: &str, to: &str) {
        for e in self.days.values_mut() {
            if e.has(from) {
                let there = e.has(to);
                e.tags.iter_mut().filter(|t| *t == from).for_each(|t| *t = to.to_string());
                if there {
                    let mut seen = false;
                    e.tags.retain(|t| t != to || !core::mem::replace(&mut seen, true));
                }
            }
        }
    }

    pub fn summary(&self, from: i32, to: i32) -> Summary {
        let of = |f: &dyn Fn(&Entry) -> Option<i32>| self.days.range(from..=to).filter_map(|d| f(d.1)).collect::<Vec<i32>>();
        let rated = |n: u8| (n > 0).then_some(n as i32);
        Summary {
            days: self.days.range(from..=to).count(),
            mood10: mean(&of(&|e| rated(e.mood)), 10),
            slept: mean(&of(&|e| e.slept()), 1),
            quality10: mean(&of(&|e| rated(e.quality)), 10),
            bed: mean_time(&of(&|e| e.bed), 12 * 60),
            up: mean_time(&of(&|e| e.up), 0),
        }
    }

    /// What the days with a better or worse mood had, the clearest difference first. Only where
    /// both sides have enough days and differ by at least 0.3.
    pub fn patterns(&self, from: i32, to: i32) -> Vec<Pattern> {
        let rated: Vec<&Entry> = self.days.range(from..=to).map(|d| d.1).filter(|e| e.mood > 0).collect();
        let mut tags: Vec<&String> = rated.iter().flat_map(|e| &e.tags).collect();
        tags.sort();
        tags.dedup();
        let compare = |tag: Option<String>, side: &dyn Fn(&Entry) -> Option<bool>| {
            let of = |w: bool| rated.iter().filter(|e| side(e) == Some(w)).map(|e| e.mood as i32).collect::<Vec<i32>>();
            let (a, b) = (of(true), of(false));
            let p = Pattern { tag, with10: mean(&a, 10)?, with_days: a.len(), without10: mean(&b, 10)?, without_days: b.len() };
            (a.len() >= ENOUGH && b.len() >= ENOUGH && (p.with10 - p.without10).abs() >= 3).then_some(p)
        };
        let mut v: Vec<Pattern> = tags.into_iter().filter_map(|t| compare(Some(t.clone()), &|e| Some(e.has(t)))).collect();
        v.extend(compare(None, &|e| e.slept().map(|m| m >= LONG_NIGHT)));
        v.sort_by_key(|p| -(p.with10 - p.without10).abs());
        v
    }

    /// `n` points over the days `from..=to`: each the mean mood (times ten) and night of its days.
    pub fn points(&self, from: i32, to: i32, n: i32) -> Vec<(Option<i32>, Option<i32>)> {
        let days = to - from + 1;
        (0..n)
            .map(|k| {
                let s = self.summary(from + days * k / n, from + days * (k + 1) / n - 1);
                (s.mood10, s.slept)
            })
            .collect()
    }
}

fn line(l: &str) -> Option<(i32, Entry)> {
    let f = days::csv_fields(l);
    let [date, mood, bed, up, quality, tags, note] = &f[..] else { return None };
    let rate = |s: &str| if s.is_empty() { Some(0) } else { s.parse::<u8>().ok().filter(|n| (1..=5).contains(n)) };
    let time = |s: &str| if s.is_empty() { Some(None) } else { days::parse_time(s).map(Some) };
    let e = Entry {
        mood: rate(mood.trim())?,
        bed: time(bed.trim())?,
        up: time(up.trim())?,
        quality: rate(quality.trim())?,
        tags: tags.split(';').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(),
        note: note.clone(),
    };
    Some((days::parse_day(date.trim())?, e))
}

/// The things offered for a day: `tags.txt`, or ours when there is none.
pub fn parse_tags(text: Option<&str>) -> Vec<String> {
    let Some(t) = text else { return TAGS.iter().map(|t| t.to_string()).collect() };
    let mut v: Vec<String> = Vec::new();
    for t in t.lines().map(clean_tag).filter(|t| !t.is_empty()) {
        if !v.contains(&t) && v.len() < MAX_TAGS {
            v.push(t);
        }
    }
    v
}
