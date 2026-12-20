//! Board Games: Reversi, Checkers, Go and Backgammon, against the Almanac at three levels or two
//! people on one device.
//!
//! The first screen shows the four; each keeps its own game, so one can be left for another. This
//! file is what they share: the frame round the board, whose turn it is, the levels, Undo and the
//! files. A game (`reversi.rs`, `checkers.rs`, `go.rs`, `gammon.rs`) is a `Table`: it draws itself
//! and takes the pen. The rules and the device's play are `crates/tabletop`'s.
//!
//! A game's file (`go.game`): a line `players me level lines handicap`, the game's own line, then
//! the positions Undo goes back to, the newest last.
#![no_std]

extern crate alloc;

mod checkers;
mod draw;
mod gammon;
mod go;
mod reversi;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use draw::{centered, disc, inside};
use pda::ctl::{self, style, Kind, Rect};
use pda::spots::{self, Spot};
use pda::{dialog, fs, AlertKind, App, Color, Event, Font};
use tabletop::Rng;

const B_NEW: u16 = 1;
const B_UNDO: u16 = 2;
const B_EXTRA: u16 = 3;
const B_BACK: u16 = 4;
const STATUS: u16 = 5;

const M_NEW: u16 = 1;
const M_UNDO: u16 = 2;
const M_RULES: u16 = 3;
const M_GAMES: u16 = 4;
const M_LEVEL: u16 = 5;
const M_LINES: u16 = 6;
const M_HANDICAP: u16 = 7;
const M_ABOUT: u16 = 8;

const LEVELS: [&str; 3] = ["Easy", "Medium", "Hard"];
const KINDS: [(&str, &str); 4] = [("Reversi", "reversi.game"), ("Checkers", "checkers.game"), ("Go", "go.game"), ("Backgammon", "backgammon.game")];
const REVERSI: usize = 0;
const CHECKERS: usize = 1;
const GO: usize = 2;
/// How far Undo goes back.
const UNDOS: usize = 40;

pub type Level = usize;

#[derive(Clone, Copy, PartialEq)]
pub enum Pen {
    Down,
    Move,
    Up,
}

/// What the pen or the extra button did.
pub enum Act {
    None,
    /// Something to show: a piece chosen.
    Draw,
    /// The game went on, but not by a move Undo should go back to.
    Went,
    Moved,
    /// Not allowed, and why (also drawn again).
    Say(&'static str),
}

/// How the device's thinking goes.
pub enum Think {
    More { ms: u32, draw: bool, percent: Option<u32> },
    Done,
}

/// A game on the table.
pub trait Table {
    /// All of it as one line of text.
    fn text(&self) -> String;
    fn turn(&self) -> usize;
    /// The winner (None: a draw) and how, once it is over.
    fn result(&self) -> Option<(Option<usize>, String)>;
    /// A number for each player beside the board, and what it counts.
    fn counts(&self) -> Option<[u32; 2]> {
        None
    }
    fn counting(&self) -> &'static str {
        ""
    }
    /// After whose turn it is.
    fn note(&self) -> Option<&'static str> {
        None
    }
    /// The device waits for the people here, whoever's turn it is; what to say.
    fn pause(&self) -> Option<String> {
        None
    }
    fn names(&self) -> [&'static str; 2] {
        ["Dark", "Light"]
    }
    /// Takes the whole width.
    fn wide(&self) -> bool {
        false
    }
    /// A button of its own.
    fn extra(&self) -> Option<&'static str> {
        None
    }
    fn press_extra(&mut self, _rng: &mut Rng) -> Act {
        Act::None
    }
    /// `show`: a person is to move, so where they can.
    fn draw(&self, r: Rect, show: bool);
    fn pen(&mut self, p: Pen, r: Rect, x: i32, y: i32) -> Act;
    /// The places to tap, for a device worked with keys.
    fn spots(&self, r: Rect) -> Vec<Spot>;
    /// One step of the device's turn.
    fn think(&mut self, level: Level, rng: &mut Rng) -> Think;
    /// Kept for the next game (Backgammon's score).
    fn next_game(&self) -> Option<String> {
        None
    }
    fn about(&self) -> String {
        String::new()
    }
}

/// How a game is played, and the game.
struct Match {
    kind: usize,
    table: Box<dyn Table>,
    /// Against the Almanac, and which player the person is.
    versus: bool,
    me: usize,
    level: usize,
    lines: usize,
    handicap: usize,
    past: Vec<String>,
}

fn make(kind: usize, text: &str, flip: bool) -> Option<Box<dyn Table>> {
    Some(match kind {
        REVERSI => Box::new(reversi::from_text(text)?),
        CHECKERS => Box::new(checkers::from_text(text, flip)?),
        GO => Box::new(go::from_text(text)?),
        _ => Box::new(gammon::from_text(text)?),
    })
}

impl Match {
    fn fresh(&self, seed: u32) -> Box<dyn Table> {
        match self.kind {
            REVERSI => Box::new(reversi::fresh()),
            CHECKERS => Box::new(checkers::fresh(self.flip())),
            GO => Box::new(go::fresh(self.lines, self.handicap)),
            _ => {
                let score = self.table.next_game().unwrap_or_default();
                let mut n = score.split(' ').map(|n| n.parse().unwrap_or(0));
                Box::new(gammon::fresh(seed, [n.next().unwrap_or(0), n.next().unwrap_or(0)]))
            }
        }
    }

    /// The person sits at the bottom.
    fn flip(&self) -> bool {
        self.versus && self.me == 1
    }

    fn load(kind: usize, seed: u32) -> Match {
        let text = fs::read_to_string(KINDS[kind].1).unwrap_or_default();
        let mut lines = text.lines();
        let head: Vec<&str> = lines.next().unwrap_or("").split_whitespace().collect();
        let number = |k: usize, or: usize, ok: &[usize]| head.get(k).and_then(|n| n.parse().ok()).filter(|n| ok.contains(n)).unwrap_or(or);
        let mut m = Match {
            kind,
            table: Box::new(reversi::fresh()),
            versus: head.first() != Some(&"two"),
            me: number(1, 0, &[0, 1]),
            level: number(2, 0, &[0, 1, 2]),
            lines: number(3, 9, &[9, 13, 19]),
            handicap: number(4, 0, &[0, 2, 3, 4, 5, 6, 7, 8, 9]),
            past: Vec::new(),
        };
        m.table = match lines.next().and_then(|t| make(kind, t, m.flip())) {
            Some(t) => t,
            None => m.fresh(seed),
        };
        m.past = lines.map(|l| l.to_string()).collect();
        m
    }

    fn save(&self) {
        let mut t = format!("{} {} {} {} {}\n{}\n", if self.versus { "almanac" } else { "two" }, self.me, self.level, self.lines, self.handicap, self.table.text());
        for p in &self.past {
            t.push_str(p);
            t.push('\n');
        }
        let _ = fs::write(KINDS[self.kind].1, t);
    }

    fn device_turn(&self) -> bool {
        self.versus && self.table.turn() != self.me && self.table.pause().is_none() && self.table.result().is_none()
    }

    /// The game's own button; the dice are not the person's while the device has them.
    fn extra(&self) -> Option<&'static str> {
        self.table.extra().filter(|_| !(self.table.wide() && self.device_turn()))
    }

    /// The line at the bottom.
    fn status(&self) -> String {
        let t = &self.table;
        if let Some((winner, how)) = t.result() {
            return match winner {
                None => format!("A draw. {}", how),
                Some(w) if self.versus => format!("{} {}", if w == self.me { "You win." } else { "The Almanac wins." }, how),
                Some(w) => format!("{} wins. {}", t.names()[w], how),
            };
        }
        if let Some(p) = t.pause() {
            return p;
        }
        let who = if !self.versus {
            format!("{} to move", t.names()[t.turn()])
        } else if t.turn() == self.me {
            "Your turn".to_string()
        } else {
            "Thinking...".to_string()
        };
        match t.note() {
            Some(n) => format!("{} {}", who, n),
            None => who,
        }
    }
}

struct Games {
    /// None: the first screen.
    game: Option<Match>,
    thinking: bool,
    /// The extra button as shown.
    button: Option<&'static str>,
    rng: Rng,
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn tile(k: usize) -> Rect {
    let s = pda::screen();
    let (w, h) = ((s.width - 12) / 2, (s.height - 26) / 2);
    Rect::new(4 + (k as i32 % 2) * (w + 4), 20 + (k as i32 / 2) * (h + 4), w, h)
}

/// The board's place, and the column beside it when it is not a wide one.
fn places(wide: bool) -> (Rect, Rect) {
    let s = pda::screen();
    let h = bottom() - 18;
    if wide {
        return (Rect::new(0, 17, s.width, h), Rect::new(0, 0, 0, 0));
    }
    let side = h.min(s.width - 32);
    (Rect::new(1, 17, side, h), Rect::new(side + 2, 17, s.width - side - 3, h))
}

impl Games {
    // ---- The first screen ----

    fn show_tiles(&mut self) {
        self.game = None;
        self.stop_thinking();
        self.menus();
        ctl::clear();
        pda::title("Board Games");
        pda::form_draw();
        self.draw_tiles();
    }

    fn draw_tiles(&self) {
        for (k, (name, file)) in KINDS.iter().enumerate() {
            let r = tile(k);
            pda::fill_rect(r.x, r.y, r.w, r.h, Color::BG);
            pda::round_rect(r.x, r.y, r.w, r.h, 5, Color::FRAME);
            let (cx, cy) = (r.x + r.w / 2, r.y + (r.h - 34) / 2 + 2);
            match k {
                REVERSI => {
                    for (i, j, who) in [(0, 0, 1), (1, 0, 0), (0, 1, 0), (1, 1, 1)] {
                        let (x, y) = (cx - 24 + i * 24, cy - 24 + j * 24);
                        pda::rect(x, y, 25, 25, Color::BLACK);
                        disc(x + 12, y + 12, 9, who);
                    }
                }
                CHECKERS => {
                    for k in 0..9 {
                        let q = Rect::new(cx - 27 + k % 3 * 18, cy - 27 + k / 3 * 18, 18, 18);
                        if k % 2 == 0 {
                            draw::shaded(q);
                        }
                        if matches!(k, 0 | 4 | 8) {
                            disc(q.x + 9, q.y + 9, 7, (k == 0) as usize);
                        }
                    }
                    pda::rect(cx - 28, cy - 28, 56, 56, Color::BLACK);
                }
                GO => {
                    for k in -2..=2 {
                        pda::line(cx - 28, cy + k * 12, cx + 28, cy + k * 12, Color::BLACK);
                        pda::line(cx + k * 12, cy - 28, cx + k * 12, cy + 28, Color::BLACK);
                    }
                    for (i, j, who) in [(0, -1, 0), (-1, 0, 0), (1, 0, 0), (0, 0, 1), (0, 1, 1), (1, 1, 0), (-1, 1, 1)] {
                        disc(cx + i * 12, cy + j * 12, 5, who);
                    }
                }
                _ => {
                    for p in 0..5 {
                        for k in 0..36 {
                            let half = (36 - k) / 6;
                            let x = cx - 24 + p * 12;
                            let y = cy + 27 - k;
                            if p % 2 == 0 {
                                pda::fill_rect(x - half, y, 2 * half + 1, 1, Color::BLACK);
                            } else {
                                pda::pixel(x - half, y, Color::BLACK);
                                pda::pixel(x + half, y, Color::BLACK);
                            }
                        }
                    }
                    draw::die(cx - 24, cy - 28, 20, 5, false);
                    draw::die(cx + 4, cy - 28, 20, 3, false);
                }
            }
            let y = r.y + r.h - 30;
            centered(Font::Bold, Rect::new(r.x, y, r.w, 14), name, Color::TEXT);
            let state = if fs::size(file).is_err() {
                "Not played yet".to_string()
            } else {
                // read without its past, which the line does not need
                let m = Match::load(k, 1);
                if m.table.result().is_some() {
                    "Finished".to_string()
                } else if m.versus && m.table.turn() == m.me {
                    "Your turn".to_string()
                } else if m.versus {
                    "The Almanac's turn".to_string()
                } else {
                    format!("{} to move", m.table.names()[m.table.turn()])
                }
            };
            centered(Font::Small, Rect::new(r.x, y + 14, r.w, 12), &state, Color::TEXT);
        }
        let all: Vec<Spot> = (0..KINDS.len()).map(|k| tile(k)).map(|r| Spot::new(r.x, r.y, r.w, r.h)).collect();
        spots::show(&all);
    }

    fn menus(&self) {
        pda::menu::clear();
        let add = |m, id, l, s| {
            let _ = pda::menu::add(m, id, l, s);
        };
        if let Some(g) = &self.game {
            add("Game", M_NEW, "New Game...", Some('N'));
            add("Game", M_UNDO, "Undo Move", Some('U'));
            add("Game", M_RULES, "Rules", Some('R'));
            add("Game", M_GAMES, "Other Games", Some('G'));
            add("Options", M_LEVEL, "Level...", Some('L'));
            if g.kind == GO {
                add("Options", M_LINES, "Board Size...", None);
                add("Options", M_HANDICAP, "Handicap...", None);
            }
        }
        add("Options", M_ABOUT, "About Board Games", None);
    }

    // ---- A game ----

    fn open(&mut self, kind: usize) {
        let first = fs::size(KINDS[kind].1).is_err();
        self.game = Some(Match::load(kind, self.rng.next()));
        self.menus();
        self.show_game();
        self.go_on();
        if first {
            self.rules();
        }
    }

    fn show_game(&mut self) {
        let Some(g) = &self.game else { return };
        ctl::clear();
        let s = pda::screen();
        pda::title(KINDS[g.kind].0);
        let bw = pda::text_width(Font::Std, "Games") + 10;
        let _ = ctl::add(B_BACK, Kind::Button, Rect::new(s.width - bw - 1, 1, bw, 13), "Games", 0);
        let _ = ctl::set_style(B_BACK, style::BUTTON_SMALL);
        let mut x = 1;
        self.button = g.extra();
        for (id, t) in [(B_NEW, Some("New")), (B_UNDO, Some("Undo")), (B_EXTRA, self.button)] {
            if let Some(t) = t {
                let w = pda::text_width(Font::Std, t) + 12;
                let _ = ctl::add(id, Kind::Button, Rect::new(x, bottom() + 1, w, 16), t, 0);
                x += w + 3;
            }
        }
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x + 2, bottom() + 4, s.width - x - 3, Font::Small.height() + 1), &g.status(), 0);
        let _ = ctl::set_font(STATUS, Font::Small);
        self.paint();
    }

    fn paint(&self) {
        pda::form_draw();
        self.draw_board();
    }

    fn draw_board(&self) {
        let Some(g) = &self.game else { return self.draw_tiles() };
        let (r, side) = places(g.table.wide());
        g.table.draw(r, !self.thinking && !g.device_turn() && g.table.result().is_none());
        spots::show(&g.table.spots(r));
        let Some(n) = g.table.counts() else { return };
        // the players beside the board, the person (or the first) at the bottom
        pda::fill_rect(side.x, side.y, side.w, side.h, Color::BG);
        let below = if g.versus { g.me } else { 0 };
        let cx = side.x + side.w / 2;
        for (who, y) in [(1 - below, side.y + 12), (below, side.y + side.h - 40)] {
            disc(cx, y, 8, who);
            if g.table.turn() == who && g.table.result().is_none() {
                pda::rect(cx - 12, y - 12, 25, 25, Color::FRAME);
            }
            centered(Font::Bold, Rect::new(side.x, y + 14, side.w, 14), &n[who].to_string(), Color::TEXT);
            centered(Font::Small, Rect::new(side.x, y + 26, side.w, 12), g.table.counting(), Color::TEXT);
        }
    }

    /// After anything changed: the board, the line at the bottom, the extra button.
    fn refresh(&mut self) {
        let Some(g) = &self.game else { return };
        if g.extra() != self.button {
            return self.show_game();
        }
        self.draw_board();
        self.say(&g.status());
    }

    fn say(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    fn stop_thinking(&mut self) {
        self.thinking = false;
        pda::set_timer(None);
    }

    /// The device's turn begins, if it is.
    fn go_on(&mut self) {
        if self.game.as_ref().is_some_and(|g| g.device_turn()) {
            self.thinking = true;
            pda::set_timer(Some(300)); // a moment to see what happened
        }
    }

    /// What a person's pen or button did.
    fn did(&mut self, act: Act, before: String) {
        let Some(g) = &mut self.game else { return };
        match act {
            Act::None => return,
            Act::Draw => return self.refresh(),
            Act::Say(t) => {
                self.draw_board();
                return self.say(t);
            }
            Act::Moved => {
                if g.past.len() >= UNDOS {
                    g.past.remove(0);
                }
                g.past.push(before);
            }
            Act::Went => {}
        }
        g.save();
        self.refresh();
        self.ended();
        self.go_on();
    }

    fn ended(&self) {
        let Some(g) = &self.game else { return };
        if g.table.result().is_some() {
            pda::alert(AlertKind::Info, "Game Over", &g.status(), "OK");
            self.paint();
        }
    }

    fn pen(&mut self, p: Pen, x: i32, y: i32) {
        let Some(g) = &mut self.game else {
            if p == Pen::Down {
                if let Some(k) = (0..4).find(|k| inside(tile(*k), x, y)) {
                    self.open(k);
                }
            }
            return;
        };
        let (r, _) = places(g.table.wide());
        if self.thinking || g.table.result().is_some() || (p == Pen::Down && !inside(r, x, y)) {
            return;
        }
        // Go's moves come with the pen's lifting; only then is the position before it needed
        let before = if p == Pen::Move { String::new() } else { g.table.text() };
        let act = g.table.pen(p, r, x, y);
        self.did(act, before);
    }

    fn timer(&mut self) {
        let Some(g) = &mut self.game else { return };
        if !self.thinking {
            return;
        }
        let level = g.level;
        match g.table.think(level, &mut self.rng) {
            Think::More { ms, draw, percent } => {
                pda::set_timer(Some(ms));
                if draw {
                    self.draw_board();
                    let g = self.game.as_ref();
                    if let Some(n) = g.and_then(|g| g.table.note()) {
                        self.say(&format!("The Almanac {}", n));
                    }
                } else if let Some(p) = percent.filter(|p| p % 10 == 0 && *p > 0) {
                    self.say(&format!("Thinking... {}%", p));
                }
            }
            Think::Done => {
                g.save();
                self.stop_thinking();
                self.refresh();
                self.ended();
                self.go_on(); // still its turn, as when the person cannot move
            }
        }
    }

    fn undo(&mut self) {
        let Some(g) = &mut self.game else { return };
        let flip = g.flip();
        let Some(t) = g.past.pop().and_then(|t| make(g.kind, &t, flip)) else { return self.say("Nothing to undo") };
        g.table = t;
        g.save();
        self.stop_thinking();
        self.refresh();
        self.go_on();
    }

    fn new_game(&mut self) {
        let Some(g) = &mut self.game else { return };
        let names = g.table.names();
        let (a, b) = (format!("You are {} and begin", names[0]), format!("You are {}", names[1]));
        let dice = g.kind > GO;
        let items = if dice { alloc::vec!["Against the Almanac", "Two players"] } else { alloc::vec![a.as_str(), b.as_str(), "Two players"] };
        let last = items.len() - 1;
        let was = if !g.versus { last } else if dice { 0 } else { g.me };
        let Some(i) = dialog::choose("New Game", &items, Some(was)) else { return self.paint() };
        g.versus = i != last;
        g.me = if g.versus { i } else { 0 };
        self.start();
    }

    fn start(&mut self) {
        let seed = self.rng.next();
        if let Some(g) = &mut self.game {
            g.table = g.fresh(seed);
            g.past.clear();
            g.save();
        }
        self.stop_thinking();
        self.show_game();
        self.go_on();
    }

    fn rules(&mut self) {
        let Some(g) = &self.game else { return };
        let (title, text) = match g.kind {
            REVERSI => ("Reversi", "Put a disc so that it and another of yours have the other's discs in a straight line between them: they all turn to yours. Who cannot move is passed by. The most discs at the end win."),
            CHECKERS => ("Checkers", "Choose a piece, then where it goes: one dark square forward. Jump the other's pieces to take them; a jump must be taken, and gone on with. A piece at the far row becomes a king and goes both ways. Who cannot move loses."),
            GO => ("Go", "Put stones on the crossings. Stones with no empty crossing beside their group are taken. Nobody may bring an earlier position back. Pass when nothing is left to gain: after two passes choose the dead stones, then Done. Stones and the room they surround count."),
            _ => ("Backgammon", "Bring your men round to the bottom right, then off. Each die moves a man. Two or more of the other's men close a point; one alone is hit and starts again from the bar. Choose a man, then where it goes."),
        };
        pda::alert(AlertKind::Info, title, text, "OK");
        self.paint();
    }

    fn menu(&mut self, id: u16) {
        if self.game.is_none() && id != M_ABOUT {
            return;
        }
        match id {
            M_NEW => self.new_game(),
            M_UNDO => self.undo(),
            M_RULES => self.rules(),
            M_GAMES => self.show_tiles(),
            M_LEVEL => {
                let Some(g) = &mut self.game else { return };
                let pick = dialog::choose("Level", &LEVELS, Some(g.level));
                if let Some(i) = pick {
                    g.level = i;
                    g.save();
                }
                self.paint();
            }
            M_LINES | M_HANDICAP => {
                let Some(g) = &mut self.game else { return };
                let pick = if id == M_LINES {
                    let was = [9, 13, 19].iter().position(|n| *n == g.lines);
                    dialog::choose("Board Size", &["9 lines", "13 lines", "19 lines"], was).map(|i| g.lines = [9, 13, 19][i])
                } else {
                    let names = ["None", "2 stones", "3 stones", "4 stones", "5 stones", "6 stones", "7 stones", "8 stones", "9 stones"];
                    dialog::choose("Black's Handicap", &names, Some(g.handicap.saturating_sub(1))).map(|i| g.handicap = if i == 0 { 0 } else { i + 1 })
                };
                if pick.is_some() {
                    g.save();
                }
                // what it changes is the next game: now, if this one has not begun
                let begun = !g.past.is_empty();
                if pick.is_some() && !begun {
                    return self.start();
                }
                self.paint();
                if pick.is_some() {
                    self.say("From the next game on");
                }
            }
            M_ABOUT => {
                let more = self.game.as_ref().map(|g| g.table.about()).filter(|t| !t.is_empty()).map(|t| format!("\n\nThis game: {}.", t)).unwrap_or_default();
                pda::alert(AlertKind::Info, "About Board Games", &format!("Board Games 1.0\n\nReversi, Checkers, Go and Backgammon, against the Almanac or a friend on the same device.{}", more), "OK");
                self.paint();
            }
            _ => {}
        }
    }

    fn extra(&mut self) {
        let Some(g) = &mut self.game else { return };
        if self.thinking {
            return;
        }
        let before = g.table.text();
        let act = g.table.press_extra(&mut self.rng);
        self.did(act, before);
    }
}

impl App for Games {
    fn start() -> Self {
        let seed = pda::time::now() as u32 ^ pda::time::millis().rotate_left(16);
        let mut g = Games { game: None, thinking: false, button: None, rng: Rng::new(seed) };
        g.show_tiles();
        g
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Redraw => self.paint(),
            Event::Timer => self.timer(),
            Event::PenDown { x, y } => self.pen(Pen::Down, x, y),
            Event::PenMove { x, y } => self.pen(Pen::Move, x, y),
            Event::PenUp { x, y } => self.pen(Pen::Up, x, y),
            Event::Control { id, .. } => match id {
                B_NEW => self.new_game(),
                B_UNDO => self.undo(),
                B_EXTRA => self.extra(),
                B_BACK => self.show_tiles(),
                _ => {}
            },
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }
}

pda::app!(Games);
