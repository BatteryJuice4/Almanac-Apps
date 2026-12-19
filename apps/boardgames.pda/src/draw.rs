//! What the boards are drawn with.

use crate::{Color, Font, Rect};

pub fn centered(font: Font, r: Rect, text: &str, c: Color) {
    let w = pda::text_width(font, text);
    pda::text(font, r.x + (r.w - w) / 2, r.y + (r.h - font.height()) / 2, text, c);
}

pub fn inside(r: Rect, x: i32, y: i32) -> bool {
    x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
}

/// A player's piece: 0 dark, 1 light with a dark rim, each with a thin light edge round it.
pub fn disc(cx: i32, cy: i32, r: i32, who: usize) {
    pda::fill_circle(cx, cy, r + 1, Color::WHITE);
    pda::fill_circle(cx, cy, r, Color::BLACK);
    if who == 1 {
        pda::fill_circle(cx, cy, r - 1 - (r > 8) as i32, Color::WHITE);
    }
}

/// The color that shows on a player's piece.
pub fn on(who: usize) -> Color {
    if who == 0 { Color::WHITE } else { Color::BLACK }
}

/// A light pattern of dots (a tint on a color screen): the dark squares.
pub fn shaded(r: Rect) {
    if pda::color_mode() {
        return pda::fill_rect(r.x, r.y, r.w, r.h, Color::CYAN);
    }
    pda::fill_rect(r.x, r.y, r.w, r.h, Color::WHITE);
    for y in (r.y..r.y + r.h).step_by(2) {
        for x in ((r.x + (y - r.y) % 4 / 2)..r.x + r.w).step_by(2) {
            pda::pixel(x, y, Color::BLACK);
        }
    }
}

const PIPS: [u16; 6] = [0b000_010_000, 0b100_000_001, 0b100_010_001, 0b101_000_101, 0b101_010_101, 0b101_101_101];

/// A die showing `n`; a used one is only its outline and gray pips.
pub fn die(x: i32, y: i32, s: i32, n: u8, used: bool) {
    pda::fill_round_rect(x, y, s, s, 3, Color::WHITE);
    pda::round_rect(x, y, s, s, 3, Color::BLACK);
    for k in 0..9 {
        if PIPS[(n as usize).clamp(1, 6) - 1] >> k & 1 == 1 {
            let (px, py) = (x + s / 2 + (k % 3 - 1) * (s / 2 - 4), y + s / 2 + (k / 3 - 1) * (s / 2 - 4));
            if used {
                pda::pixel(px, py, Color::BLACK);
            } else {
                pda::fill_rect(px - 1, py - 1, 3, 3, Color::BLACK);
            }
        }
    }
    if used {
        pda::line(x + 2, y + s - 3, x + s - 3, y + 2, Color::BLACK);
    }
}
