//! Habits for the Almanac's Habits app, without device calls, so it is tested on the PC
//! (`cargo test` here; tests/run.sh runs it).
//!
//! Days are whole days since 1970-01-01 in local time (`pda::time::now() / 86400`, as the
//! API has no time zone); weekdays count from 0 = Sunday, as the system's do.
//!
//! The app's files:
//! - `habits.txt`: a habit a line, in the list's order: its number, a tab, its days (the
//!   weekdays it is due as a 7-bit mask, bit 0 Sunday), a tab, the day it was made, a tab,
//!   its name
//! - `done.txt`: what was done, a line each: the habit's number, a tab, the day
#![no_std]

extern crate alloc;

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const EVERY_DAY: u8 = 0x7F;

/// The weekday of a day (0 = Sunday): 1970-01-01 was a Thursday.
pub fn weekday(day: i32) -> u8 {
    (day + 4).rem_euclid(7) as u8
}

/// (year, month 1..12, day 1..31) of a day (Howard Hinnant's civil_from_days).
pub fn civil(day: i32) -> (i32, u32, u32) {
    let z = day as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((y + if m <= 2 { 1 } else { 0 }) as i32, m, d)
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

pub fn days_in_month(y: i32, m: u32) -> u32 {
    let next = if m == 12 { day_of(y + 1, 1, 1) } else { day_of(y, m + 1, 1) };
    (next - day_of(y, m, 1)) as u32
}

#[derive(Clone, Debug, PartialEq)]
pub struct Habit {
    pub id: u32,
    pub name: String,
    /// The weekdays it is due, bit 0 Sunday.
    pub days: u8,
    /// The day it was made: nothing before counts.
    pub since: i32,
}

impl Habit {
    pub fn due(&self, day: i32) -> bool {
        day >= self.since && self.days & (1 << weekday(day)) != 0
    }

    /// Its days in words: "Every day", "Weekdays", "Weekends", "Mon, Wed, Fri".
    pub fn days_text(&self) -> String {
        match self.days & EVERY_DAY {
            EVERY_DAY => "Every day".to_string(),
            0x3E => "Weekdays".to_string(),
            0x41 => "Weekends".to_string(),
            0 => "No days".to_string(),
            m => {
                const N: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
                // Monday first, Sunday last
                let order = [1, 2, 3, 4, 5, 6, 0];
                order.iter().filter(|d| m & (1 << *d) != 0).map(|d| N[*d]).collect::<Vec<_>>().join(", ")
            }
        }
    }
}

/// Every habit and what was done.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    pub habits: Vec<Habit>,
    pub done: BTreeSet<(u32, i32)>,
}

/// A habit's numbers on a day.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Due days done in a row up to the day (the day itself counts once done; until then
    /// the streak still stands from the day before).
    pub streak: u32,
    pub best: u32,
    /// In the day's month, up to the day: due days done, and due days.
    pub month_done: u32,
    pub month_due: u32,
    /// Every day it was done.
    pub total: u32,
}

impl Book {
    pub fn parse(habits: &str, done: &str) -> Book {
        let habits = habits
            .lines()
            .filter_map(|l| {
                let mut f = l.splitn(4, '\t');
                Some(Habit {
                    id: f.next()?.parse().ok()?,
                    days: f.next()?.parse().ok()?,
                    since: f.next()?.parse().ok()?,
                    name: f.next()?.to_string(),
                })
            })
            .collect();
        let done = done
            .lines()
            .filter_map(|l| {
                let (h, d) = l.split_once('\t')?;
                Some((h.parse().ok()?, d.parse().ok()?))
            })
            .collect();
        Book { habits, done }
    }

    pub fn habits_text(&self) -> String {
        let mut s = String::new();
        for h in &self.habits {
            s += &format!("{}\t{}\t{}\t{}\n", h.id, h.days, h.since, h.name.replace(['\t', '\n'], " "));
        }
        s
    }

    pub fn done_text(&self) -> String {
        let mut s = String::new();
        for (h, d) in &self.done {
            s += &format!("{}\t{}\n", h, d);
        }
        s
    }

    pub fn find(&self, id: u32) -> Option<&Habit> {
        self.habits.iter().find(|h| h.id == id)
    }

    /// Adds a habit made on `today`; its number.
    pub fn add(&mut self, name: &str, days: u8, today: i32) -> u32 {
        let id = self.habits.iter().map(|h| h.id).max().unwrap_or(0) + 1;
        self.habits.push(Habit { id, name: name.to_string(), days: days & EVERY_DAY, since: today });
        id
    }

    pub fn remove(&mut self, id: u32) {
        self.habits.retain(|h| h.id != id);
        self.done.retain(|(h, _)| *h != id);
    }

    pub fn is_done(&self, id: u32, day: i32) -> bool {
        self.done.contains(&(id, day))
    }

    /// Ticks or unticks a habit on a day; whether it is done now.
    pub fn toggle(&mut self, id: u32, day: i32) -> bool {
        if !self.done.remove(&(id, day)) {
            self.done.insert((id, day));
            true
        } else {
            false
        }
    }

    /// The habits due on a day, in the list's order.
    pub fn due_on(&self, day: i32) -> Vec<&Habit> {
        self.habits.iter().filter(|h| h.due(day)).collect()
    }

    /// A habit's numbers as of a day.
    pub fn stats(&self, h: &Habit, day: i32) -> Stats {
        let mut s = Stats { total: self.done.range((h.id, i32::MIN)..=(h.id, i32::MAX)).count() as u32, ..Stats::default() };
        // the streak: back from the day (or the day before, if the day isn't done yet)
        let mut d = if self.is_done(h.id, day) { day } else { day - 1 };
        while d >= h.since {
            if h.due(d) {
                if !self.is_done(h.id, d) {
                    break;
                }
                s.streak += 1;
            }
            d -= 1;
        }
        // the best run: through every due day from the start to the day
        let mut run = 0;
        let mut d = h.since;
        while d <= day {
            if h.due(d) {
                if self.is_done(h.id, d) {
                    run += 1;
                    s.best = s.best.max(run);
                } else if d < day {
                    run = 0;
                }
            }
            d += 1;
        }
        let (y, m, _) = civil(day);
        let mut d = day_of(y, m, 1).max(h.since);
        while d <= day {
            if h.due(d) {
                s.month_due += 1;
                if self.is_done(h.id, d) {
                    s.month_done += 1;
                }
            }
            d += 1;
        }
        s
    }

    /// The days of a month a habit was done (1..31).
    pub fn month_marks(&self, id: u32, y: i32, m: u32) -> Vec<u32> {
        let first = day_of(y, m, 1);
        (0..days_in_month(y, m)).filter(|i| self.is_done(id, first + *i as i32)).map(|i| i + 1).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(weekday(0), 4); // Thursday
        let d = day_of(2026, 12, 10);
        assert_eq!(civil(d), (2026, 12, 10));
        assert_eq!(weekday(d), 4);
        assert_eq!(civil(day_of(2024, 2, 29)), (2024, 2, 29));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2026, 12), 31);
        assert_eq!(civil(-1), (1969, 12, 31));
    }

    #[test]
    fn streaks() {
        let today = day_of(2026, 12, 10); // a Thursday
        let mut b = Book::default();
        let walk = b.add("Walk", EVERY_DAY, today - 20);
        let gym = b.add("Gym", 0x2A, today - 20); // Mon, Wed, Fri
        assert_eq!(b.find(gym).unwrap().days_text(), "Mon, Wed, Fri");
        assert_eq!(b.find(walk).unwrap().days_text(), "Every day");
        // walked the last 5 days before today, missed the day before those, 3 before that
        for d in 1..=5 {
            b.toggle(walk, today - d);
        }
        for d in 7..=9 {
            b.toggle(walk, today - d);
        }
        let w = b.find(walk).unwrap().clone();
        let s = b.stats(&w, today);
        assert_eq!((s.streak, s.best, s.total), (5, 5, 8)); // today not done yet: still 5
        assert!(b.toggle(walk, today));
        let s = b.stats(&w, today);
        assert_eq!((s.streak, s.best, s.month_done, s.month_due), (6, 6, 9, 10));
        // gym: due Mon/Wed/Fri only; rest days don't break the run
        let g = b.find(gym).unwrap().clone();
        assert!(!g.due(today));
        for d in [day_of(2026, 12, 9), day_of(2026, 12, 7), day_of(2026, 12, 4)] {
            b.toggle(gym, d);
        }
        assert_eq!(b.stats(&g, today).streak, 3);
        assert_eq!(b.due_on(today).len(), 1);
        assert_eq!(b.month_marks(gym, 2026, 12), [4, 7, 9]);
        // nothing before a habit was made
        assert!(!w.due(today - 21));
        // the files, there and back
        let back = Book::parse(&b.habits_text(), &b.done_text());
        assert_eq!(back, b);
        b.remove(walk);
        assert!(b.find(walk).is_none() && b.done.iter().all(|(h, _)| *h == gym));
        assert!(!b.toggle(gym, day_of(2026, 12, 9)));
    }
}
