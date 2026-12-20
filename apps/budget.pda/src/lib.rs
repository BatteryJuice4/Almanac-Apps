//! Budget: a month's limit for each category of Expenses, and how the month is going.
//!
//! The spending is Expenses' own, read through the records API (revision 63), so nothing is
//! typed twice: an expense added here is an expense in Expenses too. Four screens: the month
//! (everything spent against the limits' total, then a bar for each category with a mark for
//! the share of the month gone), a category (its last six months and this month's expenses),
//! the limits (with suggestions from the last three months, and the day months start) and an
//! expense's editor. The logic and the budget's file are in `crates/budgetbook`.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use budgetbook::{
    amount, categories, civil, day_of, elapsed, history, parse_amount, per_day, round_amount, suggest, summary, total, Budget,
    Expense, Line, Period, CENTS_MAX, PAYMENTS,
};
use pda::ctl::{self, flags, style, Kind, Rect};
use pda::dialog::{self, Input};
use pda::records::{self, Kind as Rec};
use pda::time::{format as format_time, Form};
use pda::spots::{self, Edges, Spot};
use pda::{AlertKind, App, Color, Error, Event, Font, Key};

// the month
const B_PREV: u16 = 1;
const B_MONTH: u16 = 2;
const B_NEXT: u16 = 3;
const SCROLL: u16 = 4;
const B_ADD: u16 = 5;
const B_LIMITS: u16 = 6;
const STATUS: u16 = 7;
const INFO: u16 = 8;
// a category
const C_LIST: u16 = 20;
const B_DONE: u16 = 21;
const B_LIMIT: u16 = 22;
const B_CADD: u16 = 23;
// the limits
const L_LIST: u16 = 30;
const B_LDONE: u16 = 31;
const B_SUGGEST: u16 = 32;
const B_START: u16 = 33;
// the editor
const L_DATE: u16 = 40;
const D_DATE: u16 = 41;
const L_AMOUNT: u16 = 42;
const F_AMOUNT: u16 = 43;
const L_CAT: u16 = 44;
const B_CAT: u16 = 45;
const L_PAY: u16 = 46;
const B_PAY: u16 = 47;
const L_VENDOR: u16 = 48;
const F_VENDOR: u16 = 49;
const L_NOTE: u16 = 50;
const F_NOTE: u16 = 51;
const B_OK: u16 = 52;
const B_CANCEL: u16 = 53;
const B_DELETE: u16 = 54;

const MN_THIS: u16 = 1;
const MN_ADD: u16 = 2;
const MN_LIMITS: u16 = 3;
const MN_START: u16 = 4;
const MN_ABOUT: u16 = 5;

/// The month screen's drawing: the total, then a row for each category.
const TOTAL_TOP: i32 = 36;
const ROWS_TOP: i32 = 64;
const ROW_H: i32 = 26;
/// The category screen's chart.
const CHART_TOP: i32 = 20;
const CHART_H: i32 = 58;
const MONTHS_SHOWN: usize = 6;

#[derive(Clone, PartialEq)]
enum Screen {
    Month,
    Category(String),
    Limits,
    /// An expense: its ID, or None for a new one; and the screen to go back to.
    Edit(Option<String>, Back),
}

#[derive(Clone, Copy, PartialEq)]
enum Back {
    Month,
    Category,
}

/// The expense editor's choices so far (category and payment are buttons).
struct Draft {
    category: String,
    payment: String,
}

struct BudgetApp {
    screen: Screen,
    budget: Budget,
    expenses: Vec<Expense>,
    /// Why the expenses couldn't be read, if they couldn't.
    problem: Option<Error>,
    /// Expenses read (after the first Redraw).
    loaded: bool,
    period: Period,
    lines: Vec<Line>,
    /// The first category row shown on the month screen.
    top: usize,
    /// The category screen's expenses, by their place in `expenses`.
    rows: Vec<usize>,
    /// The limits screen's categories, or the editor's.
    cat_rows: Vec<String>,
    /// The editor's ways of paying.
    pay_rows: Vec<String>,
    draft: Draft,
    /// The category last looked at, to go back to.
    last_cat: String,
}

fn today() -> i32 {
    pda::time::now().div_euclid(86400) as i32
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

fn label(id: u16, x: i32, y: i32, w: i32, text: &str) {
    let _ = ctl::add(id, Kind::Label, Rect::new(x, y, w, Font::Bold.height() + 2), text, flags::RIGHT);
    let _ = ctl::set_font(id, Font::Bold);
}

fn save_budget(b: &Budget) {
    let _ = pda::fs::write("budget.txt", b.to_text());
}

/// The ink for a bar: in color green while within the pace, red when over.
fn bar_ink(over: bool) -> Color {
    if !pda::color_mode() {
        Color::TEXT
    } else if over {
        Color::RED
    } else {
        Color::GREEN
    }
}

/// A bar: `part` of `whole` filled, a gray fill when over (mono: a stripe pattern), and a
/// mark at `pace` (0-1000) when given.
fn draw_bar(x: i32, y: i32, w: i32, h: i32, part: i64, whole: i64, pace: Option<i32>) {
    pda::fill_rect(x, y, w, h, Color::BG);
    pda::rect(x, y, w, h, Color::FRAME);
    let over = whole > 0 && part > whole;
    let fill = if whole <= 0 { 0 } else { ((part.max(0) * (w - 2) as i64) / whole).min((w - 2) as i64) as i32 };
    if fill > 0 {
        pda::fill_rect(x + 1, y + 1, fill, h - 2, bar_ink(over));
        if over && !pda::color_mode() {
            // diagonal gaps say "over" without color
            for i in (0..fill + h).step_by(4) {
                for k in 0..h - 2 {
                    let px = x + 1 + i - k;
                    if px > x && px < x + 1 + fill {
                        pda::pixel(px, y + 1 + k, Color::BG);
                    }
                }
            }
        }
    }
    if let Some(p) = pace {
        if p > 0 && p < 1000 {
            let px = x + 1 + (p * (w - 2)) / 1000;
            pda::line(px, y - 2, px, y + h + 1, Color::TEXT);
        }
    }
}

impl BudgetApp {
    // ---- Reading and writing Expenses ----

    fn load(&mut self) {
        match records::read_all(Rec::Expense) {
            Ok(texts) => {
                self.expenses = texts.iter().filter_map(|t| Expense::parse(t)).collect();
                self.problem = None;
            }
            Err(e) => {
                self.expenses.clear();
                // no card or no file yet is simply no expenses
                self.problem = if e == Error::NotFound { None } else { Some(e) };
            }
        }
        self.lines = summary(&self.budget, &self.expenses, self.period);
    }

    fn problem_text(&self) -> Option<&'static str> {
        match self.problem {
            None => None,
            Some(Error::Denied) => Some(
                "**Budget can't read Expenses.**\n\nIts spending comes from Expenses. To let Budget read it, hold Budget's icon in the launcher, then Info, and allow Records.",
            ),
            Some(Error::Format) => Some("**Expenses' file can't be read.**\n\nOpen Expenses to see what is wrong with it."),
            Some(_) => Some("**Expenses can't be read just now.**"),
        }
    }

    // ---- The month ----

    fn status_label(&self, x: i32) {
        let s = pda::screen();
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, bottom() + 4, s.width - x - 2, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
        let _ = ctl::set_style(STATUS, style::LABEL_MIDDLE);
    }

    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    fn rows_fit(&self) -> usize {
        ((bottom() - 2 - ROWS_TOP) / ROW_H).max(1) as usize
    }

    fn show_month(&mut self) {
        self.screen = Screen::Month;
        ctl::clear();
        let s = pda::screen();
        pda::title("Budget");
        let fh = Font::Std.height() + 2;
        let _ = ctl::add(B_PREV, Kind::Repeat, Rect::new(2, 17, 14, fh), "", 0);
        let _ = ctl::set_style(B_PREV, style::REPEAT_LEFT);
        let _ = ctl::add(B_MONTH, Kind::Button, Rect::new(20, 17, s.width - 40, fh), "", flags::NO_FRAME);
        let _ = ctl::set_font(B_MONTH, Font::Bold);
        let _ = ctl::add(B_NEXT, Kind::Repeat, Rect::new(s.width - 16, 17, 14, fh), "", 0);
        let _ = ctl::set_style(B_NEXT, style::REPEAT_RIGHT);
        let _ = ctl::add(SCROLL, Kind::Scroll, Rect::new(s.width - 7, ROWS_TOP, 7, self.rows_fit() as i32 * ROW_H), "", 0);
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, 38, s.width - 16, bottom() - 42), "", 0);
        let mut x = button(B_ADD, 1, "Add") + 5;
        x += button(B_LIMITS, x, "Limits");
        self.status_label(x + 6);
        pda::form_draw();
        self.fill_month();
    }

    fn fill_month(&mut self) {
        self.lines = summary(&self.budget, &self.expenses, self.period);
        let _ = ctl::set_text(B_MONTH, &self.period.label());
        ctl::draw(B_MONTH);
        if !self.loaded {
            // nothing to show until Expenses is read
            let _ = ctl::show(SCROLL, false);
            let _ = ctl::show(INFO, false);
            return;
        }
        let fit = self.rows_fit();
        let more = self.lines.len().saturating_sub(fit);
        self.top = self.top.min(more);
        let _ = ctl::set_range(SCROLL, 0, more as i32, fit as i32);
        let _ = ctl::set_value(SCROLL, self.top as i32);
        let empty = self.lines.is_empty() || self.problem.is_some();
        let _ = ctl::show(SCROLL, !empty && more > 0);
        let _ = ctl::show(INFO, empty);
        if empty {
            let text = self.problem_text().map(|t| t.to_string()).unwrap_or_else(|| {
                if self.budget.limits.is_empty() {
                    "**No budget yet.**\n\nTap Limits to give categories of Expenses a month's limit: Suggest offers some from what was spent before.\n\nWhat Expenses records is counted here, and an expense added here goes into Expenses.".to_string()
                } else {
                    "Nothing spent this month.".to_string()
                }
            });
            let _ = ctl::set_long_text(INFO, &text);
        }
        ctl::draw(INFO);
        ctl::draw(SCROLL);
        self.draw_month();
        self.month_status();
    }

    fn month_status(&self) {
        if self.problem.is_some() {
            return self.status("");
        }
        if self.budget.limits.is_empty() {
            return self.status("Limits sets some");
        }
        let t = total(&self.lines);
        let (td, p) = (today(), self.period);
        if t.limit > 0 && p.contains(td) {
            let left = t.limit - t.budgeted_spent;
            let days = p.to - td + 1;
            return match per_day(left, p, td) {
                Some(d) => self.status(&format!("{} days left: {} a day", days, amount(d))),
                None => self.status(&format!("{} days left", days)),
            };
        }
        if td > p.to && t.limit > 0 {
            let left = t.limit - t.budgeted_spent;
            return self.status(&if left >= 0 { format!("{} under", amount(left)) } else { format!("{} over", amount(-left)) });
        }
        self.status(&format!("{} expenses", self.lines.iter().map(|l| l.count).sum::<usize>()))
    }

    fn draw_month(&self) {
        if self.screen != Screen::Month || !self.loaded || self.lines.is_empty() || self.problem.is_some() {
            return;
        }
        let s = pda::screen();
        let fit = self.rows_fit();
        let scroll = self.lines.len() > fit;
        let w = s.width - 6 - if scroll { 9 } else { 0 };
        let pace = if self.period.contains(today()) { Some(elapsed(self.period, today())) } else { None };
        // the total
        let t = total(&self.lines);
        pda::fill_rect(0, TOTAL_TOP - 2, s.width, ROWS_TOP - TOTAL_TOP, Color::BG);
        let (left_text, right_text) = if t.limit > 0 {
            let left = t.limit - t.budgeted_spent;
            (
                format!("{} of {}", amount(t.budgeted_spent), round_amount(t.limit)),
                if left >= 0 { format!("{} left", amount(left)) } else { format!("{} over", amount(-left)) },
            )
        } else {
            (format!("Spent {}", amount(t.spent)), String::new())
        };
        pda::text(Font::Bold, 3, TOTAL_TOP, &left_text, Color::TEXT);
        let rw = pda::text_width(Font::Std, &right_text);
        pda::text(Font::Std, s.width - 3 - rw, TOTAL_TOP, &right_text, Color::TEXT);
        if t.limit > 0 {
            draw_bar(3, TOTAL_TOP + Font::Bold.height() + 2, s.width - 6, 9, t.budgeted_spent, t.limit, pace);
        }
        pda::line(0, ROWS_TOP - 3, s.width - 1, ROWS_TOP - 3, Color::FRAME);
        // the categories, which the keys go through and scroll
        let rows = fit.min(self.lines.len() - self.top.min(self.lines.len()));
        let edges = Edges { up: self.top > 0, down: self.top + fit < self.lines.len(), ..Edges::default() };
        spots::show(&[Spot::new(0, ROWS_TOP, w + 6, rows as i32 * ROW_H).grid(1, rows).edges(edges)]);
        pda::fill_rect(0, ROWS_TOP, w + 6, fit as i32 * ROW_H, Color::BG);
        for (k, l) in self.lines.iter().skip(self.top).take(fit).enumerate() {
            let y = ROWS_TOP + k as i32 * ROW_H;
            let right = match l.left() {
                Some(left) if left >= 0 => format!("{} left", amount(left)),
                Some(left) => format!("{} over", amount(-left)),
                None => format!("{}, no limit", amount(l.spent)),
            };
            let rw = pda::text_width(Font::Small, &right);
            let name_w = w - rw - 8;
            let mut name = l.category.clone();
            while pda::text_width(Font::Std, &name) > name_w && name.pop().is_some() {}
            pda::text(Font::Std, 3, y + 1, &name, Color::TEXT);
            pda::text(Font::Small, 3 + w - rw, y + 3, &right, Color::TEXT);
            match l.limit {
                Some(lim) => draw_bar(3, y + 15, w, 7, l.spent, lim, pace),
                None => {
                    let mut x = 3;
                    while x < 3 + w {
                        pda::pixel(x, y + 18, Color::FRAME);
                        x += 3;
                    }
                }
            }
        }
    }

    fn row_at(&self, y: i32) -> Option<usize> {
        if y < ROWS_TOP {
            return None;
        }
        let k = ((y - ROWS_TOP) / ROW_H) as usize;
        (k < self.rows_fit()).then_some(self.top + k).filter(|i| *i < self.lines.len())
    }

    fn go_period(&mut self, p: Period) {
        self.period = p;
        self.top = 0;
        self.fill_month();
    }

    fn choose_month(&mut self) {
        let now = self.budget.period_of(today());
        let list: Vec<Period> = (-11..=1).rev().map(|n| now.shift(self.budget.start, n)).collect();
        let names: Vec<String> = list.iter().map(|p| p.label()).collect();
        let sel = list.iter().position(|p| *p == self.period);
        if let Some(i) = dialog::choose("Month", &names, sel) {
            self.go_period(list[i]);
        }
    }

    // ---- A category ----

    fn show_category(&mut self, cat: &str) {
        self.screen = Screen::Category(cat.to_string());
        self.last_cat = cat.to_string();
        ctl::clear();
        let s = pda::screen();
        pda::title(cat);
        let top = CHART_TOP + CHART_H + Font::Std.height() + 6;
        let _ = ctl::add(C_LIST, Kind::List, Rect::new(0, top, s.width, bottom() - top - 2), "", 0);
        let _ = ctl::set_style(C_LIST, style::LIST_COLUMNS);
        let _ = ctl::set_row_menu(C_LIST, &["Edit...", "Delete"]);
        let mut x = button(B_DONE, 1, "Done") + 5;
        x += button(B_LIMIT, x, "Limit...") + 5;
        x += button(B_CADD, x, "Add");
        self.status_label(x + 6);
        pda::form_draw();
        self.fill_category();
    }

    fn fill_category(&mut self) {
        let Screen::Category(cat) = self.screen.clone() else { return };
        let p = self.period;
        let mut rows: Vec<usize> =
            (0..self.expenses.len()).filter(|&i| p.contains(self.expenses[i].day) && self.expenses[i].category.eq_ignore_ascii_case(&cat)).collect();
        rows.sort_by(|&a, &b| self.expenses[b].day.cmp(&self.expenses[a].day));
        let items: Vec<String> = rows
            .iter()
            .map(|&i| {
                let e = &self.expenses[i];
                let what = if !e.vendor.is_empty() {
                    e.vendor.as_str()
                } else if !e.note.is_empty() {
                    e.note.as_str()
                } else {
                    e.payment.as_str()
                };
                format!("{}  {}\t{}", format_time(Form::MonthDay, e.day as i64 * 86400), what, amount(e.cents))
            })
            .collect();
        self.rows = rows;
        let _ = ctl::set_items(C_LIST, &items);
        ctl::draw(C_LIST);
        self.draw_category();
        self.status(if items.is_empty() { "Nothing this month" } else { "" });
    }

    fn draw_category(&self) {
        let Screen::Category(cat) = &self.screen else { return };
        let s = pda::screen();
        let p = self.period;
        let lim = self.budget.limit(cat);
        let h = history(&self.expenses, self.budget.start, p, MONTHS_SHOWN, Some(cat));
        pda::fill_rect(0, CHART_TOP - 2, s.width, CHART_H + Font::Std.height() + 8, Color::BG);
        let top = h.iter().copied().max().unwrap_or(0).max(lim.unwrap_or(0)).max(1);
        let lw = 30; // the scale's column
        let (x0, y0, w, ch) = (lw, CHART_TOP + 2, s.width - lw - 4, CHART_H - Font::Small.height() - 4);
        let bw = w / MONTHS_SHOWN as i32;
        let ypos = |v: i64| y0 + ch - ((v.max(0) * ch as i64) / top) as i32;
        pda::line(x0, y0 + ch, x0 + w, y0 + ch, Color::FRAME);
        let scale = round_amount(top);
        pda::text(Font::Small, 2, y0 - 2, &scale, Color::TEXT);
        pda::text(Font::Small, lw - 2 - pda::text_width(Font::Small, "0"), y0 + ch - Font::Small.height() + 1, "0", Color::TEXT);
        for (k, v) in h.iter().enumerate() {
            let bx = x0 + k as i32 * bw + 3;
            let over = lim.is_some_and(|l| *v > l);
            let y = ypos(*v);
            if *v > 0 {
                let ink = if k + 1 == MONTHS_SHOWN { bar_ink(over) } else if pda::color_mode() { Color::BLUE } else { Color::TEXT };
                pda::fill_rect(bx, y, bw - 6, y0 + ch - y, ink);
                if k + 1 != MONTHS_SHOWN && !pda::color_mode() {
                    // earlier months lighter: every other pixel
                    for yy in y..y0 + ch {
                        for xx in bx..bx + bw - 6 {
                            if (xx + yy) % 2 == 0 {
                                pda::pixel(xx, yy, Color::BG);
                            }
                        }
                    }
                }
            }
            let m = civil(p.shift(self.budget.start, k as i32 + 1 - MONTHS_SHOWN as i32).from).1;
            let name = &budgetbook::MONTHS[m as usize - 1][..3];
            let nw = pda::text_width(Font::Small, name);
            pda::text(Font::Small, bx + (bw - 6 - nw) / 2, y0 + ch + 2, name, Color::TEXT);
        }
        if let Some(l) = lim {
            let ly = ypos(l);
            let mut x = x0;
            while x < x0 + w {
                pda::line(x, ly, (x + 3).min(x0 + w), ly, Color::TEXT);
                x += 6;
            }
        }
        // this month in words
        let spent = h.last().copied().unwrap_or(0);
        let line = match lim {
            Some(l) if l >= spent => format!("{} of {}: {} left", amount(spent), round_amount(l), amount(l - spent)),
            Some(l) => format!("{} of {}: {} over", amount(spent), round_amount(l), amount(spent - l)),
            None => format!("{} spent, no limit", amount(spent)),
        };
        pda::text(Font::Std, 3, CHART_TOP + CHART_H + 2, &line, Color::TEXT);
    }

    fn set_limit_for(&mut self, cat: &str) -> bool {
        let now = self.budget.limit(cat).map_or(String::new(), budgetbook::plain_amount);
        let Some(t) = dialog::prompt(&format!("{} Limit", cat), "A month:", &now, Input::Number, 12) else { return false };
        let t = t.trim();
        if t.is_empty() {
            self.budget.set_limit(cat, None);
        } else {
            match parse_amount(t).filter(|c| *c > 0) {
                Some(c) => self.budget.set_limit(cat, Some(c)),
                None => {
                    dialog::status(Some("That isn't an amount."), 0);
                    return false;
                }
            }
        }
        save_budget(&self.budget);
        true
    }

    fn delete_expense(&mut self, i: usize) -> bool {
        let Some(e) = self.expenses.get(i).cloned() else { return false };
        let what = if e.vendor.is_empty() { e.category.clone() } else { e.vendor.clone() };
        let q = format!("Delete {} ({}) from Expenses?", what, amount(e.cents));
        if pda::alert(AlertKind::Confirm, "Delete Expense", &q, "Delete|Cancel") != Some(0) {
            return false;
        }
        if let Err(err) = records::delete(Rec::Expense, &e.id) {
            dialog::status(Some(&format!("Not deleted: {:?}", err)), 0);
            return false;
        }
        self.load();
        true
    }

    // ---- The limits ----

    fn show_limits(&mut self) {
        self.screen = Screen::Limits;
        ctl::clear();
        let s = pda::screen();
        pda::title("Limits");
        let _ = ctl::add(L_LIST, Kind::List, Rect::new(0, 18, s.width, bottom() - 20), "", 0);
        let _ = ctl::set_style(L_LIST, style::LIST_COLUMNS);
        let mut x = button(B_LDONE, 1, "Done") + 5;
        x += button(B_SUGGEST, x, "Suggest") + 5;
        x += button(B_START, x, "Starts...");
        self.status_label(x + 6);
        pda::form_draw();
        self.fill_limits();
    }

    fn fill_limits(&mut self) {
        self.cat_rows = categories(&self.budget, &self.expenses);
        let items: Vec<String> = self
            .cat_rows
            .iter()
            .map(|c| format!("{}\t{}", c, self.budget.limit(c).map_or("–".to_string(), amount)))
            .collect();
        let _ = ctl::set_items(L_LIST, &items);
        ctl::draw(L_LIST);
        let t = self.budget.total_limit();
        pda::title(&if t > 0 { format!("Limits: {} a month", amount(t)) } else { "Limits".to_string() });
        self.status("");
    }

    fn suggest_limits(&mut self) {
        let now = self.budget.period_of(today());
        let s = suggest(&self.expenses, self.budget.start, now);
        if s.is_empty() {
            return dialog::status(Some("Nothing spent in the 3 months before."), 0);
        }
        let list: Vec<String> = s.iter().map(|(c, a)| format!("{}: {}", c, round_amount(*a))).collect();
        let q = format!("A month's average over the last three months, rounded up:\n{}\nUse these limits?", list.join(", "));
        if pda::alert(AlertKind::Confirm, "Suggest", &q, "Use|Cancel") != Some(0) {
            return;
        }
        for (c, a) in s {
            self.budget.set_limit(&c, Some(a));
        }
        save_budget(&self.budget);
        self.fill_limits();
    }

    fn choose_start(&mut self) {
        let names: Vec<String> = (1..=28u32)
            .map(|d| {
                let th = match d {
                    1 | 21 => "st",
                    2 | 22 => "nd",
                    3 | 23 => "rd",
                    _ => "th",
                };
                format!("The {}{}", d, th)
            })
            .collect();
        if let Some(i) = dialog::choose("Months Start On", &names, Some(self.budget.start as usize - 1)) {
            self.budget.start = i as u32 + 1;
            save_budget(&self.budget);
            self.period = self.budget.period_of(today());
            if self.screen == Screen::Limits {
                self.status(&format!("From the {}", &names[i][4..]));
            }
        }
    }

    // ---- The editor ----

    fn show_edit(&mut self, id: Option<String>, back: Back) {
        let e = id.as_ref().and_then(|i| self.expenses.iter().find(|e| &e.id == i).cloned());
        let default_cat = match &self.screen {
            Screen::Category(c) => c.clone(),
            _ => "Groceries".to_string(),
        };
        self.draft = Draft {
            category: e.as_ref().map_or(default_cat, |e| e.category.clone()),
            payment: e.as_ref().map_or("Card".to_string(), |e| e.payment.clone()),
        };
        self.screen = Screen::Edit(id.clone(), back);
        ctl::clear();
        let s = pda::screen();
        pda::title(if id.is_some() { "Edit Expense" } else { "New Expense" });
        let fh = Font::Std.height() + 2;
        let lw = pda::text_width(Font::Bold, "Category:") + 6;
        let (fx, fw) = (6 + lw, s.width - 10 - lw);
        let step = fh + 6;
        let mut y = 22;
        label(L_DATE, 2, y, lw, "Date:");
        let _ = ctl::add(D_DATE, Kind::Date, Rect::new(fx, y, fw, fh), "", 0);
        let day = e.as_ref().map_or_else(|| self.default_day(), |e| e.day);
        let (yy, mm, dd) = civil(day);
        let _ = ctl::set_date(D_DATE, yy, mm as i32, dd as i32);
        y += step;
        label(L_AMOUNT, 2, y, lw, "Amount:");
        let amt = e.as_ref().map_or(String::new(), |e| budgetbook::plain_amount(e.cents));
        let _ = ctl::field(F_AMOUNT, Rect::new(fx, y, 80, fh), 12, &amt, flags::NUMBER);
        y += step;
        label(L_CAT, 2, y, lw, "Category:");
        let mut cats = categories(&self.budget, &self.expenses);
        if !cats.iter().any(|c| c.eq_ignore_ascii_case(&self.draft.category)) {
            cats.push(self.draft.category.clone());
        }
        let cat = cats.iter().position(|c| c.eq_ignore_ascii_case(&self.draft.category)).unwrap_or(0);
        let _ = ctl::add(B_CAT, Kind::Popup, Rect::new(fx, y, fw, fh), &cats[cat], 0);
        let _ = ctl::set_items(B_CAT, &cats);
        let _ = ctl::set_value(B_CAT, cat as i32);
        self.cat_rows = cats;
        y += step;
        label(L_PAY, 2, y, lw, "Paid by:");
        let mut pays: Vec<String> = PAYMENTS.iter().map(|p| p.to_string()).collect();
        if !self.draft.payment.is_empty() && !pays.iter().any(|p| p.eq_ignore_ascii_case(&self.draft.payment)) {
            pays.push(self.draft.payment.clone());
        }
        let pay = pays.iter().position(|p| p.eq_ignore_ascii_case(&self.draft.payment)).unwrap_or(1);
        let _ = ctl::add(B_PAY, Kind::Popup, Rect::new(fx, y, fw, fh), &pays[pay], 0);
        let _ = ctl::set_items(B_PAY, &pays);
        let _ = ctl::set_value(B_PAY, pay as i32);
        self.draft.payment = pays[pay].clone();
        self.pay_rows = pays;
        y += step;
        label(L_VENDOR, 2, y, lw, "Where:");
        let _ = ctl::field(F_VENDOR, Rect::new(fx, y, fw, fh), 47, e.as_ref().map_or("", |e| e.vendor.as_str()), 0);
        y += step;
        label(L_NOTE, 2, y, lw, "Note:");
        let _ = ctl::field(F_NOTE, Rect::new(fx, y, fw, fh), 47, e.as_ref().map_or("", |e| e.note.as_str()), 0);
        let mut x = 1 + button(B_OK, 1, "OK") + 4;
        x += button(B_CANCEL, x, "Cancel") + 4;
        if id.is_some() {
            button(B_DELETE, x, "Delete...");
        }
        let _ = ctl::set_style(B_OK, style::BUTTON_DEFAULT);
        pda::form_draw();
        let _ = ctl::focus(F_AMOUNT);
    }

    /// A new expense's day: today, or the month shown's last day when that is past.
    fn default_day(&self) -> i32 {
        let t = today();
        if self.period.contains(t) {
            t
        } else {
            self.period.to.min(t).max(self.period.from)
        }
    }

    fn picked(&mut self, id: u16, value: i32) {
        let Ok(i) = usize::try_from(value) else { return };
        if id == B_CAT {
            if let Some(c) = self.cat_rows.get(i) {
                self.draft.category = c.clone();
            }
        } else if let Some(p) = self.pay_rows.get(i) {
            self.draft.payment = p.clone();
        }
    }

    fn finish_edit(&mut self, id: Option<String>, back: Back) {
        let Some(cents) = parse_amount(&ctl::field_text(F_AMOUNT)).filter(|c| *c != 0 && c.abs() <= CENTS_MAX) else {
            return dialog::status(Some("Give the amount (a minus for a refund)."), 0);
        };
        let Ok((y, m, d)) = ctl::date(D_DATE) else { return };
        let e = Expense {
            id: id.clone().unwrap_or_default(),
            day: day_of(y, m as u32, d as u32),
            category: self.draft.category.clone(),
            cents,
            payment: self.draft.payment.clone(),
            vendor: ctl::field_text(F_VENDOR).trim().to_string(),
            note: ctl::field_text(F_NOTE).trim().to_string(),
        };
        if let Err(err) = records::put(Rec::Expense, &e.to_line()) {
            let why = match err {
                Error::Denied => "Budget isn't allowed to change Expenses.".to_string(),
                Error::Limit => "Expenses is full.".to_string(),
                other => format!("Not saved: {:?}", other),
            };
            return dialog::status(Some(&why), 0);
        }
        self.load();
        if !self.period.contains(e.day) {
            self.period = self.budget.period_of(e.day);
        }
        self.leave_edit(back);
    }

    fn leave_edit(&mut self, back: Back) {
        match back {
            Back::Month => self.show_month(),
            Back::Category => {
                let c = self.last_cat.clone();
                self.show_category(&c)
            }
        }
    }

    // ---- Events ----

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen.clone(), id) {
            (Screen::Month, B_PREV) => self.go_period(self.period.shift(self.budget.start, -1)),
            (Screen::Month, B_NEXT) => self.go_period(self.period.shift(self.budget.start, 1)),
            (Screen::Month, B_MONTH) => self.choose_month(),
            (Screen::Month, SCROLL) => {
                self.top = value.max(0) as usize;
                self.draw_month();
            }
            (Screen::Month, B_ADD) => self.show_edit(None, Back::Month),
            (Screen::Month, B_LIMITS) => self.show_limits(),
            (Screen::Category(_), B_DONE) => self.show_month(),
            (Screen::Category(c), B_LIMIT) => {
                if self.set_limit_for(&c) {
                    self.fill_category();
                }
            }
            (Screen::Category(_), B_CADD) => self.show_edit(None, Back::Category),
            (Screen::Category(_), C_LIST) if value >= 0 => {
                if let Some(&i) = self.rows.get(value as usize) {
                    let id = self.expenses[i].id.clone();
                    self.show_edit(Some(id), Back::Category);
                }
            }
            (Screen::Limits, B_LDONE) => self.show_month(),
            (Screen::Limits, B_SUGGEST) => self.suggest_limits(),
            (Screen::Limits, B_START) => self.choose_start(),
            (Screen::Limits, L_LIST) if value >= 0 => {
                if let Some(c) = self.cat_rows.get(value as usize).cloned() {
                    if self.set_limit_for(&c) {
                        self.fill_limits();
                    }
                }
            }
            (Screen::Edit(..), B_CAT | B_PAY) => self.picked(id, value),
            (Screen::Edit(id, back), B_OK) => self.finish_edit(id, back),
            (Screen::Edit(_, back), B_CANCEL) => self.leave_edit(back),
            (Screen::Edit(Some(id), back), B_DELETE) => {
                if let Some(i) = self.expenses.iter().position(|e| e.id == id) {
                    if self.delete_expense(i) {
                        self.leave_edit(back);
                    }
                }
            }
            _ => {}
        }
    }

    fn pen_up(&mut self, x: i32, y: i32) {
        if self.screen != Screen::Month || self.problem.is_some() {
            return;
        }
        let s = pda::screen();
        if x >= s.width - 9 && self.lines.len() > self.rows_fit() {
            return; // the scroll bar's
        }
        if let Some(i) = self.row_at(y) {
            let c = self.lines[i].category.clone();
            self.show_category(&c);
        }
    }

    fn row_menu(&mut self, list: u16, row: i32, item: i32) {
        if !matches!(self.screen, Screen::Category(_)) || list != C_LIST {
            return;
        }
        let Some(&i) = usize::try_from(row).ok().and_then(|r| self.rows.get(r)) else { return };
        if item == 0 {
            let id = self.expenses[i].id.clone();
            self.show_edit(Some(id), Back::Category);
        } else if self.delete_expense(i) {
            self.fill_category();
        }
    }

    fn menu(&mut self, id: u16) {
        match id {
            MN_THIS => {
                self.period = self.budget.period_of(today());
                self.top = 0;
                self.show_month();
            }
            MN_ADD => self.show_edit(None, Back::Month),
            MN_LIMITS => self.show_limits(),
            MN_START => {
                self.choose_start();
                if self.screen == Screen::Month {
                    self.fill_month();
                }
            }
            MN_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Budget",
                    "Budget 1.0\nA month's limit for each category of Expenses. The spending is Expenses' own: an expense added here is in Expenses too.\nThe mark on each bar is how much of the month has gone.",
                    "OK",
                );
            }
            _ => {}
        }
    }
}

impl App for BudgetApp {
    fn start() -> Self {
        let budget = Budget::parse(&pda::fs::read_to_string("budget.txt").unwrap_or_default());
        let period = budget.period_of(today());
        let mut b = BudgetApp {
            screen: Screen::Month,
            budget,
            expenses: Vec::new(),
            problem: None,
            loaded: false,
            period,
            lines: Vec::new(),
            top: 0,
            rows: Vec::new(),
            cat_rows: Vec::new(),
            pay_rows: Vec::new(),
            draft: Draft { category: String::new(), payment: String::new() },
            last_cat: String::new(),
        };
        for (menu, id, label, key) in [
            ("Budget", MN_THIS, "This Month", Some('T')),
            ("Budget", MN_ADD, "New Expense...", Some('N')),
            ("Budget", MN_LIMITS, "Limits", Some('L')),
            ("Options", MN_START, "Months Start On...", None),
            ("Options", MN_ABOUT, "About Budget", None),
        ] {
            let _ = pda::menu::add(menu, id, label, key);
        }
        // the screen first: reading Expenses may ask the user once (on the first Redraw)
        b.show_month();
        b
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::RowMenu { id, row, item, .. } => self.row_menu(id, row, item),
            Event::PenUp { x, y } => self.pen_up(x, y),
            Event::Menu(id) => self.menu(id),
            Event::KeyDown(k @ (Key::Up | Key::Down)) if self.screen == Screen::Month && spots::at().is_some() => {
                let last = self.lines.len().saturating_sub(self.rows_fit());
                self.top = if k == Key::Up { self.top.saturating_sub(1) } else { (self.top + 1).min(last) };
                let _ = ctl::set_value(SCROLL, self.top as i32);
                ctl::draw(SCROLL);
                self.draw_month();
            }
            Event::Redraw if !self.loaded => {
                self.loaded = true;
                self.load();
                self.fill_month();
            }
            Event::Redraw => match self.screen {
                Screen::Month => self.draw_month(),
                Screen::Category(_) => self.draw_category(),
                _ => {}
            },
            _ => {}
        }
    }
}

pda::app!(BudgetApp);
