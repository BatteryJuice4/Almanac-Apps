//! Recipes: a cookbook of Markdown files.
//!
//! The list (with a search field over titles, tags and ingredients), a recipe (its
//! ingredients scaled by a servings stepper), a shopping list (the ingredients to buy,
//! added to To Do through the records API, revision 31) and an editor for a recipe's text.
//! Recipes are `.md` files in `PDA/appdata/recipes/`; the format and the scaling are in
//! `crates/recipebook`.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use pda::ctl::{self, flags, style, Kind, Rect};
use pda::dialog;
use pda::fs;
use pda::records::{self, Kind as RecKind};
use pda::{AlertKind, App, Event, Font};

use recipebook::{fold, Item, Recipe, TEMPLATE};

// the list
const SEARCH: u16 = 1;
const LIST: u16 = 2;
const B_NEW: u16 = 3;
const STATUS: u16 = 4;
const INFO: u16 = 5;
// a recipe
const VIEW: u16 = 10;
const B_DONE: u16 = 11;
const L_SERVES: u16 = 12;
const SERVES: u16 = 13;
const B_SHOP: u16 = 14;
// the shopping list
const SHOP: u16 = 20;
const B_ADD: u16 = 21;
const B_CANCEL: u16 = 22;
// the editor
const TEXT: u16 = 30;
const B_SAVE: u16 = 31;
const B_DELETE: u16 = 32;

const M_NEW: u16 = 1;
const M_EDIT: u16 = 2;
const M_DELETE: u16 = 3;
const M_SHOP: u16 = 4;
const M_ABOUT: u16 = 5;

const MAX_RECIPES: usize = 500;
const MAX_TEXT: usize = 8000;

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    List,
    Recipe,
    Shop,
    /// Editing (true: a new recipe).
    Edit(bool),
}

struct Entry {
    file: String,
    recipe: Recipe,
}

struct Recipes {
    screen: Screen,
    all: Vec<Entry>,
    /// The entries listed (indexes into `all`).
    rows: Vec<usize>,
    /// The recipe open, and the servings shown.
    open: Option<usize>,
    serves: u32,
    /// The shopping list's lines.
    shop: Vec<String>,
}

fn bottom() -> i32 {
    pda::screen().height - 18
}

fn button(id: u16, x: i32, text: &str) -> i32 {
    let w = pda::text_width(Font::Std, text) + 14;
    let _ = ctl::add(id, Kind::Button, Rect::new(x, bottom() + 2, w, Font::Std.height() + 4), text, 0);
    w
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            '\n' | '\r' | '\t' => o.push(' '),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// A file name for a recipe's title. Card apps' file names are up to 31 letters, digits,
/// `.`, `-` and `_`: other characters become `_`.
fn file_for(title: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let base: String = recipebook::plain(title).trim().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(24).collect();
    let base = base.trim_matches('_');
    let base = if base.is_empty() { "Recipe" } else { base };
    let mut name = format!("{}.md", base);
    let mut n = 2;
    while taken(&name) {
        name = format!("{}_{}.md", base, n);
        n += 1;
    }
    name
}

impl Recipes {
    fn load(&mut self) {
        let mut files: Vec<String> = fs::list().into_iter().filter(|f| f.ends_with(".md")).collect();
        files.truncate(MAX_RECIPES);
        self.all = files
            .into_iter()
            .map(|f| {
                let text = fs::read(&f).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                Entry { recipe: Recipe::parse(&text), file: f }
            })
            .collect();
        self.all.sort_by_key(|e| recipebook::search_key(&e.recipe.title)); /* É with E */
    }

    fn status(&self, t: &str) {
        let _ = ctl::set_text(STATUS, t);
        ctl::draw(STATUS);
    }

    fn status_label(&self, x: i32) {
        let s = pda::screen();
        let _ = ctl::add(STATUS, Kind::Label, Rect::new(x, bottom() + 4, s.width - x - 2, Font::Small.height()), "", 0);
        let _ = ctl::set_font(STATUS, Font::Small);
    }

    // ---- The list ----

    fn show_list(&mut self) {
        let text = if self.screen == Screen::List { ctl::field_text(SEARCH) } else { String::new() };
        self.screen = Screen::List;
        ctl::clear();
        let s = pda::screen();
        pda::title("Recipes");
        let fh = Font::Std.height() + 4;
        let _ = ctl::field(SEARCH, Rect::new(4, 21, s.width - 8, fh), 40, &text, 0);
        let _ = ctl::set_style(SEARCH, style::FIELD_SEARCH);
        let _ = ctl::set_hint(SEARCH, "Find a recipe or ingredient");
        let top = 21 + fh + 4;
        let _ = ctl::add(LIST, Kind::List, Rect::new(0, top, s.width, bottom() - top - 2), "", 0);
        let _ = ctl::set_style(LIST, style::LIST_COLUMNS);
        let _ = ctl::add(INFO, Kind::TextView, Rect::new(8, top + 4, s.width - 16, bottom() - top - 8), "", 0);
        let x = button(B_NEW, 1, "New");
        self.status_label(x + 6);
        pda::form_draw();
        self.fill_list();
        let _ = ctl::focus(SEARCH);
    }

    fn fill_list(&mut self) {
        let q = ctl::field_text(SEARCH);
        self.rows = (0..self.all.len()).filter(|i| self.all[*i].recipe.matches(&q)).collect();
        let items: Vec<String> = self
            .rows
            .iter()
            .map(|i| {
                let r = &self.all[*i].recipe;
                format!("{}\t{}", fold(&r.title), fold(&r.time))
            })
            .collect();
        let _ = ctl::set_items(LIST, &items);
        let empty = self.all.is_empty();
        let _ = ctl::show(LIST, !empty);
        let _ = ctl::show(INFO, empty);
        if empty {
            let _ = ctl::set_long_text(
                INFO,
                "**No recipes yet.**\n\nTap New to write one, or copy recipes (Markdown files named with letters, digits, - and _) into the card's PDA/appdata/recipes folder.",
            );
        }
        ctl::draw(LIST);
        ctl::draw(INFO);
        let n = self.rows.len();
        self.status(&if empty {
            String::new()
        } else if q.trim().is_empty() {
            format!("{} recipe{}", n, if n == 1 { "" } else { "s" })
        } else if n == 0 {
            "None found".to_string()
        } else {
            format!("{} found", n)
        });
    }

    // ---- A recipe ----

    fn show_recipe(&mut self, i: usize) {
        let Some(e) = self.all.get(i) else { return self.show_list() };
        if self.open != Some(i) {
            self.serves = e.recipe.serves.unwrap_or(1);
        }
        self.open = Some(i);
        self.screen = Screen::Recipe;
        ctl::clear();
        let s = pda::screen();
        pda::title(&fold(&e.recipe.title));
        let _ = ctl::add(VIEW, Kind::TextView, Rect::new(4, 19, s.width - 6, bottom() - 21), "", 0);
        let mut x = 1 + button(B_DONE, 1, "Done") + 4;
        if e.recipe.serves.is_some() {
            let lw = pda::text_width(Font::Std, "Serves") + 4;
            let _ = ctl::add(L_SERVES, Kind::Label, Rect::new(x, bottom() + 4, lw, Font::Std.height()), "Serves", 0);
            x += lw;
            let sw = 70;
            let _ = ctl::add(SERVES, Kind::Stepper, Rect::new(x, bottom() + 2, sw, Font::Std.height() + 4), "", 0);
            let _ = ctl::set_style(SERVES, style::STEPPER_INLINE);
            let _ = ctl::set_range(SERVES, 1, 99, 1);
            let _ = ctl::set_value(SERVES, self.serves as i32);
            x += sw + 4;
        }
        if !e.recipe.ingredients.is_empty() {
            button(B_SHOP, x, "Shop...");
        }
        pda::form_draw();
        self.fill_recipe();
    }

    fn fill_recipe(&self) {
        let Some(e) = self.open.and_then(|i| self.all.get(i)) else { return };
        let _ = ctl::set_long_text(VIEW, &e.recipe.render(self.serves));
        ctl::draw(VIEW);
    }

    // ---- The shopping list ----

    fn show_shop(&mut self) {
        let Some(e) = self.open.and_then(|i| self.all.get(i)) else { return };
        self.shop = e
            .recipe
            .scaled(self.serves)
            .into_iter()
            .filter_map(|i| match i {
                Item::Ingredient(t) => Some(fold(&t)),
                Item::Group(_) => None,
            })
            .collect();
        self.screen = Screen::Shop;
        ctl::clear();
        let s = pda::screen();
        pda::title("Shopping List");
        let hint = Font::Small.height() + 6;
        let _ = ctl::add(INFO, Kind::Label, Rect::new(4, 20, s.width - 8, Font::Small.height()), "Untick what you have; the rest go to To Do.", 0);
        let _ = ctl::set_font(INFO, Font::Small);
        let _ = ctl::add(SHOP, Kind::List, Rect::new(0, 18 + hint, s.width, bottom() - 20 - hint), "", 0);
        let _ = ctl::set_style(SHOP, style::LIST_CHECKS);
        let _ = ctl::set_items(SHOP, &self.shop);
        for i in 0..self.shop.len() {
            let _ = ctl::set_checked(SHOP, i as u32, true);
        }
        let mut x = 1 + button(B_ADD, 1, "Add to To Do") + 4;
        x += button(B_CANCEL, x, "Cancel") + 4;
        self.status_label(x + 2);
        pda::form_draw();
        self.count_shop();
    }

    fn count_shop(&self) {
        let n = (0..self.shop.len()).filter(|i| ctl::checked(SHOP, *i as u32).unwrap_or(false)).count();
        self.status(&format!("{} of {}", n, self.shop.len()));
    }

    fn add_shop(&mut self) {
        let Some(title) = self.open.and_then(|i| self.all.get(i)).map(|e| fold(&e.recipe.title)) else { return };
        let mut added = 0;
        for (i, line) in self.shop.iter().enumerate() {
            if !ctl::checked(SHOP, i as u32).unwrap_or(false) {
                continue;
            }
            let rec = format!("{{\"text\": {}, \"done\": false}}", json_str(&format!("{} ({})", line, title)));
            match records::put(RecKind::Todo, &rec) {
                Ok(_) => added += 1,
                Err(pda::Error::Denied) => {
                    return dialog::status(Some("Recipes may not add to To Do: allow it in the launcher's Info."), 0);
                }
                Err(_) => break,
            }
        }
        let i = self.open.unwrap_or(0);
        self.show_recipe(i);
        let msg = match added {
            0 => "Nothing was added.".to_string(),
            1 => "1 item added to To Do.".to_string(),
            n => format!("{} items added to To Do.", n),
        };
        dialog::status(Some(&msg), 1500);
    }

    // ---- The editor ----

    fn show_edit(&mut self, new: bool) {
        let text = if new {
            TEMPLATE.to_string()
        } else {
            let Some(e) = self.open.and_then(|i| self.all.get(i)) else { return };
            fs::read(&e.file).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
        };
        if text.len() > MAX_TEXT {
            return dialog::status(Some("This recipe is too long to edit here: edit it on a computer."), 0);
        }
        self.screen = Screen::Edit(new);
        ctl::clear();
        let s = pda::screen();
        pda::title(if new { "New Recipe" } else { "Edit Recipe" });
        let _ = ctl::field(TEXT, Rect::new(4, 20, s.width - 8, bottom() - 22), MAX_TEXT, &text, flags::MULTILINE);
        let _ = ctl::set_style(TEXT, style::FIELD_BOXED);
        let mut x = 1 + button(B_SAVE, 1, "Save") + 4;
        x += button(B_CANCEL, x, "Cancel") + 4;
        if !new {
            button(B_DELETE, x, "Delete...");
        }
        pda::form_draw(); // not focused: the text shows from its start, a tap puts the cursor
    }

    fn save_edit(&mut self, new: bool) {
        let text = ctl::field_text(TEXT);
        let recipe = Recipe::parse(&text);
        let file = if new {
            let names: Vec<String> = self.all.iter().map(|e| e.file.clone()).collect();
            file_for(&recipe.title, &|n| names.iter().any(|f| f == n))
        } else {
            match self.open.and_then(|i| self.all.get(i)) {
                Some(e) => e.file.clone(),
                None => return,
            }
        };
        if fs::write(&file, &text).is_err() {
            return dialog::status(Some("The recipe couldn't be saved."), 0);
        }
        self.load();
        match self.all.iter().position(|e| e.file == file) {
            Some(i) => {
                self.open = None; // servings from the recipe again
                self.show_recipe(i);
            }
            None => self.show_list(),
        }
    }

    fn delete(&mut self) {
        let Some(e) = self.open.and_then(|i| self.all.get(i)) else { return };
        let q = format!("Delete the recipe \"{}\"?", fold(&e.recipe.title));
        if pda::alert(AlertKind::Confirm, "Delete Recipe", &q, "Delete|Cancel") != Some(0) {
            return;
        }
        let _ = fs::remove(&e.file);
        self.open = None;
        self.load();
        self.screen = Screen::Recipe; // not List: the search starts empty
        self.show_list();
    }

    fn control(&mut self, id: u16, value: i32) {
        match (self.screen, id) {
            (Screen::List, SEARCH) => self.fill_list(),
            (Screen::List, LIST) if value >= 0 => {
                if let Some(&i) = self.rows.get(value as usize) {
                    self.open = None;
                    self.show_recipe(i);
                }
            }
            (Screen::List, B_NEW) => self.show_edit(true),
            (Screen::Recipe, B_DONE) => self.show_list(),
            (Screen::Recipe, SERVES) => {
                self.serves = value.clamp(1, 99) as u32;
                self.fill_recipe();
            }
            (Screen::Recipe, B_SHOP) => self.show_shop(),
            (Screen::Shop, SHOP) => self.count_shop(),
            (Screen::Shop, B_ADD) => self.add_shop(),
            (Screen::Shop, B_CANCEL) => {
                let i = self.open.unwrap_or(0);
                self.show_recipe(i);
            }
            (Screen::Edit(new), B_SAVE) => self.save_edit(new),
            (Screen::Edit(true), B_CANCEL) => self.show_list(),
            (Screen::Edit(false), B_CANCEL) => {
                let i = self.open.unwrap_or(0);
                self.show_recipe(i);
            }
            (Screen::Edit(false), B_DELETE) => self.delete(),
            _ => {}
        }
    }

    fn menu(&mut self, id: u16) {
        let in_recipe = self.screen == Screen::Recipe;
        match id {
            M_NEW => self.show_edit(true),
            M_EDIT | M_DELETE | M_SHOP if !in_recipe => dialog::status(Some("Open a recipe first."), 0),
            M_EDIT => self.show_edit(false),
            M_DELETE => self.delete(),
            M_SHOP => self.show_shop(),
            M_ABOUT => {
                pda::alert(
                    AlertKind::Info,
                    "About Recipes",
                    "Recipes 1.0\n\nRecipes are Markdown files: a # title, Serves, Time and Tags lines, then ## Ingredients and ## Method. Quantities follow the servings.",
                    "OK",
                );
            }
            _ => {}
        }
    }
}

impl App for Recipes {
    fn start() -> Self {
        for (m, id, label, key) in [
            ("Recipe", M_NEW, "New Recipe...", Some('N')),
            ("Recipe", M_EDIT, "Edit Recipe...", Some('E')),
            ("Recipe", M_SHOP, "Shopping List...", Some('S')),
            ("Recipe", M_DELETE, "Delete Recipe...", None),
            ("Options", M_ABOUT, "About Recipes", None),
        ] {
            let _ = pda::menu::add(m, id, label, key);
        }
        let mut r = Recipes { screen: Screen::Recipe, all: Vec::new(), rows: Vec::new(), open: None, serves: 1, shop: Vec::new() };
        r.load();
        // opened from a recipe the Find button found
        match pda::find_target().and_then(|t| r.all.iter().position(|e| e.file == t.file)) {
            Some(i) => r.show_recipe(i),
            None => r.show_list(),
        }
        r
    }

    fn event(&mut self, e: &Event) {
        match *e {
            Event::Control { id, value, .. } => self.control(id, value),
            Event::Menu(id) => self.menu(id),
            _ => {}
        }
    }
}

pda::app!(Recipes);
