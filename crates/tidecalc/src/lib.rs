//! Tides predicted from a station's harmonic constants, for the Almanac's Tides app: no
//! device calls, so it is tested on the PC (`cargo test` here).
//!
//! The height of the tide is a sum of cosines, one per constituent (M2, the moon's twice-daily
//! pull; S2, the sun's; K1, O1 and so on): `h(t) = MSL + Σ f·A·cos(V0 + σ·t + u − κ)`, where A
//! and κ (amplitude and Greenwich phase) are the station's constants, σ the constituent's
//! speed, V0 its equilibrium argument at the start of the year, and f and u the nodal factor
//! and angle for the middle of the year (the 18.6-year cycle of the moon's orbit). This is how
//! the US National Ocean Service predicts tides (Schureman, *Manual of Harmonic Analysis and
//! Prediction of Tides*, 1958): predictions from NOAA's constants agree with NOAA's own to the
//! millimetre (`tests.rs`, from their published predictions for four stations).
//!
//! - `station`: the station file (`*.tide`, our own plain text) and NOAA's JSON turned into one
//! - `index`: the list of NOAA's stations built into the app, searched by name or position
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod index;
pub mod station;

use alloc::vec::Vec;
use libm::{acos, asin, atan, cos, sin, sqrt, tan};
pub use station::Station;

const RAD: f64 = core::f64::consts::PI / 180.0;

/// How a constituent's nodal factor and angle are found (Schureman's formulas).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Node {
    One,
    M2,
    /// The opposite angle of M2 (MSF, 2SM2: S2 − M2 and 2S2 − M2).
    NegM2,
    M2Sq,
    M2Cube,
    M2Fourth,
    K1,
    O1,
    K2,
    M2K1,
    M2SqOverK1,
    OO1,
    J1,
    Mm,
    Mf,
    M3,
    L2,
    M1,
}

/// A constituent: its name, speed (degrees an hour), the multiples of the astronomical
/// arguments T (the mean sun's hour angle + 180°), s, h, p and p1 (the mean longitudes of the
/// moon, the sun, the lunar perigee and the solar perigee) in its argument, a constant in
/// degrees, and its node.
struct Constituent {
    name: &'static str,
    speed: f64,
    args: [i8; 5],
    offset: i16,
    node: Node,
}

macro_rules! c {
    ($n:expr, $sp:expr, [$a:expr, $b:expr, $c:expr, $d:expr, $e:expr], $o:expr, $node:ident) => {
        Constituent { name: $n, speed: $sp, args: [$a, $b, $c, $d, $e], offset: $o, node: Node::$node }
    };
}

/// NOAA's 37 constituents, in the order of their harmonic constants.
const CONSTITUENTS: [Constituent; 37] = [
    c!("M2", 28.9841042, [2, -2, 2, 0, 0], 0, M2),
    c!("S2", 30.0, [2, 0, 0, 0, 0], 0, One),
    c!("N2", 28.4397295, [2, -3, 2, 1, 0], 0, M2),
    c!("K1", 15.0410686, [1, 0, 1, 0, 0], -90, K1),
    c!("M4", 57.9682084, [4, -4, 4, 0, 0], 0, M2Sq),
    c!("O1", 13.9430356, [1, -2, 1, 0, 0], 90, O1),
    c!("M6", 86.9523127, [6, -6, 6, 0, 0], 0, M2Cube),
    c!("MK3", 44.0251729, [3, -2, 3, 0, 0], -90, M2K1),
    c!("S4", 60.0, [4, 0, 0, 0, 0], 0, One),
    c!("MN4", 57.4238337, [4, -5, 4, 1, 0], 0, M2Sq),
    c!("NU2", 28.5125831, [2, -3, 4, -1, 0], 0, M2),
    c!("S6", 90.0, [6, 0, 0, 0, 0], 0, One),
    c!("MU2", 27.9682084, [2, -4, 4, 0, 0], 0, M2),
    c!("2N2", 27.8953548, [2, -4, 2, 2, 0], 0, M2),
    c!("OO1", 16.1391017, [1, 2, 1, 0, 0], -90, OO1),
    c!("LAM2", 29.4556253, [2, -1, 0, 1, 0], 180, M2),
    c!("S1", 15.0, [1, 0, 0, 0, 0], 0, One),
    c!("M1", 14.4966939, [1, -1, 1, 0, 0], -90, M1),
    c!("J1", 15.5854433, [1, 1, 1, -1, 0], -90, J1),
    c!("MM", 0.5443747, [0, 1, 0, -1, 0], 0, Mm),
    c!("SSA", 0.0821373, [0, 0, 2, 0, 0], 0, One),
    c!("SA", 0.0410686, [0, 0, 1, 0, 0], 0, One),
    c!("MSF", 1.0158958, [0, 2, -2, 0, 0], 0, NegM2),
    c!("MF", 1.0980331, [0, 2, 0, 0, 0], 0, Mf),
    c!("RHO", 13.4715145, [1, -3, 3, -1, 0], 90, O1),
    c!("Q1", 13.3986609, [1, -3, 1, 1, 0], 90, O1),
    c!("T2", 29.9589333, [2, 0, -1, 0, 1], 0, One),
    c!("R2", 30.0410667, [2, 0, 1, 0, -1], 180, One),
    c!("2Q1", 12.8542862, [1, -4, 1, 2, 0], 90, O1),
    c!("P1", 14.9589314, [1, 0, -1, 0, 0], 90, One),
    c!("2SM2", 31.0158958, [2, 2, -2, 0, 0], 0, NegM2),
    c!("M3", 43.4761563, [3, -3, 3, 0, 0], 0, M3),
    c!("L2", 29.5284789, [2, -1, 2, -1, 0], 180, L2),
    c!("2MK3", 42.9271398, [3, -4, 3, 0, 0], 90, M2SqOverK1),
    c!("K2", 30.0821373, [2, 0, 2, 0, 0], 0, K2),
    c!("M8", 115.9364166, [8, -8, 8, 0, 0], 0, M2Fourth),
    c!("MS4", 58.9841042, [4, -2, 2, 0, 0], 0, M2),
];

/// The index of a constituent by name ("M2", "RHO1" as "RHO"), case aside.
pub fn constituent(name: &str) -> Option<usize> {
    let n = name.trim().to_ascii_uppercase();
    let n = match n.as_str() {
        "RHO1" => "RHO",
        "LAMBDA2" => "LAM2",
        _ => n.as_str(),
    };
    CONSTITUENTS.iter().position(|c| c.name == n)
}

pub fn constituent_name(i: usize) -> &'static str {
    CONSTITUENTS[i].name
}

pub const COUNT: usize = CONSTITUENTS.len();

/// Days from 1970-01-01 00:00 UTC to J2000.0 (2000-01-01 12:00 UTC).
const J2000_DAYS: f64 = 10957.5;

/// The astronomical arguments (degrees) at `t` (seconds since 1970 UTC): T, s, h, p, N, p1.
fn astro(t: i64) -> [f64; 6] {
    let d = t as f64 / 86400.0 - J2000_DAYS;
    let c = d / 36525.0; // Julian centuries
    let s = 218.3164477 + 481267.88123421 * c;
    let h = 280.46646 + 36000.76983 * c;
    let p = 83.3532465 + 4069.0137287 * c;
    let n = 125.04452 - 1934.136261 * c;
    let p1 = 282.93768 + 1.71946 * c;
    let hours = t.rem_euclid(86400) as f64 / 3600.0;
    [180.0 + 15.0 * hours, s, h, p, n, p1]
}

/// Each constituent's nodal factor f and angle u (radians), for the moon's node N and
/// perigee p (degrees).
fn nodal(n_deg: f64, p_deg: f64) -> [(f64, f64); COUNT] {
    let n = n_deg * RAD;
    let i = acos(0.913694997 - 0.035692561 * cos(n));
    let nu = asin(0.089683723 * sin(n) / sin(i));
    let xi = n - 2.0 * atan(0.64412306 * tan(n / 2.0)) - nu;
    let nu1 = atan(sin(2.0 * i) * sin(nu) / (sin(2.0 * i) * cos(nu) + 0.3347994));
    let nu2 = atan(sin(i) * sin(i) * sin(2.0 * nu) / (sin(i) * sin(i) * cos(2.0 * nu) + 0.0726184));
    let half = i / 2.0;
    let (f_m2, u_m2) = (libm::pow(cos(half), 4.0) / 0.9154, 2.0 * xi - 2.0 * nu);
    let (f_o1, u_o1) = (sin(i) * cos(half) * cos(half) / 0.3800, 2.0 * xi - nu);
    let f_k1 = sqrt(0.8965 * sin(2.0 * i) * sin(2.0 * i) + 0.6001 * sin(2.0 * i) * cos(nu) + 0.1006);
    let f_k2 = sqrt(19.0444 * libm::pow(sin(i), 4.0) + 2.7702 * sin(i) * sin(i) * cos(2.0 * nu) + 0.0981);
    let (u_k1, u_k2) = (-nu1, -nu2);
    // L2 and M1 (Schureman's 1/Ra, R and 1/Qa, Q)
    let pp = p_deg * RAD - xi;
    let t2 = tan(half) * tan(half);
    let ra = sqrt(1.0 - 12.0 * t2 * cos(2.0 * pp) + 36.0 * t2 * t2);
    let r = atan(sin(2.0 * pp) / (1.0 / (6.0 * t2) - cos(2.0 * pp)));
    let k = cos(i) / (cos(half) * cos(half));
    let qa = sqrt(0.25 + 1.5 * k * cos(2.0 * pp) + 2.25 * k * k);
    let q = atan((5.0 * cos(i) - 1.0) / (7.0 * cos(i) + 1.0) * tan(pp));
    let mut out = [(1.0, 0.0); COUNT];
    for (o, c) in out.iter_mut().zip(CONSTITUENTS.iter()) {
        *o = match c.node {
            Node::One => (1.0, 0.0),
            Node::M2 => (f_m2, u_m2),
            Node::NegM2 => (f_m2, -u_m2),
            Node::M2Sq => (f_m2 * f_m2, 2.0 * u_m2),
            Node::M2Cube => (f_m2 * f_m2 * f_m2, 3.0 * u_m2),
            Node::M2Fourth => (f_m2 * f_m2 * f_m2 * f_m2, 4.0 * u_m2),
            Node::K1 => (f_k1, u_k1),
            Node::O1 => (f_o1, u_o1),
            Node::K2 => (f_k2, u_k2),
            Node::M2K1 => (f_m2 * f_k1, u_m2 + u_k1),
            Node::M2SqOverK1 => (f_m2 * f_m2 * f_k1, 2.0 * u_m2 - u_k1),
            Node::OO1 => (sin(i) * sin(half) * sin(half) / 0.01640, -2.0 * xi - nu),
            Node::J1 => (sin(2.0 * i) / 0.7214, -nu),
            Node::Mm => ((2.0 / 3.0 - sin(i) * sin(i)) / 0.5021, 0.0),
            Node::Mf => (sin(i) * sin(i) / 0.1578, -2.0 * xi),
            Node::M3 => (libm::pow(cos(half), 6.0) / 0.8758, 3.0 * xi - 3.0 * nu),
            Node::L2 => (f_m2 * ra, u_m2 - r),
            Node::M1 => (f_o1 * qa, xi - nu + q),
        };
    }
    out
}

/// A year's arguments: V0 + u − κ for each of the station's constituents, and f·A (NOAA
/// works out each year so, and its tables jump a little at New Year: `Tide` blends them).
struct Year {
    year: i32,
    start: i64,
    terms: Vec<(f64, f64, f64)>, // (f·A, speed in radians a second, V0 + u − κ)
}

/// Seconds since 1970 UTC of 1 January of `year`.
fn year_start(year: i32) -> i64 {
    days::day_of(year, 1, 1) as i64 * 86400
}

fn year_of(t: i64) -> i32 {
    days::civil(t.div_euclid(86400) as i32).0
}

/// A station's tides, worked out a year at a time.
pub struct Tide {
    pub station: Station,
    /// The years worked out last (two: a day around New Year needs both).
    years: [Option<Year>; 2],
}

/// A high or low water.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extreme {
    /// Seconds since 1970 UTC.
    pub t: i64,
    /// Metres above the chart datum.
    pub height: f64,
    pub high: bool,
}

/// Around New Year (UTC) the two years' predictions are blended over this many seconds
/// each side: their nodal terms differ, by up to 15 cm at a big station.
const BLEND: i64 = 12 * 3600;

impl Tide {
    pub fn new(station: Station) -> Tide {
        Tide { station, years: [None, None] }
    }

    fn year(&mut self, y: i32) -> &Year {
        let slot = match self.years.iter().position(|c| c.as_ref().is_some_and(|c| c.year == y)) {
            Some(i) => i,
            None => {
                // replace the one further from this year
                let i = match (&self.years[0], &self.years[1]) {
                    (None, _) => 0,
                    (_, None) => 1,
                    (Some(a), Some(b)) => usize::from((a.year - y).abs() < (b.year - y).abs()),
                };
                self.years[i] = Some(self.work_out(y));
                i
            }
        };
        self.years[slot].as_ref().unwrap()
    }

    fn work_out(&self, y: i32) -> Year {
        let start = year_start(y);
        // the equilibrium arguments at the year's start, the nodal terms at its middle
        let a = astro(start);
        let mid = astro(start + (year_start(y + 1) - start) / 2);
        let fu = nodal(mid[4], mid[3]);
        let mut terms = Vec::new();
        for k in &self.station.constants {
            let c = &CONSTITUENTS[k.index];
            let mut v0 = c.offset as f64;
            for (m, arg) in c.args.iter().zip([a[0], a[1], a[2], a[3], a[5]]) {
                v0 += *m as f64 * arg;
            }
            let (f, u) = fu[k.index];
            terms.push((f * k.amplitude, c.speed * RAD / 3600.0, (v0 - k.phase) * RAD + u));
        }
        Year { year: y, start, terms }
    }

    /// The sum of the cosines (`d`: their slope, metres a second) by year `y`'s terms.
    fn sum(&mut self, y: i32, t: i64, d: bool) -> f64 {
        let yr = self.year(y);
        let dt = (t - yr.start) as f64;
        if d {
            -yr.terms.iter().map(|&(a, w, p)| a * w * sin(w * dt + p)).sum::<f64>()
        } else {
            yr.terms.iter().map(|&(a, w, p)| a * cos(w * dt + p)).sum::<f64>()
        }
    }

    fn blended(&mut self, t: i64, d: bool) -> f64 {
        let y = year_of(t);
        let (start, next) = (year_start(y), year_start(y + 1));
        // the New Year nearest t, and the year on its other side
        let (edge, other) = if t - start < next - t { (start, y - 1) } else { (next, y + 1) };
        let off = t - edge;
        let here = self.sum(y, t, d);
        if off.abs() >= BLEND {
            return here;
        }
        // from all of the old year's terms to all of the new year's, evenly
        let w_new = (off + BLEND) as f64 / (2 * BLEND) as f64;
        let there = self.sum(other, t, d);
        let (old, new) = if other < y { (there, here) } else { (here, there) };
        old * (1.0 - w_new) + new * w_new
    }

    /// The height above the chart datum (metres) at `t` (seconds since 1970 UTC).
    pub fn height(&mut self, t: i64) -> f64 {
        self.station.msl + self.blended(t, false)
    }

    /// How fast it rises (metres an hour; falling below 0).
    pub fn rate(&mut self, t: i64) -> f64 {
        self.blended(t, true) * 3600.0
    }

    /// The highs and lows from `from` to `to` (seconds since 1970 UTC), in order.
    pub fn extremes(&mut self, from: i64, to: i64) -> Vec<Extreme> {
        const STEP: i64 = 360;
        let mut out = Vec::new();
        let mut t = from;
        let mut r0 = self.rate(t);
        while t < to {
            let t1 = (t + STEP).min(to);
            let r1 = self.rate(t1);
            if (r0 > 0.0) != (r1 > 0.0) && r0 != 0.0 {
                // halve the step until the turn is found to the second
                let (mut a, mut b, ra) = (t, t1, r0);
                while b - a > 1 {
                    let m = (a + b) / 2;
                    if (self.rate(m) > 0.0) == (ra > 0.0) {
                        a = m;
                    } else {
                        b = m;
                    }
                }
                let te = if (self.rate(a)).abs() < (self.rate(b)).abs() { a } else { b };
                out.push(Extreme { t: te, height: self.height(te), high: r0 > 0.0 });
            }
            t = t1;
            r0 = r1;
        }
        out
    }
}

#[cfg(test)]
mod tests;
