//! Graph: a graphing calculator. Up to six functions of x (y1 to y6, written as people
//! write them: `2x^2 - 3`, `sin x`, `√(x+1)`, `y1(x-2)`), drawn together, each in its own
//! line (dashes and dots on a black-and-white screen, colours on a colour one). Drag the
//! graph to move it, zoom in and out, fit it to the functions; tap or Trace to read values
//! along a curve (the arrow buttons move along it and change curves). Find: zeros, lowest
//! and highest points, where two meet, the value and slope at x, the area under a curve.
//! A table of values. The functions and the window are kept in `graph.txt`.
//!
//! The mathematics is `crates/plotmath`'s; this file draws and asks.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;
use pda::ctl::{self, flags, style, Kind as Ctl, Rect};
use pda::dialog::{self, Input};
use pda::spots::{self, Edges, Spot};
use pda::{AlertKind, App, Color, Event, Font, Key};
use plotmath::{doc_text, eval, fmt, parse, parse_doc, Angle, Ctx, Doc, Expr, View, FUNCS};

// the functions (each row: check C_ON+k, label L_FN+k, field F_FN+k)
const C_ON: u16 = 1;
const L_FN: u16 = 10;
const F_FN: u16 = 20;
const B_GRAPH: u16 = 30;
const B_TABLE: u16 = 31;
const B_INSERT: u16 = 32;
const L_HELP: u16 = 33;
// the graph
const B_FNS: u16 = 40;
const B_FIND: u16 = 41;
const B_OUT: u16 = 42;
const B_IN: u16 = 43;
const B_FIT: u16 = 44;
const B_TRACE: u16 = 45;
const B_TAB2: u16 = 46;
// the table
const TABLE: u16 = 50;
const SCROLL: u16 = 51;
const F_FROM: u16 = 52;
const F_STEP: u16 = 53;
const L_FROM: u16 = 54;
const L_STEP: u16 = 55;
const B_SHOW: u16 = 56;
// the window
const F_XMIN: u16 = 60;
const F_XMAX: u16 = 61;
const F_YMIN: u16 = 62;
const F_YMAX: u16 = 63;
const C_GRID: u16 = 64;
const P_ANGLE: u16 = 65;
const B_OK: u16 = 66;
const B_CANCEL: u16 = 67;
const B_STANDARD: u16 = 68;
const LABELS: u16 = 100;

const MN_FNS: u16 = 1;
const MN_GRAPH: u16 = 2;
const MN_TABLE: u16 = 3;
const MN_WINDOW: u16 = 4;
const MN_STANDARD: u16 = 5;
const MN_FIT: u16 = 6;
const MN_HELP: u16 = 7;
const MN_ABOUT: u16 = 8;
const MN_CLEAR: u16 = 9;

/// Rows a table shows.
const TABLE_ROWS: i32 = 200;
/// Functions a table shows beside x.
const TABLE_COLS: usize = 3;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Functions,
    Plot,
    Table,
    Window,
}

/// What a Find left on the graph.
#[derive(Clone, Default)]
struct Found {
    /// Points marked (x, y).
    marks: Vec<(f64, f64)>,
    /// The area shaded: function, from, to.
    shade: Option<(usize, f64, f64)>,
    /// A tangent: function, x, slope.
    tangent: Option<(usize, f64, f64)>,
}

struct Graph {
    screen: Screen,
    doc: Doc,
    exprs: Vec<Option<Expr>>,
    /// Tracing: the function and x.
    trace: Option<(usize, f64)>,
    trace_mode: bool,
    /// A pen on the graph: where it went down, the view then, and whether it moved.
    pen: Option<(i32, i32, View, bool)>,
    found: Found,
    /// The table's cells, row by row (drawn by the table's callback).
    cells: Rc<RefCell<Vec<Vec<String>>>>,
    /// The field "Insert" adds to.
    last_field: u16,
    /// The screen the Window page goes back to.
    window_back: Screen,
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 12;
    let _ = ctl::add(id, Ctl::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

/// The graph's rectangle: under the title, over the buttons.
fn plot_rect() -> Rect {
    let s = pda::screen();
    Rect::new(0, 16, s.width, bottom() - 16)
}

/// A number typed: an expression without x ("-2pi", "1/3").
fn number(text: &str, angle: Angle) -> Option<f64> {
    let e = parse(text).ok()?;
    let v = eval(&e, 0.0, &Ctx { angle, fns: &[] });
    v.is_finite().then_some(v)
}

/// A function's line: (dash, gap, thick).
fn pattern(k: usize) -> (u32, u32, bool) {
    [(1, 0, false), (5, 3, false), (1, 2, false), (1, 0, true), (8, 3, false), (5, 3, true)][k % FUNCS]
}

fn ink(k: usize) -> Color {
    if pda::color_mode() {
        [Color::BLUE, Color::RED, Color::GREEN, Color::MAGENTA, Color::BLACK, Color::CYAN][k % FUNCS]
    } else {
        Color::TEXT
    }
}

/// Lines through `pts` (graph pixels, offset by `ox`, `oy`) in function k's pattern; the
/// count carries the dashes on from one piece to the next.
fn stroke(pts: &[(f64, f64)], ox: i32, oy: i32, k: usize, w: f64, h: f64, count: &mut u32) {
    let (on, off, thick) = pattern(k);
    let c = ink(k);
    let dot = |x: i32, y: i32, count: &mut u32| {
        if off == 0 || *count % (on + off) < on {
            pda::pixel(ox + x, oy + y, c);
            if thick {
                pda::pixel(ox + x, oy + y + 1, c);
                pda::pixel(ox + x + 1, oy + y, c);
            }
        }
        *count += 1;
    };
    if pts.len() == 1 {
        let (x, y) = pts[0];
        if x >= 0.0 && y >= 0.0 && x < w && y < h {
            dot(x as i32, y as i32, count);
        }
        return;
    }
    for p in pts.windows(2) {
        let Some((x0, y0, x1, y1)) = plotmath::clip(p[0].0, p[0].1, p[1].0, p[1].1, w, h) else { continue };
        let n = libm_round((x1 - x0).abs().max((y1 - y0).abs())).max(1.0) as i32;
        for i in 0..n {
            let t = i as f64 / n as f64;
            dot(libm_round(x0 + (x1 - x0) * t) as i32, libm_round(y0 + (y1 - y0) * t) as i32, count);
        }
    }
}

fn libm_round(v: f64) -> f64 {
    if v >= 0.0 {
        (v + 0.5) as i64 as f64
    } else {
        -((-v + 0.5) as i64 as f64)
    }
}

impl Graph {
    fn ctx(&self) -> Ctx<'_> {
        Ctx { angle: self.doc.angle, fns: &self.exprs }
    }

    fn value(&self, k: usize, x: f64) -> f64 {
        match &self.exprs[k] {
            Some(e) => eval(e, x, &self.ctx()),
            None => f64::NAN,
        }
    }

    /// The functions drawn: written, readable and switched on.
    fn shown(&self) -> Vec<usize> {
        (0..FUNCS).filter(|&k| self.doc.on[k] && self.exprs[k].is_some()).collect()
    }

    fn save(&self) {
        let _ = pda::fs::write("graph.txt", doc_text(&self.doc));
    }

    /// Reads every function; the first that cannot be read, and why.
    fn read_functions(&mut self) -> Option<(usize, String)> {
        let mut bad = None;
        self.exprs = (0..FUNCS)
            .map(|k| {
                let t = self.doc.text[k].trim();
                if t.is_empty() {
                    return None;
                }
                match parse(t) {
                    Ok(e) => Some(e),
                    Err(e) => {
                        if bad.is_none() {
                            bad = Some((k, format!("y{}: {}", k + 1, e.why)));
                        }
                        None
                    }
                }
            })
            .collect();
        if bad.is_none() {
            if let Some(k) = plotmath::circular(&self.exprs) {
                bad = Some((k, format!("y{} uses itself", k + 1)));
                self.exprs[k] = None;
            }
        }
        bad
    }

    // ---- The functions ----

    fn show_functions(&mut self) {
        self.screen = Screen::Functions;
        ctl::clear();
        let s = pda::screen();
        pda::title("Graph");
        let fh = Font::Std.height() + 2;
        let step = fh + 8;
        let lw = pda::text_width(Font::Bold, "y6=") + 2;
        let fx = 24 + 18 + lw + 2;
        for k in 0..FUNCS {
            let y = 22 + k as i32 * step;
            let id = k as u16;
            let _ = ctl::add(C_ON + id, Ctl::Check, Rect::new(1, y - 1, 22, fh + 2), "", 0);
            let _ = ctl::set_value(C_ON + id, self.doc.on[k] as i32);
            let _ = ctl::add(L_FN + id, Ctl::Label, Rect::new(24 + 18, y, lw, fh), &format!("y{}=", k + 1), 0);
            let _ = ctl::set_font(L_FN + id, Font::Bold);
            let _ = ctl::field(F_FN + id, Rect::new(fx, y, s.width - fx - 3, fh), 120, &self.doc.text[k], 0);
            let _ = ctl::set_words(F_FN + id, false);
        }
        let hy = 22 + FUNCS as i32 * step + 4;
        let _ = ctl::add(
            L_HELP,
            Ctl::Label,
            Rect::new(4, hy, s.width - 8, bottom() - hy - 2),
            "Functions of x, as written: 2x^2-3, sin x, √(x+1), (x+1)(x-2), y1(x-2). Insert has the rest.",
            0,
        );
        let _ = ctl::set_style(L_HELP, style::LABEL_WRAP);
        let _ = ctl::set_font(L_HELP, Font::Small);
        let mut x = button(B_GRAPH, 1, "Graph") + 5;
        x += button(B_TABLE, x, "Table") + 5;
        button(B_INSERT, x, "Insert...");
        let _ = ctl::set_style(B_GRAPH, style::BUTTON_DEFAULT);
        pda::form_draw();
        self.draw_samples();
        let _ = ctl::focus(F_FN + self.last_field.saturating_sub(F_FN).min(FUNCS as u16 - 1));
    }

    /// Each function's line, beside its check box.
    fn draw_samples(&self) {
        let fh = Font::Std.height() + 2;
        let step = fh + 8;
        for k in 0..FUNCS {
            let y = 22 + k as i32 * step + fh / 2;
            pda::fill_rect(24, y - 2, 16, 4, Color::BG);
            let mut count = 0;
            stroke(&[(0.0, 0.0), (14.0, 0.0)], 25, y, k, 16.0, 3.0, &mut count);
        }
    }

    /// The fields read into the document; false (with a message) when one is wrong.
    fn take_functions(&mut self) -> bool {
        if self.screen != Screen::Functions {
            return true;
        }
        for k in 0..FUNCS {
            self.doc.text[k] = ctl::field_text(F_FN + k as u16).replace(['\n', '\r'], " ").trim().to_string();
            self.doc.on[k] = ctl::value(C_ON + k as u16).unwrap_or(0) != 0;
        }
        self.save();
        self.found = Found::default();
        if let Some((k, why)) = self.read_functions() {
            dialog::status(Some(&why), 4000);
            let _ = ctl::focus(F_FN + k as u16);
            return false;
        }
        true
    }

    fn insert(&mut self) {
        let items: Vec<&str> = plotmath::PICK.to_vec();
        let Some(k) = dialog::choose("Insert", &items, None) else { return };
        let id = if (F_FN..F_FN + FUNCS as u16).contains(&self.last_field) { self.last_field } else { F_FN };
        let mut t = ctl::field_text(id);
        t.push_str(items[k]);
        let _ = ctl::set_text(id, &t);
        ctl::draw(id);
        let _ = ctl::focus(id);
    }

    // ---- The graph ----

    fn show_plot(&mut self) {
        if !self.take_functions() {
            return;
        }
        self.screen = Screen::Plot;
        ctl::clear();
        pda::title("Graph");
        let mut x = button(B_FNS, 1, "y=") + 3;
        x += button(B_TAB2, x, "Table") + 3;
        x += button(B_FIND, x, "Find") + 3;
        x += button(B_OUT, x, "-") + 3;
        x += button(B_IN, x, "+") + 3;
        x += button(B_FIT, x, "Fit") + 3;
        let tw = pda::text_width(Font::Std, "Trace") + 12;
        let _ = ctl::add(B_TRACE, Ctl::Push, Rect::new(x, bottom() + 2, tw, Font::Std.height() + 4), "Trace", 0);
        let _ = ctl::set_value(B_TRACE, self.trace_mode as i32);
        if let Some((k, _)) = self.trace {
            if !self.shown().contains(&k) {
                self.trace = None;
            }
        }
        pda::form_draw();
        self.draw_plot();
    }

    fn draw_plot(&self) {
        let r = plot_rect();
        let (w, h) = (r.w, r.h);
        let v = self.doc.view;
        pda::fill_rect(r.x, r.y, w, h, Color::BG);
        let to_y = |py: f64| r.y + py as i32;
        // the grid: dots at each step
        let sx = plotmath::nice_step(v.xmax - v.xmin, w as f64 / 24.0);
        let sy = plotmath::nice_step(v.ymax - v.ymin, h as f64 / 24.0);
        if self.doc.grid {
            let mut gx = libm_ceil(v.xmin / sx) * sx;
            while gx <= v.xmax {
                let px = v.px(gx, w) as i32;
                let mut py = 0;
                while py < h {
                    pda::pixel(px, r.y + py, Color::FRAME);
                    py += 3;
                }
                gx += sx;
            }
            let mut gy = libm_ceil(v.ymin / sy) * sy;
            while gy <= v.ymax {
                let py = to_y(v.py(gy, h));
                let mut px = 0;
                while px < w {
                    pda::pixel(px, py, Color::FRAME);
                    px += 3;
                }
                gy += sy;
            }
        }
        // the axes, their ticks and a few numbers
        let ax = v.px(0.0, w);
        let ay = v.py(0.0, h);
        let axis_x = (0.0..w as f64).contains(&ax);
        let axis_y = (0.0..h as f64).contains(&ay);
        if axis_x {
            pda::fill_rect(ax as i32, r.y, 1, h, Color::TEXT);
        }
        if axis_y {
            pda::fill_rect(0, to_y(ay), w, 1, Color::TEXT);
        }
        let lx = plotmath::nice_step(v.xmax - v.xmin, 4.0);
        let ly = plotmath::nice_step(v.ymax - v.ymin, 4.0);
        let sh = Font::Small.height();
        // numbers along x: under the axis, or along the bottom when it is out of sight
        let base = if axis_y { (to_y(ay) + 2).min(r.y + h - sh - 1) } else { r.y + h - sh - 1 };
        let mut tx = libm_ceil(v.xmin / sx) * sx;
        while tx <= v.xmax {
            let px = v.px(tx, w) as i32;
            if axis_y {
                pda::fill_rect(px, to_y(ay) - 2, 1, 5, Color::TEXT);
            }
            tx += sx;
        }
        let mut tx = libm_ceil(v.xmin / lx) * lx;
        while tx <= v.xmax {
            if libm_abs(tx) > lx / 2.0 {
                let t = fmt(tx);
                let tw = pda::text_width(Font::Small, &t);
                let px = (v.px(tx, w) as i32 - tw / 2).clamp(1, w - tw - 1);
                pda::text(Font::Small, px, base, &t, Color::TEXT);
            }
            tx += lx;
        }
        let mut ty = libm_ceil(v.ymin / sy) * sy;
        while ty <= v.ymax {
            if axis_x {
                pda::fill_rect(ax as i32 - 2, to_y(v.py(ty, h)), 5, 1, Color::TEXT);
            }
            ty += sy;
        }
        let mut ty = libm_ceil(v.ymin / ly) * ly;
        while ty <= v.ymax {
            if libm_abs(ty) > ly / 2.0 {
                let t = fmt(ty);
                let tw = pda::text_width(Font::Small, &t);
                let px = if axis_x { (ax as i32 + 4).min(w - tw - 1) } else { 2 };
                let py = (to_y(v.py(ty, h)) - sh / 2).clamp(r.y + 1, r.y + h - sh - 1);
                pda::text(Font::Small, px, py, &t, Color::TEXT);
            }
            ty += ly;
        }
        // the area shaded: every other column, from the curve to the axis
        if let Some((k, a, b)) = self.found.shade {
            let (pa, pb) = (v.px(a.min(b), w).max(0.0) as i32, v.px(a.max(b), w).min(w as f64 - 1.0) as i32);
            let mut px = pa;
            while px <= pb {
                let y = self.value(k, v.x_at(px as f64, w));
                if y.is_finite() {
                    let (y0, y1) = (v.py(y, h), v.py(0.0, h));
                    let (top, bot) = (y0.min(y1).max(0.0) as i32, y0.max(y1).min(h as f64 - 1.0) as i32);
                    let mut py = top;
                    while py <= bot {
                        if (px + py) % 2 == 0 {
                            pda::pixel(px, r.y + py, ink(k));
                        }
                        py += 1;
                    }
                }
                px += 1;
            }
        }
        // the curves
        for k in self.shown() {
            let f = |x: f64| self.value(k, x);
            let mut count = 0;
            for piece in plotmath::polylines(&f, &v, w, h) {
                stroke(&piece, 0, r.y, k, w as f64, h as f64, &mut count);
            }
        }
        // a tangent, dotted
        if let Some((k, x0, m)) = self.found.tangent {
            let y0 = self.value(k, x0);
            let (xa, xb) = (v.xmin, v.xmax);
            let pts = [(v.px(xa, w), v.py(y0 + m * (xa - x0), h)), (v.px(xb, w), v.py(y0 + m * (xb - x0), h))];
            let mut count = 0;
            stroke(&pts, 0, r.y, 2, w as f64, h as f64, &mut count);
        }
        // points found: a ring each
        for &(x, y) in &self.found.marks {
            let (px, py) = (v.px(x, w), v.py(y, h));
            if px >= 0.0 && py >= 0.0 && px < w as f64 && py < h as f64 {
                pda::round_rect(px as i32 - 3, r.y + py as i32 - 3, 7, 7, 3, Color::TEXT);
            }
        }
        self.draw_trace();
        // with keys the arrows move the window or the trace; Back goes to the buttons
        spots::show(&[Spot::new(r.x, r.y, r.w, r.h).edges(Edges::ALL)]);
    }

    /// The traced point and its numbers along the top.
    fn draw_trace(&self) {
        let Some((k, x)) = self.trace else { return };
        let r = plot_rect();
        let v = self.doc.view;
        let y = self.value(k, x);
        let (px, py) = (v.px(x, r.w), v.py(y, r.h));
        if y.is_finite() && py >= 0.0 && py < r.h as f64 {
            let (cx, cy) = (px as i32, r.y + py as i32);
            pda::fill_rect(cx - 5, cy, 4, 1, Color::TEXT);
            pda::fill_rect(cx + 2, cy, 4, 1, Color::TEXT);
            pda::fill_rect(cx, cy - 5, 1, 4, Color::TEXT);
            pda::fill_rect(cx, cy + 2, 1, 4, Color::TEXT);
            pda::rect(cx - 1, cy - 1, 3, 3, Color::TEXT);
        }
        let t = format!("y{}   x = {}   y = {}", k + 1, fmt(x), fmt(y));
        let sh = Font::Small.height();
        let tw = pda::text_width(Font::Small, &t) + 6;
        let d = if spots::at().is_some() { 5 } else { 1 }; // inside the keys' frame
        pda::fill_rect(d, r.y + d, tw, sh + 2, Color::BG);
        pda::rect(d, r.y + d, tw, sh + 2, Color::FRAME);
        pda::text(Font::Small, d + 3, r.y + d + 1, &t, Color::TEXT);
    }

    fn set_view(&mut self, v: View) {
        if v.valid() && v.xmax - v.xmin > 1e-9 && v.ymax - v.ymin > 1e-9 && v.xmax - v.xmin < 1e12 {
            self.doc.view = v;
            self.save();
        }
        self.draw_plot();
    }

    fn zoom(&mut self, f: f64) {
        let v = self.doc.view;
        let (cx, cy) = match self.trace {
            Some((k, x)) if self.value(k, x).is_finite() => (x, self.value(k, x)),
            _ => ((v.xmin + v.xmax) / 2.0, (v.ymin + v.ymax) / 2.0),
        };
        self.set_view(v.zoom(f, cx, cy));
    }

    fn fit(&mut self) {
        let shown = self.shown();
        if shown.is_empty() {
            return dialog::status(Some("No function is shown."), 2500);
        }
        let v = self.doc.view;
        let me: &Graph = self;
        let fs: Vec<_> = shown.iter().map(|&k| move |x: f64| me.value(k, x)).collect();
        let refs: Vec<&dyn Fn(f64) -> f64> = fs.iter().map(|f| f as &dyn Fn(f64) -> f64).collect();
        let found = plotmath::fit_y(&refs, v.xmin, v.xmax);
        match found {
            Some((lo, hi)) => self.set_view(View { ymin: lo, ymax: hi, ..v }),
            None => dialog::status(Some("No values in this window."), 2500),
        }
    }

    /// Traces the function nearest to pixel (px, py) of the graph, at its x.
    fn trace_at(&mut self, px: i32, py: Option<i32>) {
        let r = plot_rect();
        let v = self.doc.view;
        let x = v.x_at((px - r.x).clamp(0, r.w - 1) as f64, r.w);
        let shown = self.shown();
        if shown.is_empty() {
            return;
        }
        let k = match (py, self.trace) {
            (Some(py), _) => {
                let want = (py - r.y) as f64;
                *shown
                    .iter()
                    .min_by(|&&a, &&b| {
                        let da = libm_abs(v.py(self.value(a, x), r.h) - want);
                        let db = libm_abs(v.py(self.value(b, x), r.h) - want);
                        let da = if da.is_finite() { da } else { f64::MAX };
                        let db = if db.is_finite() { db } else { f64::MAX };
                        da.partial_cmp(&db).unwrap_or(core::cmp::Ordering::Equal)
                    })
                    .unwrap()
            }
            (None, Some((k, _))) if shown.contains(&k) => k,
            _ => shown[0],
        };
        self.trace = Some((k, x));
        self.draw_plot();
    }

    fn key(&mut self, key: Key) {
        let r = plot_rect();
        let v = self.doc.view;
        let dx = (v.xmax - v.xmin) / (r.w - 1) as f64;
        match (key, self.trace) {
            (Key::Left | Key::Right, Some((k, x))) => {
                let step = if key == Key::Left { -dx } else { dx };
                let nx = x + step * 2.0;
                self.trace = Some((k, nx));
                if nx < v.xmin || nx > v.xmax {
                    // the window follows the cursor
                    let shift = if nx < v.xmin { -(v.xmax - v.xmin) / 4.0 } else { (v.xmax - v.xmin) / 4.0 };
                    return self.set_view(View { xmin: v.xmin + shift, xmax: v.xmax + shift, ..v });
                }
                self.draw_plot();
            }
            (Key::Up | Key::Down, Some((k, x))) => {
                let shown = self.shown();
                if let Some(i) = shown.iter().position(|&s| s == k) {
                    let n = shown.len();
                    let j = if key == Key::Up { (i + n - 1) % n } else { (i + 1) % n };
                    self.trace = Some((shown[j], x));
                    self.draw_plot();
                }
            }
            (Key::Left | Key::Right, None) => {
                let d = if key == Key::Left { -40.0 } else { 40.0 };
                self.set_view(v.pan(-d, 0.0, r.w, r.h));
            }
            (Key::Up | Key::Down, None) => {
                let d = if key == Key::Up { 40.0 } else { -40.0 };
                self.set_view(v.pan(0.0, d, r.w, r.h));
            }
            _ => {}
        }
    }

    fn pen_down(&mut self, x: i32, y: i32) {
        let r = plot_rect();
        if self.screen == Screen::Plot && y >= r.y && y < r.y + r.h {
            self.pen = Some((x, y, self.doc.view, false));
        }
    }

    fn pen_move(&mut self, x: i32, y: i32) {
        let Some((x0, y0, v0, moved)) = self.pen else { return };
        if !moved && (x - x0).abs() < 4 && (y - y0).abs() < 4 {
            return;
        }
        self.pen = Some((x0, y0, v0, true));
        let r = plot_rect();
        if self.trace_mode {
            self.trace_at(x, if self.trace.is_none() { Some(y) } else { None });
        } else {
            self.doc.view = v0.pan((x - x0) as f64, (y - y0) as f64, r.w, r.h);
            self.draw_plot();
        }
    }

    fn pen_up(&mut self, x: i32, y: i32) {
        let Some((_, _, _, moved)) = self.pen.take() else { return };
        if moved {
            if !self.trace_mode {
                self.save();
            }
        } else if spots::at().is_some() && self.trace.is_some() {
            self.trace = None; // OK again: the arrows move the window
            self.draw_plot();
        } else {
            self.trace_at(x, Some(y)); // a tap reads the nearest curve there
        }
    }

    // ---- Finding ----

    /// A function to work on: the traced one, else chosen when several are shown.
    fn pick(&self, title: &str, except: Option<usize>) -> Option<usize> {
        let shown: Vec<usize> = self.shown().into_iter().filter(|&k| Some(k) != except).collect();
        match shown.len() {
            0 => {
                dialog::status(Some(if except.is_some() { "Another function is needed." } else { "No function is shown." }), 2500);
                None
            }
            1 => Some(shown[0]),
            _ => {
                let items: Vec<String> = shown.iter().map(|&k| format!("y{} = {}", k + 1, self.doc.text[k])).collect();
                let sel = self.trace.and_then(|(t, _)| shown.iter().position(|&k| k == t)).filter(|_| except.is_none());
                dialog::choose(title, &items, sel.or(Some(0))).map(|i| shown[i])
            }
        }
    }

    fn ask_x(&self, title: &str, label: &str, start: f64) -> Option<f64> {
        let t = dialog::prompt(title, label, &fmt(start), Input::Text, 40)?;
        let v = number(&t, self.doc.angle);
        if v.is_none() {
            dialog::status(Some("Not a number (2, -1.5, pi/2 and 3e4 are)."), 3000);
        }
        v
    }

    fn report(&mut self, title: &str, lines: &[String], none: &str) {
        self.draw_plot();
        let body = if lines.is_empty() {
            none.to_string()
        } else if lines.len() > 8 {
            format!("{}\nand {} more.", lines[..8].join("\n"), lines.len() - 8)
        } else {
            lines.join("\n")
        };
        pda::alert(AlertKind::Info, title, &body, "OK");
    }

    fn find(&mut self) {
        let what = ["Zeros", "Lowest points", "Highest points", "Where two meet", "Value at x...", "Slope at x...", "Area..."];
        let Some(choice) = dialog::choose("Find", &what, Some(0)) else { return };
        let v = self.doc.view;
        let (a, b) = (v.xmin, v.xmax);
        let Some(k) = self.pick("Which function?", None) else { return };
        self.found = Found::default();
        let f = |x: f64| self.value(k, x);
        let name = format!("y{}", k + 1);
        let here = format!("between x = {} and {}", fmt(a), fmt(b));
        match choice {
            0 => {
                let z = plotmath::zeros(&f, a, b);
                self.found.marks = z.iter().map(|&x| (x, 0.0)).collect();
                let lines: Vec<String> = z.iter().map(|&x| format!("x = {}", fmt(x))).collect();
                if let Some(&x) = z.first() {
                    self.trace = Some((k, x));
                }
                self.report(&format!("Zeros of {}", name), &lines, &format!("{} is not zero {}.", name, here));
            }
            1 | 2 => {
                let e = plotmath::extremes(&f, a, b, choice == 2);
                self.found.marks = e.clone();
                if let Some(&(x, _)) = e.first() {
                    self.trace = Some((k, x));
                }
                let lines: Vec<String> = e.iter().map(|&(x, y)| format!("x = {}, y = {}", fmt(x), fmt(y))).collect();
                let word = if choice == 2 { "Highest" } else { "Lowest" };
                self.report(&format!("{} points of {}", word, name), &lines, &format!("No {} point of {} {}.", word.to_ascii_lowercase(), name, here));
            }
            3 => {
                let Some(j) = self.pick("Where it meets...", Some(k)) else { return };
                let g = |x: f64| self.value(j, x);
                let m = plotmath::meets(&f, &g, a, b);
                self.found.marks = m.clone();
                if let Some(&(x, _)) = m.first() {
                    self.trace = Some((k, x));
                }
                let lines: Vec<String> = m.iter().map(|&(x, y)| format!("x = {}, y = {}", fmt(x), fmt(y))).collect();
                self.report(&format!("{} and y{} meet", name, j + 1), &lines, &format!("{} and y{} do not meet {}.", name, j + 1, here));
            }
            4 | 5 => {
                let start = self.trace.map_or(0.0, |(_, x)| x);
                let Some(x) = self.ask_x(if choice == 4 { "Value" } else { "Slope" }, "x =", start) else { return };
                let y = f(x);
                if choice == 4 {
                    self.found.marks = if y.is_finite() { alloc::vec![(x, y)] } else { Vec::new() };
                    self.trace = Some((k, x));
                    let line = if y.is_finite() { format!("At x = {}: y = {}", fmt(x), fmt(y)) } else { format!("{} has no value at x = {}.", name, fmt(x)) };
                    self.report(&format!("Value of {}", name), &[line], "");
                } else {
                    let m = plotmath::slope(&f, x);
                    if m.is_finite() && y.is_finite() {
                        self.found.marks = alloc::vec![(x, y)];
                        self.found.tangent = Some((k, x, m));
                        self.trace = Some((k, x));
                    }
                    let line = if m.is_finite() {
                        format!("At x = {}: the slope is {}", fmt(x), fmt(m))
                    } else {
                        format!("{} has no slope at x = {}.", name, fmt(x))
                    };
                    self.report(&format!("Slope of {}", name), &[line], "");
                }
            }
            _ => {
                let s = plotmath::nice_step(b - a, 4.0);
                let Some(lo) = self.ask_x("Area", "From x =", libm_ceil(a / s) * s) else { return };
                let Some(hi) = self.ask_x("Area", "To x =", libm_floor(b / s) * s) else { return };
                let area = plotmath::integral(&f, lo, hi);
                if area.is_finite() {
                    self.found.shade = Some((k, lo, hi));
                }
                let line = if area.is_finite() {
                    format!("From x = {} to {}: {}\n(below the x axis counts against it)", fmt(lo), fmt(hi), fmt(area))
                } else {
                    format!("{} has no area there: it has no value somewhere between.", name)
                };
                self.report(&format!("Area under {}", name), &[line], "");
            }
        }
    }

    // ---- The table ----

    fn show_table(&mut self) {
        if !self.take_functions() {
            return;
        }
        self.screen = Screen::Table;
        ctl::clear();
        let s = pda::screen();
        pda::title("Table");
        let fh = Font::Std.height() + 2;
        let fw = pda::text_width(Font::Bold, "From:") + 2;
        let _ = ctl::add(L_FROM, Ctl::Label, Rect::new(2, 20, fw, fh), "From:", 0);
        let _ = ctl::set_font(L_FROM, Font::Bold);
        let _ = ctl::field(F_FROM, Rect::new(fw + 4, 20, 54, fh), 20, &fmt(self.doc.table.0), 0);
        let sw = pda::text_width(Font::Bold, "Step:") + 2;
        let sx = fw + 66;
        let _ = ctl::add(L_STEP, Ctl::Label, Rect::new(sx, 20, sw, fh), "Step:", 0);
        let _ = ctl::set_font(L_STEP, Font::Bold);
        let _ = ctl::field(F_STEP, Rect::new(sx + sw + 2, 20, 44, fh), 20, &fmt(self.doc.table.1), 0);
        for f in [F_FROM, F_STEP] {
            let _ = ctl::set_words(f, false);
        }
        let bw = pda::text_width(Font::Std, "Show") + 12;
        let _ = ctl::add(B_SHOW, Ctl::Button, Rect::new(s.width - bw - 2, 19, bw, fh + 2), "Show", 0);
        let _ = ctl::set_style(B_SHOW, style::BUTTON_DEFAULT);
        let cols: Vec<usize> = self.shown().into_iter().take(TABLE_COLS).collect();
        let mut heads = alloc::vec!["x".to_string()];
        heads.extend(cols.iter().map(|k| format!("y{}", k + 1)));
        // one column may take "what is left" (0): the others share the width equally
        let each = ((s.width - 8) / heads.len() as i32).min(255) as u8;
        let mut widths = alloc::vec![each; heads.len()];
        widths[heads.len() - 1] = 0;
        let top = 20 + fh + 6;
        let cells = self.cells.clone();
        let rh = Font::Std.height() + 2;
        let _ = ctl::table(TABLE, Rect::new(0, top, s.width - 8, bottom() - top - 2), TABLE_ROWS, &widths, rh, move |c| {
            let cells = cells.borrow();
            let Some(t) = cells.get(c.row as usize).and_then(|r| r.get(c.col as usize)) else { return };
            let ink = if c.selected { Color::SELECT_TEXT } else { Color::TEXT };
            let font = if c.col == 0 { Font::Bold } else { Font::Std };
            let tw = pda::text_width(font, t);
            pda::text(font, c.rect.x + c.rect.w - tw - 4, c.rect.y + 1, t, ink);
        });
        let _ = ctl::set_heads(TABLE, &heads);
        let _ = ctl::add(SCROLL, Ctl::Scroll, Rect::new(s.width - 7, top, 7, bottom() - top - 2), "", 0);
        let _ = ctl::link_scroll(TABLE, SCROLL);
        let x = button(B_FNS, 1, "y=") + 5;
        button(B_GRAPH, x, "Graph");
        self.fill_table();
        pda::form_draw();
        if self.shown().len() > TABLE_COLS {
            dialog::status(Some("The table shows the first three functions."), 2500);
        } else if self.shown().is_empty() {
            dialog::status(Some("No function is shown: write one under y=."), 2500);
        }
    }

    fn fill_table(&mut self) {
        let cols: Vec<usize> = self.shown().into_iter().take(TABLE_COLS).collect();
        let (from, step) = self.doc.table;
        let rows: Vec<Vec<String>> = (0..TABLE_ROWS)
            .map(|i| {
                let x = from + step * i as f64;
                let x = if libm_abs(x) < libm_abs(step) * 1e-9 { 0.0 } else { x };
                let mut row = alloc::vec![fmt(x)];
                row.extend(cols.iter().map(|&k| plotmath::fmt_digits(self.value(k, x), 4)));
                row
            })
            .collect();
        *self.cells.borrow_mut() = rows;
    }

    fn table_again(&mut self) {
        let angle = self.doc.angle;
        let from = number(&ctl::field_text(F_FROM), angle);
        let step = number(&ctl::field_text(F_STEP), angle).filter(|s| *s != 0.0);
        match (from, step) {
            (Some(f), Some(s)) => {
                self.doc.table = (f, s);
                self.save();
                self.fill_table();
                let _ = ctl::set_value(TABLE, -1);
                pda::form_draw();
            }
            _ => dialog::status(Some("From and Step: numbers (Step not 0)."), 3000),
        }
    }

    // ---- The window ----

    fn show_window(&mut self) {
        if !self.take_functions() {
            return;
        }
        let back = self.screen;
        self.screen = Screen::Window;
        self.window_back = back;
        ctl::clear();
        let s = pda::screen();
        pda::title("Window");
        let fh = Font::Std.height() + 2;
        let step = fh + 8;
        let lw = pda::text_width(Font::Bold, "Smallest y:") + 4;
        let v = self.doc.view;
        let rows = [(F_XMIN, "Smallest x:", v.xmin), (F_XMAX, "Largest x:", v.xmax), (F_YMIN, "Smallest y:", v.ymin), (F_YMAX, "Largest y:", v.ymax)];
        let mut y = 24;
        for (id, label, val) in rows {
            let _ = ctl::add(id + LABELS, Ctl::Label, Rect::new(2, y, lw, fh), label, flags::RIGHT);
            let _ = ctl::set_font(id + LABELS, Font::Bold);
            let _ = ctl::field(id, Rect::new(lw + 6, y, 80, fh), 24, &plotmath::fmt_digits(val, 4), 0);
            let _ = ctl::set_words(id, false);
            y += step;
        }
        let _ = ctl::add(P_ANGLE + LABELS, Ctl::Label, Rect::new(2, y, lw, fh), "Angles:", flags::RIGHT);
        let _ = ctl::set_font(P_ANGLE + LABELS, Font::Bold);
        let _ = ctl::add(P_ANGLE, Ctl::Popup, Rect::new(lw + 6, y, 100, fh), "", 0);
        let items = ["Radians", "Degrees"];
        let a = (self.doc.angle == Angle::Degrees) as usize;
        let _ = ctl::set_items(P_ANGLE, &items);
        let _ = ctl::set_value(P_ANGLE, a as i32);
        let _ = ctl::set_text(P_ANGLE, items[a]);
        y += step;
        let _ = ctl::add(C_GRID, Ctl::Check, Rect::new(lw + 6, y, s.width - lw - 10, fh), "Grid", 0);
        let _ = ctl::set_value(C_GRID, self.doc.grid as i32);
        let mut x = button(B_OK, 1, "OK") + 5;
        x += button(B_CANCEL, x, "Cancel") + 5;
        button(B_STANDARD, x, "Standard");
        let _ = ctl::set_style(B_OK, style::BUTTON_DEFAULT);
        pda::form_draw();
        let _ = ctl::focus(F_XMIN);
    }

    fn finish_window(&mut self) {
        let angle = if ctl::value(P_ANGLE).unwrap_or(0) == 1 { Angle::Degrees } else { Angle::Radians };
        let n = |id: u16| number(&ctl::field_text(id), angle);
        let (Some(xmin), Some(xmax), Some(ymin), Some(ymax)) = (n(F_XMIN), n(F_XMAX), n(F_YMIN), n(F_YMAX)) else {
            return dialog::status(Some("Each one a number: -10, 2pi, 1e3..."), 3000);
        };
        let v = View { xmin, xmax, ymin, ymax };
        if !v.valid() {
            return dialog::status(Some("The largest must be larger than the smallest."), 3000);
        }
        self.doc.view = v;
        self.doc.angle = angle;
        self.doc.grid = ctl::value(C_GRID).unwrap_or(0) != 0;
        self.found = Found::default();
        self.save();
        self.window_done();
    }

    fn window_done(&mut self) {
        match self.window_back {
            Screen::Table => self.show_table(),
            Screen::Functions => self.show_functions(),
            _ => self.show_plot(),
        }
    }

    fn standard(&mut self) {
        let r = plot_rect();
        self.doc.view = View::standard(r.w, r.h);
        self.found = Found::default();
        self.save();
    }

    // ---- Events ----

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::Functions, B_GRAPH) => self.show_plot(),
            (Screen::Functions, B_TABLE) => self.show_table(),
            (Screen::Functions, B_INSERT) => self.insert(),
            (Screen::Functions, i) if (C_ON..C_ON + FUNCS as u16).contains(&i) => {}
            (Screen::Plot, B_FNS) | (Screen::Table, B_FNS) => self.show_functions(),
            (Screen::Plot, B_TAB2) => self.show_table(),
            (Screen::Table, B_GRAPH) => self.show_plot(),
            (Screen::Table, B_SHOW) => self.table_again(),
            (Screen::Plot, B_FIND) => self.find(),
            (Screen::Plot, B_IN) => self.zoom(2.0),
            (Screen::Plot, B_OUT) => self.zoom(0.5),
            (Screen::Plot, B_FIT) => self.fit(),
            (Screen::Plot, B_TRACE) => {
                self.trace_mode = value != 0;
                if self.trace_mode && self.trace.is_none() {
                    let r = plot_rect();
                    self.trace_at(r.w / 2, None);
                } else if !self.trace_mode {
                    self.trace = None;
                    self.draw_plot();
                }
            }
            (Screen::Window, B_OK) => self.finish_window(),
            (Screen::Window, B_CANCEL) => self.window_done(),
            (Screen::Window, B_STANDARD) => {
                self.standard();
                self.window_done();
            }
            (Screen::Window, P_ANGLE) => {
                let t = if value == 1 { "Degrees" } else { "Radians" };
                let _ = ctl::set_text(P_ANGLE, t);
                ctl::draw(P_ANGLE);
            }
            _ => {}
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            MN_FNS => {
                if self.screen != Screen::Functions {
                    self.show_functions();
                }
            }
            MN_GRAPH => self.show_plot(),
            MN_TABLE => self.show_table(),
            MN_WINDOW => {
                if self.screen != Screen::Window {
                    self.show_window();
                }
            }
            MN_STANDARD => {
                if self.take_functions() {
                    self.standard();
                    self.show_plot();
                }
            }
            MN_FIT => {
                if self.screen != Screen::Plot {
                    self.show_plot();
                }
                if self.screen == Screen::Plot {
                    self.fit();
                }
            }
            MN_CLEAR => {
                if pda::alert(AlertKind::Confirm, "Clear", "Clear all six functions?", "Clear|Cancel") == Some(0) {
                    self.doc.text = Default::default();
                    self.doc.on = [true; FUNCS];
                    self.exprs = alloc::vec![None; FUNCS];
                    self.found = Found::default();
                    self.trace = None;
                    self.save();
                    self.show_functions();
                }
            }
            MN_HELP => {
                pda::alert(
                    AlertKind::Info,
                    "Writing Functions",
                    "+ - * / and ^ (powers); 2x and (x+1)(x-1) multiply. sin cos tan, asin..., sinh..., √ or sqrt, cbrt, root(x,n), abs, ln, log, log(x,b), exp, floor, ceil, round, sign, min(a,b), max(a,b), mod(a,b), n!, π or pi, e. y1(x-2) uses y1.",
                    "OK",
                );
            }
            MN_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Graph",
                    "Graph 1.0\nSix functions of x, drawn together. Drag or use the arrows to move, - and + to zoom, Fit for the height; choose a curve or Trace to read it. Find: zeros, high and low points, meetings, slopes, areas.",
                    "OK",
                );
            }
            _ => {}
        }
    }
}

fn libm_abs(v: f64) -> f64 {
    if v < 0.0 {
        -v
    } else {
        v
    }
}

fn libm_floor(v: f64) -> f64 {
    let t = v as i64 as f64;
    if t > v {
        t - 1.0
    } else {
        t
    }
}

fn libm_ceil(v: f64) -> f64 {
    let t = v as i64 as f64;
    if t < v {
        t + 1.0
    } else {
        t
    }
}

impl App for Graph {
    fn start() -> Self {
        let r = plot_rect();
        let doc = match pda::fs::read_to_string("graph.txt") {
            Ok(t) => parse_doc(&t, r.w, r.h),
            Err(_) => {
                let mut d = Doc::new(r.w, r.h);
                d.text[0] = "sin(x)".to_string(); // something to see the first time
                d
            }
        };
        let mut g = Graph {
            screen: Screen::Functions,
            doc,
            exprs: alloc::vec![None; FUNCS],
            trace: None,
            trace_mode: false,
            pen: None,
            found: Found::default(),
            cells: Rc::new(RefCell::new(Vec::new())),
            last_field: F_FN,
            window_back: Screen::Functions,
        };
        let _ = g.read_functions();
        for (menu, id, label, key) in [
            ("Graph", MN_FNS, "Functions", Some('Y')),
            ("Graph", MN_GRAPH, "Graph", Some('G')),
            ("Graph", MN_TABLE, "Table", Some('T')),
            ("Graph", MN_CLEAR, "Clear Functions...", None),
            ("Window", MN_WINDOW, "Window...", Some('W')),
            ("Window", MN_STANDARD, "Standard Window", None),
            ("Window", MN_FIT, "Fit to Functions", Some('F')),
            ("Options", MN_HELP, "Writing Functions", None),
            ("Options", MN_ABOUT, "About Graph", None),
        ] {
            let _ = pda::menu::add(menu, id, label, key);
        }
        g.show_functions();
        g
    }

    fn event(&mut self, e: &Event) {
        if self.screen == Screen::Functions {
            if let Some(f) = ctl::focused().filter(|f| (F_FN..F_FN + FUNCS as u16).contains(f)) {
                self.last_field = f;
            }
        }
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Menu(id) => self.menu(id),
            Event::PenDown { x, y } => self.pen_down(x, y),
            Event::PenMove { x, y } => self.pen_move(x, y),
            Event::PenUp { x, y } => self.pen_up(x, y),
            Event::KeyDown(k) if self.screen == Screen::Plot => self.key(k),
            Event::Redraw => {
                pda::form_draw();
                match self.screen {
                    Screen::Plot => self.draw_plot(),
                    Screen::Functions => self.draw_samples(),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn stop(&mut self) {
        if self.screen == Screen::Functions {
            for k in 0..FUNCS {
                self.doc.text[k] = ctl::field_text(F_FN + k as u16).trim().to_string();
                self.doc.on[k] = ctl::value(C_ON + k as u16).unwrap_or(0) != 0;
            }
        }
        self.save();
    }
}

pda::app!(Graph);
