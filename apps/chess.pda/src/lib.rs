//! Chess: against the Almanac (four levels) or two players on one device.
//!
//! The board fills the screen's width; a tap on a piece shows where it can go (dots, and
//! corners on pieces it can take), a tap on one of those squares moves it. The device
//! answers a moment later (the search runs after the screen shows the move). Undo, a
//! numbered move list, and the game kept between runs (`game.txt`). The rules and the
//! engine are in `crates/chessrules`; the pieces are our own 19 x 19 drawings below.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::ToString;
use alloc::vec::Vec;
use pda::ctl::{self, Kind, Rect};
use pda::dialog;
use pda::fs;
use pda::{AlertKind, App, Color, Event, Font};

use chessrules::{best_move, color, file, kind, rank, Game, Move, Outcome, BLACK, BISHOP, KNIGHT, QUEEN, ROOK, WHITE};

const B_NEW: u16 = 1;
const B_UNDO: u16 = 2;
const STATUS: u16 = 3;
const VIEW: u16 = 4;
const B_DONE: u16 = 5;

const M_NEW: u16 = 1;
const M_UNDO: u16 = 2;
const M_MOVES: u16 = 3;
const M_FLIP: u16 = 4;
const M_LEVEL: u16 = 5;
const M_ABOUT: u16 = 6;

const LEVELS: [&str; 4] = ["Easy", "Medium", "Hard", "Hardest"];
/// Per level: depth, positions looked at, chance added (centipawns).
const SEARCH: [(i32, u32, i32); 4] = [(1, 300, 150), (2, 3000, 30), (3, 20_000, 0), (4, 60_000, 0)];

const PIECE: i32 = 19;
#[rustfmt::skip]
const ART: [[&str; 19]; 6] = [
    // P
    [
        "...................",
        "...................",
        "...................",
        "........###........",
        ".......#####.......",
        ".......#####.......",
        ".......#####.......",
        "........###........",
        ".......#####.......",
        "........###........",
        "........###........",
        ".......#####.......",
        "......#######......",
        ".....#########.....",
        "....###########....",
        "....###########....",
        "...................",
        "...................",
        "...................",
    ],
    // N
    [
        "...................",
        "...................",
        "........#.#........",
        ".......#####.......",
        "......########.....",
        ".....##########....",
        "....#####.######...",
        "...#############...",
        "..######.#######...",
        "..####..########...",
        "...##..########....",
        "......########.....",
        ".....#########.....",
        "....##########.....",
        "...###########.....",
        "..#############....",
        "..#############....",
        "...................",
        "...................",
    ],
    // B
    [
        "...................",
        "...................",
        ".........#.........",
        "........###........",
        ".......#####.......",
        "......###.###......",
        "......##.####......",
        "......#.#####......",
        "......#######......",
        ".......#####.......",
        "........###........",
        ".......#####.......",
        "........###........",
        "........###........",
        ".......#####.......",
        "....###########....",
        "...#############...",
        "...................",
        "...................",
    ],
    // R
    [
        "...................",
        "...................",
        "....##.##.##.##....",
        "....##.##.##.##....",
        "....###########....",
        "....###########....",
        ".....#########.....",
        "......#######......",
        "......#######......",
        "......#######......",
        "......#######......",
        "......#######......",
        ".....#########.....",
        "....###########....",
        "...#############...",
        "...#############...",
        "...................",
        "...................",
        "...................",
    ],
    // Q
    [
        "...................",
        "...................",
        "...#.....#.....#...",
        "...##...###...##...",
        "...###.#####.###...",
        "...#############...",
        "....###########....",
        "....###########....",
        ".....#########.....",
        ".....#########.....",
        "......#######......",
        "......#######......",
        ".....#########.....",
        "....###########....",
        "...#############...",
        "...#############...",
        "...................",
        "...................",
        "...................",
    ],
    // K
    [
        "...................",
        "...................",
        "........#..........",
        ".......###.........",
        "........#..........",
        "......#####........",
        ".####.#####.####...",
        "##################.",
        "#################..",
        "#################..",
        ".###############...",
        "..#############....",
        "...###########.....",
        "...###########.....",
        "..#############....",
        "..#############....",
        "...................",
        "...................",
        "...................",
    ],
];

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Against the Almanac: the side the person plays.
    Versus(u8),
    TwoPlayers,
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Board,
    Moves,
}

struct Chess {
    screen: Screen,
    game: Game,
    mode: Mode,
    level: usize,
    /// Black at the bottom.
    flipped: bool,
    selected: Option<u8>,
    targets: Vec<Move>,
    /// The device is about to move (its timer is set).
    thinking: bool,
    /// The pieces' masks, made once: (body, inside, halo), each bitmap_len(19 + 2, 19 + 2).
    masks: Vec<[Vec<u8>; 3]>,
}

const M: i32 = PIECE + 2; // the masks have a pixel of room round the piece for its halo

fn bits_of(set: &dyn Fn(i32, i32) -> bool) -> Vec<u8> {
    let stride = ((M + 7) / 8) as usize;
    let mut b = alloc::vec![0u8; pda::bitmap_len(M, M)];
    for y in 0..M {
        for x in 0..M {
            if set(x, y) {
                b[y as usize * stride + (x / 8) as usize] |= 0x80 >> (x % 8);
            }
        }
    }
    b
}

fn make_masks() -> Vec<[Vec<u8>; 3]> {
    ART.iter()
        .map(|rows| {
            let on = |x: i32, y: i32| -> bool {
                let (px, py) = (x - 1, y - 1);
                (0..PIECE).contains(&px) && (0..PIECE).contains(&py) && rows[py as usize].as_bytes()[px as usize] == b'#'
            };
            let around = |x: i32, y: i32, all: bool| -> bool {
                let mut n = 0;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if on(x + dx, y + dy) {
                            n += 1;
                        }
                    }
                }
                if all {
                    n == 9
                } else {
                    n > 0
                }
            };
            [bits_of(&|x, y| on(x, y)), bits_of(&|x, y| around(x, y, true)), bits_of(&|x, y| around(x, y, false))]
        })
        .collect()
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

impl Chess {
    // ---- The board's geometry ----

    fn square_size(&self) -> i32 {
        let s = pda::screen();
        ((s.width - 4) / 8).min((bottom() - 20) / 8)
    }

    fn origin(&self) -> (i32, i32) {
        let s = pda::screen();
        let sq = self.square_size();
        ((s.width - 8 * sq) / 2, 18)
    }

    /// The top-left pixel of a square.
    fn square_xy(&self, sq: u8) -> (i32, i32) {
        let (ox, oy) = self.origin();
        let n = self.square_size();
        let (c, r) = (file(sq) as i32, rank(sq) as i32);
        let (col, row) = if self.flipped { (7 - c, r) } else { (c, 7 - r) };
        (ox + col * n, oy + row * n)
    }

    fn square_at(&self, x: i32, y: i32) -> Option<u8> {
        let (ox, oy) = self.origin();
        let n = self.square_size();
        if x < ox || y < oy || x >= ox + 8 * n || y >= oy + 8 * n {
            return None;
        }
        let (col, row) = ((x - ox) / n, (y - oy) / n);
        let (c, r) = if self.flipped { (7 - col, row) } else { (col, 7 - row) };
        Some((r * 8 + c) as u8)
    }

    // ---- Drawing ----

    fn draw_square(&self, sq: u8) {
        let n = self.square_size();
        let (x, y) = self.square_xy(sq);
        let dark = (file(sq) + rank(sq)) % 2 == 0;
        pda::fill_rect(x, y, n, n, Color::BG);
        if dark {
            if pda::color_mode() {
                pda::fill_rect(x, y, n, n, Color::CYAN);
            } else {
                // a light dot screen, so the pieces stand out on it
                for yy in (y..y + n).step_by(2) {
                    for xx in ((x + (yy - y) % 4 / 2)..x + n).step_by(2) {
                        pda::pixel(xx, yy, Color::TEXT);
                    }
                }
            }
        }
        let last = self.game.moves.last();
        if last.is_some_and(|m| m.from == sq || m.to == sq) {
            pda::rect(x + 1, y + 1, n - 2, n - 2, Color::ACCENT);
        }
        let p = self.game.pos().board[sq as usize];
        if p != 0 {
            let m = &self.masks[kind(p) as usize - 1];
            let (px, py) = (x + (n - M) / 2, y + (n - M) / 2);
            pda::bitmap(px, py, M, M, &m[2], Color::BG);
            pda::bitmap(px, py, M, M, &m[0], Color::TEXT);
            if color(p) == WHITE {
                pda::bitmap(px, py, M, M, &m[1], Color::BG);
            }
        }
        if self.selected == Some(sq) {
            pda::rect(x, y, n, n, Color::TEXT);
            pda::rect(x + 1, y + 1, n - 2, n - 2, Color::TEXT);
        }
        if self.targets.iter().any(|m| m.to == sq) {
            if p == 0 && !(kind(self.game.pos().board[self.selected.unwrap_or(0) as usize]) == chessrules::PAWN && Some(sq) == self.game.pos().ep) {
                pda::fill_circle(x + n / 2, y + n / 2, 4, Color::BG);
                pda::fill_circle(x + n / 2, y + n / 2, 3, Color::TEXT);
            } else {
                // a piece that can be taken: corners
                for (cx, cy, dx, dy) in [(x, y, 1, 1), (x + n - 1, y, -1, 1), (x, y + n - 1, 1, -1), (x + n - 1, y + n - 1, -1, -1)] {
                    for i in 0..5 {
                        for t in 0..2 {
                            pda::pixel(cx + dx * i, cy + dy * t, Color::TEXT);
                            pda::pixel(cx + dx * t, cy + dy * i, Color::TEXT);
                        }
                    }
                }
            }
        }
    }

    fn draw_board(&self) {
        if self.screen != Screen::Board {
            return;
        }
        for sq in 0..64 {
            self.draw_square(sq);
        }
        let (ox, oy) = self.origin();
        let n = self.square_size();
        pda::rect(ox - 1, oy - 1, 8 * n + 2, 8 * n + 2, Color::FRAME);
        pda::spots::show(&[pda::spots::Spot::new(ox, oy, 8 * n, 8 * n).grid(8, 8)]);
    }

    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    fn side_name(side: u8) -> &'static str {
        if side == WHITE {
            "White"
        } else {
            "Black"
        }
    }

    /// The status line for the game as it stands.
    fn show_state(&self) {
        let p = self.game.pos();
        let o = self.game.outcome();
        let t = if o != Outcome::Playing {
            o.text().to_string()
        } else if self.thinking {
            "Thinking...".to_string()
        } else {
            let who = match self.mode {
                Mode::Versus(me) if p.side == me => "Your move".to_string(),
                Mode::Versus(_) => format!("{} to move", Self::side_name(p.side)),
                Mode::TwoPlayers => format!("{} to move", Self::side_name(p.side)),
            };
            if p.in_check() {
                format!("Check! {}", who)
            } else {
                who
            }
        };
        self.status(&t);
    }

    fn show_board(&mut self) {
        self.screen = Screen::Board;
        ctl::clear();
        let s = pda::screen();
        pda::title("Chess");
        let mut x = 1 + button(B_NEW, 1, "New") + 4;
        x += button(B_UNDO, x, "Undo") + 4;
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, bottom() + 4, s.width - x - 2, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
        pda::form_draw();
        self.draw_board();
        self.show_state();
    }

    // ---- Playing ----

    fn save(&self) {
        let mode = match self.mode {
            Mode::Versus(WHITE) => "white",
            Mode::Versus(_) => "black",
            Mode::TwoPlayers => "two",
        };
        let _ = fs::write("game.txt", format!("{} {} {}\n{}\n", mode, self.level, if self.flipped { 1 } else { 0 }, self.game.to_text()));
    }

    fn device_turn(&self) -> bool {
        matches!(self.mode, Mode::Versus(me) if self.game.pos().side != me) && self.game.outcome() == Outcome::Playing
    }

    /// After a move: the end of the game, or the device's turn.
    fn after_move(&mut self) {
        self.selected = None;
        self.targets.clear();
        self.save();
        self.draw_board();
        let o = self.game.outcome();
        if o != Outcome::Playing {
            self.show_state();
            pda::alert(AlertKind::Info, "Game Over", o.text(), "OK");
            return;
        }
        if self.device_turn() {
            self.thinking = true;
            pda::set_timer(Some(30)); // let the screen show the move first
        }
        self.show_state();
    }

    fn device_move(&mut self) {
        self.thinking = false;
        if !self.device_turn() {
            return self.show_state();
        }
        let (depth, budget, noise) = SEARCH[self.level.min(3)];
        if let Some(m) = best_move(&self.game, depth, budget, noise, pda::time::millis()) {
            self.game.play(m);
        }
        self.after_move();
    }

    fn tap(&mut self, sq: u8) {
        if self.thinking || self.game.outcome() != Outcome::Playing {
            return;
        }
        if let Mode::Versus(me) = self.mode {
            if self.game.pos().side != me {
                return;
            }
        }
        let p = self.game.pos().board[sq as usize];
        if let Some(m) = self.targets.iter().find(|m| m.to == sq).copied() {
            let mut m = m;
            if m.promo != 0 {
                let kinds = [QUEEN, ROOK, BISHOP, KNIGHT];
                let Some(i) = dialog::choose("Promote To", &["Queen", "Rook", "Bishop", "Knight"], Some(0)) else { return };
                m.promo = kinds[i];
            }
            self.game.play(m);
            return self.after_move();
        }
        let old = self.selected;
        if p != 0 && color(p) == self.game.pos().side && old != Some(sq) {
            self.selected = Some(sq);
            self.targets = self.game.pos().moves_from(sq);
            self.status(if self.targets.is_empty() { "That piece can't move" } else { "Where to?" });
        } else {
            self.selected = None;
            self.targets.clear();
            self.show_state();
        }
        self.draw_board();
    }

    fn undo(&mut self) {
        if self.thinking {
            return;
        }
        let plies = match self.mode {
            // back to the person's own move
            Mode::Versus(me) => {
                if self.game.pos().side == me {
                    2
                } else {
                    1
                }
            }
            Mode::TwoPlayers => 1,
        };
        let mut undone = false;
        for _ in 0..plies {
            undone |= self.game.undo();
        }
        if !undone {
            return self.status("Nothing to undo");
        }
        self.selected = None;
        self.targets.clear();
        self.save();
        self.draw_board();
        // undoing the device's only move (playing Black) gives it the move again
        if self.device_turn() {
            self.thinking = true;
            pda::set_timer(Some(30));
        }
        self.show_state();
    }

    fn new_game(&mut self) {
        let Some(i) = dialog::choose("New Game", &["Play White against the Almanac", "Play Black against the Almanac", "Two players"], Some(0)) else { return };
        self.mode = match i {
            0 => Mode::Versus(WHITE),
            1 => Mode::Versus(BLACK),
            _ => Mode::TwoPlayers,
        };
        self.flipped = self.mode == Mode::Versus(BLACK);
        self.game = Game::default();
        self.thinking = false;
        self.selected = None;
        self.targets.clear();
        self.save();
        self.show_board();
        if self.device_turn() {
            self.thinking = true;
            pda::set_timer(Some(30));
            self.show_state();
        }
    }

    fn show_moves(&mut self) {
        self.screen = Screen::Moves;
        ctl::clear();
        let s = pda::screen();
        pda::title("Moves");
        let list = self.game.san_list();
        let text = if list.is_empty() { "No moves yet.".to_string() } else { list.join(" ") };
        let o = self.game.outcome();
        let text = if o != Outcome::Playing { format!("{}\n\n**{}**", text, o.text()) } else { text };
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(4, 20, s.width - 8, bottom() - 22), "", 0);
        let _ = ctl::set_long_text(VIEW, &text);
        button(B_DONE, 1, "Done");
        pda::form_draw();
    }

    fn menu(&mut self, id: u16) {
        match id {
            M_NEW => self.new_game(),
            M_UNDO => self.undo(),
            M_MOVES => self.show_moves(),
            M_FLIP => {
                self.flipped = !self.flipped;
                self.save();
                self.draw_board();
            }
            M_LEVEL => {
                if let Some(i) = dialog::choose("Level", &LEVELS, Some(self.level)) {
                    self.level = i;
                    self.save();
                    self.status(&format!("Level: {}", LEVELS[i]));
                }
            }
            M_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Chess",
                    "Chess 1.0\n\nChoose a piece, then where it goes. Play the Almanac at four levels, or a friend on the same device.",
                    "OK",
                );
            }
            _ => {}
        }
    }
}

impl App for Chess {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Game", M_NEW, "New Game...", Some('N')),
            ("Game", M_UNDO, "Undo Move", Some('U')),
            ("Game", M_MOVES, "Moves", Some('M')),
            ("Game", M_FLIP, "Turn Board Round", None),
            ("Options", M_LEVEL, "Level...", None),
            ("Options", M_ABOUT, "About Chess", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let saved = fs::read_to_string("game.txt").unwrap_or_default();
        let mut lines = saved.lines();
        let head: Vec<&str> = lines.next().unwrap_or("").split_whitespace().collect();
        let mode = match head.first().copied() {
            Some("black") => Mode::Versus(BLACK),
            Some("two") => Mode::TwoPlayers,
            _ => Mode::Versus(WHITE),
        };
        let level = head.get(1).and_then(|s| s.parse().ok()).unwrap_or(1usize).min(3);
        let flipped = head.get(2) == Some(&"1");
        let game = Game::from_text(lines.next().unwrap_or(""));
        let mut c = Chess { screen: Screen::Board, game, mode, level, flipped, selected: None, targets: Vec::new(), thinking: false, masks: make_masks() };
        c.show_board();
        if c.device_turn() {
            c.thinking = true;
            pda::set_timer(Some(30));
            c.show_state();
        }
        c
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Redraw => self.draw_board(),
            Event::Timer => self.device_move(),
            Event::PenDown { x, y } if self.screen == Screen::Board => {
                if let Some(sq) = self.square_at(x, y) {
                    self.tap(sq);
                }
            }
            Event::Control { id, .. } => match id {
                B_NEW => self.new_game(),
                B_UNDO => self.undo(),
                B_DONE => self.show_board(),
                _ => {}
            },
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }
}

pda::app!(Chess);
