//! Routes on a map file's road graph (version 3, written by tools/mkmap.py; its format is
//! described there): the nearest road to a point, A* by travel time on foot, by bicycle or
//! by car, and the way as points and steps ("Turn left onto Mill Lane").
//!
//! The graph is read a road tile at a time through `Source`, so a big map's roads are not
//! all held at once; `MAX_SETTLED` stops a search that would not fit in the device's memory.
use alloc::collections::{BTreeMap, BinaryHeap};
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Reverse;

use crate::file::{kind, Header};
use crate::geo::{self, TILE_SHIFT};

/// Reads bytes of the map file.
pub trait Source {
    fn read(&mut self, off: u32, len: u32) -> Option<Vec<u8>>;
}

/// The most junctions a search settles before it gives up (about 3 MB on the PC; the
/// device's heap holds this many with room to spare).
pub const MAX_SETTLED: usize = 60_000;
/// Road tiles kept in memory at once outside a search.
const KEEP_TILES: usize = 64;
const SHAPE_BLOCK: u32 = 4096;

const CAR: u8 = 1;
const FOOT: u8 = 2;
const REVERSED: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Walk,
    Cycle,
    Drive,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Walk, Mode::Cycle, Mode::Drive];

    /// "on foot", "by bicycle", "by car".
    pub fn words(self) -> &'static str {
        match self {
            Mode::Walk => "on foot",
            Mode::Cycle => "by bicycle",
            Mode::Drive => "by car",
        }
    }

    /// Whether a road may be used this way (its flags for this direction).
    fn allows(self, kind: u8, flags: u8) -> bool {
        match self {
            Mode::Walk => flags & FOOT != 0,
            Mode::Drive => flags & CAR != 0,
            // bicycles go where cars may (one-way streets too) and on paths
            Mode::Cycle => kind != kind::MOTORWAY && (flags & CAR != 0 || (flags & FOOT != 0 && kind == kind::PATH)),
        }
    }

    /// Metres a second.
    fn speed(self, kind: u8) -> f64 {
        match self {
            Mode::Walk => 5.0 / 3.6,
            Mode::Cycle => 15.0 / 3.6,
            Mode::Drive => match kind {
                kind::MOTORWAY => 100.0 / 3.6,
                kind::TRUNK => 80.0 / 3.6,
                kind::PRIMARY => 60.0 / 3.6,
                kind::SECONDARY => 50.0 / 3.6,
                kind::TERTIARY => 45.0 / 3.6,
                kind::STREET => 30.0 / 3.6,
                _ => 15.0 / 3.6,
            },
        }
    }

    fn top_speed(self) -> f64 {
        self.speed(kind::MOTORWAY)
    }

    /// Tenths of a second to go `m` metres on a road of this kind.
    fn cost(self, m: f64, kind: u8) -> u32 {
        (m * 10.0 / self.speed(kind)) as u32 + 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RouteError {
    /// The map was made without roads (version 1 or 2).
    NoRoads,
    /// No road usable this way near the start (true) or the end (false).
    NoRoadNear(bool),
    /// The roads from the start never reach the end.
    NotConnected,
    /// Too far to work out in the memory there is.
    TooFar,
    /// The file could not be read.
    Unreadable,
}

#[derive(Clone, Copy, Debug)]
struct Edge {
    to: u32,
    shape: u32,
    metres: u32,
    kind: u8,
    flags: u8,
    /// Name offset + 1, or 0.
    name: u32,
}

#[derive(Clone, Debug)]
struct Node {
    x: i64,
    y: i64,
    edges: Vec<Edge>,
}

#[derive(Clone, Copy, Debug)]
struct RoadTile {
    x: u32,
    y: u32,
    off: u32,
    len: u32,
    first: u32,
}

/// A road between two junctions, as stored: its shape runs from `s` to `e`.
#[derive(Clone, Copy, Debug)]
struct Road {
    s: u32,
    e: u32,
    shape: u32,
    metres: u32,
    kind: u8,
    name: u32,
    fwd: u8,
    bwd: u8,
}

/// A point on a road: the road and how far along its shape (0 at `s`, 1 at `e`).
#[derive(Clone, Copy, Debug)]
struct OnRoad {
    road: Road,
    at: f64,
}

/// A turn at the start of a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Start,
    Straight,
    SlightLeft,
    SlightRight,
    Left,
    Right,
    SharpLeft,
    SharpRight,
    UTurn,
}

/// One step of a route: a stretch along one road (or several with the same name).
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub turn: Turn,
    /// The road's name offset in the names, if it has one.
    pub name: Option<u32>,
    pub kind: u8,
    pub metres: f64,
    /// Where it starts, in world units.
    pub at: (i64, i64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    /// The way: the first and last stretches are off the roads when `lead_in` and
    /// `lead_out` say so (from where asked to the nearest road, and back off it).
    pub points: Vec<(i64, i64)>,
    pub lead_in: bool,
    pub lead_out: bool,
    pub metres: f64,
    pub seconds: f64,
    pub steps: Vec<Step>,
}

/// A part of a road the route uses: from `a` to `b` along its shape (either way round).
#[derive(Clone, Copy, Debug)]
struct Leg {
    road: Road,
    a: f64,
    b: f64,
}

/// What the search keeps for a junction reached.
#[derive(Clone, Copy, Debug)]
struct Came {
    cost: u32,
    from: u32,
    leg: Leg,
}

const START: u32 = u32::MAX - 1;
const END: u32 = u32::MAX;

/// A map file's roads.
pub struct Roads {
    dir: Vec<RoadTile>,
    shapes_off: u32,
    shapes_len: u32,
    tiles: BTreeMap<usize, Vec<Node>>,
    blocks: BTreeMap<u32, Vec<u8>>,
}

fn varint(b: &[u8], i: &mut usize) -> Option<u32> {
    let (mut v, mut shift) = (0u64, 0);
    loop {
        let c = *b.get(*i)?;
        *i += 1;
        v |= ((c & 0x7f) as u64) << shift;
        if c < 0x80 {
            return u32::try_from(v).ok();
        }
        shift += 7;
        if shift > 35 {
            return None;
        }
    }
}

fn zigzag(v: u32) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// Metres between two points in world units (close together).
fn metres(a: (i64, i64), b: (i64, i64)) -> f64 {
    let (dx, dy) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
    libm::sqrt(dx * dx + dy * dy) * geo::meters_per_unit((a.1 + b.1) / 2)
}

fn world_len(a: (i64, i64), b: (i64, i64)) -> f64 {
    let (dx, dy) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
    libm::sqrt(dx * dx + dy * dy)
}

/// The part of a line from fraction a to b of its length (b < a: backwards).
fn slice(pts: &[(i64, i64)], a: f64, b: f64) -> Vec<(i64, i64)> {
    let total: f64 = pts.windows(2).map(|w| world_len(w[0], w[1])).sum();
    let at = |f: f64| -> (i64, i64) {
        let want = f.clamp(0.0, 1.0) * total;
        let mut run = 0.0;
        for w in pts.windows(2) {
            let l = world_len(w[0], w[1]);
            if run + l >= want && l > 0.0 {
                let t = (want - run) / l;
                return (w[0].0 + ((w[1].0 - w[0].0) as f64 * t) as i64, w[0].1 + ((w[1].1 - w[0].1) as f64 * t) as i64);
            }
            run += l;
        }
        *pts.last().unwrap()
    };
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    let mut out = Vec::new();
    out.push(at(lo));
    let mut run = 0.0;
    for w in pts.windows(2) {
        run += world_len(w[0], w[1]);
        if total > 0.0 && run / total > lo && run / total < hi {
            out.push(w[1]);
        }
    }
    out.push(at(hi));
    out.dedup();
    if a > b {
        out.reverse();
    }
    out
}

/// The nearest point of a line to p: (distance in world units, fraction along it).
fn nearest_on(pts: &[(i64, i64)], p: (i64, i64)) -> (f64, f64) {
    let total: f64 = pts.windows(2).map(|w| world_len(w[0], w[1])).sum();
    let (mut best, mut best_at, mut run) = (f64::MAX, 0.0, 0.0);
    if pts.len() == 1 {
        return (world_len(pts[0], p), 0.0);
    }
    for w in pts.windows(2) {
        let (ax, ay, bx, by) = (w[0].0 as f64, w[0].1 as f64, w[1].0 as f64, w[1].1 as f64);
        let (dx, dy) = (bx - ax, by - ay);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 { (((p.0 as f64 - ax) * dx + (p.1 as f64 - ay) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let (qx, qy) = (ax + dx * t, ay + dy * t);
        let d = libm::sqrt((p.0 as f64 - qx) * (p.0 as f64 - qx) + (p.1 as f64 - qy) * (p.1 as f64 - qy));
        let l = libm::sqrt(l2);
        if d < best {
            best = d;
            best_at = if total > 0.0 { (run + l * t) / total } else { 0.0 };
        }
        run += l;
    }
    (best, best_at)
}

/// The turn from heading along (a -> b) to heading along (b -> c), on the map (y down).
fn turn_between(a: (i64, i64), b: (i64, i64), c: (i64, i64)) -> Turn {
    let (x1, y1) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
    let (x2, y2) = ((c.0 - b.0) as f64, (c.1 - b.1) as f64);
    let cross = x1 * y2 - y1 * x2;
    let dot = x1 * x2 + y1 * y2;
    let deg = libm::atan2(cross, dot) * 180.0 / core::f64::consts::PI; // + clockwise: right
    let right = deg > 0.0;
    match libm::fabs(deg) {
        d if d < 25.0 => Turn::Straight,
        d if d < 55.0 => if right { Turn::SlightRight } else { Turn::SlightLeft },
        d if d < 120.0 => if right { Turn::Right } else { Turn::Left },
        d if d < 165.0 => if right { Turn::SharpRight } else { Turn::SharpLeft },
        _ => Turn::UTurn,
    }
}

/// A step in words: "Turn left onto Mill Lane", "Go along the path".
pub fn step_text(s: &Step, name: Option<&str>) -> String {
    let road = match name {
        Some(n) if !n.is_empty() => String::from(n),
        _ => String::from(match s.kind {
            kind::PATH => "the path",
            kind::SERVICE => "the lane",
            kind::MOTORWAY => "the motorway",
            _ => "the road",
        }),
    };
    let how = match s.turn {
        Turn::Start => "Start along",
        Turn::Straight => "Go straight on along",
        Turn::SlightLeft => "Bear left onto",
        Turn::SlightRight => "Bear right onto",
        Turn::Left => "Turn left onto",
        Turn::Right => "Turn right onto",
        Turn::SharpLeft => "Turn sharp left onto",
        Turn::SharpRight => "Turn sharp right onto",
        Turn::UTurn => "Turn around onto",
    };
    alloc::format!("{} {}", how, road)
}

/// A time in words: "4 min", "1 h 05 min".
pub fn time_text(seconds: f64) -> String {
    let min = ((seconds + 30.0) / 60.0) as u32;
    if min < 60 {
        alloc::format!("{} min", min.max(1))
    } else {
        alloc::format!("{} h {:02} min", min / 60, min % 60)
    }
}

impl Roads {
    /// The roads of a map file; NoRoads before version 3.
    pub fn open(head: &Header, src: &mut dyn Source) -> Result<Roads, RouteError> {
        if head.version < 3 || head.road_tiles == 0 {
            return Err(RouteError::NoRoads);
        }
        let b = src.read(head.road_dir_off, head.road_tiles * 20).ok_or(RouteError::Unreadable)?;
        if b.len() < head.road_tiles as usize * 20 {
            return Err(RouteError::Unreadable);
        }
        let dir = b
            .chunks_exact(20)
            .map(|e| RoadTile { x: u32_at(e, 0), y: u32_at(e, 4), off: u32_at(e, 8), len: u32_at(e, 12), first: u32_at(e, 16) })
            .collect();
        Ok(Roads { dir, shapes_off: head.shapes_off, shapes_len: head.shapes_len, tiles: BTreeMap::new(), blocks: BTreeMap::new() })
    }

    fn load(&mut self, src: &mut dyn Source, ti: usize) -> Option<()> {
        if self.tiles.contains_key(&ti) {
            return Some(());
        }
        let t = self.dir[ti];
        let b = src.read(t.off, t.len)?;
        let (cx, cy) = ((t.x as i64) << TILE_SHIFT, (t.y as i64) << TILE_SHIFT);
        let mut i = 0;
        let n = varint(&b, &mut i)?;
        let mut nodes = Vec::with_capacity(n as usize);
        for _ in 0..n {
            if i + 4 > b.len() {
                return None;
            }
            let x = cx + u16::from_le_bytes([b[i], b[i + 1]]) as i64;
            let y = cy + u16::from_le_bytes([b[i + 2], b[i + 3]]) as i64;
            i += 4;
            let ne = varint(&b, &mut i)?;
            let mut edges = Vec::with_capacity(ne as usize);
            for _ in 0..ne {
                let to = varint(&b, &mut i)?;
                let shape = varint(&b, &mut i)?;
                let metres = varint(&b, &mut i)?;
                let (kind, flags) = (*b.get(i)?, *b.get(i + 1)?);
                i += 2;
                let name = varint(&b, &mut i)?;
                edges.push(Edge { to, shape, metres, kind, flags, name });
            }
            nodes.push(Node { x, y, edges });
        }
        self.tiles.insert(ti, nodes);
        Some(())
    }

    fn tile_of(&self, n: u32) -> usize {
        self.dir.partition_point(|t| t.first <= n).saturating_sub(1)
    }

    fn node(&mut self, src: &mut dyn Source, n: u32) -> Option<&Node> {
        let ti = self.tile_of(n);
        self.load(src, ti)?;
        let first = self.dir[ti].first;
        self.tiles.get(&ti)?.get((n - first) as usize)
    }

    fn shape_byte(&mut self, src: &mut dyn Source, off: u32) -> Option<u8> {
        if off >= self.shapes_len {
            return None;
        }
        let blk = off / SHAPE_BLOCK;
        if !self.blocks.contains_key(&blk) {
            if self.blocks.len() >= 64 {
                self.blocks.clear();
            }
            let start = blk * SHAPE_BLOCK;
            let len = SHAPE_BLOCK.min(self.shapes_len - start);
            let b = src.read(self.shapes_off + start, len)?;
            self.blocks.insert(blk, b);
        }
        self.blocks.get(&blk)?.get((off % SHAPE_BLOCK) as usize).copied()
    }

    fn shape_varint(&mut self, src: &mut dyn Source, off: &mut u32) -> Option<u32> {
        let (mut v, mut shift) = (0u64, 0);
        loop {
            let c = self.shape_byte(src, *off)?;
            *off += 1;
            v |= ((c & 0x7f) as u64) << shift;
            if c < 0x80 {
                return u32::try_from(v).ok();
            }
            shift += 7;
            if shift > 35 {
                return None;
            }
        }
    }

    fn shape(&mut self, src: &mut dyn Source, at: u32) -> Option<Vec<(i64, i64)>> {
        let mut off = at;
        let n = self.shape_varint(src, &mut off)?;
        let mut x = self.shape_varint(src, &mut off)? as i64;
        let mut y = self.shape_varint(src, &mut off)? as i64;
        let mut pts = Vec::with_capacity(n as usize);
        pts.push((x, y));
        for _ in 1..n {
            x += zigzag(self.shape_varint(src, &mut off)?);
            y += zigzag(self.shape_varint(src, &mut off)?);
            pts.push((x, y));
        }
        Some(pts)
    }

    /// The road a node's edge is part of, with both directions' flags when both ends'
    /// tiles can be read.
    fn road_of(&mut self, src: &mut dyn Source, n: u32, e: Edge) -> Road {
        let (s, en) = if e.flags & REVERSED == 0 { (n, e.to) } else { (e.to, n) };
        let mut r = Road { s, e: en, shape: e.shape, metres: e.metres, kind: e.kind, name: e.name, fwd: 0, bwd: 0 };
        if e.flags & REVERSED == 0 {
            r.fwd = e.flags;
        } else {
            r.bwd = e.flags;
        }
        // the other direction is kept at the other end
        if let Some(other) = self.node(src, e.to) {
            for o in &other.edges {
                if o.shape == e.shape && o.to == n && (o.flags & REVERSED) != (e.flags & REVERSED) {
                    if o.flags & REVERSED == 0 {
                        r.fwd = o.flags;
                    } else {
                        r.bwd = o.flags;
                    }
                }
            }
        }
        r
    }

    /// The nearest road usable this way to a point (world units).
    fn snap(&mut self, src: &mut dyn Source, p: (i64, i64), mode: Mode) -> Option<OnRoad> {
        let (px, py) = ((p.0 >> TILE_SHIFT) as i64, (p.1 >> TILE_SHIFT) as i64);
        for r in 1..=3i64 {
            let near: Vec<usize> = (0..self.dir.len())
                .filter(|&i| (self.dir[i].x as i64 - px).abs() <= r && (self.dir[i].y as i64 - py).abs() <= r)
                .collect();
            let mut seen: Vec<u32> = Vec::new();
            let mut best: Option<(f64, Edge, u32, f64)> = None;
            for ti in near {
                self.load(src, ti)?;
                let first = self.dir[ti].first;
                let count = self.tiles.get(&ti)?.len();
                for k in 0..count {
                    let edges = self.tiles.get(&ti)?[k].edges.clone();
                    for e in edges {
                        if seen.contains(&e.shape) || !(mode.allows(e.kind, e.flags) || mode.allows(e.kind, e.flags & !REVERSED)) {
                            continue;
                        }
                        seen.push(e.shape);
                        let pts = self.shape(src, e.shape)?;
                        let (d, at) = nearest_on(&pts, p);
                        if best.map_or(true, |b| d < b.0) {
                            best = Some((d, e, first + k as u32, at));
                        }
                    }
                }
            }
            if let Some((_, e, n, at)) = best {
                let road = self.road_of(src, n, e);
                if mode.allows(road.kind, road.fwd) || mode.allows(road.kind, road.bwd) {
                    return Some(OnRoad { road, at });
                }
            }
            if self.tiles.len() > KEEP_TILES {
                self.tiles.clear();
            }
        }
        None
    }

    /// The quickest way from one point to another (world units).
    pub fn route(&mut self, src: &mut dyn Source, from: (i64, i64), to: (i64, i64), mode: Mode) -> Result<Route, RouteError> {
        if self.tiles.len() > KEEP_TILES {
            self.tiles.clear();
        }
        let start = self.snap(src, from, mode).ok_or(RouteError::NoRoadNear(true))?;
        let end = self.snap(src, to, mode).ok_or(RouteError::NoRoadNear(false))?;
        let end_xy = to;
        let h = |x: i64, y: i64| -> u32 { (metres((x, y), end_xy) * 10.0 / mode.top_speed()) as u32 };

        let mut came: BTreeMap<u32, Came> = BTreeMap::new();
        let mut done: BTreeMap<u32, ()> = BTreeMap::new();
        let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
        let road_cost = |r: &Road, a: f64, b: f64| mode.cost(r.metres as f64 * libm::fabs(b - a), r.kind);

        let reach = |came: &mut BTreeMap<u32, Came>, heap: &mut BinaryHeap<Reverse<(u32, u32)>>, n: u32, c: Came, hn: u32| {
            if came.get(&n).map_or(true, |o| c.cost < o.cost) {
                came.insert(n, c);
                heap.push(Reverse((c.cost.saturating_add(hn), n)));
            }
        };
        let (sr, er) = (start.road, end.road);
        // the start's road, each way it may be taken
        if mode.allows(sr.kind, sr.fwd) {
            let c = Came { cost: road_cost(&sr, start.at, 1.0), from: START, leg: Leg { road: sr, a: start.at, b: 1.0 } };
            let p = self.node(src, sr.e).map(|n| (n.x, n.y)).ok_or(RouteError::Unreadable)?;
            reach(&mut came, &mut heap, sr.e, c, h(p.0, p.1));
        }
        if mode.allows(sr.kind, sr.bwd) {
            let c = Came { cost: road_cost(&sr, start.at, 0.0), from: START, leg: Leg { road: sr, a: start.at, b: 0.0 } };
            let p = self.node(src, sr.s).map(|n| (n.x, n.y)).ok_or(RouteError::Unreadable)?;
            reach(&mut came, &mut heap, sr.s, c, h(p.0, p.1));
        }
        // the same road: straight along it
        if sr.shape == er.shape {
            let ok = if end.at >= start.at { mode.allows(sr.kind, sr.fwd) } else { mode.allows(sr.kind, sr.bwd) };
            if ok {
                let c = Came { cost: road_cost(&sr, start.at, end.at), from: START, leg: Leg { road: sr, a: start.at, b: end.at } };
                reach(&mut came, &mut heap, END, c, 0);
            }
        }
        let mut settled = 0usize;
        while let Some(Reverse((_, n))) = heap.pop() {
            if n == END {
                break;
            }
            if done.insert(n, ()).is_some() {
                continue;
            }
            settled += 1;
            if settled > MAX_SETTLED {
                self.tiles.clear();
                return Err(RouteError::TooFar);
            }
            let g = came[&n].cost;
            // the end's road from either end
            if n == er.s && mode.allows(er.kind, er.fwd) {
                let c = Came { cost: g + road_cost(&er, 0.0, end.at), from: n, leg: Leg { road: er, a: 0.0, b: end.at } };
                reach(&mut came, &mut heap, END, c, 0);
            }
            if n == er.e && mode.allows(er.kind, er.bwd) {
                let c = Came { cost: g + road_cost(&er, 1.0, end.at), from: n, leg: Leg { road: er, a: 1.0, b: end.at } };
                reach(&mut came, &mut heap, END, c, 0);
            }
            let edges = self.node(src, n).ok_or(RouteError::Unreadable)?.edges.clone();
            for e in edges {
                if !mode.allows(e.kind, e.flags) || done.contains_key(&e.to) {
                    continue;
                }
                let rev = e.flags & REVERSED != 0;
                let road = Road { s: if rev { e.to } else { n }, e: if rev { n } else { e.to }, shape: e.shape, metres: e.metres, kind: e.kind, name: e.name, fwd: 0, bwd: 0 };
                let leg = if rev { Leg { road, a: 1.0, b: 0.0 } } else { Leg { road, a: 0.0, b: 1.0 } };
                let c = Came { cost: g + mode.cost(e.metres as f64, e.kind), from: n, leg };
                let p = self.node(src, e.to).map(|t| (t.x, t.y)).ok_or(RouteError::Unreadable)?;
                reach(&mut came, &mut heap, e.to, c, h(p.0, p.1));
            }
        }
        let Some(last) = came.get(&END).copied() else {
            return Err(RouteError::NotConnected);
        };
        // back from the end
        let mut legs = Vec::new();
        let mut c = last;
        loop {
            legs.push(c.leg);
            if c.from == START {
                break;
            }
            c = came[&c.from];
        }
        legs.reverse();
        let seconds = last.cost as f64 / 10.0;
        self.build(src, &legs, from, to, seconds)
    }

    fn build(&mut self, src: &mut dyn Source, legs: &[Leg], from: (i64, i64), to: (i64, i64), seconds: f64) -> Result<Route, RouteError> {
        let mut points: Vec<(i64, i64)> = Vec::new();
        let mut steps: Vec<Step> = Vec::new();
        let mut total = 0.0;
        let mut last_dir: Option<((i64, i64), (i64, i64))> = None;
        for leg in legs {
            let pts = self.shape(src, leg.road.shape).ok_or(RouteError::Unreadable)?;
            let part = slice(&pts, leg.a, leg.b);
            let m = leg.road.metres as f64 * libm::fabs(leg.b - leg.a);
            total += m;
            if part.len() >= 2 {
                let name = if leg.road.name > 0 { Some(leg.road.name - 1) } else { None };
                let same = steps.last().map_or(false, |s| s.name == name && (name.is_some() || s.kind == leg.road.kind));
                let turn = match last_dir {
                    None => Turn::Start,
                    Some((a, b)) => turn_between(a, b, part[1]),
                };
                if same && !matches!(turn, Turn::Left | Turn::Right | Turn::SharpLeft | Turn::SharpRight | Turn::UTurn) {
                    steps.last_mut().unwrap().metres += m;
                } else {
                    steps.push(Step { turn, name, kind: leg.road.kind, metres: m, at: part[0] });
                }
                let n = part.len();
                last_dir = Some((part[n - 2], part[n - 1]));
            } else if let Some(s) = steps.last_mut() {
                s.metres += m;
            }
            for p in part {
                if points.last() != Some(&p) {
                    points.push(p);
                }
            }
        }
        // from where asked to the road, and from the road to where asked
        // (a metre or so off is on the road: a fraction's rounding)
        let off = |p: Option<&(i64, i64)>, q: (i64, i64)| p.map_or(true, |p| world_len(*p, q) > 32.0);
        let lead_in = off(points.first(), from);
        if lead_in {
            points.insert(0, from);
        } else {
            points[0] = from;
        }
        let lead_out = off(points.last(), to);
        if lead_out {
            points.push(to);
        } else if let Some(p) = points.last_mut() {
            *p = to;
        }
        if self.tiles.len() > KEEP_TILES {
            self.tiles.clear();
        }
        Ok(Route { points, lead_in, lead_out, metres: total, seconds, steps })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{name_at, tests_support::hedgely, Header};

    struct Mem(Vec<u8>, u32);
    impl Source for Mem {
        fn read(&mut self, off: u32, len: u32) -> Option<Vec<u8>> {
            self.1 += 1;
            let end = (off as usize + len as usize).min(self.0.len());
            self.0.get(off as usize..end).map(|s| s.to_vec())
        }
    }

    /// The test town's grid (tests/data/maps/mkhedgely.py's `at`).
    fn at(x: f64, y: f64) -> (i64, i64) {
        geo::project(51.75 + y * 0.001, -1.25 + x * 0.001 * 1.6)
    }

    fn names_of(f: &[u8], h: &Header, r: &Route) -> Vec<String> {
        let names = &f[h.names_off as usize..(h.names_off + h.names_len) as usize];
        r.steps.iter().map(|s| step_text(s, s.name.map(|n| name_at(names, n)))).collect()
    }

    #[test]
    fn routes() {
        let f = hedgely();
        let h = Header::parse(&f).unwrap();
        let mut src = Mem(f.clone(), 0);
        let mut roads = Roads::open(&h, &mut src).unwrap();
        // from Mill Lane's end to Orchard Close's end: along Mill Lane, up Church Road,
        // left along High Street, right into Orchard Close
        let r = roads.route(&mut src, at(16.0, 4.0), at(6.0, 15.0), Mode::Drive).unwrap();
        assert_eq!(
            names_of(&f, &h, &r),
            ["Start along Mill Lane", "Turn right onto Church Road", "Turn left onto High Street", "Turn right onto Orchard Close"]
        );
        assert!(r.metres > 2000.0 && r.metres < 3000.0, "{}", r.metres);
        assert_eq!(*r.points.first().unwrap(), at(16.0, 4.0));
        assert!(!r.lead_in); // Mill Lane's end is a junction
        assert_eq!(*r.points.last().unwrap(), at(6.0, 15.0));
        // on foot the footpath from Orchard Close's end to Church Road is shorter
        let w = roads.route(&mut src, at(16.0, 4.0), at(6.0, 15.0), Mode::Walk).unwrap();
        assert!(w.metres < r.metres);
        let ws = names_of(&f, &h, &w);
        assert!(ws.iter().any(|s| s.ends_with("the path")), "{:?}", ws);
        assert!(w.seconds > r.seconds * 3.0);
        // a car can't use the footpath: from the path's middle it starts on a street
        let c = roads.route(&mut src, at(7.5, 15.5), at(10.0, 1.0), Mode::Drive).unwrap();
        assert!(!names_of(&f, &h, &c).iter().any(|s| s.ends_with("the path")));
        // the same road: straight along it, no turns
        let s = roads.route(&mut src, at(1.0, 10.2), at(3.0, 10.0), Mode::Walk).unwrap();
        assert!(s.lead_in && s.points.len() >= 3); // a little north of High Street
        assert_eq!(names_of(&f, &h, &s), ["Start along High Street"]);
        assert!(s.metres > 150.0 && s.metres < 300.0, "{}", s.metres);
        // backwards along the same road
        let b = roads.route(&mut src, at(3.0, 10.0), at(1.0, 10.0), Mode::Drive).unwrap();
        assert!((b.metres - s.metres).abs() < 1.0);
        // far from every road
        assert_eq!(roads.route(&mut src, geo::project(40.0, 10.0), at(1.0, 10.0), Mode::Walk), Err(RouteError::NoRoadNear(true)));
        // times and words
        assert_eq!(time_text(59.0), "1 min");
        assert_eq!(time_text(3900.0), "1 h 05 min");
        // version 2 files have no roads
        let mut old = h.clone();
        old.version = 2;
        assert!(matches!(Roads::open(&old, &mut src), Err(RouteError::NoRoads)));
    }

    #[test]
    fn one_way() {
        // a one-way street: cars one way only, people both
        let road = Road { s: 0, e: 1, shape: 0, metres: 100, kind: kind::STREET, name: 0, fwd: CAR | FOOT, bwd: FOOT };
        assert!(Mode::Drive.allows(road.kind, road.fwd) && !Mode::Drive.allows(road.kind, road.bwd));
        assert!(Mode::Walk.allows(road.kind, road.bwd));
        assert!(!Mode::Cycle.allows(road.kind, road.bwd)); // bicycles keep to the one way
        assert!(Mode::Cycle.allows(kind::PATH, FOOT));
        assert!(!Mode::Cycle.allows(kind::MOTORWAY, CAR));
    }

    #[test]
    fn turns() {
        // y grows southwards: heading east then south is a right turn
        assert_eq!(turn_between((0, 0), (10, 0), (10, 10)), Turn::Right);
        assert_eq!(turn_between((0, 0), (10, 0), (10, -10)), Turn::Left);
        assert_eq!(turn_between((0, 0), (10, 0), (20, 1)), Turn::Straight);
        assert_eq!(turn_between((0, 0), (10, 0), (0, 1)), Turn::UTurn);
        let l = slice(&[(0, 0), (10, 0), (10, 10)], 0.25, 0.75);
        assert_eq!(l, [(5, 0), (10, 0), (10, 5)]);
        let r = slice(&[(0, 0), (10, 0), (10, 10)], 0.75, 0.25);
        assert_eq!(r, [(10, 5), (10, 0), (5, 0)]);
    }
}
