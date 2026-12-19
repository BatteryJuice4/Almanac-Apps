//! The Pixels card app's pictures: grids of up to 64 x 64 pixels, each one of 16 inks
//! (transparent, black, three greys, white and ten colours), the tools that draw on them, and
//! their PNG files (indexed colour with transparency, the title in a `tEXt` chunk), which any
//! picture program opens. PNG files made elsewhere are read too, each pixel taking the nearest
//! ink. The screens have 2 or 8 colours, so an ink is shown as a pattern of the panel's colours
//! ([`shade`]), as Sketch Pad's inks are. No device calls.
#![no_std]

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

#[allow(dead_code)] // the streaming half is the Bible's
mod inflate;
#[cfg(test)]
mod tests;

/// The largest picture, across and down.
pub const MAX: usize = 64;
/// Steps Undo keeps.
pub const UNDO_STEPS: usize = 40;

/// The panel's colours an ink is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Black,
    White,
    Red,
    Green,
    Blue,
    Cyan,
    Magenta,
    Yellow,
}

pub struct Ink {
    pub name: &'static str,
    /// In a PNG file.
    pub rgb: (u8, u8, u8),
    /// On a colour screen: `b` in `level` of each 2 x 2 pixels, `a` in the rest.
    pub a: Panel,
    pub b: Panel,
    pub level: u8,
}

/// Ink 0 is transparent.
pub const TRANSPARENT: u8 = 0;
pub const BLACK: u8 = 1;
pub const WHITE: u8 = 5;

use Panel::*;
pub const INKS: [Ink; 16] = [
    Ink { name: "Transparent", rgb: (255, 255, 255), a: White, b: White, level: 0 },
    Ink { name: "Black", rgb: (0, 0, 0), a: Black, b: Black, level: 0 },
    Ink { name: "Dark gray", rgb: (85, 85, 85), a: Black, b: White, level: 1 },
    Ink { name: "Gray", rgb: (128, 128, 128), a: Black, b: White, level: 2 },
    Ink { name: "Light gray", rgb: (170, 170, 170), a: Black, b: White, level: 3 },
    Ink { name: "White", rgb: (255, 255, 255), a: White, b: White, level: 0 },
    Ink { name: "Red", rgb: (255, 0, 0), a: Red, b: Red, level: 0 },
    Ink { name: "Orange", rgb: (255, 128, 0), a: Red, b: Yellow, level: 2 },
    Ink { name: "Yellow", rgb: (255, 255, 0), a: Yellow, b: Yellow, level: 0 },
    Ink { name: "Green", rgb: (0, 255, 0), a: Green, b: Green, level: 0 },
    Ink { name: "Dark green", rgb: (0, 128, 0), a: Green, b: Black, level: 2 },
    Ink { name: "Cyan", rgb: (0, 255, 255), a: Cyan, b: Cyan, level: 0 },
    Ink { name: "Blue", rgb: (0, 0, 255), a: Blue, b: Blue, level: 0 },
    Ink { name: "Magenta", rgb: (255, 0, 255), a: Magenta, b: Magenta, level: 0 },
    Ink { name: "Brown", rgb: (128, 64, 0), a: Red, b: Black, level: 2 },
    Ink { name: "Pink", rgb: (255, 128, 192), a: Red, b: White, level: 2 },
];

/// The inks a black-and-white screen offers: transparent, black, the greys, white.
pub const MONO_INKS: [u8; 6] = [0, 1, 2, 3, 4, 5];

/// How light an ink is, 0 (black) to 4 (white), for a black-and-white screen.
pub fn lightness(ink: u8) -> u8 {
    let (r, g, b) = INKS[ink as usize & 15].rgb;
    let l = (299 * r as u32 + 587 * g as u32 + 114 * b as u32) / 1000;
    ((l * 4 + 127) / 255) as u8
}

/// Whether screen pixel (x, y) takes the second colour of a pattern at `level` of 4 (a 2 x 2
/// ordered dither).
fn second(x: i32, y: i32, level: u8) -> bool {
    let rank = [0u8, 2, 3, 1][((y & 1) * 2 + (x & 1)) as usize];
    rank < level
}

/// The colour screen pixel (x, y) shows for `ink`. Transparent shows white with a dot every
/// four pixels.
pub fn shade(ink: u8, x: i32, y: i32, color: bool) -> Panel {
    if ink == TRANSPARENT {
        return if x & 3 == 0 && y & 3 == 0 { Black } else { White };
    }
    let k = &INKS[ink as usize & 15];
    if color {
        if second(x, y, k.level) {
            k.b
        } else {
            k.a
        }
    } else if second(x, y, lightness(ink)) {
        White
    } else {
        Black
    }
}

/// Whether an ink is one panel colour throughout (drawn as a filled rectangle).
pub fn solid(ink: u8, color: bool) -> Option<Panel> {
    if ink == TRANSPARENT {
        return None;
    }
    let k = &INKS[ink as usize & 15];
    if color {
        (k.level == 0 || k.a == k.b).then_some(k.a)
    } else {
        match lightness(ink) {
            0 => Some(Black),
            4 => Some(White),
            _ => None,
        }
    }
}

/// The ink nearest a colour; transparent for alpha under half.
pub fn nearest(r: u8, g: u8, b: u8, a: u8) -> u8 {
    if a < 128 {
        return TRANSPARENT;
    }
    let mut best = (u32::MAX, BLACK);
    for (i, k) in INKS.iter().enumerate().skip(1) {
        let (dr, dg, db) = (r as i32 - k.rgb.0 as i32, g as i32 - k.rgb.1 as i32, b as i32 - k.rgb.2 as i32);
        // weighted as the eye weighs them
        let d = (3 * dr * dr + 4 * dg * dg + 2 * db * db) as u32;
        if d < best.0 {
            best = (d, i as u8);
        }
    }
    best.1
}

// ---- Pictures ----

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Art {
    pub w: usize,
    pub h: usize,
    /// Row by row, an ink each.
    pub px: Vec<u8>,
}

impl Art {
    pub fn new(w: usize, h: usize) -> Art {
        let (w, h) = (w.clamp(1, MAX), h.clamp(1, MAX));
        Art { w, h, px: vec![TRANSPARENT; w * h] }
    }

    pub fn inside(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h
    }

    pub fn get(&self, x: i32, y: i32) -> u8 {
        if self.inside(x, y) {
            self.px[y as usize * self.w + x as usize]
        } else {
            TRANSPARENT
        }
    }

    pub fn set(&mut self, x: i32, y: i32, ink: u8) {
        if self.inside(x, y) {
            let w = self.w;
            self.px[y as usize * w + x as usize] = ink;
        }
    }

    /// Sets a pixel, and its mirror image across the middle when `mirror`.
    pub fn plot(&mut self, x: i32, y: i32, ink: u8, mirror: bool) {
        self.set(x, y, ink);
        if mirror {
            self.set(self.w as i32 - 1 - x, y, ink);
        }
    }

    /// A line of pixels from one to the other, ends included (Bresenham).
    pub fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, ink: u8, mirror: bool) {
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
        let (mut x, mut y, mut e) = (x0, y0, dx + dy);
        loop {
            self.plot(x, y, ink, mirror);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * e;
            if e2 >= dy {
                e += dy;
                x += sx;
            }
            if e2 <= dx {
                e += dx;
                y += sy;
            }
        }
    }

    /// A box with these corners, outlined or filled.
    pub fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, ink: u8, fill: bool, mirror: bool) {
        let (l, r, t, b) = (x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1));
        for y in t..=b {
            for x in l..=r {
                if fill || y == t || y == b || x == l || x == r {
                    self.plot(x, y, ink, mirror);
                }
            }
        }
    }

    /// An oval inside the box with these corners, outlined or filled: the pixels whose
    /// middles are inside the ellipse, the outline those of them next to one outside.
    pub fn oval(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, ink: u8, fill: bool, mirror: bool) {
        let (l, r, t, b) = (x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1));
        let (cx, cy) = ((l + r) as f32 / 2.0, (t + b) as f32 / 2.0);
        let (rx, ry) = ((r - l) as f32 / 2.0 + 0.5, (b - t) as f32 / 2.0 + 0.5);
        let inside = |x: i32, y: i32| {
            let (u, v) = ((x as f32 - cx) / rx, (y as f32 - cy) / ry);
            u * u + v * v <= 1.0
        };
        for y in t..=b {
            for x in l..=r {
                if !inside(x, y) {
                    continue;
                }
                let edge = !inside(x - 1, y) || !inside(x + 1, y) || !inside(x, y - 1) || !inside(x, y + 1);
                if fill || edge {
                    self.plot(x, y, ink, mirror);
                }
            }
        }
        // a box one pixel thin or wide is all edge
        if r - l < 2 || b - t < 2 {
            self.rect(l, t, r, b, ink, true, mirror);
        }
    }

    /// Fills the area of one ink around (x, y) (pixels touching by their sides).
    pub fn fill(&mut self, x: i32, y: i32, ink: u8, mirror: bool) {
        if !self.inside(x, y) {
            return;
        }
        let from = self.get(x, y);
        if from != ink {
            let mut todo = vec![(x, y)];
            while let Some((x, y)) = todo.pop() {
                if self.get(x, y) != from || !self.inside(x, y) {
                    continue;
                }
                self.set(x, y, ink);
                todo.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
            }
        }
        if mirror {
            let mx = self.w as i32 - 1 - x;
            if mx != x && self.get(mx, y) != ink {
                self.fill(mx, y, ink, false);
            }
        }
    }

    pub fn flip_across(&mut self) {
        for y in 0..self.h {
            self.px[y * self.w..(y + 1) * self.w].reverse();
        }
    }

    pub fn flip_down(&mut self) {
        let w = self.w;
        for y in 0..self.h / 2 {
            let (a, b) = (y * w, (self.h - 1 - y) * w);
            for x in 0..w {
                self.px.swap(a + x, b + x);
            }
        }
    }

    /// Turned a quarter clockwise (a w x h picture becomes h x w).
    pub fn turn_right(&mut self) {
        let mut out = Art { w: self.h, h: self.w, px: vec![0; self.px.len()] };
        for y in 0..self.h {
            for x in 0..self.w {
                out.px[x * out.w + (self.h - 1 - y)] = self.px[y * self.w + x];
            }
        }
        *self = out;
    }

    /// Moved by (dx, dy), what goes off one side coming in at the other.
    pub fn shift(&mut self, dx: i32, dy: i32) {
        let old = self.clone();
        let (w, h) = (self.w as i32, self.h as i32);
        for y in 0..h {
            for x in 0..w {
                let v = old.get((x - dx).rem_euclid(w), (y - dy).rem_euclid(h));
                self.set(x, y, v);
            }
        }
    }

    /// Every pixel of one ink made another; how many.
    pub fn replace(&mut self, from: u8, to: u8) -> usize {
        let mut n = 0;
        for p in &mut self.px {
            if *p == from && from != to {
                *p = to;
                n += 1;
            }
        }
        n
    }

    /// A new size, the picture kept at the top left (cut, or more transparent around it).
    pub fn resized(&self, w: usize, h: usize) -> Art {
        let mut out = Art::new(w, h);
        for y in 0..out.h.min(self.h) {
            for x in 0..out.w.min(self.w) {
                out.px[y * out.w + x] = self.px[y * self.w + x];
            }
        }
        out
    }

    /// How many pixels of each ink.
    pub fn counts(&self) -> [usize; 16] {
        let mut c = [0; 16];
        for &p in &self.px {
            c[p as usize & 15] += 1;
        }
        c
    }
}

// ---- Undo ----

/// The pictures before each change, to go back to and forward again.
#[derive(Default)]
pub struct History {
    back: Vec<Art>,
    forward: Vec<Art>,
}

impl History {
    /// Before a change: keeps how it was.
    pub fn save(&mut self, art: &Art) {
        if self.back.last() == Some(art) {
            return;
        }
        self.back.push(art.clone());
        if self.back.len() > UNDO_STEPS {
            self.back.remove(0);
        }
        self.forward.clear();
    }

    /// After a change that turned out to change nothing (a tap on a pixel of the same ink).
    pub fn drop_if_same(&mut self, art: &Art) {
        if self.back.last() == Some(art) {
            self.back.pop();
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.forward.is_empty()
    }

    pub fn undo(&mut self, art: &mut Art) -> bool {
        let Some(prev) = self.back.pop() else { return false };
        self.forward.push(core::mem::replace(art, prev));
        true
    }

    pub fn redo(&mut self, art: &mut Art) -> bool {
        let Some(next) = self.forward.pop() else { return false };
        self.back.push(core::mem::replace(art, next));
        true
    }

    pub fn clear(&mut self) {
        self.back.clear();
        self.forward.clear();
    }
}

// ---- PNG ----

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &d in data {
        a = (a + d as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// zlib data in stored (uncompressed) deflate blocks: pictures this small need no more.
fn zlib_stored(raw: &[u8]) -> Vec<u8> {
    let mut z = vec![0x78, 0x01];
    let mut chunks = raw.chunks(65535).peekable();
    if raw.is_empty() {
        z.extend_from_slice(&[1, 0, 0, 0xff, 0xff]);
    }
    while let Some(c) = chunks.next() {
        z.push(if chunks.peek().is_none() { 1 } else { 0 });
        let n = c.len() as u16;
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&(!n).to_le_bytes());
        z.extend_from_slice(c);
    }
    z.extend_from_slice(&adler32(raw).to_be_bytes());
    z
}

/// The picture as a PNG file, each pixel `scale` x `scale` (1 for the picture itself; more for
/// a copy to share), with its title.
pub fn to_png(art: &Art, title: &str, scale: usize) -> Vec<u8> {
    let s = scale.clamp(1, 16);
    let (w, h) = (art.w * s, art.h * s);
    let mut out = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 3, 0, 0, 0]); // 8-bit indexes, no interlace
    chunk(&mut out, b"IHDR", &ihdr);
    let plte: Vec<u8> = INKS.iter().flat_map(|k| [k.rgb.0, k.rgb.1, k.rgb.2]).collect();
    chunk(&mut out, b"PLTE", &plte);
    chunk(&mut out, b"tRNS", &[0]); // ink 0 transparent, the rest solid
    if !title.trim().is_empty() {
        let mut t = b"Title\0".to_vec();
        // tEXt is Latin-1; iTXt would hold any text, so it is used when the title needs it
        if title.chars().all(|c| (c as u32) < 256) {
            t.extend(title.chars().map(|c| c as u8));
            chunk(&mut out, b"tEXt", &t);
        } else {
            t.extend_from_slice(&[0, 0, 0, 0]);
            t.extend_from_slice(title.as_bytes());
            chunk(&mut out, b"iTXt", &t);
        }
    }
    let mut raw = Vec::with_capacity((w + 1) * h);
    for y in 0..h {
        raw.push(0); // no filter
        let row = &art.px[(y / s) * art.w..(y / s + 1) * art.w];
        for &p in row {
            for _ in 0..s {
                raw.push(p);
            }
        }
    }
    chunk(&mut out, b"IDAT", &zlib_stored(&raw));
    chunk(&mut out, b"IEND", &[]);
    out
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let (pa, pb, pc) = ((p - a as i16).abs(), (p - b as i16).abs(), (p - c as i16).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Reads a PNG file of up to 64 x 64 pixels (any colour type, 1 to 16 bits, not interlaced):
/// the picture, each pixel the nearest ink, and its title if it has one. Why not, as a message.
pub fn from_png(data: &[u8]) -> Result<(Art, Option<String>), &'static str> {
    read_png(data).map(|(art, title, _)| (art, title))
}

/// [`from_png`], and whether every pixel was exactly one of the inks: if not, writing the
/// picture back would lose colours the file has.
pub fn read_png(data: &[u8]) -> Result<(Art, Option<String>, bool), &'static str> {
    if data.len() < 8 || data[..8] != [0x89, b'P', b'N', b'G', 13, 10, 26, 10] {
        return Err("Not a PNG file.");
    }
    let (mut w, mut h, mut depth, mut ctype) = (0usize, 0usize, 0u8, 0u8);
    let mut plte: Vec<(u8, u8, u8)> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut idat = Vec::new();
    let mut title = None;
    let mut p = 8;
    while p + 8 <= data.len() {
        let len = u32::from_be_bytes([data[p], data[p + 1], data[p + 2], data[p + 3]]) as usize;
        let kind = &data[p + 4..p + 8];
        let Some(body) = data.get(p + 8..p + 8 + len) else { return Err("The file is cut short.") };
        match kind {
            b"IHDR" if len >= 13 => {
                w = u32::from_be_bytes([body[0], body[1], body[2], body[3]]) as usize;
                h = u32::from_be_bytes([body[4], body[5], body[6], body[7]]) as usize;
                depth = body[8];
                ctype = body[9];
                if body[12] != 0 {
                    return Err("Interlaced PNG files are not read.");
                }
            }
            b"PLTE" => plte = body.chunks_exact(3).map(|c| (c[0], c[1], c[2])).collect(),
            b"tRNS" => trns = body.to_vec(),
            b"IDAT" => idat.extend_from_slice(body),
            b"tEXt" => {
                if let Some(z) = body.iter().position(|&b| b == 0) {
                    if &body[..z] == b"Title" {
                        title = Some(body[z + 1..].iter().map(|&b| b as char).collect::<String>());
                    }
                }
            }
            b"iTXt" => {
                if let Some(z) = body.iter().position(|&b| b == 0) {
                    // keyword, 0, flag, method, language, 0, translated keyword, 0, text
                    if &body[..z] == b"Title" && body.get(z + 1) == Some(&0) {
                        let rest = &body[(z + 3).min(body.len())..];
                        let mut parts = rest.splitn(3, |&b| b == 0);
                        let (_, _, text) = (parts.next(), parts.next(), parts.next());
                        if let Some(t) = text.and_then(|t| core::str::from_utf8(t).ok()) {
                            title = Some(t.to_string());
                        }
                    }
                }
            }
            b"IEND" => break,
            _ => {}
        }
        p += 12 + len;
    }
    if w == 0 || h == 0 {
        return Err("The file has no picture.");
    }
    if w > MAX || h > MAX {
        return Err("Pictures can be at most 64 x 64 pixels.");
    }
    let channels = match ctype {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return Err("This kind of PNG is not read."),
    };
    if !matches!(depth, 1 | 2 | 4 | 8 | 16) || (ctype != 0 && ctype != 3 && depth < 8) || (ctype == 3 && depth == 16) {
        return Err("This kind of PNG is not read.");
    }
    let bits = channels * depth as usize;
    let stride = (w * bits).div_ceil(8);
    let bpp = bits.div_ceil(8).max(1);
    if idat.len() < 6 {
        return Err("The file has no picture.");
    }
    let raw = inflate::inflate(&idat[2..], (stride + 1) * h).ok_or("The picture data is damaged.")?;
    if raw.len() < (stride + 1) * h {
        return Err("The picture data is damaged.");
    }
    // undo the filters, row by row
    let mut rows = vec![0u8; stride * h];
    for y in 0..h {
        let f = raw[y * (stride + 1)];
        let src = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        for i in 0..stride {
            let a = if i >= bpp { rows[y * stride + i - bpp] } else { 0 };
            let b = if y > 0 { rows[(y - 1) * stride + i] } else { 0 };
            let c = if y > 0 && i >= bpp { rows[(y - 1) * stride + i - bpp] } else { 0 };
            let v = src[i];
            rows[y * stride + i] = match f {
                0 => v,
                1 => v.wrapping_add(a),
                2 => v.wrapping_add(b),
                3 => v.wrapping_add(((a as u16 + b as u16) / 2) as u8),
                4 => v.wrapping_add(paeth(a, b, c)),
                _ => return Err("The picture data is damaged."),
            };
        }
    }
    // a sample: whole bytes from 8 bits up (the high byte of 16), else bits from the left
    let sample = |row: &[u8], i: usize| -> u16 {
        match depth {
            8 => row[i] as u16,
            16 => row[2 * i] as u16,
            d => {
                let bit = i * d as usize;
                let byte = row[bit / 8];
                ((byte >> (8 - d as usize - bit % 8)) & ((1u8 << d) - 1)) as u16
            }
        }
    };
    let scale = |v: u16| -> u8 {
        match depth {
            1 => (v * 255) as u8,
            2 => (v * 85) as u8,
            4 => (v * 17) as u8,
            _ => v as u8,
        }
    };
    let mut exact = true;
    let mut ink_of = |r: u8, g: u8, b: u8, a: u8| -> u8 {
        let ink = nearest(r, g, b, a);
        exact &= if ink == TRANSPARENT { a == 0 } else { a == 255 && INKS[ink as usize].rgb == (r, g, b) };
        ink
    };
    let mut art = Art::new(w, h);
    for y in 0..h {
        let row = &rows[y * stride..(y + 1) * stride];
        for x in 0..w {
            let ink = match ctype {
                3 => {
                    let i = sample(row, x) as usize;
                    let (r, g, b) = plte.get(i).copied().unwrap_or((0, 0, 0));
                    ink_of(r, g, b, trns.get(i).copied().unwrap_or(255))
                }
                0 => {
                    let v = sample(row, x);
                    let clear = trns.len() >= 2 && u16::from_be_bytes([trns[0], trns[1]]) == if depth == 16 { u16::from_be_bytes([row[2 * x], row[2 * x + 1]]) } else { v };
                    let g = scale(v);
                    ink_of(g, g, g, if clear { 0 } else { 255 })
                }
                4 => {
                    let g = sample(row, 2 * x) as u8;
                    ink_of(g, g, g, sample(row, 2 * x + 1) as u8)
                }
                2 => ink_of(sample(row, 3 * x) as u8, sample(row, 3 * x + 1) as u8, sample(row, 3 * x + 2) as u8, 255),
                _ => ink_of(sample(row, 4 * x) as u8, sample(row, 4 * x + 1) as u8, sample(row, 4 * x + 2) as u8, sample(row, 4 * x + 3) as u8),
            };
            art.px[y * w + x] = ink;
        }
    }
    Ok((art, title, exact))
}

// ---- Names ----

/// A picture's file from its title: letters, digits, `-` and `_` (spaces as `_`), at most 28
/// bytes, + ".png"; "picture.png" when nothing is left. The title is kept in the file.
pub fn file_name(title: &str) -> String {
    let mut s = String::new();
    for c in title.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            s.push(c);
        } else if c == ' ' && !s.ends_with('_') {
            s.push('_');
        }
        if s.len() >= 27 {
            break;
        }
    }
    let s = s.trim_matches('_');
    let mut f = if s.is_empty() { "picture".to_string() } else { s.to_string() };
    f.push_str(".png");
    f
}

/// The same with "-2", "-3"... before ".png" until `taken` says no.
pub fn free_file_name(title: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let f = file_name(title);
    if !taken(&f) {
        return f;
    }
    let stem = &f[..f.len() - 4];
    let mut n = 2;
    loop {
        let suffix = alloc::format!("-{}", n);
        let mut st = stem.to_string();
        while st.len() + suffix.len() > 27 {
            st.pop();
        }
        let g = alloc::format!("{}{}.png", st, suffix);
        if !taken(&g) {
            return g;
        }
        n += 1;
    }
}

/// A title for a file without one: its name, `_` as spaces.
pub fn title_of(file: &str) -> String {
    file.strip_suffix(".png").or_else(|| file.strip_suffix(".PNG")).unwrap_or(file).replace('_', " ")
}
