//! Reading plans and the verse of the day.
//!
//! A plan is a list of days, each a list of readings ("GEN 1-3; MAT 1"). Three are built
//! in, made from the translation's own books and chapters: the Bible in a year (the Old
//! Testament and the New side by side), the New Testament in 90 days, Psalms and Proverbs
//! in a month. A user's own plan is a text file `plan-NAME.txt` in the app's folder, a day
//! a line: `GEN 1-3; MAT 1` (a leading day number and `#` comments allowed; a first line
//! `# Title` names it).
//!
//! Progress is `plan.txt`: `plan=year`, `start=2026-12-10`, `done=1-3,5` (days ticked).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::books::Group;
use crate::file::Bible;

/// Chapters `from..=to` of a book.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub book: String,
    pub from: u16,
    pub to: u16,
}

impl core::fmt::Display for Reading {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        if self.to > self.from {
            write!(f, "{} {}-{}", self.book, self.from, self.to)
        } else {
            write!(f, "{} {}", self.book, self.from)
        }
    }
}

pub type Day = Vec<Reading>;

/// The built-in plans: (id, name).
pub const BUILT_IN: [(&str, &str); 3] = [("year", "The Bible in a Year"), ("nt90", "New Testament in 90 Days"), ("pspr", "Psalms and Proverbs in a Month")];

/// Every chapter of the books in `groups`, in order: (book code, chapter number).
fn chapters(b: &Bible, keep: impl Fn(&str, Group) -> bool) -> Vec<(String, u16)> {
    let mut out = Vec::new();
    for bk in &b.books {
        if keep(&bk.code, bk.group) {
            for c in 0..bk.chapters as usize {
                out.push((bk.code.clone(), b.chapters[bk.first as usize + c].number));
            }
        }
    }
    out
}

/// `list` cut into `days` even parts, runs in one book joined.
fn spread(list: &[(String, u16)], days: usize) -> Vec<Day> {
    let n = list.len();
    let mut out = Vec::with_capacity(days);
    for d in 0..days {
        let (a, z) = (d * n / days, (d + 1) * n / days);
        let mut day: Day = Vec::new();
        for (code, ch) in &list[a..z] {
            match day.last_mut() {
                Some(r) if r.book == *code && r.to + 1 == *ch => r.to = *ch,
                _ => day.push(Reading { book: code.clone(), from: *ch, to: *ch }),
            }
        }
        out.push(day);
    }
    out
}

fn join(a: Vec<Day>, b: Vec<Day>) -> Vec<Day> {
    a.into_iter().zip(b).map(|(mut x, y)| {
        x.extend(y);
        x
    }).collect()
}

/// A built-in plan made from the translation's books (empty if it has none of them).
pub fn built_in(id: &str, b: &Bible) -> Vec<Day> {
    let plan = match id {
        "year" => join(spread(&chapters(b, |_, g| g == Group::Old), 365), spread(&chapters(b, |_, g| g == Group::New), 365)),
        "nt90" => spread(&chapters(b, |_, g| g == Group::New), 90),
        "pspr" => join(spread(&chapters(b, |c, _| c == "PSA"), 31), spread(&chapters(b, |c, _| c == "PRO"), 31)),
        _ => Vec::new(),
    };
    if plan.iter().all(|d| d.is_empty()) {
        Vec::new()
    } else {
        plan
    }
}

/// One reading as written: "GEN 1-3", "PSA 23", "JUD" (a whole book of one chapter).
fn parse_reading(s: &str) -> Option<Reading> {
    let mut it = s.split_whitespace();
    let book = it.next()?.to_ascii_uppercase();
    if book.len() != 3 {
        return None;
    }
    let (from, to) = match it.next() {
        None => (1, 1),
        Some(r) => match r.split_once('-') {
            Some((a, z)) => (a.parse().ok()?, z.parse().ok()?),
            None => {
                let n = r.parse().ok()?;
                (n, n)
            }
        },
    };
    (from >= 1 && to >= from && it.next().is_none()).then_some(Reading { book, from, to })
}

/// A plan file: a day a line (blank lines and `#` comments skipped, a leading day
/// number allowed). Readings it can't read are left out.
pub fn parse(text: &str) -> Vec<Day> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let line = line.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches([' ', '.', ':', '\t']);
        out.push(line.split(';').filter_map(|r| parse_reading(r.trim())).collect());
    }
    out
}

/// A plan file's name: its first line if that is `# Title`.
pub fn title(text: &str) -> Option<String> {
    let t = text.lines().next()?.trim().strip_prefix('#')?.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// A plan as its file would have it.
pub fn to_text(plan: &[Day]) -> String {
    let mut s = String::new();
    for (i, d) in plan.iter().enumerate() {
        let parts: Vec<String> = d.iter().map(|r| r.to_string()).collect();
        s.push_str(&format!("{} {}\n", i + 1, parts.join("; ")));
    }
    s
}

/// Progress in a plan.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub plan: String,
    /// The first day's date, YYYY-MM-DD.
    pub start: String,
    /// Days ticked off (1-based), in order.
    pub done: Vec<u32>,
}

impl Progress {
    pub fn parse(text: &str) -> Progress {
        let mut p = Progress::default();
        for line in text.lines() {
            match line.split_once('=') {
                Some(("plan", v)) => p.plan = v.trim().to_string(),
                Some(("start", v)) => p.start = v.trim().to_string(),
                Some(("done", v)) => {
                    for part in v.split(',') {
                        let part = part.trim();
                        let (a, z) = match part.split_once('-') {
                            Some((a, z)) => (a.parse().unwrap_or(0), z.parse().unwrap_or(0)),
                            None => {
                                let n = part.parse().unwrap_or(0);
                                (n, n)
                            }
                        };
                        if a >= 1 && z >= a && z - a < 10_000 {
                            p.done.extend(a..=z);
                        }
                    }
                }
                _ => {}
            }
        }
        p.done.sort_unstable();
        p.done.dedup();
        p
    }

    pub fn to_text(&self) -> String {
        let mut runs: Vec<String> = Vec::new();
        let mut i = 0;
        while i < self.done.len() {
            let a = self.done[i];
            let mut z = a;
            while i + 1 < self.done.len() && self.done[i + 1] == z + 1 {
                i += 1;
                z += 1;
            }
            runs.push(if z > a { format!("{}-{}", a, z) } else { a.to_string() });
            i += 1;
        }
        format!("plan={}\nstart={}\ndone={}\n", self.plan, self.start, runs.join(","))
    }

    pub fn is_done(&self, day: u32) -> bool {
        self.done.binary_search(&day).is_ok()
    }

    pub fn set_done(&mut self, day: u32, on: bool) {
        match self.done.binary_search(&day) {
            Ok(i) if !on => {
                self.done.remove(i);
            }
            Err(i) if on => self.done.insert(i, day),
            _ => {}
        }
    }

    /// The day to read on `today` (YYYY-MM-DD): days since the start, plus one; at least
    /// 1, at most `days`.
    pub fn day_on(&self, today: &str, days: u32) -> u32 {
        match (day_number(&self.start), day_number(today)) {
            (Some(a), Some(b)) if b >= a => ((b - a) as u32 + 1).min(days.max(1)),
            _ => 1,
        }
    }
}

/// Days since 1970-01-01 of a YYYY-MM-DD date.
pub fn day_number(date: &str) -> Option<i64> {
    let mut it = date.trim().splitn(3, '-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // days from civil (Howard Hinnant's algorithm)
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
}

/// Verses for the verse of the day, one a day in turn: well-known verses, by book code.
pub const VOTD_LEN: usize = 258;
pub const VOTD: &str = "\
GEN 1:1|GEN 1:27|GEN 28:15|EXO 14:14|EXO 15:2|NUM 6:24|DEU 6:5|DEU 31:6|DEU 31:8|JOS 1:9|\
1SA 16:7|2SA 22:31|1CH 16:34|2CH 7:14|NEH 8:10|JOB 19:25|PSA 1:1|PSA 4:8|PSA 16:8|PSA 18:2|\
PSA 19:1|PSA 19:14|PSA 23:1|PSA 23:4|PSA 27:1|PSA 27:14|PSA 28:7|PSA 29:11|PSA 30:5|PSA 31:24|\
PSA 32:8|PSA 34:8|PSA 34:18|PSA 37:4|PSA 37:5|PSA 40:1|PSA 42:11|PSA 46:1|PSA 46:10|PSA 51:10|\
PSA 55:22|PSA 56:3|PSA 62:1|PSA 63:1|PSA 73:26|PSA 84:11|PSA 90:12|PSA 91:1|PSA 91:11|PSA 95:1|\
PSA 100:4|PSA 103:1|PSA 103:12|PSA 107:1|PSA 118:24|PSA 119:11|PSA 119:105|PSA 121:1|PSA 121:7|PSA 127:1|\
PSA 133:1|PSA 136:1|PSA 139:14|PSA 145:18|PSA 147:3|PSA 150:6|PRO 3:5|PRO 3:6|PRO 4:23|PRO 9:10|\
PRO 15:1|PRO 16:3|PRO 16:9|PRO 17:17|PRO 18:10|PRO 22:6|PRO 27:17|PRO 31:25|ECC 3:1|ECC 4:9|\
ECC 12:13|ISA 9:6|ISA 12:2|ISA 26:3|ISA 40:8|ISA 40:29|ISA 40:31|ISA 41:10|ISA 43:2|ISA 43:19|\
ISA 53:5|ISA 54:10|ISA 55:8|ISA 55:11|ISA 58:11|ISA 61:1|JER 17:7|JER 29:11|JER 31:3|JER 33:3|\
LAM 3:22|LAM 3:25|EZK 36:26|DAN 2:20|HOS 6:3|JOL 2:13|MIC 6:8|NAM 1:7|HAB 3:19|ZEP 3:17|\
ZEC 4:6|MAL 3:10|MAT 5:3|MAT 5:9|MAT 5:14|MAT 5:16|MAT 6:21|MAT 6:33|MAT 6:34|MAT 7:7|\
MAT 7:12|MAT 11:28|MAT 11:29|MAT 16:24|MAT 18:20|MAT 19:26|MAT 22:37|MAT 28:19|MAT 28:20|MRK 9:23|\
MRK 10:45|MRK 11:24|MRK 12:31|LUK 1:37|LUK 6:31|LUK 6:38|LUK 11:9|LUK 12:34|LUK 19:10|JHN 1:1|\
JHN 1:5|JHN 1:14|JHN 3:16|JHN 3:17|JHN 4:24|JHN 6:35|JHN 8:12|JHN 8:32|JHN 10:10|JHN 10:11|\
JHN 11:25|JHN 13:34|JHN 13:35|JHN 14:1|JHN 14:6|JHN 14:27|JHN 15:5|JHN 15:12|JHN 15:13|JHN 16:33|\
ACT 1:8|ACT 2:38|ACT 4:12|ACT 16:31|ACT 20:35|ROM 1:16|ROM 3:23|ROM 5:1|ROM 5:8|ROM 6:23|\
ROM 8:1|ROM 8:18|ROM 8:28|ROM 8:31|ROM 8:38|ROM 10:9|ROM 12:2|ROM 12:12|ROM 12:21|ROM 15:13|\
1CO 10:13|1CO 13:4|1CO 13:13|1CO 15:58|1CO 16:14|2CO 4:16|2CO 4:18|2CO 5:7|2CO 5:17|2CO 9:7|\
2CO 12:9|GAL 2:20|GAL 5:1|GAL 5:22|GAL 6:9|EPH 2:8|EPH 2:10|EPH 3:20|EPH 4:2|EPH 4:32|\
EPH 6:10|PHP 1:6|PHP 2:3|PHP 4:4|PHP 4:6|PHP 4:7|PHP 4:8|PHP 4:13|PHP 4:19|COL 3:2|\
COL 3:12|COL 3:15|COL 3:23|1TH 5:11|1TH 5:16|1TH 5:18|2TH 3:3|1TI 4:12|1TI 6:6|2TI 1:7|\
2TI 3:16|2TI 4:7|TIT 3:5|HEB 4:12|HEB 4:16|HEB 10:23|HEB 11:1|HEB 11:6|HEB 12:1|HEB 12:2|\
HEB 13:5|HEB 13:8|JAS 1:2|JAS 1:5|JAS 1:12|JAS 1:17|JAS 1:22|JAS 4:8|JAS 5:16|1PE 2:9|\
1PE 3:15|1PE 4:8|1PE 5:7|2PE 3:9|1JN 1:9|1JN 3:1|1JN 3:18|1JN 4:7|1JN 4:8|1JN 4:18|\
1JN 4:19|1JN 5:14|3JN 1:2|JUD 1:24|REV 3:20|REV 21:4|REV 21:5|REV 22:13";

/// The verse of the day for a date (YYYY-MM-DD): (book code, chapter, verse). `skip`
/// moves on through the list (for a translation without that verse).
pub fn verse_of_the_day(date: &str, skip: usize) -> (String, u16, u16) {
    let list: Vec<&str> = VOTD.split('|').collect();
    let n = (day_number(date).unwrap_or(0) + skip as i64).rem_euclid(list.len() as i64) as usize;
    let (book, cv) = list[n].split_once(' ').unwrap_or(("JHN", "3:16"));
    let (c, v) = cv.split_once(':').unwrap_or(("3", "16"));
    (book.to_string(), c.parse().unwrap_or(1), v.parse().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usfm;

    fn bible() -> (Vec<u8>, Bible) {
        let mut books = Vec::new();
        for (code, n) in [("GEN", 50), ("PSA", 150), ("PRO", 31), ("MAT", 28), ("JHN", 21), ("REV", 22)] {
            let mut s = format!("\\id {code}\n");
            for c in 1..=n {
                s.push_str(&format!("\\c {c}\n\\p\n\\v 1 Text.\n"));
            }
            books.push(usfm::parse(&s).unwrap());
        }
        let data = crate::make(&[("title", "T")], &books);
        let b = Bible::open(&mut data.as_slice()).unwrap();
        (data, b)
    }

    #[test]
    fn built_in_plans() {
        let (_, b) = bible();
        let year = built_in("year", &b);
        assert_eq!(year.len(), 365);
        let total: u32 = year.iter().flatten().map(|r| (r.to - r.from + 1) as u32).sum();
        assert_eq!(total, 50 + 150 + 31 + 28 + 21 + 22);
        // (fewer chapters than days here, so some days are empty)
        assert_eq!(year.iter().flatten().next().unwrap(), &Reading { book: "GEN".into(), from: 1, to: 1 });
        assert_eq!(year[364].last().unwrap().book, "REV");
        let nt = built_in("nt90", &b);
        assert_eq!(nt.len(), 90);
        assert_eq!(nt.iter().flatten().next().unwrap(), &Reading { book: "MAT".into(), from: 1, to: 1 });
        assert_eq!(nt.iter().flatten().count(), 71); // one chapter a reading
        let pp = built_in("pspr", &b);
        assert_eq!(pp.len(), 31);
        assert_eq!(pp[0], alloc::vec![Reading { book: "PSA".into(), from: 1, to: 4 }, Reading { book: "PRO".into(), from: 1, to: 1 }]);
        assert_eq!(pp[30][1], Reading { book: "PRO".into(), from: 31, to: 31 });
        // and as a file and back
        assert_eq!(parse(&to_text(&year)), year);
    }

    #[test]
    fn plan_files() {
        let p = parse("# mine\n1 GEN 1-3; MAT 1\n\n2. psa 23\nJUD; nonsense\n");
        assert_eq!(p.len(), 3);
        assert_eq!(p[0][1], Reading { book: "MAT".into(), from: 1, to: 1 });
        assert_eq!(p[1], alloc::vec![Reading { book: "PSA".into(), from: 23, to: 23 }]);
        assert_eq!(p[2], alloc::vec![Reading { book: "JUD".into(), from: 1, to: 1 }]);
        assert_eq!(title("# mine\n1 GEN 1"), Some("mine".into()));
        assert_eq!(title("1 GEN 1"), None);
    }

    #[test]
    fn progress() {
        let mut p = Progress::parse("plan=year\nstart=2026-12-10\ndone=1-3,5\n");
        assert_eq!(p.done, alloc::vec![1, 2, 3, 5]);
        p.set_done(4, true);
        p.set_done(2, false);
        assert_eq!(p.to_text(), "plan=year\nstart=2026-12-10\ndone=1,3-5\n");
        assert_eq!(p.day_on("2026-12-10", 365), 1);
        assert_eq!(p.day_on("2027-01-01", 365), 23);
        assert_eq!(p.day_on("2028-01-01", 365), 365);
        assert_eq!(p.day_on("2026-01-01", 365), 1);
        assert_eq!(day_number("1970-01-01"), Some(0));
        assert_eq!(day_number("2000-03-01"), Some(11017));
    }

    #[test]
    fn votd() {
        assert_eq!(VOTD.split('|').count(), VOTD_LEN);
        let (b, c, v) = verse_of_the_day("2026-12-10", 0);
        assert_ne!(verse_of_the_day("2026-12-10", 1), (b.clone(), c, v));
        assert!(crate::books::known(&b).is_some() && c >= 1 && v >= 1);
        for r in VOTD.split('|') {
            let (b, cv) = r.split_once(' ').unwrap();
            assert!(crate::books::known(b).is_some(), "{r}");
            assert!(cv.split_once(':').is_some(), "{r}");
        }
    }
}
