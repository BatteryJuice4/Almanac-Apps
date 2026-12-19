//! Budgets over Expenses' records: a month's limit for each category of Expenses, what was
//! spent against it, what is left, and how that compares with the share of the month gone.
//!
//! The spending is Expenses' own (`PDA/expenses.csv`, read through the records API, revision
//! 63), so nothing is typed twice; the budget itself is a small text file of the app's own,
//! `budget.txt`:
//!
//! ```text
//! # Budget (Almanac): a month's limit for each category of Expenses.
//! start	1
//! limit	Groceries	400.00
//! limit	Meals	150.00
//! ```
//!
//! `start` is the day of the month a budget month starts on (1-28: a payday). Unknown lines
//! are kept as they are.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub use days::{civil, day_of};

#[cfg(test)]
mod tests;

/// Expenses' own categories, in its order.
pub const CATEGORIES: [&str; 12] =
    ["Meals", "Groceries", "Transport", "Fuel", "Lodging", "Supplies", "Phone", "Fun", "Gifts", "Health", "Bills", "Other"];
/// Expenses' ways of paying.
pub const PAYMENTS: [&str; 5] = ["Cash", "Card", "Check", "Transfer", "Other"];
/// The largest amount Expenses keeps: 9,999,999.99.
pub const CENTS_MAX: i64 = 999_999_999;

/// One expense: a line of `expenses.csv`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expense {
    /// 16 hex digits; empty for one not added yet.
    pub id: String,
    /// Days since 1970-01-01.
    pub day: i32,
    pub category: String,
    /// Hundredths; negative for a refund.
    pub cents: i64,
    pub payment: String,
    pub vendor: String,
    pub note: String,
}

impl Expense {
    /// A record's text: `id,date,category,amount,payment,vendor,note`.
    pub fn parse(line: &str) -> Option<Expense> {
        let f = days::csv_fields(line.trim_end_matches(['\r', '\n']));
        if f.len() < 4 {
            return None;
        }
        let get = |i: usize| f.get(i).map_or(String::new(), |s| s.trim().to_string());
        let day = days::parse_day(f[1].trim())?;
        let cents = parse_amount(&f[3])?;
        let category = get(2);
        Some(Expense {
            id: get(0).to_ascii_lowercase(),
            day,
            category: if category.is_empty() { "Other".to_string() } else { category },
            cents,
            payment: get(4),
            vendor: get(5),
            note: get(6),
        })
    }

    /// Its record text, for [`pda::records::put`]: the ID left empty adds a new one.
    pub fn to_line(&self) -> String {
        let f = |s: &str| days::csv_field(s);
        format!(
            "{},{},{},{},{},{},{}",
            self.id,
            days::iso(self.day),
            f(&self.category),
            plain_amount(self.cents),
            f(&self.payment),
            f(&self.vendor),
            f(&self.note)
        )
    }
}

/// "12", "12.5", "-3,20", "$1,234.50": hundredths, or None.
pub fn parse_amount(s: &str) -> Option<i64> {
    let mut t = s.trim();
    let neg = t.starts_with('-');
    if neg {
        t = t[1..].trim_start();
    }
    t = t.trim_start_matches(|c: char| !c.is_ascii_digit() && c != '.' && c != ',');
    if t.is_empty() {
        return None;
    }
    // a "," before exactly two last digits is a decimal comma; other commas group thousands
    let b = t.as_bytes();
    let comma_decimal = !t.contains('.') && b.len() >= 3 && b[b.len() - 3] == b',' && t.matches(',').count() == 1;
    let mut whole: i64 = 0;
    let mut frac: i64 = 0;
    let mut frac_digits = 0;
    let mut in_frac = false;
    for c in t.chars() {
        match c {
            '0'..='9' if in_frac => {
                if frac_digits == 2 {
                    return None;
                }
                frac = frac * 10 + (c as i64 - '0' as i64);
                frac_digits += 1;
            }
            '0'..='9' => {
                whole = whole.checked_mul(10)?.checked_add(c as i64 - '0' as i64)?;
                if whole > CENTS_MAX {
                    return None;
                }
            }
            '.' if !in_frac => in_frac = true,
            ',' if comma_decimal => in_frac = true,
            ',' if !in_frac => {}
            _ => return None,
        }
    }
    if frac_digits == 1 {
        frac *= 10;
    }
    let cents = whole * 100 + frac;
    if cents > CENTS_MAX {
        return None;
    }
    Some(if neg { -cents } else { cents })
}

/// "1234.50", "-3.20": as `expenses.csv` keeps it.
pub fn plain_amount(cents: i64) -> String {
    let a = cents.unsigned_abs();
    format!("{}{}.{:02}", if cents < 0 { "-" } else { "" }, a / 100, a % 100)
}

/// "1,234.50", "-3.20".
pub fn amount(cents: i64) -> String {
    let a = cents.unsigned_abs();
    let whole = (a / 100).to_string();
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}{}.{:02}", if cents < 0 { "-" } else { "" }, out, a % 100)
}

/// Whole units, rounded: "1,235", for tight places (a limit's own figure).
pub fn round_amount(cents: i64) -> String {
    let r = (cents.abs() + 50) / 100 * 100;
    let s = amount(if cents < 0 { -r } else { r });
    s.trim_end_matches(".00").to_string()
}

/// A budget month: its first and last day, both counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Period {
    pub from: i32,
    pub to: i32,
}

impl Period {
    pub fn days(&self) -> i32 {
        self.to - self.from + 1
    }

    pub fn contains(&self, day: i32) -> bool {
        (self.from..=self.to).contains(&day)
    }

    /// The month `n` after this one (before, if negative).
    pub fn shift(&self, start: u32, n: i32) -> Period {
        let (y, m, _) = civil(self.from);
        let k = y * 12 + (m as i32 - 1) + n;
        let (y2, m2) = (k.div_euclid(12), k.rem_euclid(12) as u32 + 1);
        period_of(start, day_of(y2, m2, start.clamp(1, 28)))
    }

    /// "December 2026" for a month starting on the 1st, else "Dec 15 – Jan 14".
    pub fn label(&self) -> String {
        let (y, m, d) = civil(self.from);
        if d == 1 {
            return format!("{} {}", MONTHS[m as usize - 1], y);
        }
        let (_, m2, d2) = civil(self.to);
        format!("{} {} – {} {}", &MONTHS[m as usize - 1][..3], d, &MONTHS[m2 as usize - 1][..3], d2)
    }
}

pub const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// The budget month holding `day`, for months starting on day `start` (1-28).
pub fn period_of(start: u32, day: i32) -> Period {
    let start = start.clamp(1, 28);
    let (y, m, d) = civil(day);
    let (fy, fm) = if d >= start {
        (y, m)
    } else if m == 1 {
        (y - 1, 12)
    } else {
        (y, m - 1)
    };
    let from = day_of(fy, fm, start);
    let (ny, nm) = if fm == 12 { (fy + 1, 1) } else { (fy, fm + 1) };
    Period { from, to: day_of(ny, nm, start) - 1 }
}

/// The budget: limits by category, and the day months start.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Budget {
    /// 1-28.
    pub start: u32,
    /// In the order the user set them.
    pub limits: Vec<(String, i64)>,
    /// Lines this version doesn't know, kept.
    pub other: Vec<String>,
}

impl Budget {
    pub fn parse(text: &str) -> Budget {
        let mut b = Budget { start: 1, ..Budget::default() };
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            match f.as_slice() {
                ["start", d] => b.start = d.trim().parse::<u32>().unwrap_or(1).clamp(1, 28),
                ["limit", cat, a] if !cat.trim().is_empty() => {
                    if let Some(c) = parse_amount(a).filter(|c| *c > 0) {
                        b.set_limit(cat.trim(), Some(c));
                    }
                }
                _ => b.other.push(line.to_string()),
            }
        }
        b
    }

    pub fn to_text(&self) -> String {
        let mut s = String::from("# Budget (Almanac): a month's limit for each category of Expenses.\n");
        s.push_str(&format!("start\t{}\n", self.start.clamp(1, 28)));
        for (c, a) in &self.limits {
            s.push_str(&format!("limit\t{}\t{}\n", c.replace(['\t', '\n'], " "), plain_amount(*a)));
        }
        for l in &self.other {
            s.push_str(l);
            s.push('\n');
        }
        s
    }

    pub fn limit(&self, category: &str) -> Option<i64> {
        self.limits.iter().find(|(c, _)| c.eq_ignore_ascii_case(category)).map(|(_, a)| *a)
    }

    /// Sets a category's limit, or takes it away (None).
    pub fn set_limit(&mut self, category: &str, cents: Option<i64>) {
        let at = self.limits.iter().position(|(c, _)| c.eq_ignore_ascii_case(category));
        match (at, cents) {
            (Some(i), Some(a)) => self.limits[i].1 = a,
            (Some(i), None) => {
                self.limits.remove(i);
            }
            (None, Some(a)) => self.limits.push((category.to_string(), a)),
            (None, None) => {}
        }
    }

    pub fn total_limit(&self) -> i64 {
        self.limits.iter().map(|(_, a)| a).sum()
    }

    pub fn period_of(&self, day: i32) -> Period {
        period_of(self.start, day)
    }
}

/// A category's month.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub category: String,
    pub spent: i64,
    pub limit: Option<i64>,
    pub count: usize,
}

impl Line {
    /// Left to spend (negative when over), if it has a limit.
    pub fn left(&self) -> Option<i64> {
        self.limit.map(|l| l - self.spent)
    }
}

/// The month's lines: the budgeted categories in the budget's order, spent or not, then the
/// others spent on, the most first.
pub fn summary(budget: &Budget, expenses: &[Expense], p: Period) -> Vec<Line> {
    let mut lines: Vec<Line> =
        budget.limits.iter().map(|(c, a)| Line { category: c.clone(), spent: 0, limit: Some(*a), count: 0 }).collect();
    let mut extra: Vec<Line> = Vec::new();
    for e in expenses.iter().filter(|e| p.contains(e.day)) {
        let l = match lines.iter_mut().find(|l| l.category.eq_ignore_ascii_case(&e.category)) {
            Some(l) => l,
            None => match extra.iter().position(|l| l.category.eq_ignore_ascii_case(&e.category)) {
                Some(i) => &mut extra[i],
                None => {
                    extra.push(Line { category: e.category.clone(), spent: 0, limit: None, count: 0 });
                    extra.last_mut().unwrap()
                }
            },
        };
        l.spent += e.cents;
        l.count += 1;
    }
    extra.sort_by(|a, b| b.spent.cmp(&a.spent).then_with(|| a.category.cmp(&b.category)));
    lines.extend(extra);
    lines
}

/// The whole month: everything spent, what was spent in budgeted categories, and the sum of
/// the limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Total {
    pub spent: i64,
    pub budgeted_spent: i64,
    pub limit: i64,
}

pub fn total(lines: &[Line]) -> Total {
    let mut t = Total { spent: 0, budgeted_spent: 0, limit: 0 };
    for l in lines {
        t.spent += l.spent;
        if let Some(a) = l.limit {
            t.budgeted_spent += l.spent;
            t.limit += a;
        }
    }
    t
}

/// How far through the month `today` is, from 0 to 1000 (1000 for a month gone, 0 for one
/// to come), counting today as gone.
pub fn elapsed(p: Period, today: i32) -> i32 {
    if today < p.from {
        0
    } else if today >= p.to {
        1000
    } else {
        (today - p.from + 1) * 1000 / p.days()
    }
}

/// What can still be spent each day to the month's end, today included: None when the month
/// is over, nothing is left, or it hasn't started.
pub fn per_day(left: i64, p: Period, today: i32) -> Option<i64> {
    if !p.contains(today) || left <= 0 {
        return None;
    }
    Some(left / (p.to - today + 1) as i64)
}

/// Spent in each of the `n` months up to and including `p`, the oldest first; one category's,
/// or everything's (None).
pub fn history(expenses: &[Expense], start: u32, p: Period, n: usize, category: Option<&str>) -> Vec<i64> {
    let periods: Vec<Period> = (0..n as i32).rev().map(|k| p.shift(start, -k)).collect();
    let mut out = alloc::vec![0i64; n];
    for e in expenses {
        if category.is_some_and(|c| !c.eq_ignore_ascii_case(&e.category)) {
            continue;
        }
        if let Some(i) = periods.iter().position(|q| q.contains(e.day)) {
            out[i] += e.cents;
        }
    }
    out
}

/// A limit for each category spent on in the three months before `p`: the average, rounded
/// up to the next 10 (whole units), for the categories with something spent.
pub fn suggest(expenses: &[Expense], start: u32, p: Period) -> Vec<(String, i64)> {
    let before = p.shift(start, -1);
    let mut cats: Vec<String> = Vec::new();
    for e in expenses {
        if before.shift(start, -2).from <= e.day && e.day <= before.to && !cats.iter().any(|c| c.eq_ignore_ascii_case(&e.category)) {
            cats.push(e.category.clone());
        }
    }
    let mut out = Vec::new();
    for c in cats {
        let h = history(expenses, start, before, 3, Some(&c));
        let avg = h.iter().sum::<i64>() / 3;
        if avg > 0 {
            let up = (avg + 999) / 1000 * 1000;
            out.push((c, up));
        }
    }
    let order = |c: &str| CATEGORIES.iter().position(|k| k.eq_ignore_ascii_case(c)).unwrap_or(CATEGORIES.len());
    out.sort_by(|a, b| order(&a.0).cmp(&order(&b.0)).then_with(|| a.0.cmp(&b.0)));
    out
}

/// Every category to offer: Expenses' own, then the budget's and those spent on.
pub fn categories(budget: &Budget, expenses: &[Expense]) -> Vec<String> {
    let mut out: Vec<String> = CATEGORIES.iter().map(|c| c.to_string()).collect();
    let more = budget.limits.iter().map(|(c, _)| c).chain(expenses.iter().map(|e| &e.category));
    for c in more {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(c)) {
            out.push(c.clone());
        }
    }
    out
}
