//! Pixels: small pictures drawn a pixel at a time (icons, sprites, patterns), up to 64 x 64,
//! in 16 inks. Each is a PNG file in the app's folder (`Little_ship.png`, its title kept
//! inside), so any picture program opens it; PNG files that small put there can be edited too.
//!
//! The first screen shows the pictures: tap one to open it, hold it for the rest. A picture
//! has the canvas, the tools at its right (Box and Oval tapped again draw filled ones), the inks
//! below. Zoom shows a part of it: the small picture under the tools shows which, and dragging
//! there moves it. A black-and-white screen offers the greys and shows colours as greys.
//!
//! The pictures, the drawing and the files are `crates/pixelgrid`'s; this file shows and asks.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
use pda::ctl::{self, flags, style, Kind as Ctl, Rect};
use pda::dialog::{self, Input};
use pda::spots::{self, Edges, Spot};
use pda::{AlertKind, App, Color, Event, Font, Key};
use pixelgrid::{free_file_name, lightness, read_png, shade, title_of, to_png, Art, History, Panel, BLACK, INKS, MAX, MONO_INKS, TRANSPARENT};

// the pictures
const GRID: u16 = 1;
const SCROLL: u16 = 2;
const B_NEW: u16 = 3;
const L_EMPTY: u16 = 4; // and 5
// a picture
const CANVAS: u16 = 10;
const TOOLS: u16 = 11;
const INKROW: u16 = 12;
const B_BACK: u16 = 13;

const MN_NEW: u16 = 1;
const MN_LIST: u16 = 2;
const MN_RENAME: u16 = 3;
const MN_COPY: u16 = 4;
const MN_SIZE: u16 = 5;
const MN_LARGER: u16 = 6;
const MN_DELETE: u16 = 7;
const MN_UNDO: u16 = 10;
const MN_REDO: u16 = 11;
const MN_ACROSS: u16 = 12;
const MN_DOWN: u16 = 13;
const MN_TURN: u16 = 14;
const MN_REPLACE: u16 = 15;
const MN_CLEAR: u16 = 16;
const MN_GRID: u16 = 20;
const MN_MIRROR: u16 = 21;
const MN_ZOOM: u16 = 22;
const MN_ABOUT: u16 = 23;

const STATE: &str = "pixels.state";
/// A hold: the pen still this long on a picture in the list.
const HOLD_MS: u32 = 600;
const SIZES: [usize; 6] = [8, 16, 24, 32, 48, 64];

// the list's cells
const CELL_W: i32 = 58;
const CELL_H: i32 = 66;
const THUMB: i32 = 48;

// a picture's screen
const TOP: i32 = 17;
const SIDE: i32 = 44;
const INK_H: i32 = 25;
const BTN: i32 = 20;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    List,
    Edit,
}

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Pencil,
    Eraser,
    Line,
    Fill,
    Box,
    Oval,
    Pick,
    Move,
}

const TOOL_ORDER: [Tool; 8] = [Tool::Pencil, Tool::Eraser, Tool::Line, Tool::Fill, Tool::Box, Tool::Oval, Tool::Pick, Tool::Move];

/// The tools' and commands' pictures, 12 x 12, our own.
const ICONS: [[&str; 12]; 14] = [
    // pencil
    ["........##..", ".......#..#.", "......#.#..#", ".....#...#.#", "....#.....#.", "...#.....#..", "..#.....#...", ".#.#...#....", ".#..#.#.....", "#....#......", "##.##.......", "###........."],
    // eraser
    ["............", "......####..", ".....#....#.", "....#......#", "...#......##", "..###....#.#", ".#...#..#.#.", "#.....##.#..", "#......##...", ".#.....#....", "..#####.....", "############"],
    // line
    ["..........##", "..........##", ".........#..", "........#...", ".......#....", "......#.....", ".....#......", "....#.......", "...#........", "..#.........", "##..........", "##.........."],
    // fill: a tipped bucket and a drop
    ["....#.......", "...#.#......", "...#..#.....", "...##..#....", "..#.#...#...", ".#..#....#..", "#...#.....#.", "#########.#.", ".#######.##.", "..#####..##.", "...###...##.", "....#......."],
    // box
    ["............", "############", "#..........#", "#..........#", "#..........#", "#..........#", "#..........#", "#..........#", "#..........#", "#..........#", "############", "............"],
    // oval
    ["............", "...######...", ".##......##.", ".#........#.", "#..........#", "#..........#", "#..........#", "#..........#", ".#........#.", ".##......##.", "...######...", "............"],
    // pick: a dropper
    [".........##.", "........####", ".....#.#####", "......#####.", ".....#.###..", "....#...#...", "...#...#.#..", "..#...#.....", ".#...#......", ".#..#.......", "#.##........", "##.........."],
    // move: four arrows
    [".....##.....", "....####....", ".....##.....", ".....##.....", ".#...##...#.", "############", "############", ".#...##...#.", ".....##.....", ".....##.....", "....####....", ".....##....."],
    // undo
    ["............", "...#........", "..##........", ".########...", "##########..", ".########.#.", "..##.....##.", "...#......#.", "..........#.", ".........##.", "....#####...", "............"],
    // redo
    ["............", "........#...", "........##..", "...########.", "..##########", ".#.########.", ".##.....##..", ".#......#...", ".#..........", ".##.........", "...#####....", "............"],
    // zoom: a glass
    ["...####.....", "..#....#....", ".#..##..#...", "#...##...#..", "#.######.#..", "#.######.#..", "#...##...#..", ".#..##..#...", "..#....###..", "...####.###.", ".........###", "..........##"],
    // mirror: a shape and its image across a dotted line
    [".....#......", "............", "...#.#.#....", "..##...##...", ".###.#.###..", "####...####.", "####.#.####.", ".###...###..", "..##.#.##...", "...#...#....", ".....#......", "............"],
    // box, filled
    ["............", "############", "############", "############", "############", "############", "############", "############", "############", "############", "############", "............"],
    // oval, filled
    ["............", "...######...", ".##########.", ".##########.", "############", "############", "############", "############", ".##########.", ".##########.", "...######...", "............"],
];
const CMD_UNDO: usize = 8;
const CMD_REDO: usize = 9;
const CMD_ZOOM: usize = 10;
const CMD_MIRROR: usize = 11;
const ICON_BOX_FULL: usize = 12;
const ICON_OVAL_FULL: usize = 13;

fn color_of(p: Panel) -> Color {
    match p {
        Panel::Black => Color::BLACK,
        Panel::White => Color::WHITE,
        Panel::Red => Color::RED,
        Panel::Green => Color::GREEN,
        Panel::Blue => Color::BLUE,
        Panel::Cyan => Color::CYAN,
        Panel::Magenta => Color::MAGENTA,
        Panel::Yellow => Color::YELLOW,
    }
}

/// Draws a rectangle of the screen, each pixel the panel colour `f` gives it: white, then a
/// 1-bit image for each other colour in it.
fn blit(r: Rect, f: impl Fn(i32, i32) -> Panel) {
    if r.w <= 0 || r.h <= 0 {
        return;
    }
    pda::fill_rect(r.x, r.y, r.w, r.h, Color::WHITE);
    let stride = (r.w as usize).div_ceil(8);
    let mut planes: Vec<(Panel, Vec<u8>)> = Vec::new();
    for y in 0..r.h {
        for x in 0..r.w {
            let p = f(r.x + x, r.y + y);
            if p == Panel::White {
                continue;
            }
            let k = match planes.iter().position(|(q, _)| *q == p) {
                Some(k) => k,
                None => {
                    planes.push((p, vec![0; stride * r.h as usize]));
                    planes.len() - 1
                }
            };
            planes[k].1[y as usize * stride + x as usize / 8] |= 0x80 >> (x & 7);
        }
    }
    for (p, bits) in &planes {
        pda::bitmap(r.x, r.y, r.w, r.h, bits, color_of(*p));
    }
}

/// The size `art` takes in a `side` x `side` box: whole screen pixels for each of its own
/// where they fit, else shrunk.
fn fitted(art: &Art, side: i32) -> (i32, i32) {
    let (w, h) = (art.w as i32, art.h as i32);
    let m = w.max(h);
    if m <= side {
        (w * (side / m), h * (side / m))
    } else {
        ((w * side / m).max(1), (h * side / m).max(1))
    }
}

/// `art` in the rectangle (x, y, w, h), without a grid; what is transparent stays white.
fn draw_small(art: &Art, r: Rect) {
    let color = pda::color_mode();
    blit(r, |sx, sy| {
        let ink = art.get((sx - r.x) * art.w as i32 / r.w, (sy - r.y) * art.h as i32 / r.h);
        if ink == TRANSPARENT {
            Panel::White
        } else {
            shade(ink, sx, sy, color)
        }
    });
}

fn draw_icon(k: usize, x: i32, y: i32, c: Color) {
    let mut bits = [0u8; 24];
    for (j, row) in ICONS[k].iter().enumerate() {
        for (i, ch) in row.bytes().enumerate() {
            if ch == b'#' {
                bits[j * 2 + i / 8] |= 0x80 >> (i & 7);
            }
        }
    }
    pda::bitmap(x, y, 12, 12, &bits, c);
}

/// `text` cut to `w` pixels with "..." when it is longer.
fn cut(text: &str, w: i32, font: Font) -> String {
    if pda::text_width(font, text) <= w {
        return text.to_string();
    }
    let mut s = text.to_string();
    while !s.is_empty() && pda::text_width(font, &[s.as_str(), "..."].concat()) > w {
        s.pop();
    }
    [s.trim_end(), "..."].concat()
}

// ---- The list ----

/// A file as read for the list.
struct Entry {
    file: String,
    /// Read when first shown: the picture, its title, whether it has only our inks.
    read: Option<Result<(Art, String, bool), &'static str>>,
}

#[derive(Default)]
struct Album {
    items: Vec<Entry>,
    /// The first row shown.
    top: i32,
}

fn load(file: &str) -> Result<(Art, String, bool), &'static str> {
    let data = pda::fs::read(file).map_err(|_| "The file could not be read.")?;
    let (art, title, exact) = read_png(&data)?;
    // another program's picture keeps its file as it is, so its name is the file's
    let title = title.filter(|t| exact && !t.trim().is_empty()).unwrap_or_else(|| title_of(file));
    Ok((art, title, exact))
}

/// A larger copy made by Save Larger Copy (`ship-x8.png`, over 64 pixels): not listed.
fn larger_copy(file: &str) -> bool {
    let Some(stem) = file.strip_suffix(".png") else { return false };
    let Some((_, n)) = stem.rsplit_once("-x") else { return false };
    if n.parse::<u32>().is_err() {
        return false;
    }
    let mut head = [0u8; 24];
    if pda::fs::read_at(file, 0, &mut head) != Ok(24) {
        return false;
    }
    let side = |k: usize| u32::from_be_bytes([head[k], head[k + 1], head[k + 2], head[k + 3]]);
    side(16) > MAX as u32 || side(20) > MAX as u32
}

impl Album {
    fn fresh() -> Album {
        let mut items: Vec<Entry> = pda::fs::list()
            .into_iter()
            .filter(|f| f.to_ascii_lowercase().ends_with(".png") && !larger_copy(f))
            .map(|file| Entry { file, read: None })
            .collect();
        items.sort_by_cached_key(|e| e.file.to_lowercase());
        Album { items, top: 0 }
    }

    fn cols(r: Rect) -> i32 {
        (r.w / CELL_W).max(1)
    }

    fn rows(&self, r: Rect) -> i32 {
        (self.items.len() as i32 + Self::cols(r) - 1) / Self::cols(r)
    }

    /// Reads the files of the rows shown.
    fn read_shown(&mut self, r: Rect) {
        let c = Self::cols(r);
        let from = (self.top * c) as usize;
        let n = ((r.h / CELL_H) * c) as usize;
        for e in self.items.iter_mut().skip(from).take(n) {
            if e.read.is_none() {
                e.read = Some(load(&e.file));
            }
        }
    }

    fn draw(&self, r: Rect) {
        pda::fill_rect(r.x, r.y, r.w, r.h, Color::BG);
        let c = Self::cols(r);
        let pitch = r.w / c;
        let n = ((r.h / CELL_H) * c) as usize;
        for (k, e) in self.items.iter().skip((self.top * c) as usize).take(n).enumerate() {
            let x = r.x + (k as i32 % c) * pitch;
            let y = r.y + (k as i32 / c) * CELL_H;
            let (bx, by) = (x + (pitch - THUMB) / 2, y + 2);
            let title = match &e.read {
                Some(Ok((art, title, _))) => {
                    let (w, h) = fitted(art, THUMB);
                    let a = Rect::new(bx + (THUMB - w) / 2, by + (THUMB - h) / 2, w, h);
                    draw_small(art, a);
                    title.clone()
                }
                _ => {
                    // not a picture we can show
                    pda::line(bx + 12, by + 12, bx + THUMB - 13, by + THUMB - 13, Color::FRAME);
                    pda::line(bx + THUMB - 13, by + 12, bx + 12, by + THUMB - 13, Color::FRAME);
                    title_of(&e.file)
                }
            };
            pda::rect(bx - 1, by - 1, THUMB + 2, THUMB + 2, Color::FRAME);
            let t = cut(&title, pitch - 2, Font::Small);
            let w = pda::text_width(Font::Small, &t);
            pda::text(Font::Small, x + (pitch - w) / 2, by + THUMB + 2, &t, Color::TEXT);
        }
    }

    fn at(&self, r: Rect, x: i32, y: i32) -> Option<usize> {
        let c = Self::cols(r);
        let (i, j) = ((x - r.x) / (r.w / c), (y - r.y) / CELL_H);
        if x < r.x || y < r.y || i >= c || j >= r.h / CELL_H {
            return None;
        }
        let k = ((self.top + j) * c + i) as usize;
        (k < self.items.len()).then_some(k)
    }
}

fn grid_rect() -> Rect {
    let s = pda::screen();
    Rect::new(0, TOP + 2, s.width - 8, s.height - TOP - 2 - 20)
}

// ---- A picture ----

/// What the picture's drawing reads.
struct Sheet {
    art: Art,
    hist: History,
    tool: Tool,
    /// Boxes and ovals filled.
    filled: bool,
    ink: u8,
    grid: bool,
    mirror: bool,
    /// How many times closer than the whole picture, and the first pixel shown.
    zoom: i32,
    vx: i32,
    vy: i32,
}

impl Sheet {
    /// How many of the picture's pixels show, across and down.
    fn part(&self) -> (i32, i32) {
        let f = |n: usize| (n as i32 + self.zoom - 1) / self.zoom;
        (f(self.art.w), f(self.art.h))
    }

    /// The canvas on the screen, and the screen pixels each of its pixels takes.
    fn canvas(&self) -> (Rect, i32) {
        let s = pda::screen();
        let (aw, ah) = (s.width - SIDE - 2, s.height - TOP - 2 - INK_H);
        let (pw, ph) = self.part();
        let cell = (aw / pw).min(ah / ph).max(1);
        let (w, h) = (cell * pw, cell * ph);
        (Rect::new(1 + (aw - w) / 2, TOP + 1 + (ah - h) / 2, w, h), cell)
    }

    /// Draws the canvas's pixels (x0, y0) to (x1, y1), ends included.
    fn draw_part(&self, x0: i32, y0: i32, x1: i32, y1: i32) {
        let (c, cell) = self.canvas();
        let (pw, ph) = self.part();
        let (x0, y0) = (x0.max(self.vx), y0.max(self.vy));
        let (x1, y1) = (x1.min(self.vx + pw - 1), y1.min(self.vy + ph - 1));
        if x1 < x0 || y1 < y0 {
            return;
        }
        let color = pda::color_mode();
        // the grid shows on light pixels only
        let light: [bool; 16] = core::array::from_fn(|k| k == 0 || lightness(k as u8) >= if color { 2 } else { 3 });
        let grid = self.grid && cell >= 5;
        let r = Rect::new(c.x + (x0 - self.vx) * cell, c.y + (y0 - self.vy) * cell, (x1 - x0 + 1) * cell, (y1 - y0 + 1) * cell);
        blit(r, |sx, sy| {
            let (u, v) = (sx - c.x, sy - c.y);
            let ink = self.art.get(self.vx + u / cell, self.vy + v / cell);
            if grid && (sx + sy) & 1 == 0 && light[ink as usize & 15] && (u % cell == 0 || v % cell == 0) {
                return Panel::Black;
            }
            if grid && ink == TRANSPARENT {
                // one dot in the middle: quieter than its pattern under a grid
                return if u % cell == cell / 2 && v % cell == cell / 2 { Panel::Black } else { Panel::White };
            }
            shade(ink, sx, sy, color)
        });
    }

    fn draw_canvas(&self, area: Rect) {
        pda::fill_rect(area.x, area.y, area.w, area.h, Color::BG);
        let (c, _) = self.canvas();
        pda::rect(c.x - 1, c.y - 1, c.w + 2, c.h + 2, Color::FRAME);
        self.draw_part(0, 0, MAX as i32, MAX as i32);
    }

    /// Draws what differs from `old` (a picture of the same size).
    fn draw_changes(&self, old: &Art) {
        let mut b: Option<(i32, i32, i32, i32)> = None;
        for y in 0..self.art.h as i32 {
            for x in 0..self.art.w as i32 {
                if self.art.get(x, y) != old.get(x, y) {
                    b = Some(match b {
                        None => (x, y, x, y),
                        Some((l, t, r, d)) => (l.min(x), t, r.max(x), d.max(y)),
                    });
                }
            }
        }
        if let Some((l, t, r, d)) = b {
            self.draw_part(l, t, r, d);
            self.draw_preview();
        }
    }

    /// The small picture's box under the tools.
    fn preview_box() -> Rect {
        let s = pda::screen();
        Rect::new(s.width - SIDE + 1, TOP + 2 + 6 * BTN + 4, SIDE - 2, SIDE - 2)
    }

    fn preview(&self) -> Rect {
        let b = Self::preview_box();
        let (w, h) = fitted(&self.art, b.w - 2);
        Rect::new(b.x + (b.w - w) / 2, b.y + (b.h - h) / 2, w, h)
    }

    fn draw_preview(&self) {
        let b = Self::preview_box();
        pda::fill_rect(b.x, b.y, b.w, b.h, Color::WHITE);
        pda::rect(b.x, b.y, b.w, b.h, Color::FRAME);
        let p = self.preview();
        draw_small(&self.art, p);
        if self.zoom > 1 {
            // the part shown: a frame that can be seen on any ink
            let (pw, ph) = self.part();
            let (w, h) = (self.art.w as i32, self.art.h as i32);
            let (x0, y0) = (p.x + self.vx * p.w / w, p.y + self.vy * p.h / h);
            let (x1, y1) = (p.x + (self.vx + pw) * p.w / w - 1, p.y + (self.vy + ph) * p.h / h - 1);
            let dot = |x: i32, y: i32| pda::pixel(x, y, if (x + y) & 2 == 0 { Color::BLACK } else { Color::WHITE });
            for x in x0..=x1 {
                dot(x, y0);
                dot(x, y1);
            }
            for y in y0..=y1 {
                dot(x0, y);
                dot(x1, y);
            }
        }
    }

    fn button_at(k: usize) -> (i32, i32) {
        let s = pda::screen();
        (s.width - SIDE + 1 + (k as i32 & 1) * (BTN + 1), TOP + 2 + (k as i32 / 2) * BTN)
    }

    fn draw_tools(&self, area: Rect) {
        pda::fill_rect(area.x, area.y, area.w, area.h, Color::BG);
        for k in 0..12 {
            let (x, y) = Self::button_at(k);
            let on = match k {
                0..=7 => TOOL_ORDER[k] == self.tool,
                CMD_ZOOM => self.zoom > 1,
                CMD_MIRROR => self.mirror,
                _ => false,
            };
            let off = (k == CMD_UNDO && !self.hist.can_undo()) || (k == CMD_REDO && !self.hist.can_redo());
            if on {
                pda::fill_round_rect(x, y, BTN, BTN - 1, 3, Color::SELECT_BG);
            }
            let icon = match k {
                4 if self.filled => ICON_BOX_FULL,
                5 if self.filled => ICON_OVAL_FULL,
                _ => k,
            };
            draw_icon(icon, x + 4, y + 4, if on { Color::SELECT_TEXT } else { Color::TEXT });
            if off {
                // grey: every other pixel taken away
                let bits: Vec<u8> = (0..12).flat_map(|r| if r & 1 == 0 { [0xaa, 0xa0] } else { [0x55, 0x50] }).collect();
                pda::bitmap(x + 4, y + 4, 12, 12, &bits, Color::BG);
            }
        }
        self.draw_preview();
        let b = Self::preview_box();
        let t = format!("{} x {}", self.art.w, self.art.h);
        let w = pda::text_width(Font::Small, &t);
        pda::text(Font::Small, b.x + (b.w - w) / 2, b.y + b.h + 2, &t, Color::TEXT);
    }

    /// The inks offered: all on a colour screen; on a black-and-white one the greys, and the
    /// chosen one if it is a colour picked from the picture.
    fn inks(&self) -> Vec<u8> {
        if pda::color_mode() {
            return (0..16).collect();
        }
        let mut v = MONO_INKS.to_vec();
        if !v.contains(&self.ink) {
            v.push(self.ink);
        }
        v
    }

    fn draw_inks(&self, r: Rect) {
        pda::fill_rect(r.x, r.y, r.w, r.h, Color::BG);
        let inks = self.inks();
        let pitch = r.w / inks.len() as i32;
        let color = pda::color_mode();
        for (k, &ink) in inks.iter().enumerate() {
            let x = r.x + k as i32 * pitch;
            let (y, w, h) = (r.y + 1, pitch - 1, r.h - 2);
            let inset = if ink == self.ink {
                pda::rect(x, y, w, h, Color::TEXT);
                pda::rect(x + 1, y + 1, w - 2, h - 2, Color::TEXT);
                3
            } else {
                1
            };
            let b = Rect::new(x + inset, y + inset, w - 2 * inset, h - 2 * inset);
            pda::rect(b.x, b.y, b.w, b.h, Color::FRAME);
            blit(Rect::new(b.x + 1, b.y + 1, b.w - 2, b.h - 2), |sx, sy| shade(ink, sx, sy, color));
        }
    }

    fn inside_view(&self, x: i32, y: i32) -> bool {
        let (pw, ph) = self.part();
        x >= self.vx && y >= self.vy && x < self.vx + pw && y < self.vy + ph
    }

    /// The picture's pixel under the pen, which may be outside what shows.
    fn pixel_at(&self, x: i32, y: i32) -> (i32, i32) {
        let (c, cell) = self.canvas();
        (self.vx + (x - c.x).div_euclid(cell), self.vy + (y - c.y).div_euclid(cell))
    }

    fn look_at(&mut self, cx: i32, cy: i32) {
        let (pw, ph) = self.part();
        self.vx = (cx - pw / 2).clamp(0, self.art.w as i32 - pw);
        self.vy = (cy - ph / 2).clamp(0, self.art.h as i32 - ph);
    }

    /// The next zoom: twice as close while at least 8 pixels show, then the whole again.
    fn next_zoom(&mut self) {
        let (pw, ph) = self.part();
        let mid = (self.vx + pw / 2, self.vy + ph / 2);
        self.zoom = if self.art.w.max(self.art.h) as i32 / (self.zoom * 2) >= 8 { self.zoom * 2 } else { 1 };
        self.look_at(mid.0, mid.1);
    }

    fn whole(&mut self) {
        (self.zoom, self.vx, self.vy) = (1, 0, 0);
    }
}

fn inks_rect() -> Rect {
    let s = pda::screen();
    Rect::new(0, s.height - INK_H, s.width, INK_H)
}

fn has(r: Rect, x: i32, y: i32) -> bool {
    x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h
}

/// What the pen is doing.
enum Pen {
    None,
    /// On a picture in the list.
    Item(usize, i32, i32),
    /// Drawing: the picture before, where it started and was last (`None` outside the view).
    Draw { base: Art, start: (i32, i32), last: Option<(i32, i32)> },
    Pick,
    /// Moving the part shown, in the small picture.
    Pan,
    Inks,
}

struct Pixels {
    screen: Screen,
    album: Rc<RefCell<Album>>,
    sheet: Rc<RefCell<Sheet>>,
    file: String,
    title: String,
    changed: bool,
    pen: Pen,
    /// The second OK of a line or shape drawn with keys.
    second: bool,
    /// The tool to go back to after Pick.
    before_pick: Tool,
    /// The last picture deleted, for Undo: the message's id, the file, what was in it.
    deleted: Option<(u16, String, Vec<u8>)>,
}

impl Pixels {
    // ---- The pictures ----

    fn show_list(&mut self) {
        self.screen = Screen::List;
        self.pen = Pen::None;
        self.menus();
        ctl::clear();
        let s = pda::screen();
        pda::title("Pixels");
        let top = self.album.borrow().top;
        let mut album = Album::fresh();
        album.top = top;
        *self.album.borrow_mut() = album;
        let r = grid_rect();
        let shown = self.album.clone();
        let _ = ctl::gadget(GRID, r, move |_, r| shown.borrow().draw(r));
        let _ = ctl::add(SCROLL, Ctl::Scroll, Rect::new(s.width - 7, r.y, 7, r.h), "", 0);
        if self.album.borrow().items.is_empty() {
            let _ = ctl::show(GRID, false);
            // a label holds 63 bytes: one for each sentence
            for (k, t) in ["No pictures yet. New makes one.", "PNG files up to 64 x 64 put in the app's folder show here too."].iter().enumerate() {
                let id = L_EMPTY + k as u16;
                let _ = ctl::add(id, Ctl::Label, Rect::new(10, 60 + 24 * k as i32, s.width - 20, 34), t, flags::CENTER);
                let _ = ctl::set_style(id, style::LABEL_WRAP);
            }
        }
        let w = pda::text_width(Font::Std, "New") + 12;
        let _ = ctl::add(B_NEW, Ctl::Button, Rect::new(1, s.height - 16, w, Font::Std.height() + 4), "New", 0);
        self.scroll_to(top);
        pda::form_draw();
        self.list_places();
    }

    fn scroll_to(&mut self, top: i32) {
        let r = grid_rect();
        let mut a = self.album.borrow_mut();
        let page = r.h / CELL_H;
        let max = (a.rows(r) - page).max(0);
        a.top = top.clamp(0, max);
        a.read_shown(r);
        let top = a.top;
        drop(a);
        let _ = ctl::set_range(SCROLL, 0, max, page.max(1));
        let _ = ctl::set_value(SCROLL, top);
    }

    /// The pictures shown, for a device worked with keys: the full rows, then the last one's.
    fn list_places(&self) {
        let r = grid_rect();
        let a = self.album.borrow();
        let c = Album::cols(r);
        let page = r.h / CELL_H;
        let n = (a.items.len() as i32 - a.top * c).clamp(0, page * c);
        let edges = Edges { up: a.top > 0, down: a.top + page < a.rows(r), ..Edges::default() };
        let pitch = r.w / c;
        let mut v: Vec<Spot> = Vec::new();
        if n >= c {
            v.push(Spot::new(r.x, r.y, pitch * c, n / c * CELL_H).grid(c as usize, (n / c) as usize).edges(edges));
        }
        if n % c > 0 {
            v.push(Spot::new(r.x, r.y + n / c * CELL_H, pitch * (n % c), CELL_H).grid((n % c) as usize, 1));
        }
        spots::show(&v);
    }

    /// The picture's pixels, the tools and the inks, for the keys.
    fn places(&self) {
        let sh = self.sheet.borrow();
        let (c, _) = sh.canvas();
        let (pw, ph) = sh.part();
        let (x, y) = Sheet::button_at(0);
        let n = sh.inks().len() as i32;
        let i = inks_rect();
        spots::show(&[
            Spot::new(c.x, c.y, c.w, c.h).grid(pw as usize, ph as usize).edges(Edges {
                up: sh.vy > 0,
                down: sh.vy + ph < sh.art.h as i32,
                left: sh.vx > 0,
                right: sh.vx + pw < sh.art.w as i32,
            }),
            Spot::new(x, y, 2 * (BTN + 1), 6 * BTN).grid(2, 6),
            Spot::new(i.x, i.y, i.w / n * n, i.h).grid(n as usize, 1),
        ]);
    }

    /// The keys' frame has moved, or the part under it: a line or shape begun with OK goes with it.
    fn frame_moved(&mut self, at: Option<(usize, usize)>) {
        if !matches!(self.pen, Pen::Draw { .. }) {
            return;
        }
        let Some((0, cell)) = at else {
            self.second = true;
            return self.pen_done();
        };
        let p = {
            let sh = self.sheet.borrow();
            let pw = sh.part().0;
            (sh.vx + cell as i32 % pw, sh.vy + cell as i32 / pw)
        };
        self.draw_to(p);
    }

    /// An arrow at the edge of the part shown.
    fn slide(&mut self, k: Key) {
        {
            let mut sh = self.sheet.borrow_mut();
            let (dx, dy) = match k {
                Key::Left => (-1, 0),
                Key::Right => (1, 0),
                Key::Up => (0, -1),
                Key::Down => (0, 1),
                _ => return,
            };
            let (pw, ph) = sh.part();
            sh.vx = (sh.vx + dx).clamp(0, sh.art.w as i32 - pw);
            sh.vy = (sh.vy + dy).clamp(0, sh.art.h as i32 - ph);
        }
        ctl::draw(CANVAS);
        self.sheet.borrow().draw_preview();
        self.places();
        self.frame_moved(spots::at());
    }

    /// A picture's name asked for; `None` when cancelled.
    fn ask_title(heading: &str, start: &str) -> Option<String> {
        let t = dialog::prompt(heading, "Name:", start, Input::Text, 60)?;
        let t = t.replace(['\n', '\r', '\t'], " ").trim().to_string();
        if t.is_empty() {
            dialog::status(Some("A name is needed."), 2500);
            return None;
        }
        Some(t)
    }

    fn free_file(title: &str, own: Option<&str>) -> String {
        let files = pda::fs::list();
        free_file_name(title, &|f: &str| Some(f) != own && files.iter().any(|g| g.eq_ignore_ascii_case(f)))
    }

    /// A size asked for, `now` chosen at first.
    fn ask_size(heading: &str, now: (usize, usize)) -> Option<(usize, usize)> {
        let mut items: Vec<String> = SIZES.iter().map(|n| format!("{} x {}", n, n)).collect();
        items.push("Other...".to_string());
        let sel = SIZES.iter().position(|&n| (n, n) == now).unwrap_or(SIZES.len());
        let k = dialog::choose(heading, &items, Some(sel))?;
        if let Some(&n) = SIZES.get(k) {
            return Some((n, n));
        }
        let w = dialog::prompt_number(heading, "Pixels across:", now.0 as i32, 1, MAX as i32)?;
        let h = dialog::prompt_number(heading, "Pixels down:", now.1 as i32, 1, MAX as i32)?;
        Some((w as usize, h as usize))
    }

    fn new_picture(&mut self) {
        let made = Self::ask_title("New Picture", "").and_then(|t| Self::ask_size("Size", (16, 16)).map(|s| (t, s)));
        let Some((title, (w, h))) = made else { return pda::form_draw() };
        if self.screen == Screen::Edit {
            self.save();
        }
        let art = Art::new(w, h);
        let file = Self::free_file(&title, None);
        if pda::fs::write(&file, to_png(&art, &title, 1)).is_err() {
            pda::form_draw();
            return dialog::status(Some("The picture could not be saved."), 3000);
        }
        self.edit(file, title, art);
    }

    fn open(&mut self, k: usize) {
        let (file, read) = {
            let mut a = self.album.borrow_mut();
            let e = &mut a.items[k];
            (e.file.clone(), e.read.take().unwrap_or_else(|| load(&e.file)))
        };
        self.album.borrow_mut().items[k].read = Some(read.clone());
        match read {
            Err(why) => {
                pda::alert(AlertKind::Info, &title_of(&file), why, "OK");
                pda::form_draw();
            }
            Ok((art, title, true)) => self.edit(file, title, art),
            Ok((art, title, false)) => {
                let msg = "This picture has colors Pixels does not. Edit a copy, each pixel in the nearest of the 16 inks? The picture itself stays as it is.";
                if pda::alert(AlertKind::Confirm, &title, msg, "Edit a Copy|Cancel") != Some(0) {
                    return pda::form_draw();
                }
                self.make_copy(&art, &title);
            }
        }
    }

    /// Saves `art` as a new picture named after `title`, and opens it.
    fn make_copy(&mut self, art: &Art, title: &str) {
        let title = format!("{} copy", title);
        let file = Self::free_file(&title, None);
        if pda::fs::write(&file, to_png(art, &title, 1)).is_err() {
            pda::form_draw();
            return dialog::status(Some("The copy could not be saved."), 3000);
        }
        self.edit(file, title, art.clone());
    }

    /// The picture `file` renamed: its title, and its file after it.
    fn rename(&mut self, file: &str, art: &Art, title: &str, ours: bool) -> Option<(String, String)> {
        let new = Self::ask_title("Rename", title)?;
        let to = Self::free_file(&new, Some(file));
        let fail = || dialog::status(Some("It could not be renamed."), 2500);
        if to != file && pda::fs::rename(file, &to).is_err() {
            fail();
            return None;
        }
        // another program's picture is never written again
        if ours && pda::fs::write(&to, to_png(art, &new, 1)).is_err() {
            fail();
        }
        Some((to, new))
    }

    fn larger(&self, file: &str, art: &Art, title: &str) {
        let m = art.w.max(art.h);
        let by: Vec<usize> = [2, 4, 8, 16].into_iter().filter(|s| m * s > MAX && m * s <= 256).collect();
        if by.is_empty() {
            pda::alert(AlertKind::Info, "Larger Copy", "The picture is too small: the largest copy has 16 x 16 for each pixel.", "OK");
            return;
        }
        let items: Vec<String> = by.iter().map(|s| format!("{} x {}", art.w * s, art.h * s)).collect();
        let Some(k) = dialog::choose("Larger Copy", &items, Some(by.len() - 1)) else { return };
        let end = format!("-x{}.png", by[k]);
        let mut stem = file[..file.len() - 4].to_string();
        while stem.len() + end.len() > 31 {
            stem.pop();
        }
        let f = [stem, end].concat();
        if pda::fs::write(&f, to_png(art, title, by[k])).is_err() {
            return dialog::status(Some("The copy could not be saved."), 3000);
        }
        let msg = format!("Saved as {} in the card's PDA/appdata/pixels folder, to share or print.", f);
        pda::alert(AlertKind::Info, "Larger Copy", &msg, "OK");
    }

    fn delete(&mut self, file: &str) {
        let data = pda::fs::read(file).unwrap_or_default();
        if pda::fs::remove(file).is_err() {
            return dialog::status(Some("It could not be deleted."), 2500);
        }
        self.changed = false;
        self.show_list();
        if let Some(id) = dialog::toast("Picture deleted", Some("Undo"), 0) {
            self.deleted = Some((id, file.to_string(), data));
        }
    }

    fn undelete(&mut self, id: u16) {
        let Some((want, file, data)) = self.deleted.take() else { return };
        if want != id {
            return;
        }
        // unless another has taken its name meanwhile
        let to = if pda::fs::size(&file).is_ok() { Self::free_file(&title_of(&file), None) } else { file };
        let _ = pda::fs::write(&to, data);
        if self.screen == Screen::List {
            self.show_list();
        }
    }

    fn hold_menu(&mut self, k: usize) {
        self.pen = Pen::None;
        let (file, read) = {
            let a = self.album.borrow();
            let e = &a.items[k];
            (e.file.clone(), e.read.clone())
        };
        let Some(Ok((art, title, ours))) = read else {
            if dialog::choose(&title_of(&file), &["Delete"], None) == Some(0) {
                return self.delete(&file);
            }
            return pda::form_draw();
        };
        let items = ["Open", "Rename...", "Make a Copy", "Save Larger Copy...", "Delete"];
        match dialog::choose(&cut(&title, 150, Font::Bold), &items, None) {
            Some(0) => self.open(k),
            Some(1) => {
                if self.rename(&file, &art, &title, ours).is_some() {
                    self.show_list();
                } else {
                    pda::form_draw();
                }
            }
            Some(2) => self.make_copy(&art, &title),
            Some(3) => {
                self.larger(&file, &art, &title);
                pda::form_draw();
            }
            Some(4) => self.delete(&file),
            _ => pda::form_draw(),
        }
    }

    // ---- A picture ----

    fn edit(&mut self, file: String, title: String, art: Art) {
        self.file = file;
        self.title = title;
        self.changed = false;
        {
            let mut sh = self.sheet.borrow_mut();
            sh.art = art;
            sh.hist.clear();
            sh.tool = Tool::Pencil;
            sh.mirror = false;
            sh.whole();
        }
        self.show_edit();
    }

    fn show_edit(&mut self) {
        self.screen = Screen::Edit;
        self.pen = Pen::None;
        self.menus();
        ctl::clear();
        let s = pda::screen();
        let bw = pda::text_width(Font::Std, "List") + 10;
        pda::title(&cut(&self.title, s.width - bw - 30, Font::Bold));
        let _ = ctl::add(B_BACK, Ctl::Button, Rect::new(s.width - bw - 1, 1, bw, 13), "List", 0);
        let _ = ctl::set_style(B_BACK, style::BUTTON_SMALL);
        let h = s.height - TOP - INK_H;
        let sh = self.sheet.clone();
        let _ = ctl::gadget(CANVAS, Rect::new(0, TOP, s.width - SIDE, h), move |_, r| sh.borrow().draw_canvas(r));
        let sh = self.sheet.clone();
        let _ = ctl::gadget(TOOLS, Rect::new(s.width - SIDE, TOP, SIDE, h), move |_, r| sh.borrow().draw_tools(r));
        let sh = self.sheet.clone();
        let _ = ctl::gadget(INKROW, inks_rect(), move |_, r| sh.borrow().draw_inks(r));
        pda::form_draw();
        self.places();
    }

    fn save(&mut self) {
        if self.changed {
            if pda::fs::write(&self.file, to_png(&self.sheet.borrow().art, &self.title, 1)).is_err() {
                return dialog::status(Some("The picture could not be saved."), 3000);
            }
            self.changed = false;
        }
    }

    fn save_state(&self) {
        let sh = self.sheet.borrow();
        let _ = pda::fs::write(STATE, format!("ink {}\ngrid {}\n", sh.ink, sh.grid as u8));
    }

    fn back(&mut self) {
        self.save();
        self.save_state();
        self.show_list();
    }

    fn redraw(&self) {
        ctl::draw(CANVAS);
        ctl::draw(TOOLS);
        self.places();
    }

    /// A change to the whole picture, with Undo.
    fn change(&mut self, f: impl FnOnce(&mut Art)) {
        {
            let mut guard = self.sheet.borrow_mut();
            let sh = &mut *guard;
            let old = sh.art.clone();
            f(&mut sh.art);
            if sh.art == old {
                return;
            }
            sh.hist.save(&old);
            if (sh.art.w, sh.art.h) != (old.w, old.h) {
                sh.whole();
            }
        }
        self.changed = true;
        self.redraw();
    }

    fn step(&mut self, back: bool) {
        {
            let mut guard = self.sheet.borrow_mut();
            let sh = &mut *guard;
            let size = (sh.art.w, sh.art.h);
            let done = if back { sh.hist.undo(&mut sh.art) } else { sh.hist.redo(&mut sh.art) };
            if !done {
                return;
            }
            if (sh.art.w, sh.art.h) != size {
                sh.whole();
            }
        }
        self.changed = true;
        self.redraw();
    }

    fn replace_ink(&mut self) {
        let used: Vec<u8> = {
            let c = self.sheet.borrow().art.counts();
            (0..16).filter(|&k| c[k as usize] > 0).collect()
        };
        let names: Vec<&str> = used.iter().map(|&k| INKS[k as usize].name).collect();
        let from = dialog::choose("Replace Which Ink?", &names, None).map(|k| used[k]);
        let Some(from) = from else { return pda::form_draw() };
        let all: Vec<&str> = INKS.iter().map(|k| k.name).collect();
        let now = self.sheet.borrow().ink as usize;
        let to = dialog::choose("With Which?", &all, Some(now));
        pda::form_draw();
        if let Some(to) = to {
            self.change(|a| {
                a.replace(from, to as u8);
            });
        }
    }

    fn tool_tap(&mut self, k: usize) {
        match k {
            0..=7 => {
                let mut sh = self.sheet.borrow_mut();
                let t = TOOL_ORDER[k];
                if sh.tool == t && matches!(t, Tool::Box | Tool::Oval) {
                    sh.filled = !sh.filled;
                }
                if t == Tool::Pick && sh.tool != Tool::Pick {
                    self.before_pick = if sh.tool == Tool::Eraser { Tool::Pencil } else { sh.tool };
                }
                sh.tool = t;
            }
            CMD_UNDO => return self.step(true),
            CMD_REDO => return self.step(false),
            CMD_ZOOM => {
                self.sheet.borrow_mut().next_zoom();
                return self.redraw();
            }
            _ => {
                let mut sh = self.sheet.borrow_mut();
                sh.mirror = !sh.mirror;
            }
        }
        ctl::draw(TOOLS);
        self.menus();
    }

    fn choose_ink(&mut self, x: i32) {
        let r = inks_rect();
        let mut sh = self.sheet.borrow_mut();
        let inks = sh.inks();
        let k = ((x - r.x) / (r.w / inks.len() as i32)).clamp(0, inks.len() as i32 - 1) as usize;
        if sh.ink != inks[k] {
            sh.ink = inks[k];
            drop(sh);
            ctl::draw(INKROW);
        }
    }

    // ---- The pen ----

    fn pen_down(&mut self, x: i32, y: i32) {
        if matches!(self.pen, Pen::Draw { .. }) && spots::at().is_some() {
            self.second = true; // OK again: a line or shape ends here
            return;
        }
        self.pen = Pen::None;
        self.second = false;
        if self.screen == Screen::List {
            let k = self.album.borrow().at(grid_rect(), x, y);
            if let Some(k) = k {
                self.pen = Pen::Item(k, x, y);
                pda::set_timer(Some(HOLD_MS));
            }
            return;
        }
        if has(inks_rect(), x, y) {
            self.pen = Pen::Inks;
            return self.choose_ink(x);
        }
        for k in 0..12 {
            let (bx, by) = Sheet::button_at(k);
            if has(Rect::new(bx, by, BTN + 1, BTN), x, y) {
                return self.tool_tap(k);
            }
        }
        if has(Sheet::preview_box(), x, y) {
            if self.sheet.borrow().zoom > 1 {
                self.pen = Pen::Pan;
                self.pan(x, y);
            }
            return;
        }
        let (on, p, tool) = {
            let sh = self.sheet.borrow();
            (has(sh.canvas().0, x, y), sh.pixel_at(x, y), sh.tool)
        };
        if !on {
            return;
        }
        if tool == Tool::Pick {
            self.pen = Pen::Pick;
            return self.pick(p);
        }
        let base = self.sheet.borrow().art.clone();
        self.pen = Pen::Draw { base, start: p, last: Some(p) };
        self.draw_to(p);
    }

    fn pick(&mut self, p: (i32, i32)) {
        let mut sh = self.sheet.borrow_mut();
        if sh.art.inside(p.0, p.1) && sh.art.get(p.0, p.1) != sh.ink {
            sh.ink = sh.art.get(p.0, p.1);
            drop(sh);
            ctl::draw(INKROW);
        }
    }

    fn pan(&mut self, x: i32, y: i32) {
        {
            let mut sh = self.sheet.borrow_mut();
            let p = sh.preview();
            let (w, h) = (sh.art.w as i32, sh.art.h as i32);
            let was = (sh.vx, sh.vy);
            sh.look_at((x - p.x) * w / p.w, (y - p.y) * h / p.h);
            if (sh.vx, sh.vy) == was {
                return;
            }
        }
        ctl::draw(CANVAS);
        self.sheet.borrow().draw_preview();
    }

    /// The pen's tool from its start (or last place) to pixel `p`.
    fn draw_to(&mut self, p: (i32, i32)) {
        let Pen::Draw { base, start, last } = &mut self.pen else { return };
        let mut guard = self.sheet.borrow_mut();
        let sh = &mut *guard;
        let old = sh.art.clone();
        let mirror = sh.mirror;
        let (pw, ph) = sh.part();
        // shapes stay in the part shown
        let q = (p.0.clamp(sh.vx, sh.vx + pw - 1), p.1.clamp(sh.vy, sh.vy + ph - 1));
        let ink = if sh.tool == Tool::Eraser { TRANSPARENT } else { sh.ink };
        match sh.tool {
            Tool::Pencil | Tool::Eraser => {
                if !sh.inside_view(p.0, p.1) {
                    *last = None;
                    return;
                }
                let from = last.unwrap_or(p);
                sh.art.line(from.0, from.1, p.0, p.1, ink, mirror);
                *last = Some(p);
            }
            Tool::Fill => {
                // once, where the pen went down
                if sh.art == *base {
                    sh.art.fill(start.0, start.1, ink, mirror);
                }
            }
            Tool::Line | Tool::Box | Tool::Oval => {
                sh.art = base.clone();
                let (x, y) = *start;
                match sh.tool {
                    Tool::Line => sh.art.line(x, y, q.0, q.1, ink, mirror),
                    Tool::Box => sh.art.rect(x, y, q.0, q.1, ink, sh.filled, mirror),
                    _ => sh.art.oval(x, y, q.0, q.1, ink, sh.filled, mirror),
                }
            }
            Tool::Move => {
                if *last == Some(p) {
                    return;
                }
                sh.art = base.clone();
                sh.art.shift(p.0 - start.0, p.1 - start.1);
                *last = Some(p);
            }
            Tool::Pick => return,
        }
        sh.draw_changes(&old);
    }

    fn pen_move(&mut self, x: i32, y: i32) {
        match &self.pen {
            Pen::None => {}
            Pen::Item(_, x0, y0) => {
                if (x - x0).abs() > 8 || (y - y0).abs() > 8 {
                    self.pen = Pen::None;
                    pda::set_timer(None);
                }
            }
            Pen::Inks => self.choose_ink(x),
            Pen::Pan => self.pan(x, y),
            Pen::Pick | Pen::Draw { .. } => {
                let p = self.sheet.borrow().pixel_at(x, y);
                if matches!(self.pen, Pen::Pick) {
                    self.pick(p);
                } else {
                    self.draw_to(p);
                }
            }
        }
    }

    fn pen_up(&mut self, x: i32, y: i32) {
        let shape = matches!(self.sheet.borrow().tool, Tool::Line | Tool::Box | Tool::Oval | Tool::Move);
        if matches!(self.pen, Pen::Draw { .. }) && shape && !self.second && spots::at().is_some() {
            return; // the arrows take it on from here
        }
        if matches!(self.pen, Pen::Draw { .. } | Pen::Pick | Pen::Pan | Pen::Inks) {
            self.pen_move(x, y); // the last stretch of a quick stroke
        }
        self.pen_done();
    }

    fn pen_done(&mut self) {
        match core::mem::replace(&mut self.pen, Pen::None) {
            Pen::Item(k, ..) => {
                pda::set_timer(None);
                self.open(k);
            }
            Pen::Draw { base, .. } => {
                {
                    let mut sh = self.sheet.borrow_mut();
                    if sh.art == base {
                        return;
                    }
                    sh.hist.save(&base);
                }
                self.changed = true;
                ctl::draw(TOOLS);
            }
            Pen::Pick => {
                self.sheet.borrow_mut().tool = self.before_pick;
                ctl::draw(TOOLS);
            }
            _ => {}
        }
    }

    // ---- Menus and events ----

    fn menus(&self) {
        pda::menu::clear();
        let mut m: Vec<(&str, u16, &str, Option<char>)> = Vec::new();
        if self.screen == Screen::List {
            m.push(("Picture", MN_NEW, "New Picture...", Some('N')));
            m.push(("Picture", MN_ABOUT, "About Pixels", None));
        } else {
            let sh = self.sheet.borrow();
            m.push(("Picture", MN_LIST, "Pictures", Some('L')));
            m.push(("Picture", MN_NEW, "New Picture...", Some('N')));
            m.push(("Picture", MN_RENAME, "Rename...", None));
            m.push(("Picture", MN_COPY, "Make a Copy", None));
            m.push(("Picture", MN_SIZE, "Change Size...", None));
            m.push(("Picture", MN_LARGER, "Save Larger Copy...", None));
            m.push(("Picture", MN_DELETE, "Delete", Some('D')));
            m.push(("Change", MN_UNDO, "Undo", Some('Z')));
            m.push(("Change", MN_REDO, "Redo", Some('Y')));
            m.push(("Change", MN_ACROSS, "Flip Left to Right", None));
            m.push(("Change", MN_DOWN, "Flip Top to Bottom", None));
            m.push(("Change", MN_TURN, "Turn Right", Some('T')));
            m.push(("Change", MN_REPLACE, "Replace Ink...", None));
            m.push(("Change", MN_CLEAR, "Clear", None));
            m.push(("View", MN_GRID, if sh.grid { "Hide Grid" } else { "Show Grid" }, Some('G')));
            m.push(("View", MN_MIRROR, if sh.mirror { "Stop Mirroring" } else { "Mirror Left and Right" }, Some('M')));
            m.push(("View", MN_ZOOM, "Zoom", Some('O')));
            m.push(("View", MN_ABOUT, "About Pixels", None));
        }
        for (menu, id, label, key) in m {
            let _ = pda::menu::add(menu, id, label, key);
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            MN_NEW => self.new_picture(),
            MN_LIST => self.back(),
            MN_RENAME => {
                let art = self.sheet.borrow().art.clone();
                let (file, title) = (self.file.clone(), self.title.clone());
                match self.rename(&file, &art, &title, true) {
                    Some((f, t)) => {
                        (self.file, self.title) = (f, t);
                        self.changed = false;
                        self.show_edit();
                    }
                    None => pda::form_draw(),
                }
            }
            MN_COPY => {
                self.save();
                let (art, title) = (self.sheet.borrow().art.clone(), self.title.clone());
                self.make_copy(&art, &title);
            }
            MN_SIZE => {
                let now = {
                    let sh = self.sheet.borrow();
                    (sh.art.w, sh.art.h)
                };
                let to = Self::ask_size("Change Size", now);
                pda::form_draw();
                if let Some((w, h)) = to {
                    self.change(|a| *a = a.resized(w, h));
                }
            }
            MN_LARGER => {
                self.larger(&self.file, &self.sheet.borrow().art, &self.title);
                pda::form_draw();
            }
            MN_DELETE => {
                self.save(); // Undo brings back the picture as it was drawn
                let f = self.file.clone();
                self.delete(&f);
            }
            MN_UNDO => self.step(true),
            MN_REDO => self.step(false),
            MN_ACROSS => self.change(|a| a.flip_across()),
            MN_DOWN => self.change(|a| a.flip_down()),
            MN_TURN => self.change(|a| a.turn_right()),
            MN_REPLACE => self.replace_ink(),
            MN_CLEAR => self.change(|a| *a = Art::new(a.w, a.h)),
            MN_GRID => {
                {
                    let mut sh = self.sheet.borrow_mut();
                    sh.grid = !sh.grid;
                }
                self.menus();
                ctl::draw(CANVAS);
            }
            MN_MIRROR => self.tool_tap(CMD_MIRROR),
            MN_ZOOM => self.tool_tap(CMD_ZOOM),
            MN_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Pixels",
                    "Pixels 1.0\nSmall pictures, kept as PNG files in the app's folder. Choose Box or Oval again for filled ones; when zoomed, the small picture (or the arrows at an edge) moves it.",
                    "OK",
                );
                pda::form_draw();
            }
            _ => {}
        }
    }
}

impl App for Pixels {
    fn start() -> Self {
        let (mut ink, mut grid) = (BLACK, true);
        for l in pda::fs::read_to_string(STATE).unwrap_or_default().lines() {
            match l.split_once(' ') {
                Some(("ink", n)) => ink = n.parse().ok().filter(|&k| k < 16).unwrap_or(BLACK),
                Some(("grid", n)) => grid = n != "0",
                _ => {}
            }
        }
        // a black-and-white screen starts with an ink it offers
        if !pda::color_mode() && !MONO_INKS.contains(&ink) {
            ink = BLACK;
        }
        let sheet = Sheet { art: Art::new(16, 16), hist: History::default(), tool: Tool::Pencil, filled: false, ink, grid, mirror: false, zoom: 1, vx: 0, vy: 0 };
        let mut p = Pixels {
            screen: Screen::List,
            album: Rc::new(RefCell::new(Album::default())),
            sheet: Rc::new(RefCell::new(sheet)),
            file: String::new(),
            title: String::new(),
            changed: false,
            pen: Pen::None,
            before_pick: Tool::Pencil,
            second: false,
            deleted: None,
        };
        p.show_list();
        p
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id: B_NEW, .. } => self.new_picture(),
            Event::Control { id: B_BACK, .. } => self.back(),
            Event::Control { id: SCROLL, value, .. } if self.screen == Screen::List => {
                self.scroll_to(value);
                ctl::draw(GRID);
                self.list_places();
            }
            Event::Menu(id) => self.menu(id),
            Event::PenDown { x, y } => self.pen_down(x, y),
            Event::PenMove { x, y } => self.pen_move(x, y),
            Event::PenUp { x, y } => self.pen_up(x, y),
            Event::Timer => {
                if let Pen::Item(k, ..) = self.pen {
                    self.hold_menu(k);
                }
            }
            Event::KeyDown(k @ (Key::Up | Key::Down)) if self.screen == Screen::List => {
                let top = self.album.borrow().top;
                // the keys' frame goes row by row
                let page = if spots::at().is_some() { 1 } else { (grid_rect().h / CELL_H).max(1) };
                self.scroll_to(if k == Key::Up { top - page } else { top + page });
                ctl::draw(SCROLL);
                ctl::draw(GRID);
                self.list_places();
            }
            Event::KeyDown(k) if self.screen == Screen::Edit => self.slide(k),
            Event::Spot(at) if self.screen == Screen::Edit => self.frame_moved(at),
            Event::Toast { id, used } => {
                if used {
                    self.undelete(id);
                } else if self.deleted.as_ref().is_some_and(|(d, ..)| *d == id) {
                    self.deleted = None;
                }
            }
            Event::Redraw => pda::form_draw(),
            _ => {}
        }
    }

    fn stop(&mut self) {
        // a stroke not finished is kept
        self.pen_up_quietly();
        if self.screen == Screen::Edit {
            self.save();
            self.save_state();
        }
    }
}

impl Pixels {
    fn pen_up_quietly(&mut self) {
        if let Pen::Draw { base, .. } = core::mem::replace(&mut self.pen, Pen::None) {
            self.changed |= self.sheet.borrow().art != base;
        }
    }
}

pda::app!(Pixels);
