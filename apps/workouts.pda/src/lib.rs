//! Workouts: a training log with routines, a rest timer and each exercise's progress.
//!
//! Screens: the log (newest first), a workout (its exercises; Add for another), an exercise
//! (last time's sets and the routine's goal above the sets done; the next set filled in;
//! Add Set starts the rest countdown, which sounds when it ends), the routines (each edited
//! as text, an exercise a line) and progress (an exercise's best set in each workout on a
//! chart: for weights an estimated best single lift). The files are plain text, kept by
//! `crates/workoutlog`.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, flags, style, Kind as Ctl, Rect};
use pda::dialog::{self, Found};
use pda::time::{format as format_time, Form};
use pda::{AlertKind, App, Color, Event, Font, Sound};
use workoutlog::{
    civil, clock, hundredths, next_set, parse_routines, parse_secs, parse_tenths, routines_text, tenths, Entry, Kind, Log,
    Routine, Set, Workout, KINDS,
};

// the log
const LIST: u16 = 1;
const B_START: u16 = 2;
const B_ROUTINES: u16 = 3;
const B_PROGRESS: u16 = 4;
const STATUS: u16 = 5;
const INFO: u16 = 6;
// a workout
const W_WHEN: u16 = 10;
const W_LIST: u16 = 11;
const B_WDONE: u16 = 12;
const B_ADD: u16 = 13;
const B_NOTE: u16 = 14;
// an exercise
const L_LAST: u16 = 20;
const L_GOAL: u16 = 21;
const S_LIST: u16 = 22;
const P_KIND: u16 = 23;
const F_A: u16 = 24;
const L_A: u16 = 25;
const F_B: u16 = 26;
const L_B: u16 = 27;
const B_SET: u16 = 28;
const B_EDONE: u16 = 29;
const B_REST: u16 = 30;
const COUNT: u16 = 31;
// the routines
const R_LIST: u16 = 40;
const B_RDONE: u16 = 41;
const B_NEW: u16 = 42;
// a routine's editor
const L_NAME: u16 = 50;
const F_NAME: u16 = 51;
const F_BODY: u16 = 52;
const L_HELP: u16 = 53;
const L_HELP2: u16 = 56;
const B_OK: u16 = 54;
const B_CANCEL: u16 = 55;
// progress
const P_EX: u16 = 60;
const B_PDONE: u16 = 61;
const VIEW: u16 = 62;

const MN_START: u16 = 1;
const MN_ROUTINES: u16 = 2;
const MN_PROGRESS: u16 = 3;
const MN_ABOUT: u16 = 4;

const CHART_TOP: i32 = 40;
const CHART_H: i32 = 86;
const RESTS: [u32; 5] = [60, 90, 120, 180, 30];

#[derive(Clone, PartialEq)]
enum Screen {
    Log,
    Workout(usize),
    Exercise(usize, usize),
    Routines,
    Routine(Option<usize>),
    Progress,
}

struct Workouts {
    screen: Screen,
    log: Log,
    routines: Vec<Routine>,
    /// The log's rows: workouts by their place, newest first.
    rows: Vec<usize>,
    /// The exercise screen's kind of set.
    kind: Kind,
    /// Progress: the exercises offered and the one shown.
    exercises: Vec<String>,
    shown: usize,
    /// The rest countdown is running.
    resting: bool,
}

fn now() -> i64 {
    pda::time::now()
}

fn today() -> i32 {
    now().div_euclid(86400) as i32
}

fn minute_now() -> u16 {
    (now().rem_euclid(86400) / 60) as u16
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Ctl::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

fn small_label(id: u16, x: i32, y: i32, w: i32, text: &str) {
    let _ = ctl::add(id, Ctl::Label, Rect::new(x, y, w, Font::Small.height() + 1), text, 0);
    let _ = ctl::set_font(id, Font::Small);
    let _ = ctl::set_style(id, style::LABEL_MIDDLE);
}

/// Pounds and miles (else kilograms and kilometres): the app's setting.
fn imperial() -> bool {
    pda::settings::int("units") == 1
}

fn weight_unit() -> &'static str {
    if imperial() {
        "lb"
    } else {
        "kg"
    }
}

fn rest_secs() -> u32 {
    RESTS[(pda::settings::int("rest").max(0) as usize).min(RESTS.len() - 1)]
}

fn plural(n: usize, one: &str) -> String {
    format!("{} {}{}", n, one, if n == 1 { "" } else { "s" })
}

impl Workouts {
    fn save(&self) {
        let _ = pda::fs::write("workouts.txt", self.log.to_text());
    }

    fn save_routines(&self) {
        let _ = pda::fs::write("routines.txt", routines_text(&self.routines));
    }

    fn status_label(&self, x: i32) {
        let s = pda::screen();
        let _ = ctl::add(STATUS, Ctl::Label, Rect::new(x, bottom() + 4, s.width - x - 2, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
        let _ = ctl::set_style(STATUS, style::LABEL_MIDDLE);
    }

    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    fn routine_for(&self, w: &Workout) -> Option<&Routine> {
        self.routines.iter().find(|r| r.name.eq_ignore_ascii_case(&w.name))
    }

    // ---- The log ----

    fn show_log(&mut self) {
        self.screen = Screen::Log;
        ctl::clear();
        let s = pda::screen();
        pda::title("Workouts");
        let _ = ctl::add(LIST, Ctl::List, Rect::new(0, 18, s.width, bottom() - 20), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let _ = ctl::set_row_menu(LIST, &["Open", "Delete..."]);
        let _ = ctl::add(INFO, Ctl::TextView, Rect::new(8, 22, s.width - 16, bottom() - 26), "", 0);
        let mut x = button(B_START, 1, "Start") + 5;
        x += button(B_ROUTINES, x, "Routines") + 5;
        x += button(B_PROGRESS, x, "Progress");
        self.status_label(x + 6);
        pda::form_draw();
        self.fill_log();
    }

    fn fill_log(&mut self) {
        self.rows = (0..self.log.workouts.len()).rev().collect();
        let items: Vec<String> = self
            .rows
            .iter()
            .map(|&i| {
                let w = &self.log.workouts[i];
                let name = if w.name.is_empty() { "Workout" } else { w.name.as_str() };
                let what = match w.minutes {
                    Some(m) => format!("{} min", m),
                    None => plural(w.entries.len(), "exercise"),
                };
                format!("{}  {}\t{}", format_time(Form::MonthDay, w.day as i64 * 86400), name, what)
            })
            .collect();
        let _ = ctl::set_items(LIST, &items);
        let empty = items.is_empty();
        let _ = ctl::show(LIST, !empty);
        let _ = ctl::show(INFO, empty);
        if empty {
            let _ = ctl::set_long_text(
                INFO,
                "**No workouts yet.**\n\nTap Start to begin one, from a routine or empty, and add each set as you go.\n\nRoutines are the workouts you do again and again: each exercise and the sets to aim for.",
            );
        }
        ctl::draw(LIST);
        ctl::draw(INFO);
        let t = today();
        let week = self.log.this_week(t);
        let streak = self.log.week_streak(t);
        self.status("");
        if !empty {
            // how the weeks are going, in the title (the status line is short)
            pda::title(&if streak > 1 { format!("{} this week, {} weeks running", week, streak) } else { format!("Workouts: {} this week", week) });
        }
    }

    fn start(&mut self) {
        let mut names: Vec<String> = self.routines.iter().map(|r| r.name.clone()).collect();
        names.push("Empty Workout".to_string());
        let Some(i) = dialog::choose("Start", &names, Some(0)) else { return };
        let mut w = Workout { day: today(), minute: minute_now(), ..Workout::default() };
        match self.routines.get(i) {
            Some(r) => {
                w.name = r.name.clone();
                w.entries = r.entries.iter().map(|e| Entry { exercise: e.exercise.clone(), sets: Vec::new() }).collect();
            }
            None => w.name = "Workout".to_string(),
        }
        self.log.workouts.push(w);
        self.log.sort();
        self.save();
        let at = self.log.workouts.len() - 1;
        self.show_workout(at);
    }

    fn delete_workout(&mut self, i: usize) {
        let Some(w) = self.log.workouts.get(i) else { return };
        let q = format!("Delete {} of {}?", w.name, format_time(Form::MonthDay, w.day as i64 * 86400));
        if pda::alert(AlertKind::Confirm, "Delete Workout", &q, "Delete|Cancel") == Some(0) {
            self.log.workouts.remove(i);
            self.save();
            self.fill_log();
        }
    }

    // ---- A workout ----

    fn show_workout(&mut self, i: usize) {
        let Some(w) = self.log.workouts.get(i).cloned() else { return self.show_log() };
        self.screen = Screen::Workout(i);
        ctl::clear();
        let s = pda::screen();
        pda::title(&w.name);
        small_label(W_WHEN, 3, 18, s.width - 6, "");
        let _ = ctl::add(W_LIST, Ctl::List, Rect::new(0, 32, s.width, bottom() - 34), "", 0);
        let _ = ctl::set_style(W_LIST, style::LIST_COLUMNS);
        let _ = ctl::set_row_menu(W_LIST, &["Open", "Remove"]);
        let mut x = button(B_WDONE, 1, "Done") + 5;
        x += button(B_ADD, x, "Add") + 5;
        x += button(B_NOTE, x, "Note...");
        self.status_label(x + 6);
        pda::form_draw();
        self.fill_workout();
    }

    fn fill_workout(&mut self) {
        let Screen::Workout(i) = self.screen else { return };
        let w = &self.log.workouts[i];
        let mut when = format!("{}, {}", format_time(Form::Date, w.day as i64 * 86400), format_time(Form::Time, w.minute as i64 * 60));
        if let Some(m) = w.minutes {
            when.push_str(&format!(", {} min", m));
        }
        if !w.note.is_empty() {
            when.push_str(&format!(": {}", w.note));
        }
        let _ = ctl::set_text(W_WHEN, &when);
        ctl::draw(W_WHEN);
        let routine = self.routine_for(w);
        let items: Vec<String> = w
            .entries
            .iter()
            .map(|e| {
                let goal = routine.and_then(|r| r.entries.iter().find(|g| g.exercise.eq_ignore_ascii_case(&e.exercise)));
                let right = match goal {
                    Some(g) if !g.sets.is_empty() => format!("{} of {}", e.sets.len(), plural(g.sets.len(), "set")),
                    _ if e.sets.is_empty() => "–".to_string(),
                    _ if e.sets.len() == 1 => e.sets[0].show(),
                    _ => plural(e.sets.len(), "set"),
                };
                format!("{}\t{}", e.exercise, right)
            })
            .collect();
        let _ = ctl::set_items(W_LIST, &items);
        ctl::draw(W_LIST);
        let vol = w.volume();
        if vol > 0 {
            self.status(&format!("{} {} lifted", vol / 10, weight_unit()));
        } else {
            self.status(&plural(w.sets(), "set"));
        }
    }

    fn add_exercise(&mut self, i: usize) {
        let mut names = self.log.exercises();
        for r in &self.routines {
            for e in &r.entries {
                if !names.iter().any(|n| n.eq_ignore_ascii_case(&e.exercise)) {
                    names.push(e.exercise.clone());
                }
            }
        }
        let name = match dialog::choose_find("Exercise", "Type to find, or tap New", &names, Some("New")) {
            Some(Found::Item(k)) => names[k].clone(),
            Some(Found::Other(t)) if !t.trim().is_empty() => t.trim().replace(':', " "),
            _ => return,
        };
        let w = &mut self.log.workouts[i];
        let at = match w.entries.iter().position(|e| e.exercise.eq_ignore_ascii_case(&name)) {
            Some(k) => k,
            None => {
                w.entries.push(Entry { exercise: name, sets: Vec::new() });
                w.entries.len() - 1
            }
        };
        self.save();
        self.show_exercise(i, at);
    }

    fn finish_workout(&mut self, i: usize) {
        let w = &mut self.log.workouts[i];
        // drop exercises with no sets, and note how long it took when it was today
        w.entries.retain(|e| !e.sets.is_empty());
        let took = minute_now() as i32 - w.minute as i32;
        if w.day == today() && w.minutes.is_none() && (1..=600).contains(&took) && w.sets() > 0 {
            w.minutes = Some(took as u32);
        }
        self.save();
        self.show_log();
    }

    fn edit_note(&mut self, i: usize) {
        let note = self.log.workouts[i].note.clone();
        if let Some(t) = dialog::prompt("Note", "Note:", &note, dialog::Input::Text, 80) {
            self.log.workouts[i].note = t.trim().replace('\n', " ");
            self.save();
            self.fill_workout();
        }
    }

    // ---- An exercise ----

    fn show_exercise(&mut self, i: usize, e: usize) {
        let w = self.log.workouts[i].clone();
        let Some(entry) = w.entries.get(e).cloned() else { return self.show_workout(i) };
        let last = self.log.last_for(&entry.exercise, i).cloned();
        let goal = self.routine_for(&w).and_then(|r| r.entries.iter().find(|g| g.exercise.eq_ignore_ascii_case(&entry.exercise))).cloned();
        let next = next_set(&entry.sets, goal.as_ref().filter(|g| !g.sets.is_empty()), last.as_ref());
        // the kind stays while on the screen; else the next set's
        if self.screen != Screen::Exercise(i, e) {
            self.kind = next.map_or(Kind::Weight, |s| s.kind());
        }
        self.screen = Screen::Exercise(i, e);
        ctl::clear();
        let s = pda::screen();
        pda::title(&entry.exercise);
        let last_text = last.as_ref().map_or("Last time: none".to_string(), |l| format!("Last time: {}", l.show()));
        small_label(L_LAST, 3, 18, s.width - 6, &last_text);
        let goal_text = goal.as_ref().filter(|g| !g.sets.is_empty()).map_or(String::new(), |g| format!("Goal: {}", g.show()));
        small_label(L_GOAL, 3, 18 + Font::Small.height() + 1, s.width - 6, &goal_text);
        let fh = Font::Std.height() + 2;
        let row = bottom() - fh - 6;
        let top = 20 + 2 * (Font::Small.height() + 1);
        let _ = ctl::add(S_LIST, Ctl::List, Rect::new(0, top, s.width, row - fh - 8 - top), "", 0);
        let _ = ctl::set_style(S_LIST, style::LIST_COLUMNS);
        let _ = ctl::set_row_menu(S_LIST, &["Delete"]);
        // the kind, then the set's fields and Add Set
        let names: Vec<&str> = KINDS.iter().map(|(_, n)| *n).collect();
        let k = KINDS.iter().position(|(k, _)| *k == self.kind).unwrap_or(0);
        let _ = ctl::add(P_KIND, Ctl::Popup, Rect::new(2, row - fh - 4, 120, fh), names[k], 0);
        let _ = ctl::set_items(P_KIND, &names);
        let _ = ctl::set_value(P_KIND, k as i32);
        let fill = next.filter(|n| n.kind() == self.kind);
        let unit_d = if imperial() { "mi" } else { "km" };
        let (a_w, a_label, a_text, b) = match self.kind {
            Kind::Weight => (
                44,
                weight_unit().to_string() + " ×",
                fill.and_then(|n| n.weight).map_or(String::new(), tenths),
                Some(("reps", fill.and_then(|n| n.reps).map_or(String::new(), |r| r.to_string()))),
            ),
            Kind::Reps => (44, "reps".to_string(), fill.and_then(|n| n.reps).map_or(String::new(), |r| r.to_string()), None),
            Kind::Time => (52, "m:ss".to_string(), fill.and_then(|n| n.secs).map_or(String::new(), clock), None),
            Kind::Distance => (
                44,
                unit_d.to_string() + " in",
                fill.and_then(|n| n.dist).map_or(String::new(), hundredths),
                Some(("m:ss", fill.and_then(|n| n.secs).map_or(String::new(), clock))),
            ),
        };
        let mut x = 4;
        let num = if self.kind == Kind::Time { 0 } else { flags::NUMBER };
        let _ = ctl::field(F_A, Rect::new(x, row, a_w, fh), 8, &a_text, num);
        x += a_w + 3;
        let lw = pda::text_width(Font::Std, &a_label) + 2;
        let _ = ctl::add(L_A, Ctl::Label, Rect::new(x, row, lw, fh), &a_label, 0);
        x += lw + 3;
        if let Some((lab, text)) = b {
            let bw = if self.kind == Kind::Distance { 52 } else { 34 };
            let fl = if self.kind == Kind::Distance { 0 } else { flags::NUMBER };
            let _ = ctl::field(F_B, Rect::new(x, row, bw, fh), 8, &text, fl);
            x += bw + 3;
            if self.kind == Kind::Weight {
                let lw = pda::text_width(Font::Std, lab) + 2;
                let _ = ctl::add(L_B, Ctl::Label, Rect::new(x, row, lw, fh), lab, 0);
            }
        }
        let _ = ctl::set_words(F_A, false);
        let _ = ctl::set_words(F_B, false);
        let aw = pda::text_width(Font::Std, "Add Set") + 14;
        let _ = ctl::add(B_SET, Ctl::Button, Rect::new(s.width - aw - 2, row - 1, aw, fh + 2), "Add Set", 0);
        let _ = ctl::set_style(B_SET, style::BUTTON_DEFAULT);
        let mut bx = button(B_EDONE, 1, "Done") + 5;
        bx += button(B_REST, bx, "Rest") + 5;
        let _ = ctl::add(COUNT, Ctl::Countdown, Rect::new(bx, bottom() + 3, 40, Font::Std.height() + 2), "", 0);
        let _ = ctl::set_value(COUNT, rest_secs() as i32);
        self.status_label(bx + 44);
        pda::form_draw();
        self.fill_sets();
        let _ = ctl::focus(F_A);
    }

    fn fill_sets(&mut self) {
        let Screen::Exercise(i, e) = self.screen else { return };
        let entry = &self.log.workouts[i].entries[e];
        let items: Vec<String> = entry.sets.iter().enumerate().map(|(k, s)| format!("Set {}\t{}", k + 1, s.show())).collect();
        let _ = ctl::set_items(S_LIST, &items);
        ctl::draw(S_LIST);
    }

    /// The set in the fields, or why not.
    fn read_set(&self) -> Result<Set, &'static str> {
        let a = ctl::field_text(F_A);
        let b = ctl::field_text(F_B);
        let (a, b) = (a.trim(), b.trim());
        let set = match self.kind {
            Kind::Weight => Set {
                weight: Some(parse_tenths(a).ok_or("Give the weight.")?),
                reps: Some(b.parse::<u32>().ok().filter(|r| *r > 0 && *r < 10_000).ok_or("Give the reps.")?),
                ..Set::default()
            },
            Kind::Reps => Set { reps: Some(a.parse::<u32>().ok().filter(|r| *r > 0 && *r < 10_000).ok_or("Give the reps.")?), ..Set::default() },
            Kind::Time => Set { secs: Some(parse_secs(a).ok_or("Give the time, as 1:30 or 45s.")?), ..Set::default() },
            Kind::Distance => {
                let text = format!("{}{}", a, if imperial() { "mi" } else { "km" });
                let mut s = Set::parse(&text).filter(|s| s.dist.is_some()).ok_or("Give the distance.")?;
                if !b.is_empty() {
                    s.secs = Some(parse_secs(b).ok_or("Give the time as 18:40, or none.")?);
                }
                s
            }
        };
        Ok(set)
    }

    fn add_set(&mut self) {
        let Screen::Exercise(i, e) = self.screen else { return };
        let set = match self.read_set() {
            Ok(s) => s,
            Err(why) => return dialog::status(Some(why), 0),
        };
        self.log.workouts[i].entries[e].sets.push(set);
        self.save();
        // the next set filled in, and the rest timer going
        self.show_exercise(i, e);
        self.rest(true);
    }

    fn rest(&mut self, on: bool) {
        self.resting = on;
        let _ = ctl::set_value(COUNT, rest_secs() as i32);
        let _ = ctl::set_running(COUNT, on);
        ctl::draw(COUNT);
        self.status(if on { "Resting" } else { "" });
    }

    // ---- The routines ----

    fn show_routines(&mut self) {
        self.screen = Screen::Routines;
        ctl::clear();
        let s = pda::screen();
        pda::title("Routines");
        let _ = ctl::add(R_LIST, Ctl::List, Rect::new(0, 18, s.width, bottom() - 20), "", 0);
        let _ = ctl::set_style(R_LIST, style::LIST_COLUMNS);
        let _ = ctl::set_row_menu(R_LIST, &["Edit...", "Delete..."]);
        let _ = ctl::add(INFO, Ctl::TextView, Rect::new(8, 22, s.width - 16, bottom() - 26), "", 0);
        let x = button(B_RDONE, 1, "Done") + 5;
        button(B_NEW, x, "New");
        pda::form_draw();
        self.fill_routines();
    }

    fn fill_routines(&mut self) {
        let items: Vec<String> = self.routines.iter().map(|r| format!("{}\t{}", r.name, plural(r.entries.len(), "exercise"))).collect();
        let _ = ctl::set_items(R_LIST, &items);
        let empty = items.is_empty();
        let _ = ctl::show(R_LIST, !empty);
        let _ = ctl::show(INFO, empty);
        if empty {
            let _ = ctl::set_long_text(INFO, "**No routines yet.**\n\nTap New: give it a name, then an exercise a line with the sets to aim for, such as\\\nSquat: 80x5 80x5 80x5\\\nPlank: 1:00 1:00");
        }
        ctl::draw(R_LIST);
        ctl::draw(INFO);
    }

    fn show_routine(&mut self, r: Option<usize>) {
        let routine = r.and_then(|i| self.routines.get(i)).cloned().unwrap_or_default();
        self.screen = Screen::Routine(r);
        ctl::clear();
        let s = pda::screen();
        pda::title(if r.is_some() { "Edit Routine" } else { "New Routine" });
        let fh = Font::Std.height() + 2;
        let lw = pda::text_width(Font::Bold, "Name:") + 6;
        let _ = ctl::add(L_NAME, Ctl::Label, Rect::new(2, 20, lw, fh), "Name:", flags::RIGHT);
        let _ = ctl::set_font(L_NAME, Font::Bold);
        let _ = ctl::field(F_NAME, Rect::new(lw + 6, 20, s.width - lw - 10, fh), 40, &routine.name, 0);
        let help = 2 * (Font::Small.height() + 1);
        let top = 20 + fh + 6;
        let _ = ctl::field(F_BODY, Rect::new(4, top, s.width - 8, bottom() - top - help - 6), 1500, &routine.body(), flags::MULTILINE);
        let _ = ctl::set_words(F_BODY, false); // "45s" is no word to finish
        let y = bottom() - help - 2;
        small_label(L_HELP, 4, y, s.width - 8, "Each line an exercise and its sets, such as");
        small_label(L_HELP2, 4, y + help / 2, s.width - 8, "Squat: 80x5 80x5   Dips: x12   Plank: 1:00");
        let x = button(B_OK, 1, "OK") + 5;
        button(B_CANCEL, x, "Cancel");
        let _ = ctl::set_style(B_OK, style::BUTTON_DEFAULT);
        pda::form_draw();
        let _ = ctl::focus(if r.is_some() { F_BODY } else { F_NAME });
    }

    fn finish_routine(&mut self, r: Option<usize>) {
        let name = ctl::field_text(F_NAME).trim().replace(['\n', ':'], " ");
        if name.is_empty() {
            return dialog::status(Some("Give the routine a name."), 0);
        }
        if self.routines.iter().enumerate().any(|(k, x)| Some(k) != r && x.name.eq_ignore_ascii_case(&name)) {
            return dialog::status(Some("There is a routine of that name."), 0);
        }
        let mut routine = Routine { name, entries: Vec::new() };
        let bad = routine.set_body(&ctl::field_text(F_BODY));
        if let Some(line) = bad.first() {
            return dialog::status(Some(&format!("Line {}: sets are like 60x8, x20, 1:30", line)), 0);
        }
        match r {
            Some(i) => self.routines[i] = routine,
            None => self.routines.push(routine),
        }
        self.save_routines();
        self.show_routines();
    }

    // ---- Progress ----

    fn show_progress(&mut self) {
        self.exercises = self.log.exercises();
        if self.exercises.is_empty() {
            return dialog::status(Some("No sets yet: progress shows once some are done."), 0);
        }
        self.shown = self.shown.min(self.exercises.len() - 1);
        self.screen = Screen::Progress;
        ctl::clear();
        let s = pda::screen();
        pda::title("Progress");
        let fh = Font::Std.height() + 2;
        let _ = ctl::add(P_EX, Ctl::Popup, Rect::new(2, 18, s.width - 4, fh), &self.exercises[self.shown], 0);
        let _ = ctl::set_items(P_EX, &self.exercises);
        let _ = ctl::set_value(P_EX, self.shown as i32);
        let top = CHART_TOP + CHART_H + Font::Small.height() + 6;
        let _ = ctl::add(VIEW, Ctl::TextView, Rect::new(4, top, s.width - 8, bottom() - top - 2), "", 0);
        button(B_PDONE, 1, "Done");
        pda::form_draw();
        self.fill_progress();
    }

    /// A score in words: "75 kg", "20 reps", "1:30", "5 km".
    fn score_text(&self, kind: Kind, v: i64) -> String {
        match kind {
            Kind::Weight => format!("{} {}", tenths(v as i32), weight_unit()),
            Kind::Reps => plural(v as usize, "rep"),
            Kind::Time => clock(v as u32),
            Kind::Distance => format!("{} {}", hundredths(v as u32), if imperial() { "mi" } else { "km" }),
        }
    }

    fn fill_progress(&mut self) {
        let Some(name) = self.exercises.get(self.shown).cloned() else { return };
        let p = self.log.progress(&name);
        let para = |lines: &[String]| -> String { format!("{}\n\n", lines.join("\\\n")) };
        let mut text = String::new();
        if let (Some(best), Some(last)) = (p.iter().max_by_key(|(_, s)| s.score()), p.last()) {
            let kind = last.1.kind();
            let mut lines = Vec::new();
            let day = |d: i32| format_time(Form::MonthDay, d as i64 * 86400);
            lines.push(format!("**Best:** {} on {}", best.1.show(), day(best.0)));
            if kind == Kind::Weight && best.1.reps.unwrap_or(1) > 1 {
                lines.push(format!("About {} for one lift", self.score_text(kind, best.1.score())));
            }
            lines.push(format!("**Last:** {} on {}", last.1.show(), day(last.0)));
            lines.push(format!("Done {}", plural(p.len(), "time")));
            text.push_str(&para(&lines));
        }
        let _ = ctl::set_long_text(VIEW, &text);
        ctl::draw(VIEW);
        self.draw_progress();
    }

    fn draw_progress(&self) {
        if self.screen != Screen::Progress {
            return;
        }
        let Some(name) = self.exercises.get(self.shown) else { return };
        let s = pda::screen();
        let p = self.log.progress(name);
        pda::fill_rect(0, CHART_TOP - 2, s.width, CHART_H + Font::Small.height() + 6, Color::BG);
        let Some(kind) = p.last().map(|(_, s)| s.kind()) else { return };
        // the last twelve workouts with it, of its latest kind
        let pts: Vec<(i32, i64)> = p.iter().filter(|(_, s)| s.kind() == kind).map(|(d, s)| (*d, s.score())).collect();
        let pts = &pts[pts.len().saturating_sub(12)..];
        let min = pts.iter().map(|p| p.1).min().unwrap_or(0);
        let max = pts.iter().map(|p| p.1).max().unwrap_or(1);
        // some room above and below the points
        let (lo, hi) = if max == min { (min - min / 10 - 1, max + max / 10 + 1) } else { (min - (max - min) / 8, max + (max - min) / 8) };
        let (top_t, low_t) = (self.score_text(kind, max), self.score_text(kind, min));
        let lw = 4 + pda::text_width(Font::Small, &top_t).max(pda::text_width(Font::Small, &low_t));
        let (x0, y0, w, h) = (lw + 2, CHART_TOP + 4, s.width - lw - 8, CHART_H - 8);
        pda::rect(x0 - 1, y0 - 1, w + 2, h + 2, Color::FRAME);
        let sh = Font::Small.height();
        let n = pts.len() as i32;
        let xpos = |k: i32| if n <= 1 { x0 + w / 2 } else { x0 + 4 + k * (w - 8) / (n - 1) };
        let ypos = |v: i64| y0 + h - 3 - ((v - lo) * (h - 6) as i64 / (hi - lo).max(1)) as i32;
        // the best and the lowest by their height
        pda::text(Font::Small, 2, ypos(max) - sh / 2, &top_t, Color::TEXT);
        if max != min {
            pda::text(Font::Small, 2, (ypos(min) - sh / 2).max(ypos(max) + sh / 2 + 1), &low_t, Color::TEXT);
        }
        let ink = if pda::color_mode() { Color::BLUE } else { Color::TEXT };
        for k in 0..n {
            let (x, y) = (xpos(k), ypos(pts[k as usize].1));
            if k > 0 {
                let (px, py) = (xpos(k - 1), ypos(pts[k as usize - 1].1));
                pda::line(px, py, x, y, ink);
                pda::line(px, py - 1, x, y - 1, ink);
            }
            pda::fill_circle(x, y, 2, ink);
        }
        // the first and last days under the chart
        let day = |d: i32| {
            let (_, m, dd) = civil(d);
            format!("{}/{}", m, dd)
        };
        if let (Some(first), Some(last)) = (pts.first(), pts.last()) {
            pda::text(Font::Small, x0, y0 + h + 3, &day(first.0), Color::TEXT);
            if n > 1 {
                let t = day(last.0);
                pda::text(Font::Small, x0 + w - pda::text_width(Font::Small, &t), y0 + h + 3, &t, Color::TEXT);
            }
        }
    }

    // ---- Events ----

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen.clone(), id) {
            (Screen::Log, B_START) => self.start(),
            (Screen::Log, B_ROUTINES) => self.show_routines(),
            (Screen::Log, B_PROGRESS) => self.show_progress(),
            (Screen::Log, LIST) => {
                if let Some(&i) = usize::try_from(value).ok().and_then(|v| self.rows.get(v)) {
                    self.show_workout(i);
                }
            }
            (Screen::Workout(i), B_WDONE) => self.finish_workout(i),
            (Screen::Workout(i), B_ADD) => self.add_exercise(i),
            (Screen::Workout(i), B_NOTE) => self.edit_note(i),
            (Screen::Workout(i), W_LIST) if value >= 0 => self.show_exercise(i, value as usize),
            (Screen::Exercise(i, _), B_EDONE) => self.show_workout(i),
            (Screen::Exercise(..), B_SET) => self.add_set(),
            (Screen::Exercise(..), B_REST) => self.rest(!self.resting),
            (Screen::Exercise(..), COUNT) if value == 0 => {
                self.resting = false;
                pda::sound(Sound::Message);
                self.status("Rest over");
            }
            (Screen::Exercise(i, e), P_KIND) => {
                if let Some((k, _)) = usize::try_from(value).ok().and_then(|v| KINDS.get(v)) {
                    self.kind = *k;
                    self.show_exercise(i, e);
                }
            }
            (Screen::Routines, B_RDONE) => self.show_log(),
            (Screen::Routines, B_NEW) => self.show_routine(None),
            (Screen::Routines, R_LIST) if value >= 0 => self.show_routine(Some(value as usize)),
            (Screen::Routine(r), B_OK) => self.finish_routine(r),
            (Screen::Routine(_), B_CANCEL) => self.show_routines(),
            (Screen::Progress, B_PDONE) => self.show_log(),
            (Screen::Progress, P_EX) if value >= 0 => {
                self.shown = value as usize;
                self.fill_progress();
            }
            _ => {}
        }
    }

    fn row_menu(&mut self, list: u16, row: i32, item: i32) {
        let Ok(row) = usize::try_from(row) else { return };
        match (self.screen.clone(), list) {
            (Screen::Log, LIST) => {
                let Some(&i) = self.rows.get(row) else { return };
                if item == 0 {
                    self.show_workout(i);
                } else {
                    self.delete_workout(i);
                }
            }
            (Screen::Workout(i), W_LIST) => {
                if item == 0 {
                    self.show_exercise(i, row);
                } else if row < self.log.workouts[i].entries.len() {
                    self.log.workouts[i].entries.remove(row);
                    self.save();
                    self.fill_workout();
                }
            }
            (Screen::Exercise(i, e), S_LIST) => {
                let sets = &mut self.log.workouts[i].entries[e].sets;
                if row < sets.len() {
                    sets.remove(row);
                    self.save();
                    self.show_exercise(i, e);
                }
            }
            (Screen::Routines, R_LIST) => {
                if item == 0 {
                    self.show_routine(Some(row));
                } else if let Some(r) = self.routines.get(row) {
                    let q = format!("Delete the routine {}? Workouts done with it stay.", r.name);
                    if pda::alert(AlertKind::Confirm, "Delete Routine", &q, "Delete|Cancel") == Some(0) {
                        self.routines.remove(row);
                        self.save_routines();
                        self.fill_routines();
                    }
                }
            }
            _ => {}
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            MN_START => {
                self.show_log();
                self.start();
            }
            MN_ROUTINES => self.show_routines(),
            MN_PROGRESS => self.show_progress(),
            MN_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Workouts",
                    "Workouts 1.0\nA training log: routines, each set as you go, a rest timer and progress. The units and the rest time are in Settings > App Settings.",
                    "OK",
                );
            }
            _ => {}
        }
    }
}

impl App for Workouts {
    fn start() -> Self {
        let log = Log::parse(&pda::fs::read_to_string("workouts.txt").unwrap_or_default());
        let routines = parse_routines(&pda::fs::read_to_string("routines.txt").unwrap_or_default());
        let mut w = Workouts { screen: Screen::Log, log, routines, rows: Vec::new(), kind: Kind::Weight, exercises: Vec::new(), shown: 0, resting: false };
        for (menu, id, label, key) in [
            ("Workouts", MN_START, "Start Workout...", Some('S')),
            ("Workouts", MN_ROUTINES, "Routines", Some('R')),
            ("Workouts", MN_PROGRESS, "Progress", Some('P')),
            ("Options", MN_ABOUT, "About Workouts", None),
        ] {
            let _ = pda::menu::add(menu, id, label, key);
        }
        w.show_log();
        w
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::RowMenu { id, row, item, .. } => self.row_menu(id, row, item),
            Event::Menu(id) => self.menu(id),
            Event::Redraw => self.draw_progress(),
            _ => {}
        }
    }
}

pda::app!(Workouts);
