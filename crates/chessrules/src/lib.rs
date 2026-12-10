//! Chess for the Almanac's Chess app, without device calls, so it is tested on the PC
//! (`cargo test` here; tests/run.sh runs it): the rules (every legal move, check, mate,
//! the draws), moves in standard algebraic notation, FEN, and a small engine (alpha-beta
//! with a node budget, so a move takes a bounded time on the device).
//!
//! Squares are 0..64, a1 = 0, h1 = 7, a8 = 56. Our own code and numbers, written from the
//! rules of chess (FIDE Laws of Chess); checked by perft counts.
#![no_std]

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const WHITE: u8 = 0;
pub const BLACK: u8 = 8;

pub const PAWN: u8 = 1;
pub const KNIGHT: u8 = 2;
pub const BISHOP: u8 = 3;
pub const ROOK: u8 = 4;
pub const QUEEN: u8 = 5;
pub const KING: u8 = 6;

/// A piece: its kind (1..6) plus its colour (0 or 8); 0 for an empty square.
pub type Piece = u8;

pub fn kind(p: Piece) -> u8 {
    p & 7
}

pub fn color(p: Piece) -> u8 {
    p & 8
}

pub fn file(sq: u8) -> u8 {
    sq & 7
}

pub fn rank(sq: u8) -> u8 {
    sq >> 3
}

/// "e4" for a square.
pub fn square_name(sq: u8) -> String {
    let mut s = String::new();
    s.push((b'a' + file(sq)) as char);
    s.push((b'1' + rank(sq)) as char);
    s
}

pub fn parse_square(s: &str) -> Option<u8> {
    let b = s.as_bytes();
    if b.len() != 2 || !(b'a'..=b'h').contains(&b[0]) || !(b'1'..=b'8').contains(&b[1]) {
        return None;
    }
    Some((b[1] - b'1') * 8 + (b[0] - b'a'))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    pub from: u8,
    pub to: u8,
    /// The kind a pawn becomes (0 if none).
    pub promo: u8,
}

impl Move {
    /// The move in coordinates: "e2e4", "e7e8q".
    pub fn uci(&self) -> String {
        let mut s = square_name(self.from) + &square_name(self.to);
        if self.promo != 0 {
            s.push(b" pnbrqk"[self.promo as usize] as char);
        }
        s
    }
}

const CASTLE_WK: u8 = 1;
const CASTLE_WQ: u8 = 2;
const CASTLE_BK: u8 = 4;
const CASTLE_BQ: u8 = 8;

const KNIGHT_STEPS: [(i8, i8); 8] = [(1, 2), (2, 1), (2, -1), (1, -2), (-1, -2), (-2, -1), (-2, 1), (-1, 2)];
const KING_STEPS: [(i8, i8); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];
const ROOK_DIRS: [(i8, i8); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
const BISHOP_DIRS: [(i8, i8); 4] = [(1, 1), (-1, 1), (-1, -1), (1, -1)];

fn step(sq: u8, df: i8, dr: i8) -> Option<u8> {
    let f = file(sq) as i8 + df;
    let r = rank(sq) as i8 + dr;
    if (0..8).contains(&f) && (0..8).contains(&r) {
        Some((r * 8 + f) as u8)
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub board: [Piece; 64],
    /// WHITE or BLACK.
    pub side: u8,
    castle: u8,
    /// The square a pawn may capture en passant onto.
    pub ep: Option<u8>,
    /// Half-moves since the last capture or pawn move (the 50-move rule).
    pub halfmove: u32,
    pub fullmove: u32,
}

pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

impl Default for Position {
    fn default() -> Position {
        Position::from_fen(START_FEN).unwrap()
    }
}

impl Position {
    pub fn from_fen(fen: &str) -> Option<Position> {
        let mut f = fen.split_whitespace();
        let mut board = [0u8; 64];
        let mut r = 7i32;
        let mut c = 0i32;
        for ch in f.next()?.chars() {
            match ch {
                '/' => {
                    r -= 1;
                    c = 0;
                }
                '1'..='8' => c += ch as i32 - '0' as i32,
                _ => {
                    let k = match ch.to_ascii_lowercase() {
                        'p' => PAWN,
                        'n' => KNIGHT,
                        'b' => BISHOP,
                        'r' => ROOK,
                        'q' => QUEEN,
                        'k' => KING,
                        _ => return None,
                    };
                    if !(0..8).contains(&r) || !(0..8).contains(&c) {
                        return None;
                    }
                    board[(r * 8 + c) as usize] = k | if ch.is_ascii_lowercase() { BLACK } else { WHITE };
                    c += 1;
                }
            }
        }
        let side = if f.next()? == "b" { BLACK } else { WHITE };
        let mut castle = 0;
        for ch in f.next().unwrap_or("-").chars() {
            castle |= match ch {
                'K' => CASTLE_WK,
                'Q' => CASTLE_WQ,
                'k' => CASTLE_BK,
                'q' => CASTLE_BQ,
                _ => 0,
            };
        }
        let ep = parse_square(f.next().unwrap_or("-"));
        let halfmove = f.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let fullmove = f.next().and_then(|s| s.parse().ok()).unwrap_or(1);
        Some(Position { board, side, castle, ep, halfmove, fullmove })
    }

    pub fn fen(&self) -> String {
        let mut s = String::new();
        for r in (0..8).rev() {
            let mut empty = 0;
            for c in 0..8 {
                let p = self.board[r * 8 + c];
                if p == 0 {
                    empty += 1;
                    continue;
                }
                if empty > 0 {
                    s.push((b'0' + empty) as char);
                    empty = 0;
                }
                let ch = b" pnbrqk"[kind(p) as usize] as char;
                s.push(if color(p) == WHITE { ch.to_ascii_uppercase() } else { ch });
            }
            if empty > 0 {
                s.push((b'0' + empty) as char);
            }
            if r > 0 {
                s.push('/');
            }
        }
        s += if self.side == WHITE { " w " } else { " b " };
        let mut c = String::new();
        for (bit, ch) in [(CASTLE_WK, 'K'), (CASTLE_WQ, 'Q'), (CASTLE_BK, 'k'), (CASTLE_BQ, 'q')] {
            if self.castle & bit != 0 {
                c.push(ch);
            }
        }
        s += if c.is_empty() { "-" } else { &c };
        s.push(' ');
        s += &self.ep.map_or("-".to_string(), square_name);
        s += &alloc::format!(" {} {}", self.halfmove, self.fullmove);
        s
    }

    pub fn king(&self, side: u8) -> u8 {
        (0..64).find(|s| self.board[*s as usize] == KING | side).unwrap_or(0)
    }

    /// Whether `by` attacks `sq`.
    pub fn attacked(&self, sq: u8, by: u8) -> bool {
        let b = &self.board;
        // pawns: a pawn of `by` one rank behind, diagonally
        let dr = if by == WHITE { -1 } else { 1 };
        for df in [-1, 1] {
            if let Some(s) = step(sq, df, dr) {
                if b[s as usize] == PAWN | by {
                    return true;
                }
            }
        }
        for (df, dr) in KNIGHT_STEPS {
            if let Some(s) = step(sq, df, dr) {
                if b[s as usize] == KNIGHT | by {
                    return true;
                }
            }
        }
        for (df, dr) in KING_STEPS {
            if let Some(s) = step(sq, df, dr) {
                if b[s as usize] == KING | by {
                    return true;
                }
            }
        }
        for (dirs, a, q) in [(ROOK_DIRS, ROOK, QUEEN), (BISHOP_DIRS, BISHOP, QUEEN)] {
            for (df, dr) in dirs {
                let mut s = sq;
                while let Some(n) = step(s, df, dr) {
                    let p = b[n as usize];
                    if p != 0 {
                        if p == a | by || p == q | by {
                            return true;
                        }
                        break;
                    }
                    s = n;
                }
            }
        }
        false
    }

    pub fn in_check(&self) -> bool {
        self.attacked(self.king(self.side), self.side ^ BLACK)
    }

    /// Moves that follow the pieces' rules, perhaps leaving the king in check.
    fn pseudo_moves(&self, out: &mut Vec<Move>, captures_only: bool) {
        let me = self.side;
        let them = me ^ BLACK;
        let b = &self.board;
        for from in 0..64u8 {
            let p = b[from as usize];
            if p == 0 || color(p) != me {
                continue;
            }
            match kind(p) {
                PAWN => {
                    let (dr, start, last) = if me == WHITE { (1, 1, 7) } else { (-1, 6, 0) };
                    let push = |to: u8, out: &mut Vec<Move>| {
                        if rank(to) == last {
                            for k in [QUEEN, ROOK, BISHOP, KNIGHT] {
                                out.push(Move { from, to, promo: k });
                            }
                        } else {
                            out.push(Move { from, to, promo: 0 });
                        }
                    };
                    if let Some(to) = step(from, 0, dr) {
                        if b[to as usize] == 0 && (!captures_only || rank(to) == last) {
                            push(to, out);
                            if rank(from) == start && !captures_only {
                                let two = step(to, 0, dr).unwrap();
                                if b[two as usize] == 0 {
                                    out.push(Move { from, to: two, promo: 0 });
                                }
                            }
                        }
                    }
                    for df in [-1, 1] {
                        if let Some(to) = step(from, df, dr) {
                            let t = b[to as usize];
                            if (t != 0 && color(t) == them) || Some(to) == self.ep {
                                push(to, out);
                            }
                        }
                    }
                }
                KNIGHT | KING => {
                    let steps = if kind(p) == KNIGHT { KNIGHT_STEPS } else { KING_STEPS };
                    for (df, dr) in steps {
                        if let Some(to) = step(from, df, dr) {
                            let t = b[to as usize];
                            if t == 0 && !captures_only || t != 0 && color(t) == them {
                                out.push(Move { from, to, promo: 0 });
                            }
                        }
                    }
                    if kind(p) == KING && !captures_only {
                        self.castles(from, out);
                    }
                }
                k => {
                    let dirs: &[(i8, i8)] = match k {
                        BISHOP => &BISHOP_DIRS,
                        ROOK => &ROOK_DIRS,
                        _ => &KING_STEPS, // the queen: all eight
                    };
                    for &(df, dr) in dirs {
                        let mut s = from;
                        while let Some(to) = step(s, df, dr) {
                            let t = b[to as usize];
                            if t == 0 {
                                if !captures_only {
                                    out.push(Move { from, to, promo: 0 });
                                }
                            } else {
                                if color(t) == them {
                                    out.push(Move { from, to, promo: 0 });
                                }
                                break;
                            }
                            s = to;
                        }
                    }
                }
            }
        }
    }

    fn castles(&self, from: u8, out: &mut Vec<Move>) {
        let me = self.side;
        let them = me ^ BLACK;
        let (home, k, q) = if me == WHITE { (4, CASTLE_WK, CASTLE_WQ) } else { (60, CASTLE_BK, CASTLE_BQ) };
        if from != home || self.attacked(home, them) {
            return;
        }
        let b = &self.board;
        if self.castle & k != 0 && b[home as usize + 1] == 0 && b[home as usize + 2] == 0 && b[home as usize + 3] == ROOK | me && !self.attacked(home + 1, them) && !self.attacked(home + 2, them) {
            out.push(Move { from, to: home + 2, promo: 0 });
        }
        if self.castle & q != 0
            && b[home as usize - 1] == 0
            && b[home as usize - 2] == 0
            && b[home as usize - 3] == 0
            && b[home as usize - 4] == ROOK | me
            && !self.attacked(home - 1, them)
            && !self.attacked(home - 2, them)
        {
            out.push(Move { from, to: home - 2, promo: 0 });
        }
    }

    /// The position after a move (which must be one of [`moves`](Self::moves)).
    pub fn play(&self, m: Move) -> Position {
        let mut n = *self;
        let p = n.board[m.from as usize];
        let captured = n.board[m.to as usize];
        n.board[m.to as usize] = if m.promo != 0 { m.promo | color(p) } else { p };
        n.board[m.from as usize] = 0;
        if kind(p) == PAWN && Some(m.to) == self.ep {
            // en passant: the pawn taken is beside, not on, the square moved to
            let taken = if self.side == WHITE { m.to - 8 } else { m.to + 8 };
            n.board[taken as usize] = 0;
        }
        if kind(p) == KING && (m.to as i8 - m.from as i8).abs() == 2 {
            let (rf, rt) = if m.to > m.from { (m.from + 3, m.from + 1) } else { (m.from - 4, m.from - 1) };
            n.board[rt as usize] = n.board[rf as usize];
            n.board[rf as usize] = 0;
        }
        n.ep = if kind(p) == PAWN && (m.to as i8 - m.from as i8).abs() == 16 { Some((m.from + m.to) / 2) } else { None };
        for sq in [m.from, m.to] {
            n.castle &= match sq {
                0 => !CASTLE_WQ,
                7 => !CASTLE_WK,
                4 => !(CASTLE_WK | CASTLE_WQ),
                56 => !CASTLE_BQ,
                63 => !CASTLE_BK,
                60 => !(CASTLE_BK | CASTLE_BQ),
                _ => 0xFF,
            };
        }
        n.halfmove = if kind(p) == PAWN || captured != 0 { 0 } else { self.halfmove + 1 };
        if self.side == BLACK {
            n.fullmove += 1;
        }
        n.side ^= BLACK;
        n
    }

    /// Every legal move.
    pub fn moves(&self) -> Vec<Move> {
        let mut v = Vec::with_capacity(48);
        self.pseudo_moves(&mut v, false);
        v.retain(|m| {
            let n = self.play(*m);
            !n.attacked(n.king(self.side), n.side)
        });
        v
    }

    /// The legal moves from a square.
    pub fn moves_from(&self, sq: u8) -> Vec<Move> {
        self.moves().into_iter().filter(|m| m.from == sq).collect()
    }

    /// Neither side can mate: kings alone, or with one knight or bishop.
    pub fn insufficient(&self) -> bool {
        let mut minor = 0;
        for &p in &self.board {
            match kind(p) {
                0 | KING => {}
                KNIGHT | BISHOP => minor += 1,
                _ => return false,
            }
        }
        minor <= 1
    }

    /// A number for the position (pieces, side, castling, en passant), for repetitions.
    pub fn key(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        let mut eat = |b: u8| {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        };
        for &p in &self.board {
            eat(p);
        }
        eat(self.side);
        eat(self.castle);
        eat(self.ep.unwrap_or(64));
        h
    }

    /// A move in standard algebraic notation: "Nf3", "exd5", "O-O", "e8=Q+", "Qh4#".
    pub fn san(&self, m: Move) -> String {
        let p = self.board[m.from as usize];
        let mut s = String::new();
        if kind(p) == KING && (m.to as i8 - m.from as i8).abs() == 2 {
            s += if m.to > m.from { "O-O" } else { "O-O-O" };
        } else {
            let capture = self.board[m.to as usize] != 0 || (kind(p) == PAWN && Some(m.to) == self.ep);
            if kind(p) == PAWN {
                if capture {
                    s.push((b'a' + file(m.from)) as char);
                }
            } else {
                s.push(b" PNBRQK"[kind(p) as usize] as char);
                // the same kind of piece could go there too: say which
                let others: Vec<Move> = self.moves().into_iter().filter(|o| o.to == m.to && o.from != m.from && self.board[o.from as usize] == p).collect();
                if !others.is_empty() {
                    let same_file = others.iter().any(|o| file(o.from) == file(m.from));
                    let same_rank = others.iter().any(|o| rank(o.from) == rank(m.from));
                    if !same_file {
                        s.push((b'a' + file(m.from)) as char);
                    } else if !same_rank {
                        s.push((b'1' + rank(m.from)) as char);
                    } else {
                        s += &square_name(m.from);
                    }
                }
            }
            if capture {
                s.push('x');
            }
            s += &square_name(m.to);
            if m.promo != 0 {
                s.push('=');
                s.push(b" PNBRQK"[m.promo as usize] as char);
            }
        }
        let n = self.play(m);
        if n.in_check() {
            s.push(if n.moves().is_empty() { '#' } else { '+' });
        }
        s
    }

    /// The legal move written as `text` (SAN, with or without + and #, or coordinates).
    pub fn parse_move(&self, text: &str) -> Option<Move> {
        let t = text.trim().trim_end_matches(['+', '#', '!', '?']);
        let moves = self.moves();
        moves.iter().copied().find(|m| m.uci() == t || self.san(*m).trim_end_matches(['+', '#']) == t)
    }
}

// ---- A game ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Playing,
    /// The side that won (WHITE or BLACK) by checkmate.
    Mate(u8),
    Stalemate,
    Repetition,
    FiftyMoves,
    Material,
}

impl Outcome {
    pub fn text(self) -> &'static str {
        match self {
            Outcome::Playing => "",
            Outcome::Mate(WHITE) => "Checkmate: White wins",
            Outcome::Mate(_) => "Checkmate: Black wins",
            Outcome::Stalemate => "Stalemate: a draw",
            Outcome::Repetition => "Draw: the same position three times",
            Outcome::FiftyMoves => "Draw: fifty moves without a capture or pawn move",
            Outcome::Material => "Draw: neither side can mate",
        }
    }
}

/// A game from the start: its positions and moves, for undo, repetitions and the list.
#[derive(Clone, Debug)]
pub struct Game {
    pub positions: Vec<Position>,
    pub moves: Vec<Move>,
}

impl Default for Game {
    fn default() -> Game {
        Game { positions: alloc::vec![Position::default()], moves: Vec::new() }
    }
}

impl Game {
    pub fn pos(&self) -> &Position {
        self.positions.last().unwrap()
    }

    pub fn play(&mut self, m: Move) {
        let n = self.pos().play(m);
        self.positions.push(n);
        self.moves.push(m);
    }

    pub fn undo(&mut self) -> bool {
        if self.moves.pop().is_some() {
            self.positions.pop();
            true
        } else {
            false
        }
    }

    pub fn outcome(&self) -> Outcome {
        let p = self.pos();
        if p.moves().is_empty() {
            return if p.in_check() { Outcome::Mate(p.side ^ BLACK) } else { Outcome::Stalemate };
        }
        if p.halfmove >= 100 {
            return Outcome::FiftyMoves;
        }
        if p.insufficient() {
            return Outcome::Material;
        }
        let k = p.key();
        if self.positions.iter().filter(|q| q.key() == k).count() >= 3 {
            return Outcome::Repetition;
        }
        Outcome::Playing
    }

    /// The moves in coordinates, space-separated (the app's saved game).
    pub fn to_text(&self) -> String {
        self.moves.iter().map(|m| m.uci()).collect::<Vec<_>>().join(" ")
    }

    /// A game from [`to_text`](Self::to_text); it stops at the first move it can't play.
    pub fn from_text(t: &str) -> Game {
        let mut g = Game::default();
        for w in t.split_whitespace() {
            match g.pos().parse_move(w) {
                Some(m) => g.play(m),
                None => break,
            }
        }
        g
    }

    /// The moves in algebraic notation, numbered: "1. e4 e5 2. Nf3".
    pub fn san_list(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (i, m) in self.moves.iter().enumerate() {
            let p = &self.positions[i];
            let s = p.san(*m);
            if p.side == WHITE {
                out.push(alloc::format!("{}. {}", p.fullmove, s));
            } else if i == 0 {
                out.push(alloc::format!("{}... {}", p.fullmove, s));
            } else {
                out.push(s);
            }
        }
        out
    }
}

// ---- The engine ----

const VALUE: [i32; 7] = [0, 100, 310, 330, 500, 900, 0];

/// Our own small square bonuses, from White's side (a1 first): knights and bishops
/// toward the centre, pawns forward, the king at home until the end.
fn square_bonus(k: u8, sq: u8, endgame: bool) -> i32 {
    let (f, r) = (file(sq) as i32, rank(sq) as i32);
    let centre = 6 - ((2 * f - 7).abs() + (2 * r - 7).abs()) / 2; // 0 at corners .. 6 in the middle
    match k {
        PAWN => {
            let mid = if (2..=5).contains(&f) { 4 } else { 0 };
            r * 6 + if (3..=4).contains(&r) { mid } else { 0 }
        }
        KNIGHT => centre * 6 - 12,
        BISHOP => centre * 3,
        ROOK => {
            if r == 6 {
                12
            } else {
                0
            }
        }
        QUEEN => centre,
        KING => {
            if endgame {
                centre * 6
            } else {
                -r * 12 + if f <= 2 || f >= 6 { 10 } else { 0 }
            }
        }
        _ => 0,
    }
}

/// The position's score for the side to move, in centipawns.
pub fn evaluate(p: &Position) -> i32 {
    let queens = p.board.iter().filter(|q| kind(**q) == QUEEN).count();
    let heavy: i32 = p.board.iter().map(|q| if matches!(kind(*q), KNIGHT | BISHOP | ROOK) { 1 } else { 0 }).sum();
    let endgame = queens == 0 || heavy <= 2;
    let mut s = 0;
    for sq in 0..64u8 {
        let q = p.board[sq as usize];
        if q == 0 {
            continue;
        }
        let k = kind(q);
        // from the piece's own side: Black's squares mirrored
        let own = if color(q) == WHITE { sq } else { sq ^ 56 };
        let v = VALUE[k as usize] + square_bonus(k, own, endgame);
        s += if color(q) == WHITE { v } else { -v };
    }
    if p.side == WHITE {
        s
    } else {
        -s
    }
}

const MATE: i32 = 100_000;

struct Search {
    nodes: u32,
    budget: u32,
    stopped: bool,
}

fn order(p: &Position, moves: &mut [Move], best: Option<Move>) {
    // the best move from the last depth first, then captures, most valuable victim first
    moves.sort_by_key(|m| {
        if Some(*m) == best {
            return -100_000;
        }
        let victim = VALUE[kind(p.board[m.to as usize]) as usize];
        let attacker = VALUE[kind(p.board[m.from as usize]) as usize];
        let promo = if m.promo == QUEEN { 800 } else { 0 };
        -(if victim > 0 { 10 * victim - attacker / 10 } else { 0 } + promo)
    });
}

impl Search {
    fn quiesce(&mut self, p: &Position, mut alpha: i32, beta: i32, depth: i32) -> i32 {
        self.nodes += 1;
        let stand = evaluate(p);
        if stand >= beta || depth <= -6 {
            return stand;
        }
        alpha = alpha.max(stand);
        let mut v = Vec::new();
        p.pseudo_moves(&mut v, true);
        order(p, &mut v, None);
        for m in v {
            let n = p.play(m);
            if n.attacked(n.king(p.side), n.side) {
                continue;
            }
            let s = -self.quiesce(&n, -beta, -alpha, depth - 1);
            if s >= beta {
                return s;
            }
            alpha = alpha.max(s);
        }
        alpha
    }

    fn negamax(&mut self, p: &Position, depth: i32, mut alpha: i32, beta: i32, ply: i32, seen: &mut Vec<u64>) -> i32 {
        if self.nodes >= self.budget {
            self.stopped = true;
            return 0;
        }
        let key = p.key();
        if ply > 0 && (seen.contains(&key) || p.halfmove >= 100) {
            return 0; // a repetition: call it a draw
        }
        if depth <= 0 {
            return self.quiesce(p, alpha, beta, 0);
        }
        self.nodes += 1;
        let mut moves = p.moves();
        if moves.is_empty() {
            return if p.in_check() { -MATE + ply } else { 0 };
        }
        order(p, &mut moves, None);
        seen.push(key);
        let mut best = -MATE;
        for m in moves {
            let s = -self.negamax(&p.play(m), depth - 1, -beta, -alpha, ply + 1, seen);
            if self.stopped {
                break;
            }
            best = best.max(s);
            alpha = alpha.max(s);
            if alpha >= beta {
                break;
            }
        }
        seen.pop();
        best
    }
}

/// The engine's move in a game: searches deeper until `budget` positions have been looked
/// at (or `max_depth`), keeping the best move of the last finished depth. `noise` (0..)
/// adds that many centipawns of chance to the moves' scores, for the easy level; `seed`
/// makes it repeatable.
pub fn best_move(g: &Game, max_depth: i32, budget: u32, noise: i32, seed: u32) -> Option<Move> {
    let p = *g.pos();
    let mut moves = p.moves();
    if moves.is_empty() {
        return None;
    }
    let mut seen: Vec<u64> = g.positions[..g.positions.len() - 1].iter().map(|q| q.key()).collect();
    let mut s = Search { nodes: 0, budget, stopped: false };
    let mut best = moves[0];
    let mut rng = seed | 1;
    for depth in 1..=max_depth {
        order(&p, &mut moves, Some(best));
        let mut alpha = -MATE - 1;
        let mut found = None;
        seen.push(p.key());
        for &m in &moves {
            let mut sc = -s.negamax(&p.play(m), depth - 1, -MATE - 1, -alpha, 1, &mut seen);
            if s.stopped {
                break;
            }
            if noise > 0 {
                rng ^= rng << 13;
                rng ^= rng >> 17;
                rng ^= rng << 5;
                sc += (rng % (noise as u32 + 1)) as i32;
            }
            if sc > alpha {
                alpha = sc;
                found = Some(m);
            }
        }
        seen.pop();
        if s.stopped {
            // an unfinished depth: keep its best only if it searched that move first
            if let Some(m) = found {
                if m == best {
                    best = m;
                }
            }
            break;
        }
        if let Some(m) = found {
            best = m;
        }
        if alpha >= MATE - 100 {
            break; // a mate found
        }
    }
    Some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn perft(p: &Position, depth: u32) -> u64 {
        if depth == 0 {
            return 1;
        }
        let m = p.moves();
        if depth == 1 {
            return m.len() as u64;
        }
        m.iter().map(|x| perft(&p.play(*x), depth - 1)).sum()
    }

    #[test]
    fn perft_counts() {
        // the well-known counts (Chess Programming Wiki, "Perft Results")
        let start = Position::default();
        assert_eq!([1, 2, 3, 4].map(|d| perft(&start, d)), [20, 400, 8902, 197281]);
        let kiwipete = Position::from_fen("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1").unwrap();
        assert_eq!([1, 2, 3].map(|d| perft(&kiwipete, d)), [48, 2039, 97862]);
        let p3 = Position::from_fen("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1").unwrap();
        assert_eq!([1, 2, 3, 4].map(|d| perft(&p3, d)), [14, 191, 2812, 43238]);
        let p4 = Position::from_fen("r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1").unwrap();
        assert_eq!([1, 2, 3].map(|d| perft(&p4, d)), [6, 264, 9467]);
        let p5 = Position::from_fen("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8").unwrap();
        assert_eq!([1, 2, 3].map(|d| perft(&p5, d)), [44, 1486, 62379]);
    }

    #[test]
    fn notation() {
        let p = Position::default();
        assert_eq!(p.fen(), START_FEN);
        let m = p.parse_move("Nf3").unwrap();
        assert_eq!(m.uci(), "g1f3");
        let mut g = Game::default();
        for mv in ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "Bxc6", "dxc6", "O-O"] {
            let m = g.pos().parse_move(mv).unwrap_or_else(|| panic!("{}", mv));
            g.play(m);
        }
        assert_eq!(g.san_list().join(" "), "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Bxc6 dxc6 5. O-O");
        assert_eq!(g.pos().fen(), "r1bqkbnr/1pp2ppp/p1p5/4p3/4P3/5N2/PPPP1PPP/RNBQ1RK1 b kq - 1 5");
        let back = Game::from_text(&g.to_text());
        assert_eq!(back.pos(), g.pos());
        // two knights that could take: say which
        let p = Position::from_fen("4k3/8/8/3p4/8/2N1N3/8/4K3 w - - 0 1").unwrap();
        let m = p.parse_move("c3d5").unwrap();
        assert_eq!(p.san(m), "Ncxd5");
        // promotion with mate; en passant
        let p = Position::from_fen("7k/4P3/7K/8/8/8/8/8 w - - 0 1").unwrap();
        assert_eq!(p.san(p.parse_move("e7e8q").unwrap()), "e8=Q#");
        let p = Position::from_fen("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1").unwrap();
        let m = p.parse_move("exd6").unwrap();
        assert_eq!(p.play(m).board[parse_square("d5").unwrap() as usize], 0);
    }

    #[test]
    fn endings() {
        let mut g = Game::default();
        for mv in ["f3", "e5", "g4", "Qh4"] {
            let m = g.pos().parse_move(mv).unwrap();
            g.play(m);
        }
        assert_eq!(g.outcome(), Outcome::Mate(BLACK));
        assert_eq!(g.san_list().last().unwrap(), "Qh4#");
        assert!(g.undo());
        assert_eq!(g.outcome(), Outcome::Playing);
        let g = Game { positions: alloc::vec![Position::from_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap()], moves: alloc::vec![] };
        assert_eq!(g.outcome(), Outcome::Stalemate);
        let g = Game { positions: alloc::vec![Position::from_fen("8/8/4k3/8/8/2N5/4K3/8 w - - 0 1").unwrap()], moves: alloc::vec![] };
        assert_eq!(g.outcome(), Outcome::Material);
        let mut g = Game::default();
        for mv in ["Nf3", "Nf6", "Ng1", "Ng8", "Nf3", "Nf6", "Ng1", "Ng8"] {
            let m = g.pos().parse_move(mv).unwrap();
            g.play(m);
        }
        assert_eq!(g.outcome(), Outcome::Repetition);
    }

    #[test]
    fn engine() {
        // mate in one
        let g = Game { positions: alloc::vec![Position::from_fen("6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1").unwrap()], moves: alloc::vec![] };
        let m = best_move(&g, 3, 20_000, 0, 1).unwrap();
        assert_eq!(g.pos().san(m), "Ra8#");
        // takes a free queen
        let g = Game { positions: alloc::vec![Position::from_fen("4k3/8/8/3q4/4P3/8/8/4K3 w - - 0 1").unwrap()], moves: alloc::vec![] };
        assert_eq!(g.pos().san(best_move(&g, 3, 20_000, 0, 1).unwrap()), "exd5");
        // a legal move from the start, at every level
        for (d, b, n) in [(1, 500, 80), (2, 4000, 20), (3, 20_000, 0), (4, 60_000, 0)] {
            let g = Game::default();
            let m = best_move(&g, d, b, n, 7).unwrap();
            assert!(g.pos().moves().contains(&m));
        }
    }
}
