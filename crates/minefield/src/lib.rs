//! The Mines app's puzzle, without device calls, so it is tested on the PC (`cargo test`
//! here; tests/run.sh runs it). A field of hidden cells, some holding mines: opening a
//! cell shows how many mines touch it, opening a mine ends the game, opening every other
//! cell wins it. Mines are laid after the first tap, never on or next to it (so the first
//! tap always opens an area), from the deal's number: the same deal and first tap give
//! the same field.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// No cell opened yet: the mines aren't laid.
    Fresh,
    Playing,
    Won,
    /// The mine opened.
    Lost(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub w: usize,
    pub h: usize,
    pub mines: usize,
    pub deal: u32,
    pub mine: Vec<bool>,
    pub open: Vec<bool>,
    pub flag: Vec<bool>,
    pub state: State,
}

/// A small repeatable random number source (xorshift32).
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
}

impl Field {
    pub fn new(w: usize, h: usize, mines: usize, deal: u32) -> Field {
        let n = w * h;
        Field { w, h, mines: mines.min(n.saturating_sub(9)), deal, mine: alloc::vec![false; n], open: alloc::vec![false; n], flag: alloc::vec![false; n], state: State::Fresh }
    }

    /// The cells around a cell (up to 8).
    pub fn around(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let (x, y) = ((i % self.w) as i32, (i / self.w) as i32);
        (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| (dx, dy))).filter_map(move |(dx, dy)| {
            let (nx, ny) = (x + dx, y + dy);
            if (dx, dy) != (0, 0) && nx >= 0 && ny >= 0 && (nx as usize) < self.w && (ny as usize) < self.h {
                Some(ny as usize * self.w + nx as usize)
            } else {
                None
            }
        })
    }

    /// How many mines touch a cell.
    pub fn count(&self, i: usize) -> usize {
        self.around(i).filter(|j| self.mine[*j]).count()
    }

    pub fn flags(&self) -> usize {
        self.flag.iter().filter(|f| **f).count()
    }

    /// Lays the mines, keeping clear of `first` and the cells around it.
    fn lay(&mut self, first: usize) {
        let mut rng = Rng(self.deal.wrapping_mul(2654435761).wrapping_add(first as u32 * 40503) | 1);
        for _ in 0..8 {
            rng.next();
        }
        let keep: Vec<usize> = core::iter::once(first).chain(self.around(first)).collect();
        let mut free: Vec<usize> = (0..self.w * self.h).filter(|i| !keep.contains(i)).collect();
        for _ in 0..self.mines {
            let k = rng.next() as usize % free.len();
            self.mine[free.swap_remove(k)] = true;
        }
        self.state = State::Playing;
    }

    /// Opens a cell (and the area round it when no mine touches it).
    pub fn reveal(&mut self, i: usize) {
        if i >= self.mine.len() || self.flag[i] || matches!(self.state, State::Won | State::Lost(_)) {
            return;
        }
        if self.state == State::Fresh {
            self.lay(i);
        }
        if self.open[i] {
            return self.chord(i);
        }
        if self.mine[i] {
            self.open[i] = true;
            self.state = State::Lost(i);
            return;
        }
        let mut todo = alloc::vec![i];
        while let Some(c) = todo.pop() {
            if self.open[c] || self.flag[c] {
                continue;
            }
            self.open[c] = true;
            if self.count(c) == 0 {
                todo.extend(self.around(c).filter(|j| !self.open[*j]));
            }
        }
        self.check_won();
    }

    /// An open number with as many flags round it as mines: opens the rest round it.
    fn chord(&mut self, i: usize) {
        let n = self.count(i);
        if n == 0 || self.around(i).filter(|j| self.flag[*j]).count() != n {
            return;
        }
        let rest: Vec<usize> = self.around(i).filter(|j| !self.open[*j] && !self.flag[*j]).collect();
        for j in rest {
            if matches!(self.state, State::Lost(_)) {
                break;
            }
            self.reveal(j);
        }
    }

    pub fn toggle_flag(&mut self, i: usize) {
        if i < self.flag.len() && !self.open[i] && matches!(self.state, State::Playing | State::Fresh) {
            self.flag[i] = !self.flag[i];
        }
    }

    fn check_won(&mut self) {
        if (0..self.mine.len()).all(|i| self.mine[i] || self.open[i]) {
            self.state = State::Won;
            for i in 0..self.mine.len() {
                self.flag[i] = self.mine[i];
            }
        }
    }

    /// The field as text for the saved game: "w h mines deal state", then a character a
    /// cell: '.' closed, 'o' open, 'f' flagged; over a mine '*', 'O' and 'F'.
    pub fn to_text(&self) -> String {
        let state = match self.state {
            State::Fresh => String::from("fresh"),
            State::Playing => String::from("playing"),
            State::Won => String::from("won"),
            State::Lost(i) => format!("lost{}", i),
        };
        let mut s = format!("{} {} {} {} {}\n", self.w, self.h, self.mines, self.deal, state);
        for i in 0..self.mine.len() {
            s.push(match (self.open[i], self.flag[i], self.mine[i]) {
                (true, _, false) => 'o',
                (true, _, true) => 'O',
                (_, true, false) => 'f',
                (_, true, true) => 'F',
                (_, _, false) => '.',
                (_, _, true) => '*',
            });
            if i % self.w == self.w - 1 {
                s.push('\n');
            }
        }
        s
    }

    pub fn from_text(t: &str) -> Option<Field> {
        let mut lines = t.lines();
        let head: Vec<&str> = lines.next()?.split_whitespace().collect();
        let (w, h, mines, deal) = (head.first()?.parse().ok()?, head.get(1)?.parse().ok()?, head.get(2)?.parse().ok()?, head.get(3)?.parse().ok()?);
        let mut f = Field::new(w, h, mines, deal);
        f.state = match *head.get(4)? {
            "fresh" => State::Fresh,
            "playing" => State::Playing,
            "won" => State::Won,
            s => State::Lost(s.strip_prefix("lost")?.parse().ok()?),
        };
        let cells: Vec<char> = lines.flat_map(|l| l.chars()).collect();
        if cells.len() != w * h {
            return None;
        }
        for (i, c) in cells.into_iter().enumerate() {
            f.mine[i] = matches!(c, 'O' | 'F' | '*');
            match c {
                'o' | 'O' => f.open[i] = true,
                'f' | 'F' => f.flag[i] = true,
                _ => {}
            }
        }
        Some(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playing() {
        let mut f = Field::new(9, 9, 10, 42);
        f.reveal(40);
        assert_eq!(f.state, State::Playing);
        assert_eq!(f.mine.iter().filter(|m| **m).count(), 10);
        assert!(!f.mine[40] && f.around(40).all(|j| !f.mine[j]));
        assert!(f.open[40] && f.count(40) == 0);
        assert!(f.open.iter().filter(|o| **o).count() > 9); // an area opened
        // the same deal and first tap: the same field
        let mut g = Field::new(9, 9, 10, 42);
        g.reveal(40);
        assert_eq!(f.mine, g.mine);
        // the saved game, there and back
        let back = Field::from_text(&f.to_text()).unwrap();
        assert_eq!(back, f);
        // flag every mine round an open number, then open the rest through it
        let num = (0..81).find(|i| f.open[*i] && f.count(*i) > 0 && f.around(*i).any(|j| !f.open[j])).unwrap();
        for j in f.around(num).collect::<Vec<_>>() {
            if f.mine[j] {
                f.toggle_flag(j);
            }
        }
        f.reveal(num);
        assert!(f.around(num).all(|j| f.open[j] || f.flag[j]));
        // open every safe cell: won
        for i in 0..81 {
            if !f.mine[i] {
                f.flag[i] = false;
                f.reveal(i);
            }
        }
        assert_eq!(f.state, State::Won);
        assert_eq!(f.flags(), 10);
        // a mine: lost, and nothing more opens
        let mut g = Field::new(9, 9, 10, 42);
        g.reveal(40);
        let m = (0..81).find(|i| g.mine[*i]).unwrap();
        g.reveal(m);
        assert_eq!(g.state, State::Lost(m));
        let before = g.open.clone();
        g.reveal((0..81).find(|i| !g.open[*i] && !g.mine[*i]).unwrap_or(0));
        assert_eq!(g.open, before);
        assert_eq!(g.to_text().lines().next().unwrap(), alloc::format!("9 9 10 42 lost{}", m));
    }
}
