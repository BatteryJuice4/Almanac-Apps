//! Inventory: the things kept at home, in a workshop or a small shop: how many, where, what
//! they are worth, their warranties, and what is running low.
//!
//! Screens: the list (a search line and a view: everything, running low, warranties, or one
//! place; hold a row to use one, add one, edit or delete; with a camera, Scan finds a thing by
//! its barcode, or starts a new one with it), an item's editor, and a report
//! (worth by place, running low, warranties) whose Shopping List adds the running-low items to
//! To Do. The list is `items.csv` in the app's folder, kept by `crates/stocklist`; a
//! spreadsheet opens it, and Almanac Desktop syncs it.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, flags, style, Kind as Ctl, Rect};
use pda::dialog;
use pda::{feature, Feature};
use pda::records::{self, Kind as RecKind};
use pda::scan::{self, Want};
use pda::time::{format as format_time, Form};
use pda::{AlertKind, App, Event, Font};
use stocklist::{
    barcode_key, civil, day_of, money, parse_money, parse_quantity, plain_money, warranty_words, Inventory, Item, View,
    WARRANTY_PAST,
};

// the list
const SEARCH: u16 = 1;
const P_VIEW: u16 = 2;
const LIST: u16 = 3;
const B_NEW: u16 = 4;
const B_REPORT: u16 = 5;
const STATUS: u16 = 6;
const INFO: u16 = 7;
const B_SCAN: u16 = 8;
// the editor: labels at id + 50
const F_NAME: u16 = 10;
const F_QTY: u16 = 11;
const B_LESS: u16 = 12;
const B_MORE: u16 = 13;
const F_LOW: u16 = 14;
const F_PLACE: u16 = 15;
const F_CAT: u16 = 16;
const F_VALUE: u16 = 17;
const C_BOUGHT: u16 = 18;
const D_BOUGHT: u16 = 19;
const C_WARRANTY: u16 = 20;
const D_WARRANTY: u16 = 21;
const F_SERIAL: u16 = 22;
const F_NOTE: u16 = 23;
const B_OK: u16 = 24;
const B_CANCEL: u16 = 25;
const B_DELETE: u16 = 26;
const L_EACH: u16 = 27;
const F_CODE: u16 = 28;
const B_SCAN_CODE: u16 = 29;
const LABELS: u16 = 50;
// the report
const VIEW: u16 = 40;
const B_DONE: u16 = 41;
const B_SHOP: u16 = 42;

const MN_NEW: u16 = 1;
const MN_REPORT: u16 = 2;
const MN_ABOUT: u16 = 3;
const MN_SCAN: u16 = 4;

/// The view popup's first rows; the places follow.
const VIEWS: [&str; 3] = ["All", "Running low", "Warranties"];
const ROW_MENU: [&str; 4] = ["Use One", "Add One", "Edit...", "Delete..."];

#[derive(Clone, PartialEq)]
enum Screen {
    List,
    Edit(Option<usize>),
    Report,
}

struct Inv {
    screen: Screen,
    inv: Inventory,
    view: View,
    query: String,
    /// The list's rows: items by their places.
    rows: Vec<usize>,
    places: Vec<String>,
    /// Whether the list showed nothing when last filled (None: a new form).
    shown_empty: Option<bool>,
}

fn has_camera() -> bool {
    feature(Feature::Camera).is_some()
}

fn today() -> i32 {
    pda::time::now().div_euclid(86400) as i32
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Ctl::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

fn plural(n: i64, one: &str) -> String {
    format!("{} {}{}", n, one, if n == 1 { "" } else { "s" })
}

fn day_text(d: i32) -> String {
    format_time(Form::Date, d as i64 * 86400)
}

fn set_day(id: u16, d: i32) {
    let (y, m, dd) = civil(d);
    let _ = ctl::set_date(id, y, m as i32, dd as i32);
}

fn get_day(id: u16) -> Option<i32> {
    ctl::date(id).ok().map(|(y, m, d)| day_of(y, m as u32, d as u32))
}

impl Inv {
    fn save(&self) {
        let _ = pda::fs::write("items.csv", self.inv.to_text());
    }

    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    // ---- The list ----

    fn show_list(&mut self) {
        self.screen = Screen::List;
        ctl::clear();
        let s = pda::screen();
        pda::title("Inventory");
        let fh = Font::Std.height() + 2;
        let pw = 96;
        let _ = ctl::field(SEARCH, Rect::new(3, 20, s.width - pw - 10, fh), 40, &self.query, 0);
        let _ = ctl::set_style(SEARCH, style::FIELD_SEARCH);
        let _ = ctl::set_hint(SEARCH, "Find");
        let _ = ctl::set_words(SEARCH, false);
        self.places = self.inv.places();
        let mut items: Vec<String> = VIEWS.iter().map(|v| v.to_string()).collect();
        items.extend(self.places.iter().cloned());
        let sel = match &self.view {
            View::All => 0,
            View::Low => 1,
            View::Warranty => 2,
            View::Place(p) => self.places.iter().position(|x| x == p).map_or(0, |k| k + 3),
            View::Category(_) => 0,
        };
        if sel == 0 {
            self.view = View::All;
        }
        let _ = ctl::add(P_VIEW, Ctl::Popup, Rect::new(s.width - pw - 2, 20, pw, fh), &items[sel], flags::RIGHT);
        let _ = ctl::set_items(P_VIEW, &items);
        let _ = ctl::set_value(P_VIEW, sel as i32);
        let top = 20 + fh + 4;
        let _ = ctl::add(LIST, Ctl::List, Rect::new(0, top, s.width, bottom() - top - 2), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let _ = ctl::set_row_menu(LIST, &ROW_MENU);
        let _ = ctl::add(INFO, Ctl::TextView, Rect::new(8, top + 4, s.width - 16, bottom() - top - 8), "", 0);
        let mut x = button(B_NEW, 1, "New") + 5;
        x += button(B_REPORT, x, "Report") + 5;
        if has_camera() {
            x += button(B_SCAN, x, "Scan") + 5;
        }
        x -= 5;
        let _ = ctl::add(STATUS, Ctl::Label, Rect::new(x + 6, bottom() + 4, s.width - x - 8, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
        let _ = ctl::set_style(STATUS, style::LABEL_MIDDLE);
        self.shown_empty = None;
        pda::form_draw();
        self.fill_list();
    }

    fn fill_list(&mut self) {
        let t = today();
        self.rows = self.inv.shown(&self.view, &self.query, t);
        let items: Vec<String> = self
            .rows
            .iter()
            .map(|&k| {
                let i = &self.inv.items[k];
                let right = match &self.view {
                    View::Warranty => match (i.warranty, i.warranty_left(t)) {
                        (Some(w), Some(d)) if d > 90 => format!("until {}", day_text(w)),
                        (_, d) => d.map(warranty_words).unwrap_or_default(),
                    },
                    View::Place(_) | View::Low if i.is_low() && self.view != View::Low => format!("{} (low)", i.quantity),
                    View::Place(_) | View::Low => i.quantity.to_string(),
                    _ => {
                        let q = if i.is_low() { format!("{} (low)", i.quantity) } else { i.quantity.to_string() };
                        if i.place.is_empty() {
                            q
                        } else {
                            format!("{}  {}", i.place, q)
                        }
                    }
                };
                format!("{}\t{}", i.name, right)
            })
            .collect();
        let _ = ctl::set_items(LIST, &items);
        let empty = items.is_empty();
        let _ = ctl::show(LIST, !empty);
        let _ = ctl::show(INFO, empty);
        // a hidden list leaves its frame: the form drawn again when it comes or goes
        let redraw = self.shown_empty != Some(empty);
        self.shown_empty = Some(empty);
        if empty {
            let text = if self.inv.items.is_empty() {
                "**Nothing here yet.**\n\nTap New for each thing to keep track of: how many there are, where they are kept, what one is worth, its warranty.\n\nGive a thing a number to be **low at**, and it shows when it is running low; Report's Shopping List adds those to To Do."
            } else if !self.query.trim().is_empty() {
                "Nothing matches."
            } else {
                match self.view {
                    View::Low => "Nothing is running low.",
                    View::Warranty => "No warranties are running.",
                    _ => "Nothing here.",
                }
            };
            let _ = ctl::set_long_text(INFO, text);
        }
        if redraw {
            pda::form_draw();
        } else {
            ctl::draw(LIST);
            ctl::draw(INFO);
        }
        if self.inv.items.is_empty() {
            return self.status("");
        }
        let worth: i64 = self.rows.iter().map(|&k| self.inv.items[k].worth()).sum();
        let n = plural(self.rows.len() as i64, "thing");
        self.status(&if worth > 0 { format!("{}, {}", n, money(worth)) } else { n });
    }

    fn set_view(&mut self, k: usize) {
        self.view = match k {
            0 => View::All,
            1 => View::Low,
            2 => View::Warranty,
            k => self.places.get(k - 3).map_or(View::All, |p| View::Place(p.clone())),
        };
        self.fill_list();
    }

    fn change_by(&mut self, k: usize, by: i32) {
        let i = &mut self.inv.items[k];
        if by < 0 && i.quantity == 0 {
            return dialog::status(Some("There are none left."), 0);
        }
        i.quantity = (i.quantity + by).clamp(0, 9_999_999);
        let msg = if i.is_low() && by < 0 { format!("{}: {} left, running low", i.name, i.quantity) } else { format!("{}: {}", i.name, i.quantity) };
        self.save();
        self.fill_list();
        dialog::status(Some(&msg), 1500);
    }

    fn delete(&mut self, k: usize) {
        let q = format!("Delete {}?", self.inv.items[k].name);
        if pda::alert(AlertKind::Confirm, "Delete", &q, "Delete|Cancel") == Some(0) {
            self.inv.items.remove(k);
            self.save();
            self.show_list();
        }
    }

    /// A barcode read: the thing with it opened; several shown by a search; none: a new
    /// thing with it, if the user wants.
    fn scan_find(&mut self) {
        let code = match scan::code("Scan Barcode", Want::Product) {
            Ok(Some(c)) => barcode_key(&c.text),
            Ok(None) => return,
            Err(pda::Error::NotFound) => return dialog::status(Some("There is no camera here."), 0),
            Err(_) => return dialog::status(Some("The camera could not be used."), 0),
        };
        let found = self.inv.with_barcode(&code);
        match found.len() {
            1 => self.show_edit(Some(found[0])),
            0 => {
                let q = format!("No thing has the barcode {}. Add one with it?", code);
                if pda::alert(AlertKind::Confirm, "Scan", &q, "New Thing|Cancel") == Some(0) {
                    self.show_edit_with(None, &code);
                }
            }
            _ => {
                self.query = code;
                self.view = View::All;
                self.show_list();
            }
        }
    }

    // ---- The editor ----

    fn show_edit(&mut self, k: Option<usize>) {
        self.show_edit_with(k, "");
    }

    /// The editor for item `k` (None: a new one, with `code` as its barcode).
    fn show_edit_with(&mut self, k: Option<usize>, code: &str) {
        let item = match k {
            Some(k) => self.inv.items[k].clone(),
            None => Item {
                quantity: 1,
                place: if let View::Place(p) = &self.view { p.clone() } else { String::new() },
                barcode: code.to_string(),
                ..Item::default()
            },
        };
        self.screen = Screen::Edit(k);
        ctl::clear();
        let s = pda::screen();
        pda::title(if k.is_some() { "Edit" } else { "New Thing" });
        let fh = Font::Std.height() + 2;
        // ten rows: closer together when the app area is short
        let step = (fh + 4).min((bottom() - 22) / 10).max(fh + 1);
        let lw = pda::text_width(Font::Bold, "Warranty:") + 4;
        let fx = lw + 6;
        let fw = s.width - fx - 4;
        let mut y = 20;
        let label = |id: u16, y: i32, text: &str| {
            let _ = ctl::add(id + LABELS, Ctl::Label, Rect::new(2, y, lw, fh), text, flags::RIGHT);
            let _ = ctl::set_font(id + LABELS, Font::Bold);
        };
        label(F_NAME, y, "Name:");
        let _ = ctl::field(F_NAME, Rect::new(fx, y, fw, fh), 60, &item.name, 0);
        y += step;
        label(F_QTY, y, "How many:");
        let _ = ctl::field(F_QTY, Rect::new(fx, y, 40, fh), 7, &item.quantity.to_string(), flags::NUMBER);
        let _ = ctl::add(B_LESS, Ctl::Repeat, Rect::new(fx + 44, y - 1, 16, fh + 2), "-", 0);
        let _ = ctl::add(B_MORE, Ctl::Repeat, Rect::new(fx + 62, y - 1, 16, fh + 2), "+", 0);
        let lx = fx + 84;
        let llw = pda::text_width(Font::Bold, "Low at:") + 2;
        let _ = ctl::add(F_LOW + LABELS, Ctl::Label, Rect::new(lx, y, llw, fh), "Low at:", 0);
        let _ = ctl::set_font(F_LOW + LABELS, Font::Bold);
        let low = item.low.map_or(String::new(), |l| l.to_string());
        let _ = ctl::field(F_LOW, Rect::new(lx + llw + 4, y, s.width - lx - llw - 8, fh), 7, &low, flags::NUMBER);
        y += step;
        label(F_PLACE, y, "Place:");
        let _ = ctl::field(F_PLACE, Rect::new(fx, y, fw, fh), 40, &item.place, 0);
        let _ = ctl::set_style(F_PLACE, style::FIELD_COMBO);
        let _ = ctl::set_items(F_PLACE, &self.inv.places());
        y += step;
        label(F_CAT, y, "Kind:");
        let _ = ctl::field(F_CAT, Rect::new(fx, y, fw, fh), 40, &item.category, 0);
        let _ = ctl::set_style(F_CAT, style::FIELD_COMBO);
        let _ = ctl::set_items(F_CAT, &self.inv.categories());
        y += step;
        label(F_VALUE, y, "Worth:");
        let value = item.value.map_or(String::new(), plain_money);
        let _ = ctl::field(F_VALUE, Rect::new(fx, y, 64, fh), 14, &value, flags::NUMBER);
        let _ = ctl::add(L_EACH, Ctl::Label, Rect::new(fx + 68, y, 40, fh), "each", 0);
        y += step;
        for (c, d, text, day) in [(C_BOUGHT, D_BOUGHT, "Bought:", item.bought), (C_WARRANTY, D_WARRANTY, "Warranty:", item.warranty)] {
            label(c, y, text);
            let _ = ctl::add(c, Ctl::Check, Rect::new(fx, y, 22, fh), "", 0);
            let _ = ctl::set_value(c, day.is_some() as i32);
            let _ = ctl::add(d, Ctl::Date, Rect::new(fx + 26, y, 110, fh), "", 0);
            set_day(d, day.unwrap_or_else(today));
            let _ = ctl::show(d, day.is_some());
            y += step;
        }
        label(F_SERIAL, y, "Serial:");
        let _ = ctl::field(F_SERIAL, Rect::new(fx, y, fw, fh), 40, &item.serial, 0);
        y += step;
        label(F_NOTE, y, "Note:");
        let _ = ctl::field(F_NOTE, Rect::new(fx, y, fw, fh), 120, &item.note, 0);
        y += step;
        label(F_CODE, y, "Barcode:");
        let mut cw = fw;
        if has_camera() {
            let bw = pda::text_width(Font::Std, "Scan") + 14;
            cw -= bw + 4;
            let _ = ctl::add(B_SCAN_CODE, Ctl::Button, Rect::new(fx + cw + 4, y - 1, bw, fh + 1), "Scan", 0);
        }
        let _ = ctl::field(F_CODE, Rect::new(fx, y, cw, fh), 14, &item.barcode, flags::NUMBER);
        for f in [F_QTY, F_LOW, F_VALUE, F_SERIAL, F_CODE] {
            let _ = ctl::set_words(f, false);
        }
        let mut x = button(B_OK, 1, "OK") + 5;
        x += button(B_CANCEL, x, "Cancel") + 5;
        if k.is_some() {
            button(B_DELETE, x, "Delete...");
        }
        let _ = ctl::set_style(B_OK, style::BUTTON_DEFAULT);
        pda::form_draw();
        let _ = ctl::focus(F_NAME);
    }

    fn show_date(&self, id: u16, on: bool) {
        let _ = ctl::show(id, on);
        if on {
            ctl::draw(id);
        } else {
            pda::form_draw();
        }
    }

    fn step_quantity(&mut self, by: i32) {
        let q = parse_quantity(&ctl::field_text(F_QTY)).unwrap_or(0);
        let q = (q + by).clamp(0, 9_999_999);
        let _ = ctl::set_text(F_QTY, &q.to_string());
        ctl::draw(F_QTY);
    }

    /// Scan in the editor: the barcode read into its field.
    fn scan_into_field(&mut self) {
        match scan::code("Scan Barcode", Want::Product) {
            Ok(Some(c)) => {
                let code = barcode_key(&c.text);
                let _ = ctl::set_text(F_CODE, &code);
                ctl::draw(F_CODE);
                let me = match self.screen {
                    Screen::Edit(k) => k,
                    _ => None,
                };
                if let Some(&o) = self.inv.with_barcode(&code).iter().find(|&&o| Some(o) != me) {
                    let msg = format!("{} has this barcode too.", self.inv.items[o].name);
                    dialog::status(Some(&msg), 2500);
                }
            }
            Ok(None) => {}
            Err(pda::Error::NotFound) => dialog::status(Some("There is no camera here."), 0),
            Err(_) => dialog::status(Some("The camera could not be used."), 0),
        }
    }

    fn finish_edit(&mut self, k: Option<usize>) {
        let one = |id: u16| ctl::field_text(id).trim().replace(['\n', '\r'], " ");
        let name = one(F_NAME);
        if name.is_empty() {
            return dialog::status(Some("Give it a name."), 0);
        }
        let Some(quantity) = parse_quantity(&one(F_QTY)) else {
            return dialog::status(Some("How many: a whole number."), 0);
        };
        let low = match one(F_LOW) {
            t if t.is_empty() => None,
            t => match parse_quantity(&t) {
                Some(l) => Some(l),
                None => return dialog::status(Some("Low at: a whole number, or none."), 0),
            },
        };
        let value = match one(F_VALUE) {
            t if t.is_empty() => None,
            t => match parse_money(&t) {
                Some(v) => Some(v),
                None => return dialog::status(Some("Worth: an amount such as 12.50"), 0),
            },
        };
        let day = |c: u16, d: u16| if ctl::value(c).unwrap_or(0) != 0 { get_day(d) } else { None };
        let mut item = match k {
            Some(k) => self.inv.items[k].clone(),
            None => Item { id: self.inv.new_id(pda::time::now() as u32), ..Item::default() },
        };
        item.name = name;
        item.quantity = quantity;
        item.low = low;
        item.place = one(F_PLACE);
        item.category = one(F_CAT);
        item.value = value;
        item.bought = day(C_BOUGHT, D_BOUGHT);
        item.warranty = day(C_WARRANTY, D_WARRANTY);
        item.serial = one(F_SERIAL);
        item.note = one(F_NOTE);
        item.barcode = barcode_key(&one(F_CODE));
        let id = item.id.clone();
        match k {
            Some(k) => self.inv.items[k] = item,
            None => self.inv.items.push(item),
        }
        self.inv.sort();
        self.save();
        self.show_list();
        // the item stays in sight: its row chosen
        if let Some(row) = self.inv.find(&id).and_then(|k| self.rows.iter().position(|&r| r == k)) {
            let _ = ctl::set_value(LIST, row as i32);
            ctl::draw(LIST);
        }
    }

    // ---- The report ----

    fn show_report(&mut self) {
        self.screen = Screen::Report;
        ctl::clear();
        let s = pda::screen();
        pda::title("Report");
        let _ = ctl::add(VIEW, Ctl::TextView, Rect::new(4, 20, s.width - 8, bottom() - 22), "", 0);
        let x = button(B_DONE, 1, "Done") + 5;
        if !self.inv.shopping().is_empty() {
            button(B_SHOP, x, "Shopping List");
        }
        let _ = ctl::set_long_text(VIEW, &self.report());
        pda::form_draw();
    }

    fn report(&self) -> String {
        let (all, by) = self.inv.totals();
        let mut out = String::new();
        if all.items == 0 {
            return "Nothing is kept here yet.".to_string();
        }
        let things = |t: &stocklist::Total| {
            let mut s = plural(t.items as i64, "thing");
            if t.pieces == 0 {
                s.push_str(" (none left)");
            } else if t.pieces != t.items as i64 {
                s.push_str(&format!(" ({} pieces)", t.pieces));
            }
            if t.worth > 0 {
                s.push_str(&format!(", {}", money(t.worth)));
            }
            s
        };
        out.push_str(&format!("**Everything:** {}\n\n", things(&all)));
        if !by.is_empty() {
            let lines: Vec<String> = by.iter().map(|(p, t)| format!("{}: {}", p, things(t))).collect();
            out.push_str(&format!("**By place**\\\n{}\n\n", lines.join("\\\n")));
        }
        let low: Vec<String> = self
            .inv
            .items
            .iter()
            .filter(|i| i.is_low())
            .map(|i| format!("{}: {} (low at {})", i.name, i.quantity, i.low.unwrap_or(0)))
            .collect();
        if !low.is_empty() {
            out.push_str(&format!("**Running low**\\\n{}\n\n", low.join("\\\n")));
        }
        let t = today();
        let mut w: Vec<&Item> = self.inv.items.iter().filter(|i| i.warranty_left(t).is_some_and(|d| d >= -WARRANTY_PAST)).collect();
        w.sort_by_key(|i| i.warranty);
        if !w.is_empty() {
            let lines: Vec<String> = w
                .iter()
                .map(|i| format!("{}: {}, {}", i.name, day_text(i.warranty.unwrap_or(t)), warranty_words(i.warranty_left(t).unwrap_or(0))))
                .collect();
            out.push_str(&format!("**Warranties**\\\n{}\n\n", lines.join("\\\n")));
        }
        out
    }

    fn shopping_list(&mut self) {
        let lines = self.inv.shopping();
        let mut added = 0;
        for line in &lines {
            let rec = format!("{{\"text\": {}, \"done\": false}}", json_str(line));
            match records::put(RecKind::Todo, &rec) {
                Ok(_) => added += 1,
                Err(pda::Error::Denied) => {
                    return dialog::status(Some("Not allowed: see the launcher's Info."), 0);
                }
                Err(_) => break,
            }
        }
        let msg = match added {
            0 => "Nothing was added.".to_string(),
            1 => "1 item added to To Do.".to_string(),
            n => format!("{} items added to To Do.", n),
        };
        dialog::status(Some(&msg), 1500);
    }

    // ---- Events ----

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen.clone(), id) {
            (Screen::List, SEARCH) => {
                self.query = ctl::field_text(SEARCH);
                self.fill_list();
            }
            (Screen::List, P_VIEW) if value >= 0 => self.set_view(value as usize),
            (Screen::List, LIST) => {
                if let Some(&k) = usize::try_from(value).ok().and_then(|v| self.rows.get(v)) {
                    self.show_edit(Some(k));
                }
            }
            (Screen::List, B_NEW) => self.show_edit(None),
            (Screen::List, B_REPORT) => self.show_report(),
            (Screen::List, B_SCAN) => self.scan_find(),
            (Screen::Edit(_), B_SCAN_CODE) => self.scan_into_field(),
            (Screen::Edit(_), B_LESS) => self.step_quantity(-1),
            (Screen::Edit(_), B_MORE) => self.step_quantity(1),
            (Screen::Edit(_), C_BOUGHT) => self.show_date(D_BOUGHT, value != 0),
            (Screen::Edit(_), C_WARRANTY) => self.show_date(D_WARRANTY, value != 0),
            (Screen::Edit(k), B_OK) => self.finish_edit(k),
            (Screen::Edit(_), B_CANCEL) => self.show_list(),
            (Screen::Edit(Some(k)), B_DELETE) => self.delete(k),
            (Screen::Report, B_DONE) => self.show_list(),
            (Screen::Report, B_SHOP) => self.shopping_list(),
            _ => {}
        }
    }

    fn row_menu(&mut self, list: u16, row: i32, item: i32) {
        if self.screen != Screen::List || list != LIST {
            return;
        }
        let Some(&k) = usize::try_from(row).ok().and_then(|r| self.rows.get(r)) else { return };
        match item {
            0 => self.change_by(k, -1),
            1 => self.change_by(k, 1),
            2 => self.show_edit(Some(k)),
            _ => self.delete(k),
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            MN_NEW => self.show_edit(None),
            MN_REPORT => self.show_report(),
            MN_SCAN => {
                if self.screen != Screen::List {
                    self.show_list();
                }
                self.scan_find();
            }
            MN_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Inventory",
                    "Inventory 1.1\nThe things you keep: how many, where, their worth and warranties, and what is running low. The list is items.csv in the app's folder.",
                    "OK",
                );
            }
            _ => {}
        }
    }
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl App for Inv {
    fn start() -> Self {
        let mut inv = Inventory::parse(&pda::fs::read_to_string("items.csv").unwrap_or_default());
        inv.sort();
        let mut a = Inv { screen: Screen::List, inv, view: View::All, query: String::new(), rows: Vec::new(), places: Vec::new(), shown_empty: None };
        for (menu, id, label, key) in [
            ("Inventory", MN_NEW, "New Thing", Some('N')),
            ("Inventory", MN_REPORT, "Report", Some('R')),
            ("Inventory", MN_SCAN, "Scan Barcode", Some('S')),
            ("Options", MN_ABOUT, "About Inventory", None),
        ] {
            let _ = pda::menu::add(menu, id, label, key);
        }
        a.show_list();
        a
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::RowMenu { id, row, item, .. } => self.row_menu(id, row, item),
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }
}

pda::app!(Inv);
