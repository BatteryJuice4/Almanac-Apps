//! Go on 9, 13 or 19 lines: no move may kill one's own stones or bring back an earlier position;
//! two passes end it; then each side's living stones and the empty points only they surround are
//! counted (area scoring), with White's compensation (komi).
//!
//! The device plays by Monte Carlo tree search: from each position it tries, the rest of the game
//! is played out at random many times (never filling one's own eyes, saving and taking stones
//! about to fall), and the moves that win most are looked at more. `Thinker::slice` does a few
//! games at a time. The same random games tell which stones are dead at the end.
//!
//! Player 0 is Black and begins (White with a handicap). A point is its index in a board with an
//! edge all round: (row + 1) * (n + 2) + column + 1.

use crate::Rng;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

const CELLS: usize = 21 * 21;
const EMPTY: u8 = 2;
const EDGE: u8 = 3;
/// A pass, as a move.
pub const PASS: u16 = 0;

#[derive(Clone)]
pub struct Board {
    pub n: usize,
    w: usize,
    color: [u8; CELLS],
    /// The chain each stone belongs to (one of its stones), the next stone of it in a ring, and,
    /// at the chain's own place, its liberties counted once for each stone beside them.
    chain: [u16; CELLS],
    next: [u16; CELLS],
    libs: [u16; CELLS],
    empties: Vec<u16>,
    place: [u16; CELLS],
    /// Where the other may not retake at once.
    ko: u16,
    pub turn: usize,
    pub taken: [u32; 2],
    hash: u32,
}

fn mark(p: usize, c: u8) -> u32 {
    let x = (p as u32 * 2 + c as u32 + 1).wrapping_mul(2_654_435_769);
    (x ^ x >> 15).wrapping_mul(2_246_822_519) ^ x >> 13
}

impl Board {
    pub fn new(n: usize) -> Board {
        let w = n + 2;
        let mut b = Board {
            n,
            w,
            color: [EDGE; CELLS],
            chain: [0; CELLS],
            next: [0; CELLS],
            libs: [0; CELLS],
            empties: Vec::with_capacity(n * n),
            place: [0; CELLS],
            ko: 0,
            turn: 0,
            taken: [0; 2],
            hash: 0,
        };
        for r in 0..n {
            for c in 0..n {
                let p = b.point(r, c);
                b.color[p as usize] = EMPTY;
                b.place[p as usize] = b.empties.len() as u16;
                b.empties.push(p);
            }
        }
        b
    }

    pub fn point(&self, row: usize, col: usize) -> u16 {
        ((row + 1) * self.w + col + 1) as u16
    }

    pub fn row_col(&self, p: u16) -> (usize, usize) {
        (p as usize / self.w - 1, p as usize % self.w - 1)
    }

    /// The player whose stone is there.
    pub fn stone(&self, p: u16) -> Option<usize> {
        let c = self.color[p as usize];
        (c < 2).then_some(c as usize)
    }

    fn beside(&self, p: u16) -> [u16; 4] {
        let w = self.w as u16;
        [p - w, p - 1, p + 1, p + w]
    }

    /// The stones of the chain at `p`.
    pub fn stones(&self, p: u16) -> Vec<u16> {
        let mut v = vec![p];
        let mut q = self.next[p as usize];
        while q != p {
            v.push(q);
            q = self.next[q as usize];
        }
        v
    }

    #[cfg(test)]
    pub fn kept_libs(&self, p: u16) -> u16 {
        self.libs[self.chain[p as usize] as usize]
    }

    /// Whether the player to move may play there (bar the earlier positions' rule).
    pub fn legal(&self, p: u16) -> bool {
        if self.color[p as usize] != EMPTY || p == self.ko {
            return false;
        }
        let near = self.beside(p);
        if near.iter().any(|q| self.color[*q as usize] == EMPTY) {
            return true;
        }
        for q in near {
            let c = self.color[q as usize];
            if c == EDGE {
                continue;
            }
            let h = self.chain[q as usize];
            let touches = near.iter().filter(|r| self.color[**r as usize] < 2 && self.chain[**r as usize] == h).count() as u16;
            // all its liberties are here: falls if it is the other's, dies with us if ours
            let last = self.libs[h as usize] == touches;
            if last == (c as usize != self.turn) {
                return true;
            }
        }
        false
    }

    /// The only liberty of the chain at `p`, if it has just one.
    fn atari(&self, p: u16) -> Option<u16> {
        let mut only = None;
        let mut q = p;
        loop {
            for r in self.beside(q) {
                if self.color[r as usize] == EMPTY && only != Some(r) {
                    if only.is_some() {
                        return None;
                    }
                    only = Some(r);
                }
            }
            q = self.next[q as usize];
            if q == p {
                return only;
            }
        }
    }

    fn lift(&mut self, p: u16) -> u32 {
        let c = self.color[p as usize];
        let all = self.stones(p);
        for &q in &all {
            self.color[q as usize] = EMPTY;
            self.hash ^= mark(q as usize, c);
            self.place[q as usize] = self.empties.len() as u16;
            self.empties.push(q);
        }
        for &q in &all {
            for r in self.beside(q) {
                if self.color[r as usize] < 2 {
                    self.libs[self.chain[r as usize] as usize] += 1;
                }
            }
        }
        all.len() as u32
    }

    /// Plays a legal move or `PASS`.
    pub fn play(&mut self, p: u16) {
        let me = self.turn as u8;
        self.turn = 1 - self.turn;
        self.ko = 0;
        if p == PASS {
            return;
        }
        let i = p as usize;
        let last = self.empties.pop().unwrap_or(p);
        if last != p {
            let k = self.place[i];
            self.empties[k as usize] = last;
            self.place[last as usize] = k;
        }
        self.color[i] = me;
        self.hash ^= mark(i, me);
        self.chain[i] = p;
        self.next[i] = p;
        let near = self.beside(p);
        self.libs[i] = near.iter().filter(|q| self.color[**q as usize] == EMPTY).count() as u16;
        let mut fell = 0;
        let mut one = 0;
        for q in near {
            if self.color[q as usize] < 2 {
                self.libs[self.chain[q as usize] as usize] -= 1;
            }
        }
        for q in near {
            let c = self.color[q as usize];
            if c == me {
                let (a, b) = (self.chain[i], self.chain[q as usize]);
                if a != b {
                    // join: the new stone's side takes the other's name
                    self.libs[b as usize] += self.libs[a as usize];
                    let mut r = p;
                    loop {
                        self.chain[r as usize] = b;
                        r = self.next[r as usize];
                        if r == p {
                            break;
                        }
                    }
                    self.next.swap(i, q as usize);
                }
            } else if c < 2 && self.libs[self.chain[q as usize] as usize] == 0 {
                let k = self.lift(q);
                fell += k;
                one = q;
            }
        }
        self.taken[me as usize] += fell;
        if fell == 1 && self.libs[self.chain[i] as usize] == 1 && self.next[i] == p {
            self.ko = one;
        }
    }

    /// An empty point with only one's own stones around, which one needs to live.
    fn own_eye(&self, p: u16, who: usize) -> bool {
        if self.beside(p).iter().any(|q| self.color[*q as usize] != who as u8 && self.color[*q as usize] != EDGE) {
            return false;
        }
        let w = self.w as u16;
        let mut edge = 0;
        let mut other = 0;
        for q in [p - w - 1, p - w + 1, p + w - 1, p + w + 1] {
            let c = self.color[q as usize];
            edge += (c == EDGE) as u32;
            other += (c as usize == 1 - who) as u32;
        }
        other + (edge > 0) as u32 <= 1
    }

    /// A random move worth playing, near the last one when stones are about to fall there.
    fn random(&self, last: u16, rng: &mut Rng) -> u16 {
        if last != PASS && self.color[last as usize] < 2 {
            // take the stones just played if they can be
            if let Some(p) = self.atari(last).filter(|p| self.legal(*p)) {
                if rng.below(8) > 0 {
                    return p;
                }
            }
            for q in self.beside(last) {
                if self.color[q as usize] as usize == self.turn {
                    if let Some(p) = self.atari(q) {
                        // run only where there is room
                        let room = self.beside(p).iter().filter(|r| self.color[**r as usize] == EMPTY).count();
                        if room >= 2 && rng.below(8) > 0 {
                            return p;
                        }
                    }
                }
            }
        }
        let n = self.empties.len();
        if n == 0 {
            return PASS;
        }
        let start = rng.below(n as u32) as usize;
        for k in 0..n {
            let p = self.empties[(start + k) % n];
            if !self.own_eye(p, self.turn) && self.legal(p) {
                return p;
            }
        }
        PASS
    }

    /// Who holds each point when no move is left but filling eyes.
    fn holder(&self, p: u16) -> usize {
        let c = self.color[p as usize];
        if c < 2 {
            return c as usize;
        }
        self.beside(p).iter().map(|q| self.color[*q as usize]).find(|c| *c < 2).unwrap_or(1) as usize
    }

    /// Plays to the end at random; notes who played first on each point into `firsts`.
    fn playout(&mut self, mut last: u16, rng: &mut Rng, firsts: &mut [u8; CELLS]) {
        let mut passes = 0;
        for _ in 0..self.n * self.n * 3 {
            let p = self.random(last, rng);
            if p == PASS {
                passes += 1;
                if passes == 2 {
                    break;
                }
            } else {
                passes = 0;
                if firsts[p as usize] == EMPTY {
                    firsts[p as usize] = self.turn as u8;
                }
            }
            last = p;
            self.play(p);
        }
    }

    /// The final count for Black less White's, without komi; stones marked dead are taken off.
    pub fn area(&self, dead: &[u16]) -> i32 {
        self.territory(dead).iter().map(|t| match t.1 {
            Some(0) => 1,
            Some(_) => -1,
            None => 0,
        }).sum()
    }

    /// Every point and whose it is at the end.
    pub fn territory(&self, dead: &[u16]) -> Vec<(u16, Option<usize>)> {
        let mut c = self.color;
        dead.iter().for_each(|p| c[*p as usize] = EMPTY);
        let mut out = Vec::new();
        let mut done = [false; CELLS];
        for r in 0..self.n {
            for col in 0..self.n {
                let p = self.point(r, col);
                if c[p as usize] < 2 {
                    out.push((p, Some(c[p as usize] as usize)));
                } else if !done[p as usize] {
                    let mut region = vec![p];
                    let mut sides = [false; 2];
                    done[p as usize] = true;
                    let mut k = 0;
                    while k < region.len() {
                        for q in self.beside(region[k]) {
                            match c[q as usize] {
                                EDGE => {}
                                EMPTY if !done[q as usize] => {
                                    done[q as usize] = true;
                                    region.push(q);
                                }
                                EMPTY => {}
                                s => sides[s as usize] = true,
                            }
                        }
                        k += 1;
                    }
                    let whose = match sides {
                        [true, false] => Some(0),
                        [false, true] => Some(1),
                        _ => None,
                    };
                    out.extend(region.into_iter().map(|p| (p, whose)));
                }
            }
        }
        out
    }
}

/// A game with its moves, so nothing is forgotten when it is kept as text.
#[derive(Clone)]
pub struct Game {
    pub board: Board,
    pub handicap: usize,
    pub moves: Vec<u16>,
    seen: Vec<u32>,
    /// After two passes: the stones taken as dead, and whether both agreed.
    pub dead: Vec<u16>,
    pub settled: bool,
    /// Who gave up.
    pub resigned: Option<usize>,
}

impl Game {
    pub fn new(n: usize, handicap: usize) -> Game {
        let mut board = Board::new(n);
        let handicap = if handicap < 2 { 0 } else { handicap.min(9) };
        for p in stars(&board, handicap) {
            board.play(p);
            board.turn = 0;
        }
        board.turn = (handicap > 0) as usize;
        let seen = vec![board.hash];
        Game { board, handicap, moves: Vec::new(), seen, dead: Vec::new(), settled: false, resigned: None }
    }

    /// White's compensation, in half points.
    pub fn komi2(&self) -> i32 {
        if self.handicap > 0 { 1 } else { 15 }
    }

    pub fn last(&self) -> Option<u16> {
        self.moves.last().copied()
    }

    /// Both have passed: the stones are being looked over, or it is done.
    pub fn passed(&self) -> bool {
        matches!(self.moves[..], [.., PASS, PASS])
    }

    pub fn over(&self) -> bool {
        self.settled || self.resigned.is_some()
    }

    pub fn legal(&self, p: u16) -> bool {
        if !self.board.legal(p) {
            return false;
        }
        if p == PASS {
            return true;
        }
        let mut b = self.board.clone();
        b.play(p);
        !self.seen.contains(&b.hash)
    }

    pub fn play(&mut self, p: u16) -> bool {
        if self.passed() || self.over() || (p != PASS && !self.legal(p)) {
            return false;
        }
        self.board.play(p);
        self.moves.push(p);
        if p != PASS {
            self.seen.push(self.board.hash);
        }
        true
    }

    /// Black's count less White's with komi, in half points: never 0.
    pub fn margin2(&self) -> i32 {
        self.board.area(&self.dead) * 2 - self.komi2()
    }

    /// Marks the chain at `p` dead, or alive again.
    pub fn toggle_dead(&mut self, p: u16) {
        if self.board.stone(p).is_none() {
            return;
        }
        let all = self.board.stones(p);
        if self.dead.contains(&p) {
            self.dead.retain(|q| !all.contains(q));
        } else {
            self.dead.extend(all);
        }
    }

    /// Guesses the dead stones: those whose point ends up the other's more often than not.
    pub fn guess_dead(&mut self, rng: &mut Rng) {
        let held = ownership(&self.board, 80, rng);
        self.dead.clear();
        let mut done: Vec<u16> = Vec::new();
        for r in 0..self.board.n {
            for c in 0..self.board.n {
                let p = self.board.point(r, c);
                let Some(who) = self.board.stone(p) else { continue };
                if done.contains(&p) {
                    continue;
                }
                let all = self.board.stones(p);
                let kept: i32 = all.iter().map(|q| if who == 0 { held[*q as usize] } else { 80 - held[*q as usize] }).sum();
                if kept * 2 < 80 * all.len() as i32 {
                    self.dead.extend(&all);
                }
                done.extend(all);
            }
        }
    }

    /// `9 0 playing|settled|resigned0 moves dead`, the points as letters: `cd` is column 3, row 4.
    pub fn to_text(&self) -> String {
        let list = |v: &[u16]| -> String {
            if v.is_empty() {
                return "-".into();
            }
            v.iter().map(|p| if *p == PASS { "..".into() } else {
                let (r, c) = self.board.row_col(*p);
                format!("{}{}", (b'a' + c as u8) as char, (b'a' + r as u8) as char)
            }).collect::<Vec<String>>().concat()
        };
        let state = match (self.resigned, self.settled) {
            (Some(0), _) => "resigned0",
            (Some(_), _) => "resigned1",
            (_, true) => "settled",
            _ => "playing",
        };
        format!("{} {} {} {} {}", self.board.n, self.handicap, state, list(&self.moves), list(&self.dead))
    }

    pub fn from_text(t: &str) -> Option<Game> {
        let v: Vec<&str> = t.split_whitespace().collect();
        let [n, handicap, state, moves, dead] = v[..] else { return None };
        let n: usize = n.parse().ok().filter(|n| matches!(n, 9 | 13 | 19))?;
        let mut g = Game::new(n, handicap.parse().ok().filter(|h| *h < 10)?);
        let list = |t: &str, b: &Board| -> Option<Vec<u16>> {
            if t == "-" {
                return Some(Vec::new());
            }
            t.as_bytes().chunks(2).map(|c| match c {
                b".." => Some(PASS),
                [c, r] if (b'a'..b'a' + n as u8).contains(c) && (b'a'..b'a' + n as u8).contains(r) => Some(b.point((r - b'a') as usize, (c - b'a') as usize)),
                _ => None,
            }).collect()
        };
        for p in list(moves, &g.board)? {
            if !g.play(p) {
                return None;
            }
        }
        g.dead = list(dead, &g.board)?;
        if g.dead.iter().any(|p| *p == PASS || g.board.stone(*p).is_none()) {
            return None;
        }
        match state {
            "playing" => {}
            "settled" if g.passed() => g.settled = true,
            "resigned0" => g.resigned = Some(0),
            "resigned1" => g.resigned = Some(1),
            _ => return None,
        }
        Some(g)
    }
}

/// The first `k` handicap points; with `k` 9 or more, every star point.
pub fn stars(b: &Board, k: usize) -> Vec<u16> {
    let n = b.n;
    let e = if n < 13 { 2 } else { 3 };
    let (lo, mid, hi) = (e, n / 2, n - 1 - e);
    let mut v: Vec<(usize, usize)> = vec![(lo, hi), (hi, lo), (hi, hi), (lo, lo)];
    if k >= 6 {
        v.extend([(mid, lo), (mid, hi)]);
    }
    if k >= 8 {
        v.extend([(lo, mid), (hi, mid)]);
    }
    if k == 5 || k == 7 || k >= 9 {
        v.push((mid, mid));
    }
    v.truncate(k);
    v.into_iter().map(|(r, c)| b.point(r, c)).collect()
}

/// How many of `games` random games end with Black holding each point.
fn ownership(b: &Board, games: u32, rng: &mut Rng) -> Vec<i32> {
    let mut v = vec![0; CELLS];
    for _ in 0..games {
        let mut g = b.clone();
        let mut firsts = [EMPTY; CELLS];
        g.playout(PASS, rng, &mut firsts);
        for r in 0..b.n {
            for c in 0..b.n {
                let p = b.point(r, c);
                v[p as usize] += (g.holder(p) == 0) as i32;
            }
        }
    }
    v
}

struct Node {
    p: u16,
    /// Children are `first..first + count` (count 0: none yet).
    count: u16,
    first: u32,
    /// Games through here and won by who played `p`; the same for games where that player played
    /// `p` at any later time.
    n: u32,
    won: u32,
    any_n: u32,
    any_won: u32,
}

/// Tree nodes kept at most (24 bytes each).
const NODES: usize = 14_000;

/// The device thinking about one move.
pub struct Thinker {
    root: Board,
    last: u16,
    banned: Vec<u16>,
    komi2: i32,
    tree: Vec<Node>,
    games: u32,
    want: u32,
    rng: Rng,
    won: u32,
    held: Vec<u32>,
}

/// Random games per move, by level, on 9 lines; bigger boards get fewer as each takes longer.
const GAMES: [u32; 3] = [60, 500, 3000];

impl Thinker {
    pub fn new(g: &Game, level: usize, rng: Rng) -> Thinker {
        let root = g.board.clone();
        let banned = root.empties.iter().copied().filter(|p| root.legal(*p) && !g.legal(*p)).collect();
        let want = GAMES[level.min(2)] * 100 / (root.n * root.n * 100 / 81) as u32;
        let mut t = Thinker {
            last: g.last().unwrap_or(PASS),
            komi2: g.komi2(),
            root,
            banned,
            tree: Vec::new(),
            games: 0,
            want: want.max(40),
            rng,
            won: 0,
            held: vec![0; CELLS],
        };
        t.tree.push(Node { p: PASS, count: 0, first: 0, n: 0, won: 0, any_n: 0, any_won: 0 });
        let b = t.root.clone();
        t.grow(0, &b, t.last);
        t
    }

    /// The tree's memory.
    pub fn bytes(&self) -> usize {
        self.tree.capacity() * core::mem::size_of::<Node>()
    }

    /// 0 to 100.
    pub fn percent(&self) -> u32 {
        self.games * 100 / self.want
    }

    fn grow(&mut self, k: usize, b: &Board, last: u16) {
        let first = self.tree.len();
        for &p in &b.empties {
            if b.own_eye(p, b.turn) || !b.legal(p) || (k == 0 && self.banned.contains(&p)) {
                continue;
            }
            // a first opinion: the edge is poor early, near the last move is often right, stones
            // about to fall matter
            let (r, c) = b.row_col(p);
            let line = r.min(c).min(b.n - 1 - r).min(b.n - 1 - c);
            let mut like = [2, 4, 6, 6][line.min(3)];
            if last != PASS {
                let (lr, lc) = b.row_col(last);
                if r.abs_diff(lr) + c.abs_diff(lc) <= 2 {
                    like += 2;
                }
            }
            for q in b.beside(p) {
                if b.color[q as usize] < 2 && b.atari(q) == Some(p) {
                    like += 3;
                }
            }
            self.tree.push(Node { p, count: 0, first: 0, n: 0, won: 0, any_n: 12, any_won: like.min(11) });
        }
        self.tree[k].first = first as u32;
        self.tree[k].count = (self.tree.len() - first) as u16;
    }

    /// The child to look at next: how often it won, leaning on `any` while it has few games.
    fn choose(&self, k: usize) -> usize {
        let node = &self.tree[k];
        let mut top = (-1i64, node.first as usize);
        for c in node.first as usize..node.first as usize + node.count as usize {
            let t = &self.tree[c];
            let any = t.any_won as i64 * 10_000 / t.any_n.max(1) as i64;
            let v = if t.n == 0 {
                any
            } else {
                let own = t.won as i64 * 10_000 / t.n as i64;
                // the two weigh the same at about 250 games
                let w = 250 * 1000 / (250 + 3 * t.n as i64);
                (own * (1000 - w) + any * w) / 1000
            } + 1500 / (1 + t.n as i64);
            if v > top.0 {
                top = (v, c);
            }
        }
        top.1
    }

    fn game(&mut self) {
        let mut b = self.root.clone();
        let mut last = self.last;
        let mut path = vec![0usize];
        let mut firsts = [EMPTY; CELLS];
        let mut k = 0;
        while self.tree[k].count > 0 {
            k = self.choose(k);
            path.push(k);
            last = self.tree[k].p;
            if firsts[last as usize] == EMPTY {
                firsts[last as usize] = b.turn as u8;
            }
            b.play(last);
        }
        if self.tree[k].n >= 6 && self.tree.len() + b.empties.len() < NODES {
            self.grow(k, &b, last);
        }
        b.playout(last, &mut self.rng, &mut firsts);
        let mut score = 0;
        for r in 0..b.n {
            for c in 0..b.n {
                let p = b.point(r, c);
                let black = b.holder(p) == 0;
                score += if black { 1 } else { -1 };
                self.held[p as usize] += black as u32;
            }
        }
        let winner = (score * 2 < self.komi2) as usize;
        self.won += (winner == self.root.turn) as u32;
        let mut turn = self.root.turn;
        self.tree[0].n += 1;
        for (d, &k) in path.iter().enumerate() {
            if d > 0 {
                let t = &mut self.tree[k];
                t.n += 1;
                t.won += (winner == turn) as u32;
                turn = 1 - turn;
            }
            let (first, count) = (self.tree[k].first as usize, self.tree[k].count as usize);
            for t in &mut self.tree[first..first + count] {
                if firsts[t.p as usize] as usize == turn {
                    t.any_n += 1;
                    t.any_won += (winner == turn) as u32;
                }
            }
        }
        self.games += 1;
    }

    /// Plays a few more games; true when it knows its move.
    pub fn slice(&mut self, games: u32) -> bool {
        if self.tree[0].count == 0 {
            return true;
        }
        for _ in 0..games {
            if self.games >= self.want {
                break;
            }
            self.game();
        }
        self.games >= self.want
    }

    /// The move, `PASS`, or None to give up.
    pub fn answer(&self, g: &Game) -> Option<u16> {
        let node = &self.tree[0];
        let kids = &self.tree[node.first as usize..node.first as usize + node.count as usize];
        let Some(best) = kids.iter().max_by_key(|t| t.n) else { return Some(PASS) };
        let all = self.games.max(1);
        let late = g.moves.len() > g.board.n * g.board.n / 3;
        let wins = best.won * 100 / best.n.max(1);
        if late && self.won * 100 / all < 5 && wins < 8 {
            return None;
        }
        // nothing is open any more, or the other has passed and we are ahead as it stands
        let open = |p: &u16| {
            let h = self.held[*p as usize] * 100 / all;
            (8..=92).contains(&h)
        };
        let settled = late && !self.root.empties.iter().any(open);
        if settled {
            return Some(PASS);
        }
        if late && self.last == PASS && !g.moves.is_empty() {
            let mut end = g.clone();
            end.guess_dead(&mut self.rng.clone());
            if (end.margin2() > 0) == (self.root.turn == 0) {
                return Some(PASS);
            }
        }
        Some(best.p)
    }
}
