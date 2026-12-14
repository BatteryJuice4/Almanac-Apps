//! Hours worked on projects, for the Almanac's Time Sheet app, without device calls, so it is
//! tested on the PC (`cargo test` here; tests/run.sh runs it).
//!
//! The log is a CSV file any spreadsheet opens, an entry a line, the oldest first:
//!
//! ```text
//! Start,End,Project,Note
//! 2026-12-13 09:05,2026-12-13 10:20,Garden,"Beds, paths"
//! 2026-12-13 11:00:24,,House,
//! ```
//!
//! Times are local. The entry that is running has no end (and its start has seconds). Lines
//! that can't be read are kept as they are, at the end of the file.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
pub use days::*;

const DAY: i64 = 86_400;
pub const HEAD: &str = "Start,End,Project,Note";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// Seconds since 1970, local time.
    pub start: i64,
    /// None: it is running.
    pub end: Option<i64>,
    pub project: String,
    pub note: String,
}

impl Entry {
    /// The day it counts for: the one it started on.
    pub fn day(&self) -> i32 {
        self.start.div_euclid(DAY) as i32
    }

    /// Whole minutes, up to `now` while it runs.
    pub fn minutes(&self, now: i64) -> i32 {
        ((self.end.unwrap_or(now) - self.start).max(0) / 60).min(i32::MAX as i64) as i32
    }

    /// "09:05" or "9:05 am"
    pub fn since(&self) -> String {
        time_words((self.start.rem_euclid(DAY) / 60) as i32)
    }

    /// "09:05-10:20", "09:05-" while it runs, "(+1)" after the end of another day.
    pub fn times(&self) -> String {
        let m = |s: i64| (s.rem_euclid(DAY) / 60) as i32;
        match self.end {
            None => format!("{}-", time_words(m(self.start))),
            Some(e) => {
                let over = e.div_euclid(DAY) - self.start.div_euclid(DAY);
                format!("{}{}", time_range(m(self.start), m(e)), if over > 0 { format!(" (+{})", over) } else { String::new() })
            }
        }
    }
}

pub fn seconds(day: i32, min: i32) -> i64 {
    day as i64 * DAY + min as i64 * 60
}

fn stamp(t: i64) -> String {
    let s = t.rem_euclid(DAY);
    let sec = if s % 60 == 0 { String::new() } else { format!(":{:02}", s % 60) };
    format!("{} {}{}", iso(t.div_euclid(DAY) as i32), clock((s / 60) as i32), sec)
}

/// "2026-12-13 09:05", with seconds or a "T" too.
fn parse_stamp(s: &str) -> Option<i64> {
    let s = s.trim();
    let (d, t) = s.split_once([' ', 'T'])?;
    let (hm, sec) = match t.match_indices(':').nth(1) {
        Some((i, _)) => (&t[..i], t[i + 1..].parse::<i64>().ok().filter(|s| (0..60).contains(s))?),
        None => (t, 0),
    };
    Some(seconds(parse_day(d)?, parse_time(hm)?) + sec)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Log {
    pub entries: Vec<Entry>,
    lost: Vec<String>,
}

/// A name's minutes.
pub type Sum = (String, i32);

impl Log {
    pub fn parse(text: &str) -> Log {
        let mut log = Log::default();
        for line in text.trim_start_matches('\u{feff}').lines().filter(|l| !l.trim().is_empty() && *l != HEAD) {
            let f = csv_fields(line);
            let get = |i: usize| f.get(i).map(|s| s.as_str()).unwrap_or("");
            let end = match get(1).trim() {
                "" => Some(None),
                e => parse_stamp(e).map(Some),
            };
            match (parse_stamp(get(0)), end) {
                (Some(start), Some(end)) if f.len() <= 4 && end.is_none_or(|e| e >= start) && !get(2).trim().is_empty() => {
                    log.entries.push(Entry { start, end, project: get(2).trim().to_string(), note: get(3).to_string() })
                }
                _ => log.lost.push(line.to_string()),
            }
        }
        log.sort();
        // one entry runs at most: an older one without an end ends where the next begins
        let n = log.entries.len();
        for i in 0..n.saturating_sub(1) {
            if log.entries[i].end.is_none() && log.entries[i + 1..].iter().any(|e| e.end.is_none()) {
                log.entries[i].end = Some(log.entries[i + 1].start);
            }
        }
        log
    }

    pub fn text(&self) -> String {
        let mut s = format!("{}\n", HEAD);
        for e in &self.entries {
            s += &format!("{},{},{},{}\n", stamp(e.start), e.end.map(stamp).unwrap_or_default(), csv_field(&e.project), csv_field(&e.note));
        }
        for l in &self.lost {
            s += l;
            s.push('\n');
        }
        s
    }

    pub fn sort(&mut self) {
        self.entries.sort_by_key(|e| e.start);
    }

    pub fn running(&self) -> Option<usize> {
        self.entries.iter().rposition(|e| e.end.is_none())
    }

    pub fn start(&mut self, project: &str, now: i64) {
        self.stop(now);
        self.entries.push(Entry { start: now, end: None, project: project.to_string(), note: String::new() });
        self.sort();
    }

    /// Ends the running entry, to whole minutes. One under a minute isn't kept. The minutes
    /// it had.
    pub fn stop(&mut self, now: i64) -> Option<i32> {
        let i = self.running()?;
        let e = &mut self.entries[i];
        let min = e.minutes(now);
        if min == 0 {
            self.entries.remove(i);
            return Some(0);
        }
        e.start = e.start.div_euclid(60) * 60;
        e.end = Some(e.start + min as i64 * 60);
        Some(min)
    }

    /// The entries of a day, by their place in the log.
    pub fn on(&self, day: i32) -> Vec<usize> {
        (0..self.entries.len()).filter(|i| self.entries[*i].day() == day).collect()
    }

    /// Minutes from a day to another, both in.
    pub fn total(&self, from: i32, to: i32, now: i64) -> i32 {
        self.entries.iter().filter(|e| (from..=to).contains(&e.day())).map(|e| e.minutes(now)).sum()
    }

    /// Each project's minutes in those days, the most first.
    pub fn by_project(&self, from: i32, to: i32, now: i64) -> Vec<Sum> {
        let mut v: Vec<Sum> = Vec::new();
        for e in self.entries.iter().filter(|e| (from..=to).contains(&e.day())) {
            match v.iter_mut().find(|s| s.0 == e.project) {
                Some(s) => s.1 += e.minutes(now),
                None => v.push((e.project.clone(), e.minutes(now))),
            }
        }
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        v
    }

    pub fn rename(&mut self, from: &str, to: &str) {
        for e in self.entries.iter_mut().filter(|e| e.project == from) {
            e.project = to.to_string();
        }
    }

    /// Those days for a spreadsheet, with the hours as a number; what is running is left out.
    pub fn csv(&self, from: i32, to: i32) -> String {
        let mut s = String::from("Date,Start,End,Hours,Project,Note\r\n");
        let t = |t: i64| clock((t.rem_euclid(DAY) / 60) as i32);
        for e in self.entries.iter().filter(|e| (from..=to).contains(&e.day())) {
            let Some(end) = e.end else { continue };
            let m = e.minutes(0);
            s += &format!("{},{},{},{}.{:02},{},{}\r\n", iso(e.day()), t(e.start), t(end), m / 60, (m % 60 * 100 + 30) / 60, csv_field(&e.project), csv_field(&e.note));
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "Start,End,Project,Note\n2026-12-12 23:30,2026-12-13 00:45,House,\n2026-12-13 09:05,2026-12-13 10:20,Garden,\"Beds, paths\"\n2026-12-13 11:00:24,,House,\n";

    fn at(s: &str) -> i64 {
        parse_stamp(s).unwrap()
    }

    #[test]
    fn round_trip() {
        let l = Log::parse(LOG);
        assert_eq!(l.text(), LOG);
        assert_eq!((l.entries.len(), l.running()), (3, Some(2)));
        assert_eq!(l.entries[1].note, "Beds, paths");
        assert_eq!((l.entries[0].times(), l.entries[2].times()), ("23:30-00:45 (+1)".into(), "11:00-".into()));
        let odd = "2026-12-13 10:00,2026-12-13 09:00,Backwards,\nhello\n2026-12-13T08:00,2026-12-13T08:30:00,Zoo,\n1,2,3,4,5\n2026-12-13 10:00,,,\n";
        let l = Log::parse(odd);
        assert_eq!(l.entries.len(), 1);
        for k in ["Backwards", "hello", "1,2,3,4,5", "10:00,,,"] {
            assert!(l.text().contains(k), "{}", k);
        }
        assert_eq!(Log::parse(&l.text()), l);
        // two running: the first ends where the next begins
        let l = Log::parse("2026-12-13 08:00,,A,\n2026-12-13 09:00,,B,\n");
        assert_eq!((l.entries[0].end, l.running()), (Some(at("2026-12-13 09:00")), Some(1)));
    }

    #[test]
    fn start_stop() {
        let mut l = Log::parse(LOG);
        let now = at("2026-12-13 12:10:30");
        assert_eq!(l.entries[2].minutes(now), 70);
        l.start("Garden", now);
        assert_eq!(l.entries[2].end, Some(at("2026-12-13 12:10")));
        assert_eq!(l.running(), Some(3));
        assert_eq!(l.stop(now + 59), Some(0)); // a slip of the pen
        assert_eq!((l.entries.len(), l.stop(now)), (3, None));
        l.start("Garden", now);
        assert_eq!(l.stop(now + 119), Some(1));
        assert_eq!((l.entries[3].start, l.entries[3].end), (at("2026-12-13 12:10"), Some(at("2026-12-13 12:11"))));
        l.start("Garden", now);
        assert_eq!(l.stop(now - 500), Some(0)); // the clock was set back
    }

    #[test]
    fn totals() {
        let mut l = Log::parse(LOG);
        let d = parse_day("2026-12-13").unwrap();
        let now = at("2026-12-13 12:00:24");
        assert_eq!(l.total(d, d, now), 135);
        assert_eq!(l.on(d), [1, 2]);
        assert_eq!(l.by_project(week_start(d), week_start(d) + 6, now), [("House".to_string(), 135), ("Garden".to_string(), 75)]);
        assert_eq!(
            l.csv(d - 1, d),
            "Date,Start,End,Hours,Project,Note\r\n2026-12-12,23:30,00:45,1.25,House,\r\n2026-12-13,09:05,10:20,1.25,Garden,\"Beds, paths\"\r\n"
        );
        l.rename("House", "Home");
        assert_eq!(l.entries.iter().filter(|e| e.project == "Home").count(), 2);
    }
}
