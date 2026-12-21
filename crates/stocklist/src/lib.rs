//! The Inventory card app's list of things: what, how many, where, what it cost, its
//! warranty. No device calls, so it is tested on the PC.
//!
//! The file is `items.csv` in the app's folder, a spreadsheet's CSV with a header row:
//!
//! ```text
//! id,name,quantity,low,place,category,value,bought,warranty,serial,note,barcode
//! 3f2a91c0,Paper towels,3,2,Pantry,Household,1.99,,,,,0012345678905
//! 77b0e412,Drill,1,,Garage,Tools,89.00,2025-04-12,2027-04-12,DX-55012,Blue case,
//! ```
//!
//! `value` is one piece's worth; `low` is the quantity at which it is running low (none:
//! never). Dates are ISO. `barcode` (since 1.1) is the product's EAN-13 (a UPC-A with a 0 in front)
//! or EAN-8, as scanned; files from before it have no such column and read the same, and it is
//! written only once the file has it or an item has a barcode. Columns are found by their names, so a spreadsheet may move them;
//! columns of other names are kept as they were, after ours. A file without our header is
//! read as our columns in our order.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub use days::{civil, day_of, iso, parse_day};
use days::{csv_field, csv_fields};

#[cfg(test)]
mod tests;

/// Our columns, in the order they are written.
pub const COLUMNS: [&str; 12] =
    ["id", "name", "quantity", "low", "place", "category", "value", "bought", "warranty", "serial", "note", "barcode"];

const MONEY_MAX: i64 = 99_999_999_999;
const QTY_MAX: i32 = 9_999_999;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    /// Eight hex digits, unique in the file.
    pub id: String,
    pub name: String,
    pub quantity: i32,
    /// Running low at or below this many.
    pub low: Option<i32>,
    pub place: String,
    pub category: String,
    /// One piece's worth, in hundredths.
    pub value: Option<i64>,
    pub bought: Option<i32>,
    pub warranty: Option<i32>,
    pub serial: String,
    pub note: String,
    /// The product's barcode, digits only ([`barcode_key`]).
    pub barcode: String,
    /// Other columns' values, in the file's order of those columns.
    pub extra: Vec<String>,
}

impl Item {
    pub fn is_low(&self) -> bool {
        self.low.is_some_and(|l| self.quantity <= l)
    }

    /// All its pieces' worth.
    pub fn worth(&self) -> i64 {
        self.value.unwrap_or(0).saturating_mul(self.quantity.max(0) as i64)
    }

    /// Days until the warranty ends (negative: ended that long ago).
    pub fn warranty_left(&self, today: i32) -> Option<i32> {
        self.warranty.map(|w| w - today)
    }

    /// Whether every word of `query` is in its name, place, category, serial, note or
    /// barcode, case ignored (and the accents of Latin letters).
    pub fn matches(&self, query: &str) -> bool {
        let hay = fold(&format!(
            "{}\n{}\n{}\n{}\n{}\n{}",
            self.name, self.place, self.category, self.serial, self.note, self.barcode
        ));
        fold(query).split_whitespace().all(|w| hay.contains(w))
    }
}

/// Lower case without the accents of Latin letters, for finding and sorting.
pub fn fold(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'à'..='å' | 'À'..='Å' => 'a',
            'ç' | 'Ç' => 'c',
            'è'..='ë' | 'È'..='Ë' => 'e',
            'ì'..='ï' | 'Ì'..='Ï' => 'i',
            'ñ' | 'Ñ' => 'n',
            'ò'..='ö' | 'ø' | 'Ò'..='Ö' | 'Ø' => 'o',
            'ù'..='ü' | 'Ù'..='Ü' => 'u',
            'ý' | 'ÿ' | 'Ý' => 'y',
            c => c.to_lowercase().next().unwrap_or(c),
        })
        .collect()
}

/// "12", "12.5", "3,20", "$1,234.50": hundredths, or None (negative values are refused).
pub fn parse_money(s: &str) -> Option<i64> {
    let t = s.trim().trim_start_matches(|c: char| !c.is_ascii_digit() && c != '.' && c != ',' && c != '-');
    if t.is_empty() || t.starts_with('-') {
        return None;
    }
    // a "," before one or two last digits is a decimal comma; other commas group thousands
    let b = t.as_bytes();
    let n = b.len();
    let comma_decimal =
        !t.contains('.') && t.matches(',').count() == 1 && ((n >= 2 && b[n - 2] == b',') || (n >= 3 && b[n - 3] == b','));
    let (mut whole, mut frac, mut digits, mut in_frac) = (0i64, 0i64, 0, false);
    for c in t.chars() {
        match c {
            '0'..='9' if in_frac => {
                if digits == 2 {
                    return None;
                }
                frac = frac * 10 + (c as i64 - '0' as i64);
                digits += 1;
            }
            '0'..='9' => {
                whole = whole * 10 + (c as i64 - '0' as i64);
                if whole * 100 > MONEY_MAX {
                    return None;
                }
            }
            '.' if !in_frac => in_frac = true,
            ',' if comma_decimal => in_frac = true,
            ',' if !in_frac => {}
            _ => return None,
        }
    }
    if digits == 1 {
        frac *= 10;
    }
    Some(whole * 100 + frac)
}

/// "1234.50": as the file keeps it.
pub fn plain_money(v: i64) -> String {
    format!("{}.{:02}", v / 100, v % 100)
}

/// "1,234.50".
pub fn money(v: i64) -> String {
    let whole = (v / 100).to_string();
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}.{:02}", out, v % 100)
}

/// A whole number of pieces, 0 or more.
pub fn parse_quantity(s: &str) -> Option<i32> {
    s.trim().parse::<i32>().ok().filter(|q| (0..=QTY_MAX).contains(q))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    /// The file's other columns, by name, in its order.
    pub extra_columns: Vec<String>,
    /// The file has the barcode column (else it is written only once an item has one).
    pub barcode_column: bool,
    pub items: Vec<Item>,
}

impl Inventory {
    pub fn parse(text: &str) -> Inventory {
        let mut lines = text.lines().map(|l| l.trim_end_matches('\r')).filter(|l| !l.trim().is_empty()).peekable();
        let mut inv = Inventory::default();
        // where each of the file's columns goes: one of ours by index, or an extra one
        let mut map: Vec<Result<usize, usize>> = (0..COLUMNS.len()).map(Ok).collect();
        let mut bare = true;
        if let Some(first) = lines.peek() {
            let head: Vec<String> = csv_fields(first).iter().map(|h| fold(h.trim())).collect();
            if head.iter().any(|h| h == "name") {
                lines.next();
                bare = false;
                inv.barcode_column = head.iter().any(|h| h == "barcode");
                map = head
                    .iter()
                    .map(|h| match COLUMNS.iter().position(|c| c == h) {
                        Some(i) => Ok(i),
                        None => {
                            inv.extra_columns.push(h.clone());
                            Err(inv.extra_columns.len() - 1)
                        }
                    })
                    .collect();
            }
        }
        for line in lines {
            let fields = csv_fields(line);
            let mut it = Item { extra: alloc::vec![String::new(); inv.extra_columns.len()], ..Item::default() };
            for (k, f) in fields.into_iter().enumerate() {
                match map.get(k) {
                    Some(Ok(i)) => set_column(&mut it, *i, f.trim()),
                    Some(Err(e)) => it.extra[*e] = f,
                    None => {}
                }
            }
            if it.name.trim().is_empty() {
                continue;
            }
            inv.items.push(it);
        }
        if bare {
            inv.barcode_column = inv.items.iter().any(|i| !i.barcode.is_empty());
        }
        // every item gets an ID of its own
        for i in 0..inv.items.len() {
            let taken = inv.items[i].id.len() != 8
                || !inv.items[i].id.chars().all(|c| c.is_ascii_hexdigit())
                || inv.items[..i].iter().any(|o| o.id == inv.items[i].id);
            if taken {
                inv.items[i].id = inv.new_id(i as u32);
            }
        }
        inv
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let codes = self.barcode_column || self.items.iter().any(|i| !i.barcode.is_empty());
        let ours = if codes { COLUMNS.len() } else { COLUMNS.len() - 1 };
        let head: Vec<String> =
            COLUMNS[..ours].iter().map(|c| c.to_string()).chain(self.extra_columns.iter().map(|c| csv_field(c))).collect();
        out.push_str(&head.join(","));
        out.push('\n');
        let opt = |v: Option<i32>| v.map_or(String::new(), |v| v.to_string());
        let day = |v: Option<i32>| v.map_or(String::new(), iso);
        for it in &self.items {
            let mut f = alloc::vec![
                csv_field(&it.id),
                csv_field(&it.name),
                it.quantity.to_string(),
                opt(it.low),
                csv_field(&it.place),
                csv_field(&it.category),
                it.value.map_or(String::new(), plain_money),
                day(it.bought),
                day(it.warranty),
                csv_field(&it.serial),
                csv_field(&it.note),
            ];
            if codes {
                f.push(csv_field(&it.barcode));
            }
            for k in 0..self.extra_columns.len() {
                f.push(csv_field(it.extra.get(k).map_or("", |s| s.as_str())));
            }
            out.push_str(&f.join(","));
            out.push('\n');
        }
        out
    }

    /// An ID no item has, made from `seed` (the time, say).
    pub fn new_id(&self, seed: u32) -> String {
        let mut x = seed.wrapping_mul(2_654_435_761).wrapping_add(0x9e37_79b9);
        loop {
            let id = format!("{:08x}", x);
            if !self.items.iter().any(|i| i.id == id) {
                return id;
            }
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        }
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.items.iter().position(|i| i.id == id)
    }

    /// The items with this barcode (a UPC-A and its EAN-13 with a 0 in front are the same).
    pub fn with_barcode(&self, code: &str) -> Vec<usize> {
        let key = barcode_key(code);
        if key.is_empty() {
            return Vec::new();
        }
        (0..self.items.len()).filter(|&k| barcode_key(&self.items[k].barcode) == key).collect()
    }

    /// Sorted by name.
    pub fn sort(&mut self) {
        self.items.sort_by_cached_key(|i| fold(&i.name));
    }

    /// The places used, sorted; the same name in other cases once, as first written.
    pub fn places(&self) -> Vec<String> {
        names(self.items.iter().map(|i| i.place.as_str()))
    }

    pub fn categories(&self) -> Vec<String> {
        names(self.items.iter().map(|i| i.category.as_str()))
    }

    /// The items to show: in a view, matching a search, by their places in the list.
    pub fn shown(&self, view: &View, query: &str, today: i32) -> Vec<usize> {
        let mut out: Vec<usize> = (0..self.items.len())
            .filter(|&k| {
                let i = &self.items[k];
                let in_view = match view {
                    View::All => true,
                    View::Low => i.is_low(),
                    View::Warranty => i.warranty_left(today).is_some_and(|d| d >= -WARRANTY_PAST),
                    View::Place(p) => fold(&i.place) == fold(p),
                    View::Category(c) => fold(&i.category) == fold(c),
                };
                in_view && i.matches(query)
            })
            .collect();
        if *view == View::Warranty {
            out.sort_by_key(|&k| self.items[k].warranty);
        }
        out
    }

    /// Pieces counted and their worth: everything, then each place.
    pub fn totals(&self) -> (Total, Vec<(String, Total)>) {
        let mut all = Total::default();
        let mut by: Vec<(String, Total)> = self.places().into_iter().map(|p| (p, Total::default())).collect();
        for i in &self.items {
            all.add(i);
            if let Some(t) = by.iter_mut().find(|(p, _)| fold(p) == fold(&i.place)) {
                t.1.add(i);
            }
        }
        (all, by)
    }

    /// The running-low items as shopping-list lines: "Paper towels (1 left)".
    pub fn shopping(&self) -> Vec<String> {
        self.items
            .iter()
            .filter(|i| i.is_low())
            .map(|i| if i.quantity == 0 { format!("{} (none left)", i.name) } else { format!("{} ({} left)", i.name, i.quantity) })
            .collect()
    }
}

/// How long after a warranty ends it is still listed in the Warranties view.
pub const WARRANTY_PAST: i32 = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Total {
    /// Different things.
    pub items: usize,
    /// Pieces of them.
    pub pieces: i64,
    pub worth: i64,
}

impl Total {
    fn add(&mut self, i: &Item) {
        self.items += 1;
        self.pieces += i.quantity.max(0) as i64;
        self.worth = self.worth.saturating_add(i.worth());
    }
}

/// What the list shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    All,
    Low,
    /// Warranties ending, and ended in the last month, soonest first.
    Warranty,
    Place(String),
    Category(String),
}

fn names<'a>(it: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in it {
        let n = n.trim();
        if !n.is_empty() && !out.iter().any(|o| fold(o) == fold(n)) {
            out.push(n.to_string());
        }
    }
    out.sort_by_cached_key(|n| fold(n));
    out
}

fn set_column(it: &mut Item, i: usize, f: &str) {
    match COLUMNS[i] {
        "id" => it.id = f.to_ascii_lowercase(),
        "name" => it.name = f.to_string(),
        "quantity" => it.quantity = parse_quantity(f).unwrap_or(if f.is_empty() { 1 } else { 0 }),
        "low" => it.low = parse_quantity(f),
        "place" => it.place = f.to_string(),
        "category" => it.category = f.to_string(),
        "value" => it.value = parse_money(f),
        "bought" => it.bought = parse_day(f),
        "warranty" => it.warranty = parse_day(f),
        "serial" => it.serial = f.to_string(),
        "barcode" => it.barcode = barcode_key(f),
        _ => it.note = f.to_string(),
    }
}

/// A barcode as kept and compared: its digits only (a spreadsheet may have spaced them or
/// turned them into a number), a UPC-A's 12 given the 0 in front that makes its EAN-13.
pub fn barcode_key(s: &str) -> String {
    let s = match s.split_once('.') {
        Some((whole, frac)) if frac.chars().all(|c| c == '0') => whole,
        _ => s,
    };
    let d: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if d.len() == 12 {
        format!("0{}", d)
    } else {
        d
    }
}

/// A warranty's time left in words: "ends today", "12 days left", "ended 3 days ago".
pub fn warranty_words(left: i32) -> String {
    match left {
        0 => "ends today".to_string(),
        1 => "1 day left".to_string(),
        -1 => "ended yesterday".to_string(),
        d if d > 0 => format!("{} days left", d),
        d => format!("ended {} days ago", -d),
    }
}
