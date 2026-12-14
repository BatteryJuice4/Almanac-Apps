//! Days, dates and times of day for the card apps, without device calls. Days are whole days
//! since 1970-01-01 in local time (`pda::time::now() / 86400`: the API has no time zone), times
//! of day are minutes after midnight, weekdays count from 0 = Sunday.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use core::sync::atomic::{AtomicU8, Ordering};

const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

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

/// "09:40", as files have it.
pub fn clock(min: i32) -> String {
    format!("{:02}:{:02}", min / 60 % 24, min % 60)
}

/// How the user writes times and dates (the app copies `pda::time::style()` here when it
/// starts): bit 0 a 12-hour clock, bit 1 the month first, then the week's first day. The
/// words below follow it; files are written with `iso` and `clock`, which don't.
static STYLE: AtomicU8 = AtomicU8::new(1 << 2);

pub fn set_style(h24: bool, month_first: bool, week_start: u8) {
    STYLE.store(!h24 as u8 | (month_first as u8) << 1 | (week_start % 7) << 2, Ordering::Relaxed);
}

fn month_first() -> bool {
    STYLE.load(Ordering::Relaxed) & 2 != 0
}

/// A time of day to read: "09:40", or "9:40 am".
pub fn time_words(min: i32) -> String {
    if STYLE.load(Ordering::Relaxed) & 1 == 0 {
        return clock(min);
    }
    let h = min / 60 % 24;
    format!("{}:{:02} {}", (h + 11) % 12 + 1, min % 60, if h < 12 { "am" } else { "pm" })
}

/// "09:40-12:20", "9:40 am-12:20 pm"; "9:05-10:20 am" when both are in the same half of the day.
pub fn time_range(a: i32, b: i32) -> String {
    let (from, to) = (time_words(a), time_words(b));
    match from.split_once(' ') {
        Some((t, half)) if to.ends_with(half) => format!("{}-{}", t, to),
        _ => format!("{}-{}", from, to),
    }
}

/// "12 Mar", or "Mar 12"
pub fn day_month(day: i32) -> String {
    let (_, m, d) = civil(day);
    let mn = MONTHS[m as usize - 1];
    if month_first() {
        format!("{} {}", mn, d)
    } else {
        format!("{} {}", d, mn)
    }
}

/// "Fri 12 Mar", or "Fri, Mar 12"
pub fn short_day(day: i32) -> String {
    format!("{}{} {}", WEEKDAYS[weekday(day)], if month_first() { "," } else { "" }, day_month(day))
}

/// "12-18 Mar 2027", "28 Feb-3 Mar 2027", "30 Dec 2026-2 Jan 2027", "12 Mar 2027"; or
/// "Mar 12-18, 2027", "Feb 28-Mar 3, 2027", "Dec 30, 2026-Jan 2, 2027", "Mar 12, 2027"
pub fn range_words(from: i32, to: i32) -> String {
    let to = to.max(from);
    let ((y, m, d), (y2, m2, d2)) = (civil(from), civil(to));
    let comma = if month_first() { "," } else { "" };
    if from == to {
        format!("{}{} {}", day_month(from), comma, y)
    } else if y != y2 {
        format!("{}{} {}-{}{} {}", day_month(from), comma, y, day_month(to), comma, y2)
    } else if m != m2 {
        format!("{}-{}{} {}", day_month(from), day_month(to), comma, y)
    } else if month_first() {
        format!("{} {}-{}, {}", MONTHS[m as usize - 1], d, d2, y)
    } else {
        format!("{}-{} {} {}", d, d2, MONTHS[m as usize - 1], y)
    }
}

/// The first day of a day's week, as the user's calendars start it (Monday unless set).
pub fn week_start(day: i32) -> i32 {
    let first = (STYLE.load(Ordering::Relaxed) >> 2) as i32;
    day - (weekday(day) as i32 + 7 - first) % 7
}

/// "2:05" for 125 minutes.
pub fn hours(min: i32) -> String {
    format!("{}:{:02}", min / 60, min % 60)
}

/// A field of a CSV line, quoted when it has to be (RFC 4180).
pub fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// The fields of one CSV line.
pub fn csv_fields(line: &str) -> alloc::vec::Vec<String> {
    let mut out = alloc::vec![String::new()];
    let mut quoted = false;
    let mut it = line.chars().peekable();
    while let Some(c) = it.next() {
        let n = out.len() - 1;
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                it.next();
                out[n].push('"');
            }
            '"' if quoted || out[n].is_empty() => quoted = !quoted,
            ',' if !quoted => out.push(String::new()),
            c => out[n].push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(parse_day("1970-01-01"), Some(0));
        assert_eq!(short_day(parse_day("2027-03-12").unwrap()), "Fri 12 Mar");
        for s in ["2027-02-29", "2027-13-01", "2027-00-10", "27-01-01", "2027-03-1\u{e9}"] {
            assert_eq!(parse_day(s), None, "{}", s);
        }
        for d in -800_000..800_000 {
            let (y, m, dd) = civil(d);
            assert_eq!(day_of(y, m, dd), d);
        }
        let r = |a: &str, b: &str| range_words(parse_day(a).unwrap(), parse_day(b).unwrap());
        assert_eq!(r("2027-03-12", "2027-03-18"), "12-18 Mar 2027");
        assert_eq!(r("2027-02-28", "2027-03-03"), "28 Feb-3 Mar 2027");
        assert_eq!(r("2026-12-30", "2027-01-02"), "30 Dec 2026-2 Jan 2027");
        assert_eq!(r("2027-03-12", "2027-03-12"), "12 Mar 2027");
        let m = parse_day("2026-12-07").unwrap(); // a Monday
        for d in m..m + 7 {
            assert_eq!(week_start(d), m);
        }
        assert_eq!(week_start(m - 1), m - 7);
        assert_eq!((time_words(580), time_range(580, 740)), ("09:40".into(), "09:40-12:20".into()));
        set_style(false, true, 0);
        assert_eq!(week_start(m), m - 1); // from Sunday
        assert_eq!(week_start(m - 1), m - 1);
        assert_eq!(short_day(m), "Mon, Dec 7");
        assert_eq!(r("2027-03-12", "2027-03-18"), "Mar 12-18, 2027");
        assert_eq!(r("2027-02-28", "2027-03-03"), "Feb 28-Mar 3, 2027");
        assert_eq!(r("2026-12-30", "2027-01-02"), "Dec 30, 2026-Jan 2, 2027");
        assert_eq!(r("2027-03-12", "2027-03-12"), "Mar 12, 2027");
        assert_eq!((time_range(545, 620), time_range(580, 740)), ("9:05-10:20 am".into(), "9:40 am-12:20 pm".into()));
        assert_eq!([0, 725, 1439].map(time_words), ["12:00 am", "12:05 pm", "11:59 pm"]);
    }

    #[test]
    fn times_and_csv() {
        assert_eq!((parse_time("9:40"), parse_time("24:00"), parse_time("9:4")), (Some(580), None, None));
        assert_eq!((clock(580), hours(125)), ("09:40".into(), "2:05".into()));
        for s in ["", "a b", "a, b", "say \"hi\"", "\""] {
            assert_eq!(csv_fields(&format!("{},x", csv_field(s))), [s, "x"]);
        }
    }
}
