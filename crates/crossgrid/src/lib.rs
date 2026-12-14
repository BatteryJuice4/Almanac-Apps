//! Crosswords for the Almanac's Crossword app, without device calls, so it is tested on the
//! PC (`cargo test` here; tests/run.sh runs it).
//!
//! - [`Puzzle`]: a crossword read from an `.ipuz` file, the open JSON format for puzzles:
//!   blocks, left-out cells, bars, circles, letters given, clues, and the solution when the
//!   file has one
//! - [`Game`]: the letters written so far and the place, kept as text ([`Game::text`]):
//!   `crossword 1`, `at CELL across|down`, `done N of M` or `done solved`, then a line a row with each square's letter
//!   (`.` empty), then the same rows with what is known about each (`x` wrong, `r` shown)
#![no_std]

extern crate alloc;

pub mod json;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use json::Json;

/// The most squares a side.
pub const SIDE_MAX: usize = 40;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// A letter goes here.
    pub open: bool,
    /// Not part of the grid at all.
    pub void: bool,
    pub label: String,
    pub circle: bool,
    pub bar_left: bool,
    pub bar_top: bool,
    pub given: Option<char>,
    /// The right letter (for a square with several letters, the first).
    pub answer: Option<char>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub across: bool,
    pub label: String,
    pub clue: String,
    pub cells: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Puzzle {
    pub title: String,
    pub author: String,
    pub copyright: String,
    pub w: usize,
    pub h: usize,
    pub cells: Vec<Cell>,
    /// Across by place, then down.
    pub words: Vec<Word>,
}

/// Why a file can't be played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bad {
    /// Not an ipuz file, or a damaged one.
    Format,
    /// An ipuz file of another kind of puzzle.
    NotCrossword,
    TooBig,
}

/// A clue's text: tags out, the common entities decoded.
pub fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(['<', '&']) {
        out += &rest[..i];
        rest = &rest[i..];
        if rest.starts_with('<') {
            // a tag starts with a letter or a slash: "a < b" isn't one
            let tag = rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/');
            match rest.find('>').filter(|_| tag) {
                Some(e) => rest = &rest[e + 1..],
                None => {
                    out.push('<');
                    rest = &rest[1..];
                }
            }
            continue;
        }
        let end = rest.find(';').filter(|e| *e <= 8);
        let c = end.and_then(|e| match &rest[1..e] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            n => n.strip_prefix('#').and_then(|n| n.parse().ok()).and_then(char::from_u32),
        });
        match (c, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out += rest;
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn letter(s: &str) -> Option<char> {
    s.chars().find(|c| !c.is_whitespace()).and_then(|c| c.to_uppercase().next())
}

impl Puzzle {
    pub fn parse(text: &str) -> Result<Puzzle, Bad> {
        // some files are wrapped for web pages: ipuz({...})
        let (a, b) = (text.find('{').ok_or(Bad::Format)?, text.rfind('}').ok_or(Bad::Format)?);
        let j = Json::parse(text.get(a..=b).ok_or(Bad::Format)?).ok_or(Bad::Format)?;
        let kinds = j.get("kind").ok_or(Bad::Format)?;
        let cross = |k: &Json| k.text().is_some_and(|k| k.contains("crossword"));
        if !cross(kinds) && !kinds.arr().iter().any(cross) {
            return Err(Bad::NotCrossword);
        }
        let dim = |k: &str| j.get("dimensions").and_then(|d| d.get(k)).and_then(|n| n.text()).and_then(|n| n.parse::<usize>().ok());
        let (w, h) = (dim("width").ok_or(Bad::Format)?, dim("height").ok_or(Bad::Format)?);
        if w == 0 || h == 0 {
            return Err(Bad::Format);
        }
        if w > SIDE_MAX || h > SIDE_MAX {
            return Err(Bad::TooBig);
        }
        let block = j.get("block").and_then(|b| b.text()).unwrap_or("#");
        let empty = j.get("empty").and_then(|b| b.text()).unwrap_or("0");
        let mut p = Puzzle { w, h, cells: vec![Cell::default(); w * h], ..Default::default() };
        for (k, out) in [("title", &mut p.title), ("author", &mut p.author), ("copyright", &mut p.copyright)] {
            *out = plain(j.get(k).and_then(|v| v.text()).unwrap_or(""));
        }
        let grid = j.get("puzzle").ok_or(Bad::Format)?.arr();
        let (mut right, mut below) = (Vec::new(), Vec::new());
        for i in 0..w * h {
            let c = &mut p.cells[i];
            let v = grid.get(i / w).and_then(|r| r.arr().get(i % w)).unwrap_or(&Json::Null);
            let inner = match v {
                Json::Obj(_) => v.get("cell").unwrap_or(&Json::Null),
                _ => v,
            };
            match inner.text() {
                None => c.void = true,
                Some(t) if t == block => {}
                Some(t) => {
                    c.open = true;
                    if t != empty && t != "0" {
                        c.label = t.to_string();
                    }
                }
            }
            if c.open {
                c.given = v.get("value").and_then(|g| g.text()).and_then(letter);
            }
            let style = match v.get("style") {
                Some(Json::Str(name)) => j.get("styles").and_then(|s| s.get(name)),
                s => s,
            };
            if let Some(s) = style {
                c.circle = s.get("shapebg").and_then(|s| s.text()) == Some("circle");
                let bars = s.get("barred").and_then(|s| s.text()).unwrap_or("");
                c.bar_left = bars.contains('L');
                c.bar_top = bars.contains('T');
                if bars.contains('R') {
                    right.push(i);
                }
                if bars.contains('B') {
                    below.push(i);
                }
            }
        }
        for i in right.into_iter().filter(|i| i % w + 1 < w) {
            p.cells[i + 1].bar_left = true;
        }
        for i in below.into_iter().filter(|i| i / w + 1 < h) {
            p.cells[i + w].bar_top = true;
        }
        if let Some(sol) = j.get("solution") {
            for i in 0..w * h {
                let Some(v) = sol.arr().get(i / w).and_then(|r| r.arr().get(i % w)) else { continue };
                let v = v.get("value").or(v.get("cell")).unwrap_or(v);
                if let (true, Some(t)) = (p.cells[i].open, v.text()) {
                    if t != block && t != empty {
                        p.cells[i].answer = letter(t);
                    }
                }
            }
        }
        if !p.cells.iter().any(|c| c.open) {
            return Err(Bad::Format);
        }
        p.find_words();
        p.read_clues(j.get("clues").unwrap_or(&Json::Null));
        Ok(p)
    }

    /// The square before `i` in a direction, when both are in one word.
    fn before(&self, i: usize, across: bool) -> Option<usize> {
        let c = &self.cells[i];
        let j = if across { (i % self.w > 0 && !c.bar_left).then(|| i - 1) } else { (i >= self.w && !c.bar_top).then(|| i - self.w) }?;
        (c.open && self.cells[j].open).then_some(j)
    }

    fn after(&self, i: usize, across: bool) -> Option<usize> {
        let j = if across { (i % self.w + 1 < self.w).then_some(i + 1) } else { (i + self.w < self.w * self.h).then_some(i + self.w) }?;
        (self.before(j, across) == Some(i)).then_some(j)
    }

    fn find_words(&mut self) {
        let starts = |p: &Puzzle, i: usize, across| p.cells[i].open && p.before(i, across).is_none() && p.after(i, across).is_some();
        if self.cells.iter().all(|c| c.label.is_empty()) {
            let mut n = 0; // a grid without numbers gets the usual ones
            for i in 0..self.cells.len() {
                if starts(self, i, true) || starts(self, i, false) {
                    n += 1;
                    self.cells[i].label = n.to_string();
                }
            }
        }
        for across in [true, false] {
            for i in 0..self.cells.len() {
                if !starts(self, i, across) {
                    continue;
                }
                let mut cells = vec![i];
                while let Some(j) = self.after(cells[cells.len() - 1], across) {
                    cells.push(j);
                }
                self.words.push(Word { across, label: self.cells[i].label.clone(), clue: String::new(), cells });
            }
        }
    }

    fn read_clues(&mut self, clues: &Json) {
        let Json::Obj(lists) = clues else { return };
        for (name, list) in lists {
            let name = name.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
            let across = match name.as_str() {
                "across" => true,
                "down" => false,
                _ => continue,
            };
            for c in list.arr() {
                let (label, text, count) = match c {
                    Json::Arr(a) => (a.first().and_then(|n| n.text()), a.get(1).and_then(|t| t.text()), None),
                    Json::Obj(_) => (
                        c.get("number").or(c.get("label")).and_then(|n| n.text()),
                        c.get("clue").and_then(|t| t.text()),
                        c.get("enumeration").and_then(|t| t.text()),
                    ),
                    _ => (None, c.text(), None),
                };
                let mut clue = plain(text.unwrap_or(""));
                if let Some(n) = count.filter(|n| !clue.ends_with(')') && !n.is_empty()) {
                    clue += &format!(" ({})", n);
                }
                // without a number: the next word that has no clue
                let w = self.words.iter_mut().find(|w| w.across == across && label.map_or(w.clue.is_empty(), |l| w.label == l));
                if let Some(w) = w {
                    w.clue = clue;
                }
            }
        }
    }

    pub fn word_at(&self, cell: usize, across: bool) -> Option<usize> {
        self.words.iter().position(|w| w.across == across && w.cells.contains(&cell))
    }

    pub fn has_solution(&self) -> bool {
        self.cells.iter().all(|c| !c.open || c.answer.is_some())
    }

    pub fn squares(&self) -> usize {
        self.cells.iter().filter(|c| c.open).count()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mark {
    #[default]
    None,
    /// Checked, and not right.
    Wrong,
    /// The app wrote it.
    Shown,
}

/// What a check or a reveal is about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scope {
    Square,
    Word,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Open,
    /// Every square has a letter; whether they are right isn't known, or they aren't.
    Full { wrong: bool },
    Solved,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub letters: Vec<Option<char>>,
    pub marks: Vec<Mark>,
    pub at: usize,
    pub across: bool,
}

/// How far a kept game is, for a list: "Solved", "40%", or nothing.
pub fn progress(kept: &str) -> Option<String> {
    let d = kept.lines().nth(2)?.strip_prefix("done ")?;
    if d == "solved" {
        return Some("Solved".to_string());
    }
    let (n, m) = d.split_once(" of ")?;
    let (n, m): (usize, usize) = (n.parse().ok()?, m.parse().ok()?);
    (m > 0 && n > 0).then(|| format!("{}%", (n * 100 / m).clamp(1, 100)))
}

/// Whether a letter written is the answer. An accent in one of the two is let go: the
/// grids of most languages are filled without them.
fn right(answer: char, c: char) -> bool {
    answer == c || base(answer) == base(c)
}

fn base(c: char) -> char {
    match c {
        '\u{C0}'..='\u{C5}' => 'A',
        '\u{C7}' => 'C',
        '\u{C8}'..='\u{CB}' => 'E',
        '\u{CC}'..='\u{CF}' => 'I',
        '\u{D1}' => 'N',
        '\u{D2}'..='\u{D6}' | '\u{D8}' => 'O',
        '\u{D9}'..='\u{DC}' => 'U',
        '\u{DD}' | '\u{178}' => 'Y',
        c => c,
    }
}

impl Game {
    pub fn new(p: &Puzzle) -> Game {
        let mut g = Game {
            letters: p.cells.iter().map(|c| c.given).collect(),
            marks: vec![Mark::None; p.cells.len()],
            at: p.cells.iter().position(|c| c.open).unwrap_or(0),
            across: true,
        };
        if let Some(w) = p.words.first() {
            (g.at, g.across) = (w.cells[0], w.across);
        }
        g
    }

    pub fn text(&self, p: &Puzzle) -> String {
        let mut s = format!("crossword 1\nat {} {}\n", self.at, if self.across { "across" } else { "down" });
        s += &match self.state(p) {
            State::Solved => "done solved\n".to_string(),
            _ => format!("done {} of {}\n", self.filled(p), p.squares()),
        };
        for r in self.letters.chunks(p.w) {
            s.extend(r.iter().map(|c| c.unwrap_or('.')));
            s.push('\n');
        }
        for r in self.marks.chunks(p.w) {
            s.extend(r.iter().map(|m| match m {
                Mark::None => '.',
                Mark::Wrong => 'x',
                Mark::Shown => 'r',
            }));
            s.push('\n');
        }
        s
    }

    /// A kept game. One that doesn't fit the puzzle (another file with its name) is none.
    pub fn parse(text: &str, p: &Puzzle) -> Option<Game> {
        let mut l = text.lines();
        if l.next()? != "crossword 1" {
            return None;
        }
        let mut at = l.next()?.strip_prefix("at ")?.split(' ');
        let (at, across) = (at.next()?.parse::<usize>().ok()?, at.next()? == "across");
        l.next()?.strip_prefix("done ")?;
        let mut g = Game::new(p);
        let rows: Vec<&str> = l.collect();
        if rows.len() != 2 * p.h || !p.cells.get(at)?.open {
            return None;
        }
        for (r, line) in rows.iter().enumerate() {
            let cs: Vec<char> = line.chars().collect();
            if cs.len() != p.w {
                return None;
            }
            for (x, c) in cs.into_iter().enumerate() {
                let i = r % p.h * p.w + x;
                match (r < p.h, c) {
                    (_, '.') => {}
                    _ if !p.cells[i].open => return None,
                    (true, c) if p.cells[i].given.is_none() => g.letters[i] = Some(c),
                    (false, 'x') => g.marks[i] = Mark::Wrong,
                    (false, 'r') => g.marks[i] = Mark::Shown,
                    _ => {}
                }
            }
        }
        (g.at, g.across) = (at, across);
        g.turn_if_needed(p);
        Some(g)
    }

    /// The word the place is in.
    pub fn word(&self, p: &Puzzle) -> Option<usize> {
        p.word_at(self.at, self.across)
    }

    /// A square in a word of one direction only is read in that one.
    fn turn_if_needed(&mut self, p: &Puzzle) {
        if self.word(p).is_none() && p.word_at(self.at, !self.across).is_some() {
            self.across = !self.across;
        }
    }

    /// A tap: another square, or the other direction on the same one.
    pub fn tap(&mut self, p: &Puzzle, cell: usize) -> bool {
        if !p.cells.get(cell).is_some_and(|c| c.open) {
            return false;
        }
        if cell == self.at {
            return self.turn(p);
        }
        self.at = cell;
        self.turn_if_needed(p);
        true
    }

    pub fn turn(&mut self, p: &Puzzle) -> bool {
        let can = p.word_at(self.at, !self.across).is_some();
        self.across ^= can;
        can
    }

    /// An arrow: along the direction to the next open square, or turning to it first.
    pub fn arrow(&mut self, p: &Puzzle, dx: i32, dy: i32) {
        let across = dx != 0;
        if across != self.across && p.word_at(self.at, across).is_some() {
            self.across = across;
            return;
        }
        let (mut x, mut y) = ((self.at % p.w) as i32 + dx, (self.at / p.w) as i32 + dy);
        while x >= 0 && y >= 0 && x < p.w as i32 && y < p.h as i32 {
            let i = y as usize * p.w + x as usize;
            if p.cells[i].open {
                self.at = i;
                self.turn_if_needed(p);
                return;
            }
            (x, y) = (x + dx, y + dy);
        }
    }

    /// The next (or the one before) word, at its first empty square.
    pub fn next_word(&mut self, p: &Puzzle, back: bool) {
        let n = p.words.len();
        if n == 0 {
            return;
        }
        let k = match self.word(p) {
            Some(k) if back => (k + n - 1) % n,
            Some(k) => (k + 1) % n,
            None => 0,
        };
        self.go(p, k);
    }

    pub fn go(&mut self, p: &Puzzle, word: usize) {
        let Some(w) = p.words.get(word) else { return };
        self.at = w.cells.iter().copied().find(|i| self.letters[*i].is_none()).unwrap_or(w.cells[0]);
        self.across = w.across;
    }

    fn locked(&self, p: &Puzzle, i: usize) -> bool {
        p.cells[i].given.is_some() || self.marks[i] == Mark::Shown
    }

    /// Writes a letter and moves on: to the word's next empty square, or after a square
    /// that had a letter to the very next. False for what can't be written.
    pub fn write(&mut self, p: &Puzzle, c: char) -> bool {
        let Some(c) = c.to_uppercase().next().filter(|c| c.is_alphanumeric()) else { return false };
        let had = self.letters[self.at].is_some();
        if !self.locked(p, self.at) {
            self.letters[self.at] = Some(c);
            self.marks[self.at] = Mark::None;
        }
        if let Some(w) = self.word(p) {
            let cells = &p.words[w].cells;
            let k = cells.iter().position(|i| *i == self.at).unwrap_or(0);
            let next = cells.get(k + 1).copied();
            let empty = cells[k + 1..].iter().copied().find(|i| self.letters[*i].is_none());
            self.at = if had { next } else { empty.or(next) }.unwrap_or(self.at);
        }
        true
    }

    /// Backspace: the square's letter, or the one before when it has none.
    pub fn erase(&mut self, p: &Puzzle) {
        if self.letters[self.at].is_none() || self.locked(p, self.at) {
            let Some(w) = self.word(p) else { return };
            let cells = &p.words[w].cells;
            let k = cells.iter().position(|i| *i == self.at).unwrap_or(0);
            if k == 0 {
                return;
            }
            self.at = cells[k - 1];
        }
        if !self.locked(p, self.at) {
            self.letters[self.at] = None;
            self.marks[self.at] = Mark::None;
        }
    }

    fn scope(&self, p: &Puzzle, s: Scope) -> Vec<usize> {
        match s {
            Scope::Square => vec![self.at],
            Scope::Word => self.word(p).map(|w| p.words[w].cells.clone()).unwrap_or_else(|| vec![self.at]),
            Scope::All => (0..p.cells.len()).filter(|i| p.cells[*i].open).collect(),
        }
    }

    /// Marks the wrong letters; how many there are.
    pub fn check(&mut self, p: &Puzzle, s: Scope) -> usize {
        let mut n = 0;
        for i in self.scope(p, s) {
            if let (Some(a), Some(c)) = (p.cells[i].answer, self.letters[i]) {
                if !right(a, c) && !self.locked(p, i) {
                    self.marks[i] = Mark::Wrong;
                    n += 1;
                }
            }
        }
        n
    }

    /// Writes the right letters where they are missing or wrong.
    pub fn reveal(&mut self, p: &Puzzle, s: Scope) {
        for i in self.scope(p, s) {
            if let Some(a) = p.cells[i].answer {
                if !self.letters[i].is_some_and(|c| right(a, c)) {
                    self.letters[i] = Some(a);
                    self.marks[i] = Mark::Shown;
                } else if self.marks[i] == Mark::Wrong {
                    self.marks[i] = Mark::None;
                }
            }
        }
    }

    pub fn filled(&self, p: &Puzzle) -> usize {
        (0..p.cells.len()).filter(|i| p.cells[*i].open && self.letters[*i].is_some()).count()
    }

    /// Letters the app wrote.
    pub fn shown(&self) -> usize {
        self.marks.iter().filter(|m| **m == Mark::Shown).count()
    }

    pub fn word_full(&self, w: &Word) -> bool {
        w.cells.iter().all(|i| self.letters[*i].is_some())
    }

    pub fn state(&self, p: &Puzzle) -> State {
        if self.filled(p) < p.squares() {
            return State::Open;
        }
        if !p.has_solution() {
            return State::Full { wrong: false };
        }
        let ok = p.cells.iter().zip(&self.letters).all(|(c, l)| match (c.answer, l) {
            (Some(a), Some(l)) if c.open && c.given.is_none() => right(a, *l),
            _ => true,
        });
        if ok {
            State::Solved
        } else {
            State::Full { wrong: true }
        }
    }
}

#[cfg(test)]
mod tests;
