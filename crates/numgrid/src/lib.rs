//! Number puzzles for the Almanac's Number Puzzles, without device calls, so all of it is tested
//! on the PC (`cargo test --release` here; tests/run.sh runs it).
//!
//! Every puzzle is a square of N x N cells in which each row and column has the numbers 1 to N once.
//! Sudoku adds boxes; More or Less adds signs between neighbors, each pointing at the smaller
//! number. The same seed, kind and level always make the same puzzle (`make`): a full square is
//! filled at random and numbers are taken out while plain reasoning still finds the rest, so every
//! puzzle has one answer and never needs a guess. `Solver::step` is that reasoning, one finding at
//! a time; the app's Hint shows it.
//!
//! - Easy: only one number fits a cell, or only one cell takes a number; many numbers given.
//! - Medium: the same with as few given as that allows.
//! - Hard: also pairs of cells that share two numbers, and numbers held to one line of a box
//!   (6 x 6 Sudoku is too small to need that often: there it only has fewer numbers).
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

#[cfg(test)]
mod tests;

/// Random numbers (xorshift); the same seed always gives the same ones.
struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Rng {
        let mut r = Rng((seed.wrapping_mul(2_654_435_769) ^ 0x2545_f491).max(1));
        r.below(2);
        r.below(2);
        r
    }

    fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        ((self.0 as u64 * n as u64) >> 32) as u32
    }

    fn shuffle<T>(&mut self, v: &mut [T]) {
        for k in (1..v.len()).rev() {
            v.swap(k, self.below(k as u32 + 1) as usize);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Boxes 3 x 3.
    Sudoku9,
    /// Boxes 3 wide and 2 high.
    Sudoku6,
    More5,
    More6,
}

pub const KINDS: [Kind; 4] = [Kind::Sudoku9, Kind::Sudoku6, Kind::More5, Kind::More6];

impl Kind {
    pub fn n(self) -> usize {
        match self {
            Kind::Sudoku9 => 9,
            Kind::Sudoku6 | Kind::More6 => 6,
            Kind::More5 => 5,
        }
    }

    /// A box's width and height; None without boxes.
    pub fn boxes(self) -> Option<(usize, usize)> {
        match self {
            Kind::Sudoku9 => Some((3, 3)),
            Kind::Sudoku6 => Some((3, 2)),
            _ => None,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Kind::Sudoku9 => "sudoku9",
            Kind::Sudoku6 => "sudoku6",
            Kind::More5 => "more5",
            Kind::More6 => "more6",
        }
    }
}

/// A sign between two neighbors: `low` has the smaller number.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sign {
    pub low: u8,
    pub high: u8,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Puzzle {
    pub kind: Kind,
    pub level: usize,
    pub seed: u32,
    /// The numbers given, 0 for none, row by row.
    pub given: Vec<u8>,
    pub signs: Vec<Sign>,
    pub answer: Vec<u8>,
}

/// The rows, columns and boxes, as cells.
pub fn units(kind: Kind) -> Vec<Vec<u8>> {
    let n = kind.n();
    let mut v: Vec<Vec<u8>> = Vec::new();
    for a in 0..n {
        v.push((0..n).map(|b| (a * n + b) as u8).collect());
    }
    for a in 0..n {
        v.push((0..n).map(|b| (b * n + a) as u8).collect());
    }
    if let Some((w, h)) = kind.boxes() {
        for k in 0..n {
            let (r, c) = (k / (n / w) * h, k % (n / w) * w);
            v.push((0..n).map(|b| ((r + b / w) * n + c + b % w) as u8).collect());
        }
    }
    v
}

/// What a kind's reasoning goes by: its units, and each line with each box it crosses (both ways).
pub struct Rules {
    units: Vec<Vec<u8>>,
    cross: Vec<Cross>,
}

/// Where units `of` and `with` meet: the cells in both, in `of` only and in `with` only.
struct Cross {
    both: Vec<u8>,
    of: Vec<u8>,
    with: Vec<u8>,
}

impl Rules {
    pub fn new(kind: Kind) -> Rules {
        let units = units(kind);
        let lines = 2 * kind.n();
        let mut cross = Vec::new();
        for (i, u) in units.iter().enumerate() {
            for (j, w) in units.iter().enumerate() {
                let both: Vec<u8> = u.iter().copied().filter(|c| w.contains(c)).collect();
                if (i < lines) != (j < lines) && !both.is_empty() {
                    let rest = |u: &[u8]| u.iter().copied().filter(|c| !both.contains(c)).collect();
                    cross.push(Cross { of: rest(u), with: rest(w), both });
                }
            }
        }
        Rules { units, cross }
    }
}

/// Why a number is sure.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    /// No other number fits the cell.
    OnlyNumber,
    /// No other cell of this row, column or box (an index into `units`) takes the number.
    OnlyCell(usize),
}

/// Reasons from the numbers in a square.
pub struct Solver<'a> {
    rules: &'a Rules,
    signs: &'a [Sign],
    pub cells: Vec<u8>,
    /// What each empty cell may still be: bit v for the number v.
    pub may: Vec<u16>,
}

impl<'a> Solver<'a> {
    pub fn new(n: usize, rules: &'a Rules, signs: &'a [Sign], cells: &[u8]) -> Solver<'a> {
        let mut s = Solver { rules, signs, cells: vec![0; n * n], may: vec![(1 << (n + 1)) - 2; n * n] };
        for (c, v) in cells.iter().enumerate().filter(|c| *c.1 > 0) {
            s.put(c, *v);
        }
        s.compare();
        s
    }

    pub fn put(&mut self, cell: usize, v: u8) {
        self.cells[cell] = v;
        self.may[cell] = 1 << v;
        for u in self.rules.units.iter().filter(|u| u.contains(&(cell as u8))) {
            for &c in u.iter().filter(|c| **c as usize != cell) {
                self.may[c as usize] &= !(1 << v);
            }
        }
    }

    /// What the signs leave: the low cell under the high one's most, the high over the low's least.
    fn compare(&mut self) -> bool {
        let mut any = false;
        let mut again = true;
        while again {
            again = false;
            for s in self.signs {
                let (l, h) = (self.may[s.low as usize], self.may[s.high as usize]);
                if l == 0 || h == 0 {
                    return any;
                }
                let most = 15 - h.leading_zeros();
                let l2 = l & ((1u16 << most) - 1);
                let h2 = h & !((2u16 << l.trailing_zeros()) - 1);
                if (l2, h2) != (l, h) {
                    self.may[s.low as usize] = l2;
                    self.may[s.high as usize] = h2;
                    again = true;
                    any = true;
                }
            }
        }
        any
    }

    /// The next number that is sure without the harder reasoning.
    fn single(&self) -> Option<(usize, u8, Why)> {
        for (k, u) in self.rules.units.iter().enumerate().rev() {
            let (mut once, mut more) = (0u16, 0u16);
            for &c in u {
                let m = self.may[c as usize];
                more |= once & m;
                once |= m;
            }
            let mut only = once & !more;
            while only != 0 {
                let v = only.trailing_zeros() as u8;
                only &= only - 1;
                if let Some(c) = u.iter().find(|c| self.cells[**c as usize] == 0 && self.may[**c as usize] >> v & 1 == 1) {
                    return Some((*c as usize, v, Why::OnlyCell(k)));
                }
            }
        }
        (0..self.cells.len())
            .find(|c| self.cells[*c] == 0 && self.may[*c].count_ones() == 1)
            .map(|c| (c, self.may[c].trailing_zeros() as u8, Why::OnlyNumber))
    }

    /// Two cells of a unit with the same two numbers: the others there lose both. A number whose
    /// cells in one unit all lie in another too: the rest of that one loses it.
    fn narrow(&mut self) -> bool {
        let mut any = false;
        for u in &self.rules.units {
            for (k, &a) in u.iter().enumerate() {
                let m = self.may[a as usize];
                if m.count_ones() != 2 {
                    continue;
                }
                if let Some(&b) = u[k + 1..].iter().find(|b| self.may[**b as usize] == m) {
                    for &c in u.iter().filter(|c| **c != a && **c != b) {
                        any |= self.may[c as usize] & m != 0;
                        self.may[c as usize] &= !m;
                    }
                }
            }
        }
        for x in &self.rules.cross {
            let sum = |v: &[u8]| v.iter().fold(0, |m, c| m | self.may[*c as usize]);
            let here = sum(&x.both) & !sum(&x.of);
            if sum(&x.with) & here != 0 {
                any = true;
                x.with.iter().for_each(|c| self.may[*c as usize] &= !here);
            }
        }
        any
    }

    /// Finds a number that is sure and puts it in; true if it needed the harder reasoning.
    pub fn step(&mut self, hard: bool) -> Option<(usize, u8, Why, bool)> {
        let mut harder = false;
        loop {
            self.compare();
            if let Some((c, v, why)) = self.single() {
                self.put(c, v);
                return Some((c, v, why, harder));
            }
            if !hard || !self.narrow() {
                return None;
            }
            harder = true;
        }
    }

    /// Solves what it can: None when stuck, else whether harder reasoning was needed.
    fn solve(&mut self, hard: bool) -> Option<bool> {
        let mut harder = false;
        while self.cells.contains(&0) {
            harder |= self.step(hard)?.3;
        }
        Some(harder)
    }
}

/// A full square at random.
fn fill(kind: Kind, units: &[Vec<u8>], rng: &mut Rng) -> Vec<u8> {
    fn go(cells: &mut Vec<u8>, may: &[u16], peers: &[Vec<u8>], rng: &mut Rng, tries: &mut u32) -> bool {
        // the cell with the fewest numbers left
        let Some(c) = (0..cells.len()).filter(|c| cells[*c] == 0).min_by_key(|c| may[*c].count_ones()) else { return true };
        let mut vs: Vec<u8> = (1..10).filter(|v| may[c] >> v & 1 == 1).collect();
        rng.shuffle(&mut vs);
        for v in vs {
            *tries += 1;
            if *tries > 2000 {
                return false;
            }
            cells[c] = v;
            let mut next = may.to_vec();
            peers[c].iter().for_each(|p| next[*p as usize] &= !(1 << v));
            if go(cells, &next, peers, rng, tries) {
                return true;
            }
            cells[c] = 0;
        }
        false
    }
    let n = kind.n();
    let peers: Vec<Vec<u8>> = (0..(n * n) as u8)
        .map(|c| {
            let mut v: Vec<u8> = units.iter().filter(|u| u.contains(&c)).flatten().copied().filter(|p| *p != c).collect();
            v.sort_unstable();
            v.dedup();
            v
        })
        .collect();
    loop {
        let mut cells = vec![0; n * n];
        if go(&mut cells, &vec![(1 << (n + 1)) - 2; n * n], &peers, rng, &mut 0) {
            return cells;
        }
    }
}

/// Makes one puzzle's try; the second value says whether it needs the harder reasoning.
fn attempt(kind: Kind, level: usize, rules: &Rules, rng: &mut Rng) -> (Vec<u8>, Vec<Sign>, Vec<u8>, bool) {
    let n = kind.n();
    let answer = fill(kind, &rules.units, rng);
    let hard = level >= 2;
    let mut given = answer.clone();
    let mut signs: Vec<Sign> = Vec::new();
    if kind.boxes().is_none() {
        for c in 0..n * n {
            for d in [(c % n + 1 < n).then_some(c + 1), (c / n + 1 < n).then_some(c + n)].into_iter().flatten() {
                signs.push(if answer[c] < answer[d] { Sign { low: c as u8, high: d as u8 } } else { Sign { low: d as u8, high: c as u8 } });
            }
        }
        // about a third of the places have a sign
        rng.shuffle(&mut signs);
        signs.truncate(n * n * 4 / 10 + 2);
    }
    // how many numbers stay at Easy
    let keep = if level > 0 { 0 } else { match kind {
        Kind::Sudoku9 => 38,
        Kind::Sudoku6 => 16,
        Kind::More5 => 7,
        Kind::More6 => 12,
    } };
    let mut order: Vec<usize> = (0..n * n).collect();
    rng.shuffle(&mut order);
    let mut left = n * n;
    let paired = kind.boxes().is_some();
    // Sudoku's numbers go in pairs across the middle, the customary look; at Hard then one by one
    let turns = order.iter().map(|c| (*c, paired)).chain(order.iter().filter(|_| paired && hard).map(|c| (*c, false)));
    for (c, paired) in turns {
        let pair = if paired { n * n - 1 - c } else { c };
        if given[c] == 0 || left <= keep {
            continue;
        }
        let was = (given[c], given[pair]);
        given[c] = 0;
        given[pair] = 0;
        if Solver::new(n, rules, &signs, &given).solve(hard).is_some() {
            left -= if pair == c { 1 } else { 2 };
        } else {
            given[c] = was.0;
            given[pair] = was.1;
        }
    }
    let harder = Solver::new(n, rules, &signs, &given).solve(hard).unwrap_or(false);
    // signs that are not needed go, at Hard only
    if hard {
        let mut k = 0;
        while k < signs.len() {
            let s = signs.swap_remove(k);
            if Solver::new(n, rules, &signs, &given).solve(hard).is_none() {
                signs.push(s);
                let last = signs.len() - 1;
                signs.swap(k, last);
                k += 1;
            }
        }
    }
    (given, signs, answer, harder)
}

/// Puzzle number `seed` of a kind and level.
pub fn make(kind: Kind, level: usize, seed: u32) -> Puzzle {
    let rules = Rules::new(kind);
    let mut rng = Rng::new(seed.wrapping_mul(16) + level as u32 * 4 + kind as u32);
    let mut tries = 0;
    loop {
        let (given, signs, answer, harder) = attempt(kind, level, &rules, &mut rng);
        tries += 1;
        if level < 2 || harder || tries == if kind == Kind::Sudoku9 { 12 } else { 4 } {
            return Puzzle { kind, level, seed, given, signs, answer };
        }
    }
}

/// A puzzle being solved.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Game {
    pub puzzle: Puzzle,
    pub cells: Vec<u8>,
    /// Small numbers noted in empty cells, as bits.
    pub notes: Vec<u16>,
    /// Hints taken.
    pub hints: u32,
    undo: Vec<Vec<(u8, u8, u16)>>,
}

const UNDOS: usize = 200;

impl Game {
    pub fn new(puzzle: Puzzle) -> Game {
        let n = puzzle.given.len();
        Game { cells: puzzle.given.clone(), notes: vec![0; n], hints: 0, undo: Vec::new(), puzzle }
    }

    pub fn is_given(&self, c: usize) -> bool {
        self.puzzle.given[c] != 0
    }

    fn keep(&mut self, was: Vec<(u8, u8, u16)>) {
        if self.undo.len() >= UNDOS {
            self.undo.remove(0);
        }
        self.undo.push(was);
    }

    /// Writes a number (0: rubs it out) and takes it from the notes it rules out.
    pub fn write(&mut self, c: usize, v: u8) -> bool {
        if self.is_given(c) || v as usize > self.puzzle.kind.n() || (self.cells[c] == v && (v > 0 || self.notes[c] == 0)) {
            return false;
        }
        let mut was = vec![(c as u8, self.cells[c], self.notes[c])];
        self.cells[c] = v;
        self.notes[c] = 0;
        if v > 0 {
            for u in units(self.puzzle.kind).iter().filter(|u| u.contains(&(c as u8))) {
                for &p in u {
                    let p = p as usize;
                    if self.notes[p] >> v & 1 == 1 {
                        was.push((p as u8, self.cells[p], self.notes[p]));
                        self.notes[p] &= !(1 << v);
                    }
                }
            }
        }
        self.keep(was);
        true
    }

    pub fn note(&mut self, c: usize, v: u8) -> bool {
        if self.cells[c] != 0 || v == 0 || v as usize > self.puzzle.kind.n() {
            return false;
        }
        self.keep(vec![(c as u8, 0, self.notes[c])]);
        self.notes[c] ^= 1 << v;
        true
    }

    /// Notes every number the others in its row, column and box leave a cell.
    pub fn note_all(&mut self) {
        let units = units(self.puzzle.kind);
        let mut was = Vec::new();
        for c in 0..self.cells.len() {
            if self.cells[c] == 0 {
                was.push((c as u8, 0, self.notes[c]));
                let mut m = (1 << (self.puzzle.kind.n() + 1)) - 2;
                units.iter().filter(|u| u.contains(&(c as u8))).flatten().for_each(|p| m &= !(1 << self.cells[*p as usize]));
                self.notes[c] = m;
            }
        }
        self.keep(was);
    }

    /// Goes back one change; the cell it was at.
    pub fn undo(&mut self) -> Option<usize> {
        let was = self.undo.pop()?;
        for &(c, v, m) in was.iter().rev() {
            self.cells[c as usize] = v;
            self.notes[c as usize] = m;
        }
        was.first().map(|w| w.0 as usize)
    }

    /// The cells that break a rule: the same number twice, a sign not true.
    pub fn clashes(&self) -> Vec<bool> {
        let mut bad = vec![false; self.cells.len()];
        for u in units(self.puzzle.kind) {
            for &a in &u {
                bad[a as usize] |= self.cells[a as usize] > 0 && u.iter().any(|b| *b != a && self.cells[*b as usize] == self.cells[a as usize]);
            }
        }
        for s in &self.puzzle.signs {
            let (l, h) = (s.low as usize, s.high as usize);
            if self.cells[l] > 0 && self.cells[h] > 0 && self.cells[l] >= self.cells[h] {
                bad[l] = true;
                bad[h] = true;
            }
        }
        bad
    }

    pub fn wrong(&self) -> Vec<usize> {
        (0..self.cells.len()).filter(|c| self.cells[*c] != 0 && self.cells[*c] != self.puzzle.answer[*c]).collect()
    }

    pub fn solved(&self) -> bool {
        self.cells == self.puzzle.answer
    }

    /// How many of the number are still to be written.
    pub fn left(&self, v: u8) -> usize {
        self.puzzle.kind.n().saturating_sub(self.cells.iter().filter(|c| **c == v).count())
    }

    /// The next number reasoning finds from what is written (which must not be wrong).
    pub fn hint(&self) -> Option<(usize, u8, Why, bool)> {
        let u = Rules::new(self.puzzle.kind);
        Solver::new(self.puzzle.kind.n(), &u, &self.puzzle.signs, &self.cells).step(true)
    }

    /// `sudoku9 2 1234 hints`, then the numbers written and the notes as hexadecimal. The puzzle
    /// itself is made again from its number; `given` is kept to notice if that ever differs.
    pub fn to_text(&self) -> String {
        let p = &self.puzzle;
        let digits = |v: &[u8]| v.iter().map(|d| (b'0' + d) as char).collect::<String>();
        let mut t = format!("{} {} {} {}\n{}\n{}\n", p.kind.word(), p.level, p.seed, self.hints, digits(&p.given), digits(&self.cells));
        for (k, n) in self.notes.iter().enumerate() {
            t.push_str(&format!("{}{:x}", if k == 0 { "" } else { " " }, n));
        }
        t.push('\n');
        t
    }

    pub fn from_text(t: &str) -> Option<Game> {
        let mut lines = t.lines();
        let head: Vec<&str> = lines.next()?.split_whitespace().collect();
        let [kind, level, seed, hints] = head[..] else { return None };
        let kind = KINDS.into_iter().find(|k| k.word() == kind)?;
        let mut g = Game::new(make(kind, level.parse().ok().filter(|l| *l < 3)?, seed.parse().ok()?));
        g.hints = hints.parse().ok()?;
        let n = kind.n();
        let digits = |t: &str| -> Option<Vec<u8>> {
            let v: Vec<u8> = t.bytes().map(|b| b.wrapping_sub(b'0')).collect();
            (v.len() == n * n && v.iter().all(|d| *d as usize <= n)).then_some(v)
        };
        if digits(lines.next()?)? != g.puzzle.given {
            return None;
        }
        let cells = digits(lines.next()?)?;
        if cells.iter().zip(&g.puzzle.given).any(|(c, v)| *v > 0 && c != v) {
            return None;
        }
        g.cells = cells;
        let notes: Vec<u16> = lines.next()?.split(' ').map(|x| u16::from_str_radix(x, 16).ok()).collect::<Option<_>>()?;
        if notes.len() != n * n || notes.iter().any(|m| *m & !((1 << (n + 1)) - 2) != 0) {
            return None;
        }
        g.notes = notes;
        Some(g)
    }
}
