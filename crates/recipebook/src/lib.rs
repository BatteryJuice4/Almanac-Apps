//! Recipes for the Almanac's Recipes app, without device calls, so it is tested on the PC
//! (`cargo test` here; tests/run.sh runs it).
//!
//! A recipe is a Markdown file, readable and writable anywhere:
//!
//! ```text
//! # Pancakes
//!
//! Serves: 4
//! Time: 25 min
//! Tags: breakfast, sweet
//! Source: Gran
//!
//! Thin ones, for a Sunday.
//!
//! ## Ingredients
//!
//! - 200 g flour
//! - 1 1/2 cups milk
//! ### For the top
//! - 2 tbsp sugar
//!
//! ## Method
//!
//! 1. Whisk everything.
//! 2. Fry thin.
//!
//! ## Notes
//!
//! Anything else.
//! ```
//!
//! The title is the first `#` heading; `Serves`, `Time`, `Tags` and `Source` lines come
//! before the first `##` section, other text there is the introduction. Ingredients are
//! the `-` or `*` lines under `## Ingredients`, `###` lines group them; the method's steps
//! are the lines (numbered or not) under `## Method` (or Steps, Directions,
//! Instructions); `## Notes` is kept as written. An ingredient's leading quantity (`2`,
//! `1.5`, `1/2`, `1 1/2`, `½`, `2-3`) is scaled for the servings.
#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// An ingredients line.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Ingredient(String),
    /// A `###` group heading ("For the sauce").
    Group(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recipe {
    pub title: String,
    pub serves: Option<u32>,
    pub time: String,
    pub tags: Vec<String>,
    pub source: String,
    pub intro: String,
    pub ingredients: Vec<Item>,
    pub steps: Vec<String>,
    pub notes: String,
}

/// A new recipe's text.
/// Short enough to fit the editor whole (a field shows the end of its text).
pub const TEMPLATE: &str = "# New recipe\nServes: 4\nTime: 30 min\nTags: \n\n## Ingredients\n- \n\n## Method\n1. \n";

#[derive(PartialEq)]
enum Part {
    Head,
    Ingredients,
    Method,
    Notes,
    Other,
}

/// "3. Fry" -> "Fry"; "- Fry" -> "Fry".
fn strip_marker(l: &str) -> &str {
    let t = l.trim_start();
    if t == "-" || t == "*" {
        return "";
    }
    if let Some(r) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        return r.trim();
    }
    let d = t.bytes().take_while(|b| b.is_ascii_digit()).count();
    if d > 0 {
        if let Some(r) = t[d..].strip_prefix(". ").or_else(|| t[d..].strip_prefix(") ")) {
            return r.trim();
        }
        if &t[d..] == "." || &t[d..] == ")" {
            return "";
        }
    }
    t.trim()
}

impl Recipe {
    pub fn parse(text: &str) -> Recipe {
        let mut r = Recipe::default();
        let mut part = Part::Head;
        let mut para = String::new(); // a method step running over several lines
        let flush = |r: &mut Recipe, para: &mut String| {
            if !para.is_empty() {
                r.steps.push(core::mem::take(para));
            }
        };
        for line in text.lines() {
            let l = line.trim_end();
            let t = l.trim();
            if let Some(h) = t.strip_prefix("# ") {
                if r.title.is_empty() {
                    r.title = h.trim().to_string();
                    continue;
                }
            }
            if let Some(h) = t.strip_prefix("## ") {
                flush(&mut r, &mut para);
                let h = h.trim().to_ascii_lowercase();
                part = if h.starts_with("ingredient") {
                    Part::Ingredients
                } else if ["method", "steps", "directions", "instructions", "preparation"].iter().any(|k| h.starts_with(k)) {
                    Part::Method
                } else if h.starts_with("note") {
                    Part::Notes
                } else {
                    Part::Other
                };
                continue;
            }
            match part {
                Part::Head => {
                    if let Some((k, v)) = t.split_once(':') {
                        let v = v.trim();
                        match k.trim().to_ascii_lowercase().as_str() {
                            "serves" | "servings" | "serves:" | "yield" | "makes" => {
                                r.serves = v.split(|c: char| !c.is_ascii_digit()).find(|s| !s.is_empty()).and_then(|s| s.parse().ok());
                                continue;
                            }
                            "time" => {
                                r.time = v.to_string();
                                continue;
                            }
                            "tags" | "category" | "categories" => {
                                r.tags = v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                                continue;
                            }
                            "source" => {
                                r.source = v.to_string();
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if !t.is_empty() {
                        if !r.intro.is_empty() {
                            r.intro.push(' ');
                        }
                        r.intro += t;
                    } else if !r.intro.is_empty() && !r.intro.ends_with("\n\n") {
                        r.intro += "\n\n";
                    }
                }
                Part::Ingredients => {
                    if let Some(g) = t.strip_prefix("###") {
                        r.ingredients.push(Item::Group(g.trim().trim_end_matches(':').to_string()));
                    } else if !t.is_empty() {
                        let s = strip_marker(t);
                        if !s.is_empty() {
                            r.ingredients.push(Item::Ingredient(s.to_string()));
                        }
                    }
                }
                Part::Method => {
                    if t.is_empty() {
                        flush(&mut r, &mut para);
                        continue;
                    }
                    let marked = t.starts_with("- ") || t.starts_with("* ") || strip_marker(t).len() != t.len();
                    if marked {
                        flush(&mut r, &mut para);
                    }
                    let s = strip_marker(t);
                    if s.is_empty() {
                        continue;
                    }
                    if !para.is_empty() {
                        para.push(' ');
                    }
                    para += s;
                }
                Part::Notes => {
                    r.notes += l;
                    r.notes.push('\n');
                }
                Part::Other => {}
            }
        }
        flush(&mut r, &mut para);
        r.intro = r.intro.trim().to_string();
        r.notes = r.notes.trim().to_string();
        if r.title.is_empty() {
            r.title = "Untitled".to_string();
        }
        r
    }

    /// Whether the recipe has every word of `query` in its title, tags or ingredients
    /// (case and accents ignored).
    pub fn matches(&self, query: &str) -> bool {
        let mut hay = self.title.clone();
        for t in &self.tags {
            hay += " ";
            hay += t;
        }
        for i in &self.ingredients {
            if let Item::Ingredient(s) = i {
                hay += " ";
                hay += s;
            }
        }
        let hay = search_key(&hay); /* "creme" finds "Crème" */
        search_key(query).split_whitespace().all(|w| hay.contains(w))
    }

    /// The ingredients for `serves` (or as written when the recipe gives no servings).
    pub fn scaled(&self, serves: u32) -> Vec<Item> {
        let f = match self.serves {
            Some(n) if n > 0 && serves > 0 => serves as f64 / n as f64,
            _ => 1.0,
        };
        self.ingredients
            .iter()
            .map(|i| match i {
                Item::Ingredient(s) => Item::Ingredient(scale_line(s, f)),
                g => g.clone(),
            })
            .collect()
    }

    /// The recipe as text-view Markdown, its ingredients for `serves`.
    pub fn render(&self, serves: u32) -> String {
        let mut s = String::new();
        let mut info = Vec::new();
        if let Some(n) = self.serves {
            info.push(format!("Serves {}{}", serves, if serves != n { format!(" (written for {})", n) } else { String::new() }));
        }
        if !self.time.is_empty() {
            info.push(self.time.clone());
        }
        if !info.is_empty() {
            s += &esc(&info.join(", "));
            s += "\n\n";
        }
        if !self.intro.is_empty() {
            s += &esc(&self.intro);
            s += "\n\n";
        }
        if !self.ingredients.is_empty() {
            s += "## Ingredients\n\n";
            for i in self.scaled(serves) {
                match i {
                    Item::Ingredient(t) => s += &format!("- {}\n", esc(&t)),
                    Item::Group(g) => s += &format!("\n**{}**\n\n", esc(&g)),
                }
            }
            s += "\n";
        }
        if !self.steps.is_empty() {
            s += "## Method\n\n";
            for (n, st) in self.steps.iter().enumerate() {
                s += &format!("{}. {}\n", n + 1, esc(st));
            }
            s += "\n";
        }
        if !self.notes.is_empty() {
            s += "## Notes\n\n";
            s += &esc(&self.notes.replace('\n', " "));
            s += "\n\n";
        }
        let mut foot = Vec::new();
        if !self.tags.is_empty() {
            foot.push(format!("Tags: {}", self.tags.join(", ")));
        }
        if !self.source.is_empty() {
            foot.push(format!("From: {}", self.source));
        }
        if !foot.is_empty() {
            s += &format!("> {}\n", esc(&foot.join(". ")));
        }
        s
    }
}

/// Text as the device shows it (`webtext::doc::fold_into`): fractions the fonts don't
/// draw (all but ½ ¼ ¾) written out.
pub fn fold(t: &str) -> String {
    let mut s = String::new();
    for c in t.chars() {
        match vulgar(c) {
            Some((n, d)) if !webtext::doc::drawn(c) => s += &format!("{}/{}", n, d),
            _ => webtext::doc::fold_into(&mut s, c),
        }
    }
    s
}

/// The nearest ASCII, case kept (file names).
pub fn plain(t: &str) -> String {
    let mut s = String::new();
    for c in t.chars() {
        webtext::doc::plain_into(&mut s, c);
    }
    s
}

/// Text for searching and sorting: ASCII in lower case, fractions written out.
pub fn search_key(t: &str) -> String {
    let mut s = String::new();
    for c in t.chars() {
        match vulgar(c) {
            Some((n, d)) => s += &format!("{}/{}", n, d),
            None => s.push(c),
        }
    }
    webtext::doc::search_key(&s)
}

fn esc(t: &str) -> String {
    let mut s = String::new();
    webtext::doc::escape_into(&mut s, &fold(t));
    s
}

/// The fraction characters: (numerator, denominator).
fn vulgar(c: char) -> Option<(u32, u32)> {
    Some(match c {
        '½' => (1, 2),
        '⅓' => (1, 3),
        '⅔' => (2, 3),
        '¼' => (1, 4),
        '¾' => (3, 4),
        '⅕' => (1, 5),
        '⅙' => (1, 6),
        '⅛' => (1, 8),
        '⅜' => (3, 8),
        '⅝' => (5, 8),
        '⅞' => (7, 8),
        _ => return None,
    })
}

/// A quantity at the start of a line: (amount, the end of a range, written as a decimal,
/// the bytes it took).
fn quantity(s: &str) -> Option<(f64, Option<f64>, bool, usize)> {
    let (a, dec, n) = number(s)?;
    // a range: "2-3", "2 - 3", "2 to 3"
    let rest = &s[n..];
    for sep in ["-", " - ", " to ", "–"] {
        if let Some(r) = rest.strip_prefix(sep) {
            if let Some((b, dec2, m)) = number(r) {
                return Some((a, Some(b), dec || dec2, n + sep.len() + m));
            }
        }
    }
    Some((a, None, dec, n))
}

/// One number: "2", "1.5", "1,5", "1/2", "1 1/2", "1½", "½".
fn number(s: &str) -> Option<(f64, bool, usize)> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let whole_end = i;
    if whole_end == 0 {
        let c = s.chars().next()?;
        let (n, d) = vulgar(c)?;
        return Some((n as f64 / d as f64, false, c.len_utf8()));
    }
    let whole: f64 = s[..whole_end].parse().ok()?;
    // a decimal
    if i + 1 < b.len() && (b[i] == b'.' || b[i] == b',') && b[i + 1].is_ascii_digit() {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        let t = s[..j].replace(',', ".");
        return Some((t.parse().ok()?, true, j));
    }
    // a fraction: its digits were the numerator ("3/4")
    if let Some((_, d, m)) = fraction(&s[i..]) {
        return Some((whole / d, false, i + m));
    }
    // a mixed number: "1 1/2", "1½"
    let rest = &s[i..];
    if let Some(c) = rest.chars().next() {
        if let Some((n, d)) = vulgar(c) {
            return Some((whole + n as f64 / d as f64, false, i + c.len_utf8()));
        }
    }
    if let Some(r) = rest.strip_prefix(' ') {
        let rb = r.as_bytes();
        let k = rb.iter().take_while(|x| x.is_ascii_digit()).count();
        if k > 0 {
            if let Some((_, d, m)) = fraction(&r[k..]) {
                let n: f64 = r[..k].parse().ok()?;
                return Some((whole + n / d, false, i + 1 + k + m));
            }
        }
        if let Some(c) = r.chars().next() {
            if let Some((n, d)) = vulgar(c) {
                return Some((whole + n as f64 / d as f64, false, i + 1 + c.len_utf8()));
            }
        }
    }
    Some((whole, false, whole_end))
}

/// "/2" after a numerator: (numerator placeholder, denominator, bytes).
fn fraction(s: &str) -> Option<(f64, f64, usize)> {
    let r = s.strip_prefix('/')?;
    let k = r.bytes().take_while(|x| x.is_ascii_digit()).count();
    if k == 0 {
        return None;
    }
    let d: f64 = r[..k].parse().ok()?;
    if d == 0.0 {
        return None;
    }
    Some((0.0, d, 1 + k))
}

fn round(x: f64) -> f64 {
    if x >= 0.0 {
        ((x + 0.5) as i64) as f64
    } else {
        -(((-x) + 0.5) as i64) as f64
    }
}

/// A scaled amount written back: fractions cooks use when the recipe used them, else
/// decimals; big amounts of grams and millilitres whole.
pub fn fmt_qty(x: f64, decimal: bool, unit: &str) -> String {
    let metric = matches!(unit, "g" | "ml" | "gram" | "grams" | "millilitres" | "milliliters" | "mL");
    if metric && x >= 10.0 {
        let step = if x >= 100.0 { 5.0 } else { 1.0 };
        return format!("{}", round(x / step) as i64 * step as i64);
    }
    if decimal || metric {
        let places = if x >= 10.0 { 1.0 } else { 100.0 };
        let r = round(x * places) / places;
        let mut t = format!("{}", r);
        if t.contains('.') {
            while t.ends_with('0') {
                t.pop();
            }
            if t.ends_with('.') {
                t.pop();
            }
        }
        return t;
    }
    let w = (x as i64) as f64;
    let f = x - w;
    const NICE: [(f64, &str); 8] = [(0.0, ""), (0.125, "1/8"), (0.25, "1/4"), (1.0 / 3.0, "1/3"), (0.5, "1/2"), (2.0 / 3.0, "2/3"), (0.75, "3/4"), (1.0, "")];
    let best = NICE.iter().enumerate().min_by(|a, b| (a.1 .0 - f).abs().partial_cmp(&(b.1 .0 - f).abs()).unwrap()).unwrap();
    if (best.1 .0 - f).abs() <= 0.06 || x >= 10.0 {
        let w = if best.0 == 7 { w + 1.0 } else { w } as i64;
        let fr = best.1 .1;
        return match (w, fr) {
            (0, "") => "0".to_string(),
            (0, fr) => fr.to_string(),
            (w, "") => format!("{}", w),
            (w, fr) => format!("{} {}", w, fr),
        };
    }
    let r = round(x * 100.0) / 100.0;
    format!("{}", r)
}

/// An ingredient with its leading quantity times `f`.
pub fn scale_line(line: &str, f: f64) -> String {
    if (f - 1.0).abs() < 1e-9 {
        return line.to_string();
    }
    let Some((a, b, dec, n)) = quantity(line) else { return line.to_string() };
    let rest = &line[n..];
    let unit = rest.trim_start().split(|c: char| !c.is_alphabetic()).next().unwrap_or("");
    let mut s = fmt_qty(a * f, dec, unit);
    if let Some(b) = b {
        s += "-";
        s += &fmt_qty(b * f, dec, unit);
    }
    s + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANCAKES: &str = "# Pancakes\n\nServes: 4\nTime: 25 min\nTags: breakfast, sweet\nSource: Gran\n\nThin ones,\nfor a Sunday.\n\n## Ingredients\n\n- 200 g flour\n- 1 1/2 cups milk\n- 2 eggs\n* a pinch of salt\n### For the top:\n- ½ lemon\n- 2-3 tbsp sugar\n\n## Method\n\n1. Whisk the flour, milk,\n   eggs and salt.\n2. Rest *30* minutes.\n\nFry thin, in butter.\n\n## Notes\n\nKeeps a day.\n";

    #[test]
    fn reading() {
        let r = Recipe::parse(PANCAKES);
        assert_eq!(r.title, "Pancakes");
        assert_eq!(r.serves, Some(4));
        assert_eq!(r.time, "25 min");
        assert_eq!(r.tags, ["breakfast", "sweet"]);
        assert_eq!(r.source, "Gran");
        assert_eq!(r.intro, "Thin ones, for a Sunday.");
        assert_eq!(r.ingredients.len(), 7);
        assert_eq!(r.ingredients[3], Item::Ingredient("a pinch of salt".into()));
        assert_eq!(r.ingredients[4], Item::Group("For the top".into()));
        assert_eq!(r.steps, ["Whisk the flour, milk, eggs and salt.", "Rest *30* minutes.", "Fry thin, in butter."]);
        assert_eq!(r.notes, "Keeps a day.");
        assert!(r.matches("LEMON pan"));
        assert!(r.matches("sweet"));
        assert!(!r.matches("chocolate"));
        let t = Recipe::parse(TEMPLATE);
        assert_eq!((t.title.as_str(), t.serves), ("New recipe", Some(4)));
        assert!(t.ingredients.is_empty() && t.steps.is_empty()); // the empty "- " and "1. "
        assert_eq!(Recipe::parse("just text").title, "Untitled");
    }

    #[test]
    fn scaling() {
        assert_eq!(scale_line("200 g flour", 1.5), "300 g flour");
        assert_eq!(scale_line("1 1/2 cups milk", 0.5), "3/4 cups milk");
        assert_eq!(scale_line("2 eggs", 1.5), "3 eggs");
        assert_eq!(scale_line("1 egg", 1.5), "1 1/2 egg");
        assert_eq!(scale_line("½ lemon", 2.0), "1 lemon");
        assert_eq!(scale_line("1½ tsp salt", 2.0), "3 tsp salt");
        assert_eq!(scale_line("3/4 cup oats", 2.0), "1 1/2 cup oats");
        assert_eq!(scale_line("2-3 tbsp sugar", 2.0), "4-6 tbsp sugar");
        assert_eq!(scale_line("1.5 kg potatoes", 0.5), "0.75 kg potatoes");
        assert_eq!(scale_line("1,5 l stock", 2.0), "3 l stock");
        assert_eq!(scale_line("125 ml cream", 1.5), "190 ml cream"); // 187.5 to the nearest 5
        assert_eq!(scale_line("a pinch of salt", 3.0), "a pinch of salt");
        assert_eq!(scale_line("1 onion", 1.0 / 3.0), "1/3 onion");
        assert_eq!(scale_line("2 cloves garlic", 0.25), "1/2 cloves garlic");
        assert_eq!(fmt_qty(0.4, false, ""), "0.4");
        let r = Recipe::parse(PANCAKES);
        let s = r.scaled(8);
        assert_eq!(s[0], Item::Ingredient("400 g flour".into()));
        assert_eq!(s[5], Item::Ingredient("1 lemon".into()));
        assert_eq!(Recipe::parse("# X\n## Ingredients\n- 2 eggs\n").scaled(10)[0], Item::Ingredient("2 eggs".into())); // no servings: as written
    }

    #[test]
    fn showing() {
        let r = Recipe::parse(PANCAKES);
        let t = r.render(2);
        assert!(t.starts_with("Serves 2 (written for 4), 25 min\n\nThin ones, for a Sunday.\n\n## Ingredients\n\n- 100 g flour\n- 3/4 cups milk\n"));
        assert!(t.contains("\n**For the top**\n\n- 1/4 lemon\n- 1-1 1/2 tbsp sugar\n"));
        assert!(t.contains("## Method\n\n1. Whisk the flour, milk, eggs and salt.\n2. Rest \\*30\\* minutes.\n3. Fry thin, in butter.\n"));
        assert!(t.ends_with("## Notes\n\nKeeps a day.\n\n> Tags: breakfast, sweet. From: Gran\n"));
        assert_eq!(fold("Crème brûlée, 180°, ⅓ cup, ½ tsp"), "Crème brûlée, 180°, 1/3 cup, ½ tsp");
        assert_eq!(search_key("Crème Brûlée ⅓"), "creme brulee 1/3");
    }
}
