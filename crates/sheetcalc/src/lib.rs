//! Spreadsheets for the Almanac's Sheets app, without device calls, so it is tested on the
//! PC (`cargo test` here; tests/run.sh runs it).
//!
//! A sheet is a CSV file: each cell keeps the text the user typed. A cell starting with `=`
//! is a formula, worked out when shown and kept as typed, so the file stays plain CSV that
//! other programs read (they see the formulas as text):
//!
//! - numbers, `"text"`, cells (`B3`, `$B$3`) and ranges (`A1:B10`, for functions)
//! - `+ - * / ^`, `&` joins text, comparisons `= <> < > <= >=` give 1 or 0
//! - SUM, AVERAGE, MIN, MAX, COUNT, COUNTA, ROUND, ABS, INT, SQRT, IF, AND, OR, NOT, LEN
//! - errors: `#REF!`, `#DIV/0!`, `#NAME?`, `#VALUE!`, `#CYCLE!`, `#ERROR!` (bad formula)
//!
//! Inserting or deleting rows and columns moves the references in every formula, as a
//! spreadsheet does; sorting takes a row's formulas with it (relative rows follow).
#![no_std]

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const MAX_ROWS: usize = 5000;
pub const MAX_COLS: usize = 52;

// ---- CSV ----

/// The separator a CSV file uses: the most common of `,` `;` and tab in its first line.
pub fn guess_separator(text: &str) -> char {
    let first = text.lines().next().unwrap_or("");
    let count = |c| first.chars().filter(|x| *x == c).count();
    let (comma, semi, tab) = (count(','), count(';'), count('\t'));
    if tab > comma && tab >= semi {
        '\t'
    } else if semi > comma {
        ';'
    } else {
        ','
    }
}

/// Rows of cells from CSV text (RFC 4180: quoted cells may hold separators, quotes as
/// `""` and line breaks).
pub fn parse_csv(text: &str, sep: char) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        any = true;
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
        } else if c == '"' && cell.is_empty() {
            quoted = true;
        } else if c == sep {
            row.push(core::mem::take(&mut cell));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(core::mem::take(&mut cell));
            rows.push(core::mem::take(&mut row));
            any = false;
        } else {
            cell.push(c);
        }
    }
    if any {
        row.push(cell);
        rows.push(row);
    }
    rows
}

fn csv_cell(s: &str, sep: char) -> String {
    if s.contains([sep, '"', '\n', '\r']) || s.starts_with(' ') || s.ends_with(' ') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

// ---- Cell names ----

/// A column's letters: 0 = A, 25 = Z, 26 = AA.
pub fn col_name(c: usize) -> String {
    let mut s = String::new();
    let mut n = c + 1;
    while n > 0 {
        let r = (n - 1) % 26;
        s.insert(0, (b'A' + r as u8) as char);
        n = (n - 1) / 26;
    }
    s
}

/// "B3" for row 2, column 1 (both from 0).
pub fn cell_name(r: usize, c: usize) -> String {
    format!("{}{}", col_name(c), r + 1)
}

/// A reference's parts at the start of `s`: (row, col, row fixed, col fixed, its length).
fn parse_ref(s: &[u8]) -> Option<(usize, usize, bool, bool, usize)> {
    let mut i = 0;
    let cfix = s.first() == Some(&b'$');
    if cfix {
        i += 1;
    }
    let cs = i;
    let mut col = 0usize;
    while i < s.len() && s[i].is_ascii_alphabetic() && i - cs < 3 {
        col = col * 26 + (s[i].to_ascii_uppercase() - b'A' + 1) as usize;
        i += 1;
    }
    if i == cs || (i < s.len() && s[i].is_ascii_alphabetic()) {
        return None;
    }
    let rfix = s.get(i) == Some(&b'$');
    if rfix {
        i += 1;
    }
    let rs = i;
    let mut row = 0usize;
    while i < s.len() && s[i].is_ascii_digit() && i - rs < 6 {
        row = row * 10 + (s[i] - b'0') as usize;
        i += 1;
    }
    if i == rs || row == 0 || (i < s.len() && (s[i].is_ascii_alphanumeric() || s[i] == b'_' || s[i] == b'(')) {
        return None;
    }
    Some((row - 1, col - 1, rfix, cfix, i))
}

/// A cell named like "B3" (for Go To).
pub fn parse_cell_name(s: &str) -> Option<(usize, usize)> {
    let s = s.trim();
    let (r, c, _, _, n) = parse_ref(s.as_bytes())?;
    (n == s.len()).then_some((r, c))
}

fn ref_text(r: usize, c: usize, rfix: bool, cfix: bool) -> String {
    format!("{}{}{}{}", if cfix { "$" } else { "" }, col_name(c), if rfix { "$" } else { "" }, r + 1)
}

// ---- Values ----

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Empty,
    Num(f64),
    Text(String),
    Err(&'static str),
}

impl Value {
    /// The value as shown in a cell.
    pub fn show(&self) -> String {
        match self {
            Value::Empty => String::new(),
            Value::Num(n) => fmt_num(*n),
            Value::Text(t) => t.clone(),
            Value::Err(e) => e.to_string(),
        }
    }

    pub fn is_num(&self) -> bool {
        matches!(self, Value::Num(_))
    }

    fn num(&self) -> Result<f64, &'static str> {
        match self {
            Value::Empty => Ok(0.0),
            Value::Num(n) => Ok(*n),
            Value::Text(t) => number(t).ok_or("#VALUE!"),
            Value::Err(e) => Err(e),
        }
    }

    fn text(&self) -> Result<String, &'static str> {
        match self {
            Value::Err(e) => Err(e),
            v => Ok(v.show()),
        }
    }
}

/// A number written in a cell: digits with an optional sign, point and exponent; spaces
/// around it are allowed.
pub fn number(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b)) {
        return None;
    }
    if !s.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<f64>().ok()
}

/// A number as shown: whole numbers as they are, others to 10 significant digits.
pub fn fmt_num(n: f64) -> String {
    if !n.is_finite() {
        return "#VALUE!".to_string();
    }
    if n == 0.0 {
        return "0".to_string();
    }
    let a = libm::fabs(n);
    if !(1e-6..1e15).contains(&a) {
        return format!("{:e}", n);
    }
    if n == libm::trunc(n) {
        return format!("{}", n as i64);
    }
    let e = libm::floor(libm::log10(a)) as i32;
    let scale = libm::pow(10.0, (9 - e) as f64);
    let r = libm::round(n * scale) / scale;
    format!("{}", r)
}

// ---- The sheet ----

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub rows: Vec<Vec<String>>,
}

impl Sheet {
    pub fn from_csv(text: &str, sep: char) -> Sheet {
        let mut rows = parse_csv(text, sep);
        rows.truncate(MAX_ROWS);
        for r in &mut rows {
            r.truncate(MAX_COLS);
        }
        let mut s = Sheet { rows };
        s.trim();
        s
    }

    /// The sheet as CSV: every row as wide as the widest, lines ending in CR LF.
    pub fn to_csv(&self, sep: char) -> String {
        let w = self.width();
        let mut out = String::new();
        for r in &self.rows {
            let cells: Vec<String> = (0..w).map(|c| csv_cell(r.get(c).map_or("", |s| s.as_str()), sep)).collect();
            out += &cells.join(&sep.to_string());
            out += "\r\n";
        }
        out
    }

    pub fn height(&self) -> usize {
        self.rows.len()
    }

    pub fn width(&self) -> usize {
        self.rows.iter().map(|r| r.len()).max().unwrap_or(0)
    }

    /// The text typed in a cell ("" outside the sheet).
    pub fn get(&self, r: usize, c: usize) -> &str {
        self.rows.get(r).and_then(|row| row.get(c)).map_or("", |s| s.as_str())
    }

    pub fn set(&mut self, r: usize, c: usize, text: &str) {
        if r >= MAX_ROWS || c >= MAX_COLS {
            return;
        }
        if text.is_empty() && self.get(r, c).is_empty() {
            return;
        }
        while self.rows.len() <= r {
            self.rows.push(Vec::new());
        }
        let row = &mut self.rows[r];
        while row.len() <= c {
            row.push(String::new());
        }
        row[c] = text.to_string();
        self.trim();
    }

    /// Drops empty cells at the ends of rows and empty rows at the end.
    fn trim(&mut self) {
        for r in &mut self.rows {
            while r.last().is_some_and(|s| s.is_empty()) {
                r.pop();
            }
        }
        while self.rows.last().is_some_and(|r| r.is_empty()) {
            self.rows.pop();
        }
    }

    fn rewrite_formulas(&mut self, f: impl Fn(&str) -> String) {
        for row in &mut self.rows {
            for cell in row.iter_mut() {
                if cell.starts_with('=') {
                    *cell = f(cell);
                }
            }
        }
    }

    /// A new empty row before row `at`.
    pub fn insert_row(&mut self, at: usize) {
        if at < self.rows.len() {
            self.rows.insert(at, Vec::new());
        }
        self.rewrite_formulas(|f| shift_refs(f, true, at, 1));
        self.rows.truncate(MAX_ROWS);
        self.trim();
    }

    pub fn delete_row(&mut self, at: usize) {
        if at < self.rows.len() {
            self.rows.remove(at);
        }
        self.rewrite_formulas(|f| shift_refs(f, true, at, -1));
        self.trim();
    }

    /// A new empty column before column `at`.
    pub fn insert_col(&mut self, at: usize) {
        for r in &mut self.rows {
            if at < r.len() {
                r.insert(at, String::new());
                r.truncate(MAX_COLS);
            }
        }
        self.rewrite_formulas(|f| shift_refs(f, false, at, 1));
        self.trim();
    }

    pub fn delete_col(&mut self, at: usize) {
        for r in &mut self.rows {
            if at < r.len() {
                r.remove(at);
            }
        }
        self.rewrite_formulas(|f| shift_refs(f, false, at, -1));
        self.trim();
    }

    /// Sorts the rows from row `from` on by column `col`'s values: numbers first, then
    /// text (case ignored), empty cells last either way.
    pub fn sort(&mut self, col: usize, desc: bool, from: usize) {
        if from >= self.rows.len() {
            return;
        }
        let mut calc = Calc::new(self);
        let keys: Vec<Value> = (from..self.rows.len()).map(|r| calc.value(r, col)).collect();
        let mut order: Vec<usize> = (0..keys.len()).collect();
        order.sort_by(|a, b| {
            use core::cmp::Ordering::*;
            let rank = |v: &Value| match v {
                Value::Num(_) => 0,
                Value::Text(_) => 1,
                Value::Err(_) => 2,
                Value::Empty => 3,
            };
            let (x, y) = (&keys[*a], &keys[*b]);
            let (rx, ry) = (rank(x), rank(y));
            if rx == 3 || ry == 3 || rx != ry {
                return rx.cmp(&ry); // empty last, whichever way
            }
            let o = match (x, y) {
                (Value::Num(p), Value::Num(q)) => p.partial_cmp(q).unwrap_or(Equal),
                _ => x.show().to_lowercase().cmp(&y.show().to_lowercase()),
            };
            if desc {
                o.reverse()
            } else {
                o
            }
        });
        let old: Vec<Vec<String>> = self.rows.drain(from..).collect();
        for (to, i) in order.into_iter().enumerate() {
            // a row's formulas move with it: their relative row references follow
            let dr = to as i32 - i as i32;
            let row = old[i].iter().map(|c| if c.starts_with('=') && dr != 0 { move_rows(c, dr) } else { c.clone() }).collect();
            self.rows.push(row);
        }
        self.trim();
    }
}

/// A formula with its references moved for `delta` rows (`rows`) or columns inserted
/// (+1) or deleted (-1) at `at`. References to a deleted cell become `#REF!`.
pub fn shift_refs(f: &str, rows: bool, at: usize, delta: i32) -> String {
    let b = f.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    let moved = |n: usize, end: Option<bool>| -> Option<usize> {
        // end: None for a single cell, Some(false) for a range's start, Some(true) its end
        if delta > 0 {
            Some(if n >= at { n + 1 } else { n })
        } else if n > at {
            Some(n - 1)
        } else if n == at {
            match end {
                None => None,
                Some(false) => Some(n),
                Some(true) => n.checked_sub(1),
            }
        } else {
            Some(n)
        }
    };
    while i < b.len() {
        let c = b[i];
        if c == b'"' {
            // a string: copied as it is
            let start = i;
            i += 1;
            while i < b.len() {
                if b[i] == b'"' {
                    if b.get(i + 1) == Some(&b'"') {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            out += &f[start..i];
            continue;
        }
        let after_word = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        if !after_word {
            if let Some((r, c0, rf, cf, n)) = parse_ref(&b[i..]) {
                // a range?
                let range = if b.get(i + n) == Some(&b':') { parse_ref(&b[i + n + 1..]) } else { None };
                if let Some((r2, c2, rf2, cf2, n2)) = range {
                    let (a0, a1) = if rows { (r, r2) } else { (c0, c2) };
                    let (s0, s1) = (a0.min(a1), a0.max(a1));
                    match (moved(s0, Some(false)), moved(s1, Some(true))) {
                        (Some(x), Some(y)) if x <= y => {
                            let (x, y) = if a0 <= a1 { (x, y) } else { (y, x) };
                            let (ra, ca, rb, cb) = if rows { (x, c0, y, c2) } else { (r, x, r2, y) };
                            out += &ref_text(ra, ca, rf, cf);
                            out.push(':');
                            out += &ref_text(rb, cb, rf2, cf2);
                        }
                        _ => out += "#REF!",
                    }
                    i += n + 1 + n2;
                } else {
                    match moved(if rows { r } else { c0 }, None) {
                        Some(x) => out += &if rows { ref_text(x, c0, rf, cf) } else { ref_text(r, x, rf, cf) },
                        None => out += "#REF!",
                    }
                    i += n;
                }
                continue;
            }
        }
        let ch = f[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// A formula moved `dr` rows down (up if negative): its row references without `$` move
/// with it, as when a sorted row takes its formulas along. Off the top: `#REF!`.
pub fn move_rows(f: &str, dr: i32) -> String {
    let b = f.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'"' {
            let start = i;
            i += 1;
            while i < b.len() {
                if b[i] == b'"' {
                    if b.get(i + 1) == Some(&b'"') {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            out += &f[start..i];
            continue;
        }
        let after_word = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        if !after_word {
            if let Some((r, c, rf, cf, n)) = parse_ref(&b[i..]) {
                let nr = if rf { Some(r as i64) } else { Some(r as i64 + dr as i64) };
                match nr {
                    Some(x) if x >= 0 => out += &ref_text(x as usize, c, rf, cf),
                    _ => out += "#REF!",
                }
                i += n;
                continue;
            }
        }
        let ch = f[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

// ---- Working out formulas ----

/// Works out cells, remembering what it found: make a new one after every change.
pub struct Calc<'a> {
    sheet: &'a Sheet,
    done: BTreeMap<(usize, usize), Value>,
    busy: BTreeSet<(usize, usize)>,
}

enum Arg {
    V(Value),
    Range(usize, usize, usize, usize),
}

impl<'a> Calc<'a> {
    pub fn new(sheet: &'a Sheet) -> Calc<'a> {
        Calc { sheet, done: BTreeMap::new(), busy: BTreeSet::new() }
    }

    /// A cell's value.
    pub fn value(&mut self, r: usize, c: usize) -> Value {
        if let Some(v) = self.done.get(&(r, c)) {
            return v.clone();
        }
        let raw = self.sheet.get(r, c);
        let v = if let Some(f) = raw.strip_prefix('=') {
            if !self.busy.insert((r, c)) || self.busy.len() > 200 {
                return Value::Err("#CYCLE!");
            }
            let f = f.to_string();
            let mut p = Parser { s: f.as_bytes(), i: 0, calc: self };
            let v = match p.expr() {
                Ok(Arg::V(v)) => {
                    p.space();
                    if p.i < p.s.len() {
                        Value::Err("#ERROR!")
                    } else {
                        v
                    }
                }
                Ok(Arg::Range(r0, c0, ..)) if p.i >= p.s.len() => {
                    // a lone range: its first cell
                    p.calc.value(r0, c0)
                }
                Ok(_) => Value::Err("#ERROR!"),
                Err(e) => Value::Err(e),
            };
            self.busy.remove(&(r, c));
            v
        } else if raw.is_empty() {
            Value::Empty
        } else if let Some(n) = number(raw) {
            Value::Num(n)
        } else {
            Value::Text(raw.to_string())
        };
        self.done.insert((r, c), v.clone());
        v
    }
}

struct Parser<'p, 'a> {
    s: &'p [u8],
    i: usize,
    calc: &'p mut Calc<'a>,
}

type R<T> = Result<T, &'static str>;

impl Parser<'_, '_> {
    fn space(&mut self) {
        while self.s.get(self.i) == Some(&b' ') {
            self.i += 1;
        }
    }

    fn eat(&mut self, t: &str) -> bool {
        self.space();
        if self.s[self.i..].starts_with(t.as_bytes()) {
            self.i += t.len();
            true
        } else {
            false
        }
    }

    fn val(&mut self, a: Arg) -> R<Value> {
        match a {
            Arg::V(Value::Err(e)) => Err(e),
            Arg::V(v) => Ok(v),
            Arg::Range(..) => Err("#VALUE!"),
        }
    }

    fn expr(&mut self) -> R<Arg> {
        let a = self.concat()?;
        for (op, k) in [("<>", 0), ("<=", 1), (">=", 2), ("=", 3), ("<", 4), (">", 5)] {
            if self.eat(op) {
                let x = self.val(a)?;
                let b = self.concat()?;
                let y = self.val(b)?;
                let o = match (x.num(), y.num()) {
                    (Ok(p), Ok(q)) if !matches!((&x, &y), (Value::Text(_), _) | (_, Value::Text(_))) => p.partial_cmp(&q),
                    _ => Some(x.show().to_lowercase().cmp(&y.show().to_lowercase())),
                };
                use core::cmp::Ordering::*;
                let t = match (k, o) {
                    (0, o) => o != Some(Equal),
                    (1, o) => matches!(o, Some(Less | Equal)),
                    (2, o) => matches!(o, Some(Greater | Equal)),
                    (3, o) => o == Some(Equal),
                    (4, o) => o == Some(Less),
                    (_, o) => o == Some(Greater),
                };
                return Ok(Arg::V(Value::Num(if t { 1.0 } else { 0.0 })));
            }
        }
        Ok(a)
    }

    fn concat(&mut self) -> R<Arg> {
        let mut a = self.additive()?;
        while self.eat("&") {
            let x = self.val(a)?.text()?;
            let b = self.additive()?;
            let y = self.val(b)?.text()?;
            a = Arg::V(Value::Text(x + &y));
        }
        Ok(a)
    }

    fn additive(&mut self) -> R<Arg> {
        let mut a = self.term()?;
        loop {
            let plus = if self.eat("+") {
                true
            } else if self.eat("-") {
                false
            } else {
                return Ok(a);
            };
            let x = self.val(a)?.num()?;
            let b = self.term()?;
            let y = self.val(b)?.num()?;
            a = Arg::V(Value::Num(if plus { x + y } else { x - y }));
        }
    }

    fn term(&mut self) -> R<Arg> {
        let mut a = self.power()?;
        loop {
            let times = if self.eat("*") {
                true
            } else if self.eat("/") {
                false
            } else {
                return Ok(a);
            };
            let x = self.val(a)?.num()?;
            let b = self.power()?;
            let y = self.val(b)?.num()?;
            if !times && y == 0.0 {
                return Err("#DIV/0!");
            }
            a = Arg::V(Value::Num(if times { x * y } else { x / y }));
        }
    }

    fn power(&mut self) -> R<Arg> {
        let mut a = self.unary()?;
        while self.eat("^") {
            let x = self.val(a)?.num()?;
            let b = self.unary()?;
            let y = self.val(b)?.num()?;
            let p = libm::pow(x, y);
            if !p.is_finite() {
                return Err("#VALUE!");
            }
            a = Arg::V(Value::Num(p));
        }
        Ok(a)
    }

    fn unary(&mut self) -> R<Arg> {
        if self.eat("-") {
            let a = self.unary()?;
            return Ok(Arg::V(Value::Num(-self.val(a)?.num()?)));
        }
        if self.eat("+") {
            return self.unary();
        }
        self.primary()
    }

    fn primary(&mut self) -> R<Arg> {
        self.space();
        let s = self.s;
        let Some(&c) = s.get(self.i) else { return Err("#ERROR!") };
        if c == b'(' {
            self.i += 1;
            let a = self.expr()?;
            if !self.eat(")") {
                return Err("#ERROR!");
            }
            return Ok(a);
        }
        if c == b'"' {
            let mut t = String::new();
            self.i += 1;
            loop {
                match s.get(self.i) {
                    None => return Err("#ERROR!"),
                    Some(b'"') if s.get(self.i + 1) == Some(&b'"') => {
                        t.push('"');
                        self.i += 2;
                    }
                    Some(b'"') => {
                        self.i += 1;
                        break;
                    }
                    Some(_) => {
                        let ch = core::str::from_utf8(&s[self.i..]).ok().and_then(|x| x.chars().next()).ok_or("#ERROR!")?;
                        t.push(ch);
                        self.i += ch.len_utf8();
                    }
                }
            }
            return Ok(Arg::V(Value::Text(t)));
        }
        if c.is_ascii_digit() || c == b'.' {
            let st = self.i;
            while self.i < s.len() && (s[self.i].is_ascii_digit() || s[self.i] == b'.') {
                self.i += 1;
            }
            if self.i < s.len() && (s[self.i] == b'e' || s[self.i] == b'E') {
                let save = self.i;
                self.i += 1;
                if self.i < s.len() && (s[self.i] == b'+' || s[self.i] == b'-') {
                    self.i += 1;
                }
                if self.i < s.len() && s[self.i].is_ascii_digit() {
                    while self.i < s.len() && s[self.i].is_ascii_digit() {
                        self.i += 1;
                    }
                } else {
                    self.i = save;
                }
            }
            let t = core::str::from_utf8(&s[st..self.i]).unwrap_or("");
            return t.parse::<f64>().map(|n| Arg::V(Value::Num(n))).map_err(|_| "#ERROR!");
        }
        if s[self.i..].starts_with(b"#REF!") {
            self.i += 5;
            return Err("#REF!");
        }
        if let Some((r, c0, _, _, n)) = parse_ref(&s[self.i..]) {
            self.i += n;
            if s.get(self.i) == Some(&b':') {
                if let Some((r2, c2, _, _, n2)) = parse_ref(&s[self.i + 1..]) {
                    self.i += 1 + n2;
                    return Ok(Arg::Range(r.min(r2), c0.min(c2), r.max(r2), c0.max(c2)));
                }
                return Err("#ERROR!");
            }
            return Ok(Arg::V(self.calc.value(r, c0)));
        }
        if c.is_ascii_alphabetic() {
            let st = self.i;
            while self.i < s.len() && (s[self.i].is_ascii_alphanumeric() || s[self.i] == b'.') {
                self.i += 1;
            }
            let name = core::str::from_utf8(&s[st..self.i]).unwrap_or("").to_ascii_uppercase();
            if !self.eat("(") {
                return match name.as_str() {
                    "TRUE" => Ok(Arg::V(Value::Num(1.0))),
                    "FALSE" => Ok(Arg::V(Value::Num(0.0))),
                    _ => Err("#NAME?"),
                };
            }
            let mut args = Vec::new();
            if !self.eat(")") {
                loop {
                    args.push(self.expr());
                    if self.eat(")") {
                        break;
                    }
                    if !self.eat(",") && !self.eat(";") {
                        return Err("#ERROR!");
                    }
                }
            }
            return self.call(&name, args).map(Arg::V);
        }
        Err("#ERROR!")
    }

    /// The numbers in the arguments, for SUM and the like: in ranges, only number cells
    /// count; numbers given directly count as numbers.
    fn numbers(&mut self, args: Vec<R<Arg>>) -> R<Vec<f64>> {
        let mut out = Vec::new();
        for a in args {
            match a? {
                Arg::Range(r0, c0, r1, c1) => {
                    let r1 = r1.min(self.calc.sheet.height().saturating_sub(1).max(r0));
                    for r in r0..=r1 {
                        for c in c0..=c1 {
                            match self.calc.value(r, c) {
                                Value::Num(n) => out.push(n),
                                Value::Err(e) => return Err(e),
                                _ => {}
                            }
                        }
                    }
                }
                Arg::V(v) => out.push(self.val(Arg::V(v))?.num()?),
            }
        }
        Ok(out)
    }

    fn one(&mut self, args: Vec<R<Arg>>) -> R<Value> {
        let mut it = args.into_iter();
        match (it.next(), it.next()) {
            (Some(a), None) => {
                let a = a?;
                self.val(a)
            }
            _ => Err("#VALUE!"),
        }
    }

    fn call(&mut self, name: &str, args: Vec<R<Arg>>) -> R<Value> {
        let num = |n: f64| Ok(Value::Num(n));
        match name {
            "SUM" => num(self.numbers(args)?.iter().sum()),
            "AVERAGE" | "AVG" => {
                let v = self.numbers(args)?;
                if v.is_empty() {
                    return Err("#DIV/0!");
                }
                num(v.iter().sum::<f64>() / v.len() as f64)
            }
            "MIN" => num(self.numbers(args)?.into_iter().reduce(f64::min).unwrap_or(0.0)),
            "MAX" => num(self.numbers(args)?.into_iter().reduce(f64::max).unwrap_or(0.0)),
            "COUNT" | "COUNTA" => {
                let mut n = 0;
                for a in args {
                    match a? {
                        Arg::Range(r0, c0, r1, c1) => {
                            let r1 = r1.min(self.calc.sheet.height().saturating_sub(1).max(r0));
                            for r in r0..=r1 {
                                for c in c0..=c1 {
                                    let v = self.calc.value(r, c);
                                    if (name == "COUNT" && v.is_num()) || (name == "COUNTA" && v != Value::Empty) {
                                        n += 1;
                                    }
                                }
                            }
                        }
                        Arg::V(v) => {
                            if (name == "COUNT" && v.is_num()) || (name == "COUNTA" && v != Value::Empty) {
                                n += 1;
                            }
                        }
                    }
                }
                num(n as f64)
            }
            "ROUND" => {
                let mut it = args.into_iter();
                let x = it.next().ok_or("#VALUE!")??;
                let x = self.val(x)?.num()?;
                let d = match it.next() {
                    Some(a) => {
                        let a = a?;
                        self.val(a)?.num()?
                    }
                    None => 0.0,
                };
                let p = libm::pow(10.0, libm::trunc(d));
                num(libm::round(x * p) / p)
            }
            "ABS" => num(libm::fabs(self.one(args)?.num()?)),
            "INT" => num(libm::floor(self.one(args)?.num()?)),
            "SQRT" => {
                let x = self.one(args)?.num()?;
                if x < 0.0 {
                    return Err("#VALUE!");
                }
                num(libm::sqrt(x))
            }
            "LEN" => num(self.one(args)?.text()?.chars().count() as f64),
            "NOT" => num(if self.one(args)?.num()? == 0.0 { 1.0 } else { 0.0 }),
            "AND" | "OR" => {
                let v = self.numbers(args)?;
                let t = if name == "AND" { v.iter().all(|x| *x != 0.0) } else { v.iter().any(|x| *x != 0.0) };
                num(if t { 1.0 } else { 0.0 })
            }
            "IF" => {
                let mut it = args.into_iter();
                let cond = it.next().ok_or("#VALUE!")??;
                let cond = self.val(cond)?.num()? != 0.0;
                let yes = it.next();
                let no = it.next();
                let pick = if cond { yes } else { no };
                match pick {
                    Some(a) => {
                        let a = a?;
                        self.val(a)
                    }
                    None => num(if cond { 1.0 } else { 0.0 }),
                }
            }
            _ => Err("#NAME?"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(csv: &str) -> Sheet {
        Sheet::from_csv(csv, ',')
    }

    fn show(s: &Sheet, cell: &str) -> String {
        let (r, c) = parse_cell_name(cell).unwrap();
        Calc::new(s).value(r, c).show()
    }

    #[test]
    fn csv() {
        let t = "Name,Note\r\n\"Smith, J\",\"said \"\"hi\"\"\"\nTwo,\"line\none\"\n";
        let s = sheet(t);
        assert_eq!(s.rows, [["Name", "Note"], ["Smith, J", "said \"hi\""], ["Two", "line\none"]]);
        assert_eq!(sheet(&s.to_csv(',')), s);
        assert_eq!(guess_separator("a;b;c\n1;2;3"), ';');
        assert_eq!(guess_separator("a\tb"), '\t');
        assert_eq!(guess_separator("a,b"), ',');
        let mut s = Sheet::default();
        s.set(2, 1, "x");
        assert_eq!(s.to_csv(','), ",\r\n,\r\n,x\r\n");
        s.set(2, 1, "");
        assert_eq!(s.height(), 0);
    }

    #[test]
    fn names() {
        assert_eq!(col_name(0), "A");
        assert_eq!(col_name(25), "Z");
        assert_eq!(col_name(26), "AA");
        assert_eq!(cell_name(2, 1), "B3");
        assert_eq!(parse_cell_name("b3"), Some((2, 1)));
        assert_eq!(parse_cell_name("$AA$10"), Some((9, 26)));
        assert_eq!(parse_cell_name("B0"), None);
        assert_eq!(parse_cell_name("SUM"), None);
    }

    #[test]
    fn numbers() {
        assert_eq!(fmt_num(0.1 + 0.2), "0.3");
        assert_eq!(fmt_num(12.0), "12");
        assert_eq!(fmt_num(-2.5), "-2.5");
        assert_eq!(fmt_num(1.0 / 3.0), "0.3333333333");
        assert_eq!(fmt_num(1e20), "1e20");
        assert_eq!(number(" 42 "), Some(42.0));
        assert_eq!(number("1e3"), Some(1000.0));
        assert_eq!(number("12 apples"), None);
        assert_eq!(number("-"), None);
    }

    #[test]
    fn formulas() {
        let s = sheet("Item,Cost,Qty\nPens,1.5,4\nPaper,3,2\nInk,12.25,1\n,=SUM(B2:B4),=B2*C2+B3*C3\n");
        assert_eq!(show(&s, "B5"), "16.75");
        assert_eq!(show(&s, "C5"), "12");
        let mut s = s;
        let f = |s: &mut Sheet, f: &str| {
            s.set(9, 0, f);
            show(s, "A10")
        };
        assert_eq!(f(&mut s, "=1+2*3"), "7");
        assert_eq!(f(&mut s, "=(1+2)*3"), "9");
        assert_eq!(f(&mut s, "=2^3^2"), "64"); // left to right, as spreadsheets do
        assert_eq!(f(&mut s, "=-B2"), "-1.5");
        assert_eq!(f(&mut s, "=AVERAGE(B2:B4)"), "5.583333333");
        assert_eq!(f(&mut s, "=MAX(B2:C4)"), "12.25");
        assert_eq!(f(&mut s, "=MIN(B2:B4, 0.5)"), "0.5");
        assert_eq!(f(&mut s, "=COUNT(A1:C4)"), "6");
        assert_eq!(f(&mut s, "=COUNTA(A1:A4)"), "4");
        assert_eq!(f(&mut s, "=ROUND(B4*1.1, 1)"), "13.5");
        assert_eq!(f(&mut s, "=IF(B4>10, \"dear\", \"cheap\")"), "dear");
        assert_eq!(f(&mut s, "=A2&\" x\"&C2"), "Pens x4");
        assert_eq!(f(&mut s, "=LEN(A3)"), "5");
        assert_eq!(f(&mut s, "=AND(1, B2>1)"), "1");
        assert_eq!(f(&mut s, "=sum(b2:b3)"), "4.5");
        assert_eq!(f(&mut s, "=$B$2+B3"), "4.5");
        assert_eq!(f(&mut s, "=B2+A2"), "#VALUE!");
        assert_eq!(f(&mut s, "=1/0"), "#DIV/0!");
        assert_eq!(f(&mut s, "=FOO(1)"), "#NAME?");
        assert_eq!(f(&mut s, "=1+"), "#ERROR!");
        assert_eq!(f(&mut s, "=(1"), "#ERROR!");
        assert_eq!(f(&mut s, "=A10"), "#CYCLE!");
        assert_eq!(f(&mut s, "=Z99+1"), "1"); // empty cells are 0
        s.set(10, 0, "=A10*2");
        s.set(9, 0, "=B2");
        assert_eq!(show(&s, "A11"), "3");
        s.set(9, 0, "=A11");
        assert_eq!(show(&s, "A11"), "#CYCLE!");
    }

    #[test]
    fn moving() {
        assert_eq!(shift_refs("=A1+B3*SUM(A2:A5)", true, 2, 1), "=A1+B4*SUM(A2:A6)");
        assert_eq!(shift_refs("=A1+B3*SUM(A2:A5)", true, 2, -1), "=A1+#REF!*SUM(A2:A4)");
        assert_eq!(shift_refs("=SUM(A3:A3)", true, 2, -1), "=SUM(#REF!)");
        assert_eq!(shift_refs("=$C$1&\"B2\"", false, 1, 1), "=$D$1&\"B2\"");
        assert_eq!(shift_refs("=SUM(B1:D1)", false, 1, -1), "=SUM(B1:C1)");
        assert_eq!(shift_refs("=LOG10(A1)", true, 0, 1), "=LOG10(A2)");
        let mut s = sheet("1\n2\n3\n=SUM(A1:A3)\n");
        s.insert_row(1);
        assert_eq!(s.get(4, 0), "=SUM(A1:A4)");
        s.set(1, 0, "10");
        assert_eq!(show(&s, "A5"), "16");
        s.delete_row(0);
        assert_eq!(s.get(3, 0), "=SUM(A1:A3)");
        assert_eq!(show(&s, "A4"), "15");
        let mut s = sheet("1,2,=A1+B1\n");
        s.insert_col(1);
        assert_eq!(s.rows[0], ["1", "", "2", "=A1+C1"]);
        s.delete_col(0);
        assert_eq!(s.rows[0], ["", "2", "=#REF!+B1"]);
        assert_eq!(show(&s, "C1"), "#REF!");
    }

    #[test]
    fn sorting() {
        let mut s = sheet("Name,Age\nbo,30\nAl,\ncy,7\nDee,x\n");
        s.sort(0, false, 1);
        assert_eq!(s.rows.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), ["Name", "Al", "bo", "cy", "Dee"]);
        s.sort(1, false, 1);
        assert_eq!(s.rows.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), ["Name", "cy", "bo", "Dee", "Al"]);
        s.sort(1, true, 1);
        assert_eq!(move_rows("=B2*$C$1+SUM(A1:A2)&\"B2\"", 3), "=B5*$C$1+SUM(A4:A5)&\"B2\"");
        assert_eq!(move_rows("=A1", -1), "=#REF!");
        let mut b = sheet("Item,Cost,Qty,Total\nPens,1.5,4,=B2*C2\nInk,12.25,1,=B3*C3\n");
        b.sort(3, true, 1); // by Total, largest first: Ink's formula goes up with it
        assert_eq!(b.rows[1], ["Ink", "12.25", "1", "=B2*C2"]);
        assert_eq!(show(&b, "D2"), "12.25");
        assert_eq!(show(&b, "D3"), "6");
        assert_eq!(s.rows.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), ["Name", "bo", "cy", "Dee", "Al"]);
    }
}
