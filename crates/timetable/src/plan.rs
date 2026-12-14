//! Planning a journey: the earliest arrival with one ride, with two, and so on (the RAPTOR
//! algorithm of Delling, Pajor and Werneck, written from their paper's description).
//!
//! Each round takes every pattern that calls where the last round got to, rides it on from the
//! first such stop, and then walks from where one got off. Changing at a place takes its own
//! minutes; after a walk one may get on at once. There is one walk between two rides.
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::{Pattern, Source, Timetable, DAY};

/// Rides in a journey.
pub const RIDES: usize = 5;
/// How long after the time asked for a journey may end.
const LONGEST: i32 = DAY;
/// Steps kept while planning (20 bytes each).
const STEPS_MAX: usize = 24_000;
const NONE: u32 = u32::MAX;
const FAR: u16 = u16::MAX;
/// Times are kept from a day before the one asked about.
const ZERO: i32 = DAY;

#[derive(Clone, Debug, PartialEq)]
pub enum Leg {
    Walk { from: u32, to: u32, leave: i32, arrive: i32 },
    Ride { pattern: u32, run: u16, day: i8, on: u16, off: u16, from: u32, to: u32, leave: i32, arrive: i32 },
}

impl Leg {
    pub fn leave(&self) -> i32 {
        match self {
            Leg::Walk { leave, .. } | Leg::Ride { leave, .. } => *leave,
        }
    }

    pub fn arrive(&self) -> i32 {
        match self {
            Leg::Walk { arrive, .. } | Leg::Ride { arrive, .. } => *arrive,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Journey {
    pub legs: Vec<Leg>,
}

impl Journey {
    pub fn leave(&self) -> i32 {
        self.legs[0].leave()
    }

    pub fn arrive(&self) -> i32 {
        self.legs[self.legs.len() - 1].arrive()
    }

    pub fn rides(&self) -> usize {
        self.legs.iter().filter(|l| matches!(l, Leg::Ride { .. })).count()
    }
}

#[derive(Debug, PartialEq)]
pub enum Failed {
    /// The file can't be read, or there is something wrong in it.
    File,
    /// The search got too big for the memory.
    TooBig,
    /// The caller stopped it.
    Stopped,
}

/// How one got to a place: a ride, or a walk (`pattern` NONE), from the step before.
#[derive(Clone, Copy)]
struct Step {
    before: u32,
    place: u32,
    pattern: u32,
    run: u16,
    on: u16,
    off: u16,
    /// Arrival.
    at: u16,
    day: i8,
}

/// The state of one search. The arrays are by place.
struct Search {
    /// The earliest one can get on there, and the step that says how.
    ready: Vec<u16>,
    ready_step: Vec<u32>,
    /// The same as the round before left it: this round's rides start from these.
    was: Vec<u16>,
    was_step: Vec<u32>,
    /// The earliest arrival by a ride, and its step.
    rode: Vec<u16>,
    rode_step: Vec<u32>,
    steps: Vec<Vec<Step>>,
}

const CHUNK: usize = 1024;

impl Search {
    fn step(&mut self, s: Step) -> Result<u32, Failed> {
        let n = self.steps.len();
        if n == 0 || self.steps[n - 1].len() == CHUNK {
            if n * CHUNK >= STEPS_MAX {
                return Err(Failed::TooBig);
            }
            let mut v = Vec::new();
            v.try_reserve_exact(CHUNK).map_err(|_| Failed::TooBig)?;
            self.steps.push(v);
        }
        let last = self.steps.len() - 1;
        self.steps[last].push(s);
        Ok((last * CHUNK + self.steps[last].len() - 1) as u32)
    }

    fn get(&self, i: u32) -> Step {
        self.steps[i as usize / CHUNK][i as usize % CHUNK]
    }
}

fn array<T: Clone>(v: T, n: usize) -> Result<Vec<T>, Failed> {
    let mut a = Vec::new();
    a.try_reserve_exact(n).map_err(|_| Failed::TooBig)?;
    a.resize(n, v);
    Ok(a)
}

impl<S: Source> Timetable<S> {
    /// The next journeys from one place to another, leaving at `t` on `day` or later: up to
    /// `max`, none of which another betters (leaves no earlier, arrives no later and changes
    /// no more). `go_on` is called now and then with how far it is, 0..100; false stops it.
    pub fn journeys(&mut self, from: u32, to: u32, day: i32, t: i32, max: usize, go_on: &mut dyn FnMut(u32) -> bool) -> Result<Vec<Journey>, Failed> {
        let mut out: Vec<Journey> = Vec::new();
        let mut at = t;
        // one search finds the earliest arrivals; the next starts a minute after the first
        // of those leaves, which also finds the journeys with less waiting on the way
        for n in 0..max * 2 {
            let part = (100 / (max * 2)) as u32;
            let found = self.earliest(from, to, day, at, &mut |p| go_on(n as u32 * part + p * part / 100))?;
            let Some(next) = found.iter().filter(|j| j.rides() > 0).map(|j| j.leave()).min() else {
                out.extend(found);
                break;
            };
            out.extend(found);
            at = next + 1;
            prune(&mut out);
            if out.iter().filter(|j| j.rides() > 0).count() > max || at > t + LONGEST {
                break;
            }
        }
        prune(&mut out);
        out.truncate(max);
        Ok(out)
    }

    /// The earliest arrival for each number of rides that makes it earlier.
    fn earliest(&mut self, from: u32, to: u32, day: i32, t: i32, go_on: &mut dyn FnMut(u32) -> bool) -> Result<Vec<Journey>, Failed> {
        let n = self.places as usize;
        if from as usize >= n || to as usize >= n || from == to {
            return Ok(Vec::new());
        }
        let mut s = Search {
            ready: array(FAR, n)?,
            ready_step: array(NONE, n)?,
            was: array(FAR, n)?,
            was_step: array(NONE, n)?,
            rode: array(FAR, n)?,
            rode_step: array(NONE, n)?,
            steps: Vec::new(),
        };
        let mut found = Vec::new();
        let start = (t + ZERO) as u16;
        // nothing that arrives after the best so far is of use
        let mut best = (t + LONGEST + ZERO) as u16;
        let mut marked: Vec<u32> = alloc::vec![from];
        s.ready[from as usize] = start;
        for (q, min) in self.place(from).ok_or(Failed::File)?.walks {
            let at = start + min as u16;
            let i = s.step(Step { before: NONE, place: q, pattern: NONE, run: 0, on: 0, off: 0, at, day: 0 })?;
            s.ready[q as usize] = at;
            s.ready_step[q as usize] = i;
            marked.push(q);
            if q == to {
                best = at;
                found.push(self.journey(&s, i, from, t)?);
            }
        }
        let mut p = Pattern::default();
        for round in 0..RIDES {
            if !go_on((round * 100 / RIDES) as u32) {
                return Err(Failed::Stopped);
            }
            s.was.copy_from_slice(&s.ready);
            s.was_step.copy_from_slice(&s.ready_step);
            // the patterns to ride, each from the first stop the last round got to
            let mut ride: BTreeMap<u32, u16> = BTreeMap::new();
            marked.sort_unstable(); // in the file's order
            marked.dedup();
            for q in &marked {
                if s.was[*q as usize] >= best {
                    continue;
                }
                for (pattern, k) in self.place(*q).ok_or(Failed::File)?.calls {
                    let e = ride.entry(pattern).or_insert(k);
                    *e = k.min(*e);
                }
            }
            marked.clear();
            let mut reached: Vec<u32> = Vec::new(); // by a ride, in this round
            let (all, mut done) = (ride.len().max(1), 0);
            let mut end = NONE; // the step that is at the destination
            for (pattern, first) in ride {
                done += 1;
                if done % 64 == 0 && !go_on(((round * 100 + done * 100 / all) / RIDES) as u32) {
                    return Err(Failed::Stopped);
                }
                self.read_pattern(pattern, &mut p).ok_or(Failed::File)?;
                let mut on: Option<(usize, i32, usize)> = None; // run, its day, where one got on
                for k in first as usize..p.stops.len() {
                    let q = p.stops[k].place as usize;
                    if let Some((run, off, from_k)) = on {
                        let at = (p.arrive(run, k) + off * DAY + ZERO) as u16;
                        if !p.stops[k].no_off && at < best && at < s.rode[q] {
                            let before = s.was_step[p.stops[from_k].place as usize];
                            let i = s.step(Step { before, place: q as u32, pattern, run: run as u16, on: from_k as u16, off: k as u16, at, day: off as i8 })?;
                            reached.push(q as u32);
                            s.rode[q] = at;
                            s.rode_step[q] = i;
                            if q as u32 == to {
                                best = at;
                                end = i;
                            }
                        }
                    }
                    if p.stops[k].no_on || k + 1 == p.stops.len() || s.was[q] == FAR {
                        continue;
                    }
                    let since = s.was[q] as i32 - ZERO;
                    if on.is_some_and(|(run, off, _)| p.leave(run, k) + off * DAY <= since) {
                        continue; // one can't have caught an earlier one here
                    }
                    let mut take: Option<(i32, usize, i32)> = on.map(|(run, off, _)| (p.leave(run, k) + off * DAY, run, off));
                    let mut better = false;
                    for off in -1..=1 {
                        for run in p.from(k, since - off * DAY)..p.runs.len() {
                            let leave = p.leave(run, k) + off * DAY;
                            if leave + ZERO >= best as i32 || take.is_some_and(|(l, ..)| leave >= l) {
                                break;
                            }
                            if self.runs_on(p.runs[run].service, day + off) {
                                take = Some((leave, run, off));
                                better = true;
                                break;
                            }
                        }
                    }
                    if better {
                        on = take.map(|(_, run, off)| (run, off, k));
                    }
                }
            }
            // change there, or walk on
            reached.sort_unstable();
            reached.dedup();
            for q in &reached {
                let i = s.rode_step[*q as usize];
                let at = s.rode[*q as usize];
                if at >= best && *q != to {
                    continue;
                }
                let place = self.place(*q).ok_or(Failed::File)?;
                let ready = at + place.change as u16;
                if ready < s.ready[*q as usize] {
                    s.ready[*q as usize] = ready;
                    s.ready_step[*q as usize] = i;
                    marked.push(*q);
                }
                for (w, min) in place.walks {
                    let there = at + min as u16;
                    if there < s.ready[w as usize] && there < best {
                        let j = s.step(Step { before: i, place: w, pattern: NONE, run: 0, on: 0, off: 0, at: there, day: 0 })?;
                        s.ready[w as usize] = there;
                        s.ready_step[w as usize] = j;
                        marked.push(w);
                        if w == to {
                            best = there;
                            end = j;
                        }
                    }
                }
            }
            if end != NONE {
                found.push(self.journey(&s, end, from, t)?);
            }
            if marked.is_empty() {
                break;
            }
        }
        Ok(found)
    }

    /// The steps back from the last one as a journey; its start moved to leave no earlier than
    /// it has to.
    fn journey(&mut self, s: &Search, end: u32, from: u32, t: i32) -> Result<Journey, Failed> {
        let mut steps = Vec::new();
        let mut i = end;
        while i != NONE {
            let x = s.get(i);
            steps.push(x);
            i = x.before;
        }
        steps.reverse();
        let mut legs: Vec<Leg> = Vec::new();
        let (mut place, mut now) = (from, t);
        for x in &steps {
            let arrive = x.at as i32 - ZERO;
            if x.pattern == NONE {
                legs.push(Leg::Walk { from: place, to: x.place, leave: now, arrive });
            } else {
                let p = self.pattern(x.pattern).ok_or(Failed::File)?;
                let leave = p.leave(x.run as usize, x.on as usize) + x.day as i32 * DAY;
                legs.push(Leg::Ride { pattern: x.pattern, run: x.run, day: x.day, on: x.on, off: x.off, from: place, to: x.place, leave, arrive });
            }
            (place, now) = (x.place, arrive);
        }
        // a walk to the first stop starts in time for the ride
        if legs.len() > 1 {
            let ride = legs[1].leave();
            if let Leg::Walk { leave, arrive, .. } = &mut legs[0] {
                *leave += ride - *arrive;
                *arrive = ride;
            }
        }
        Ok(Journey { legs })
    }
}

/// Takes out every journey another one betters, and puts the rest in order of leaving.
fn prune(all: &mut Vec<Journey>) {
    all.sort_by_key(|j| (j.arrive(), -j.leave(), j.rides()));
    let mut keep: Vec<Journey> = Vec::new();
    for j in all.drain(..) {
        // walking there can be done at any time: it is kept once, whatever the rides do
        let walk = j.rides() == 0;
        let worse = |k: &Journey| {
            if walk || k.rides() == 0 {
                walk == (k.rides() == 0)
            } else {
                k.leave() >= j.leave() && k.arrive() <= j.arrive() && k.rides() <= j.rides()
            }
        };
        if !keep.iter().any(worse) {
            keep.push(j);
        }
    }
    keep.sort_by_key(|j| (j.rides() > 0, j.leave(), j.arrive()));
    *all = keep;
}
