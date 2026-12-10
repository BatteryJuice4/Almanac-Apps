//! A 1-bit picture (rows of `(w + 7) / 8` bytes, most significant bit first, 1 = ink), as
//! pda::bitmap draws it: lines of any width, filled areas with patterns, dots.
use alloc::vec;
use alloc::vec::Vec;

/// How an area is filled: every pixel, or a pattern of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fill {
    Solid,
    /// Every other pixel.
    Half,
    /// One pixel in 4 by 4: parks.
    Dots,
    /// Short horizontal dashes on every third row: water.
    Waves,
    /// Diagonal lines: woods.
    Hatch,
    /// Clears to paper.
    Clear,
}

impl Fill {
    fn ink(self, x: i32, y: i32) -> Option<bool> {
        let (x, y) = (x & 0xFFFF, y & 0xFFFF);
        match self {
            Fill::Solid => Some(true),
            Fill::Clear => Some(false),
            Fill::Half => ((x + y) & 1 == 0).then_some(true),
            Fill::Dots => (x % 4 == 0 && y % 4 == 0).then_some(true),
            Fill::Waves => (y % 3 == 0 && (x + (y / 3) * 2) % 6 < 3).then_some(true),
            Fill::Hatch => ((x + y) % 6 == 0).then_some(true),
        }
    }
}

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub bits: Vec<u8>,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Canvas {
        Canvas { w, h, bits: vec![0; ((w + 7) / 8 * h).max(0) as usize] }
    }

    pub fn clear(&mut self) {
        self.bits.fill(0);
    }

    fn stride(&self) -> i32 {
        (self.w + 7) / 8
    }

    pub fn set(&mut self, x: i32, y: i32, ink: bool) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let i = (y * self.stride() + x / 8) as usize;
        let m = 0x80u8 >> (x & 7);
        if ink {
            self.bits[i] |= m;
        } else {
            self.bits[i] &= !m;
        }
    }

    pub fn get(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h && self.bits[(y * self.stride() + x / 8) as usize] & (0x80 >> (x & 7)) != 0
    }

    /// A run of a row in a fill.
    pub fn span(&mut self, x0: i32, x1: i32, y: i32, fill: Fill) {
        if y < 0 || y >= self.h {
            return;
        }
        for x in x0.max(0)..=x1.min(self.w - 1) {
            if let Some(ink) = fill.ink(x, y) {
                self.set(x, y, ink);
            }
        }
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, fill: Fill) {
        for yy in y..y + h {
            self.span(x, x + w - 1, yy, fill);
        }
    }

    /// A filled disc of radius r (r 0: a pixel).
    pub fn disc(&mut self, cx: i32, cy: i32, r: i32, fill: Fill) {
        for dy in -r..=r {
            let mut dx = 0;
            while (dx + 1) * (dx + 1) + dy * dy <= r * r + r {
                dx += 1;
            }
            self.span(cx - dx, cx + dx, cy + dy, fill);
        }
    }

    pub fn ring(&mut self, cx: i32, cy: i32, r: i32, ink: bool) {
        let mut x = r;
        let mut y = 0;
        let mut err = 1 - r;
        while x >= y {
            for (a, b) in [(x, y), (y, x), (-y, x), (-x, y), (-x, -y), (-y, -x), (y, -x), (x, -y)] {
                self.set(cx + a, cy + b, ink);
            }
            y += 1;
            if err < 0 {
                err += 2 * y + 1;
            } else {
                x -= 1;
                err += 2 * (y - x) + 1;
            }
        }
    }

    /// A line `width` pixels wide with round ends, or every `dash`-th run of pixels left
    /// out (dash 0: none).
    pub fn line(&mut self, a: (i32, i32), b: (i32, i32), width: i32, fill: Fill, dash: i32) {
        // one box for every width, so a road's edge and middle are clipped to the same line
        let m = 64.max(width + 2);
        let Some((a, b)) = clip(a, b, -m, -m, self.w + m, self.h + m) else { return };
        if width >= 3 && dash == 0 {
            // a band: the rectangle round the line, and round ends
            let (dx, dy) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
            let len = libm::sqrt(dx * dx + dy * dy);
            let r = (width - 1) / 2;
            if len >= 1.0 {
                let h = width as f64 / 2.0;
                let (nx, ny) = (-dy / len * h, dx / len * h);
                let p = |x: i32, y: i32, sx: f64, sy: f64| (x as f64 + 0.5 + sx, y as f64 + 0.5 + sy);
                self.polygon_f(&[p(a.0, a.1, nx, ny), p(b.0, b.1, nx, ny), p(b.0, b.1, -nx, -ny), p(a.0, a.1, -nx, -ny)], fill);
            }
            self.disc(a.0, a.1, r, fill);
            self.disc(b.0, b.1, r, fill);
            return;
        }
        let r = (width - 1) / 2;
        let (mut x, mut y) = a;
        let dx = (b.0 - a.0).abs();
        let dy = -(b.1 - a.1).abs();
        let sx = if a.0 < b.0 { 1 } else { -1 };
        let sy = if a.1 < b.1 { 1 } else { -1 };
        let mut err = dx + dy;
        let mut step = 0;
        loop {
            if dash == 0 || (step / dash) % 2 == 0 {
                if width <= 1 {
                    if let Some(ink) = fill.ink(x, y) {
                        self.set(x, y, ink);
                    }
                } else if width == 2 {
                    self.span(x, x + 1, y, fill);
                    self.span(x, x + 1, y + 1, fill);
                } else {
                    self.disc(x, y, r, fill);
                }
            }
            if (x, y) == b {
                break;
            }
            step += 1;
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    pub fn polyline(&mut self, pts: &[(i32, i32)], width: i32, fill: Fill, dash: i32) {
        for w in pts.windows(2) {
            self.line(w[0], w[1], width, fill, dash);
        }
    }

    /// Fills a polygon (even-odd rule): the pixels whose middles are inside.
    pub fn polygon(&mut self, pts: &[(i32, i32)], fill: Fill) {
        let f: Vec<(f64, f64)> = pts.iter().map(|p| (p.0 as f64, p.1 as f64)).collect();
        self.polygon_f(&f, fill);
    }

    /// The same with corners between pixels (a pixel's middle is at x + 0.5).
    pub fn polygon_f(&mut self, pts: &[(f64, f64)], fill: Fill) {
        if pts.len() < 3 {
            return;
        }
        let lo = pts.iter().map(|p| p.1).fold(f64::MAX, f64::min);
        let hi = pts.iter().map(|p| p.1).fold(f64::MIN, f64::max);
        let y0 = (libm::floor(lo) as i32).max(0);
        let y1 = (libm::ceil(hi) as i32).min(self.h - 1);
        let mut xs: Vec<f64> = Vec::new();
        for y in y0..=y1 {
            xs.clear();
            let yc = y as f64 + 0.5;
            for i in 0..pts.len() {
                let (ax, ay) = pts[i];
                let (bx, by) = pts[(i + 1) % pts.len()];
                if (ay <= yc && by > yc) || (by <= yc && ay > yc) {
                    xs.push(ax + (yc - ay) / (by - ay) * (bx - ax));
                }
            }
            xs.sort_unstable_by(|a, b| a.total_cmp(b));
            for p in xs.chunks_exact(2) {
                // pixels whose middles x + 0.5 lie in [p0, p1)
                let a = libm::ceil(p[0] - 0.5).max(-1.0) as i32;
                let b = (libm::ceil(p[1] - 0.5) as i32).min(self.w + 1) - 1;
                self.span(a, b, y, fill);
            }
        }
    }

    /// Ink for every set bit of a `w` x `h` picture at (x, y) (rows of (w + 7) / 8 bytes).
    pub fn blit(&mut self, x: i32, y: i32, w: i32, h: i32, bits: &[u8], ink: bool) {
        let stride = (w + 7) / 8;
        for r in 0..h {
            for c in 0..w {
                if bits.get((r * stride + c / 8) as usize).is_some_and(|b| b & (0x80 >> (c & 7)) != 0) {
                    self.set(x + c, y + r, ink);
                }
            }
        }
    }
}

/// Cohen-Sutherland: the part of a line inside a box, or None.
pub(crate) fn clip(mut a: (i32, i32), mut b: (i32, i32), x0: i32, y0: i32, x1: i32, y1: i32) -> Option<((i32, i32), (i32, i32))> {
    let code = |p: (i32, i32)| (p.0 < x0) as u8 | ((p.0 > x1) as u8) << 1 | ((p.1 < y0) as u8) << 2 | ((p.1 > y1) as u8) << 3;
    let (mut ca, mut cb) = (code(a), code(b));
    for _ in 0..8 {
        if ca | cb == 0 {
            return Some((a, b));
        }
        if ca & cb != 0 {
            return None;
        }
        let c = if ca != 0 { ca } else { cb };
        let (ax, ay, bx, by) = (a.0 as i64, a.1 as i64, b.0 as i64, b.1 as i64);
        let p = if c & 8 != 0 {
            ((ax + (bx - ax) * (y1 as i64 - ay) / (by - ay)) as i32, y1)
        } else if c & 4 != 0 {
            ((ax + (bx - ax) * (y0 as i64 - ay) / (by - ay)) as i32, y0)
        } else if c & 2 != 0 {
            (x1, (ay + (by - ay) * (x1 as i64 - ax) / (bx - ax)) as i32)
        } else {
            (x0, (ay + (by - ay) * (x0 as i64 - ax) / (bx - ax)) as i32)
        };
        if c == ca {
            a = p;
            ca = code(a);
        } else {
            b = p;
            cb = code(b);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(c: &Canvas) -> usize {
        c.bits.iter().map(|b| b.count_ones() as usize).sum()
    }

    #[test]
    fn drawing() {
        let mut c = Canvas::new(20, 10);
        assert_eq!(c.bits.len(), 30);
        c.line((0, 0), (19, 0), 1, Fill::Solid, 0);
        assert_eq!(count(&c), 20);
        c.clear();
        c.line((-100, 5), (100, 5), 3, Fill::Solid, 0); // clipped, 3 rows
        assert_eq!(count(&c), 60);
        c.clear();
        c.line((0, 0), (19, 0), 1, Fill::Solid, 2); // dashed: half the pixels
        assert_eq!(count(&c), 10);
        c.clear();
        c.polygon(&[(2, 2), (6, 2), (6, 6), (2, 6)], Fill::Solid);
        assert_eq!(count(&c), 16); // rows and columns 2..5
        assert!(c.get(2, 2) && !c.get(2, 6));
        c.clear();
        c.rect(0, 0, 8, 8, Fill::Dots);
        assert_eq!(count(&c), 4);
        c.rect(0, 0, 4, 4, Fill::Clear);
        assert_eq!(count(&c), 3);
        c.clear();
        c.disc(10, 5, 2, Fill::Solid);
        assert!(c.get(10, 3) && c.get(12, 5) && !c.get(12, 3));
        assert_eq!(clip((-5, 0), (5, 0), 0, 0, 10, 10), Some(((0, 0), (5, 0))));
        assert_eq!(clip((-5, -5), (-1, -1), 0, 0, 10, 10), None);
    }
}
