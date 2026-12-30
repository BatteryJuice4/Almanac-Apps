//! A page made ready to show: blocks of the text view's light Markdown (one paragraph,
//! heading, list item, quote or rule each), the addresses its links go to, and its title.
//! Links are written `[text](l:N)`, N an index into `links`, so long addresses never
//! reach the text view; long pages are shown a part at a time (a text view holds 32 KB).
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// The most text in one part (the text view takes 32767 bytes; room for the part links).
pub const PART_MAX: usize = 30_000;

#[derive(Default)]
pub struct Doc {
    pub title: String,
    pub blocks: Vec<String>,
    pub links: Vec<String>,
    /// The page's forms; their controls in the text link to `f:FORM.FIELD`.
    pub forms: Vec<crate::form::Form>,
}

/// Latin-1's letters (U+00C0..U+00FF) as ASCII.
const LATIN1: [&str; 64] = [
    "A", "A", "A", "A", "A", "A", "AE", "C", "E", "E", "E", "E", "I", "I", "I", "I", //
    "D", "N", "O", "O", "O", "O", "O", "x", "O", "U", "U", "U", "U", "Y", "Th", "ss", //
    "a", "a", "a", "a", "a", "a", "ae", "c", "e", "e", "e", "e", "i", "i", "i", "i", //
    "d", "n", "o", "o", "o", "o", "o", "/", "o", "u", "u", "u", "u", "y", "th", "y",
];
/// Latin Extended-A (U+0100..U+017F), two letters each: the base letter of each pair.
const EXT_A: &str = "AaAaAaCcCcCcCcDdDdEeEeEeEeEeGgGgGgGgHhHhIiIiIiIiIiJjJjKkkLlLlLlLlLlNnNnNnnNnOoOoOoOoRrRrRrSsSsSsSsTtTtTtUuUuUuUuUuUuWwYyYZzZzZzs";

/// Whether the device's fonts draw `c` themselves (docs/unicode.md in the OS: stage 1's
/// Latin letters and symbols; Greek and Cyrillic come with stage 2).
pub fn drawn(c: char) -> bool {
    matches!(c as u32,
        0x20..=0x7E | 0xA1..=0xAC | 0xAE..=0x17F | 0x192 | 0x218..=0x21B
        | 0x370..=0x3FF | 0x400..=0x4FF
        | 0x2013 | 0x2014 | 0x2018..=0x201E | 0x2020..=0x2022 | 0x2026 | 0x2030
        | 0x2032 | 0x2033 | 0x2039 | 0x203A | 0x20AC | 0x2122 | 0x2190..=0x2193
        | 0x2713 | 0xFFFD)
}

/// What the device shows for `c`: itself if its fonts draw it, else the nearest ASCII
/// ("?" if none). Spaces of every width become one space; invisible ones nothing.
pub fn fold_into(out: &mut String, c: char) {
    match c as u32 {
        0x09 | 0xA0 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000 => out.push(' '),
        0xAD | 0x200B..=0x200D | 0x2060 | 0xFEFF => {}
        0x2010..=0x2012 | 0x2015 | 0x2212 => out.push('-'),
        _ if drawn(c) => out.push(c),
        _ => plain_into(out, c),
    }
}

/// Text for comparing: the nearest ASCII in lower case, so "Crème" and "creme" match and
/// sort together.
pub fn search_key(text: &str) -> String {
    let mut s = String::new();
    for c in text.chars() {
        plain_into(&mut s, c);
    }
    s.make_ascii_lowercase();
    s
}

/// The nearest ASCII ("?" if none): for file names and for comparing text without
/// accents (`search_key`).
pub fn plain_into(out: &mut String, c: char) {
    let u = c as u32;
    if u < 0x80 {
        out.push(if c == '\t' { ' ' } else { c });
        return;
    }
    let s: &str = match u {
        0xA0 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000 => " ",
        0xAD | 0x200B..=0x200D | 0x2060 | 0xFEFF => "",
        0xA9 => "(c)",
        0xAE => "(R)",
        0x2122 => "(TM)",
        0xAB | 0xBB | 0x201C | 0x201D | 0x201E | 0x2033 => "\"",
        0x2018 | 0x2019 | 0x201A | 0x2032 | 0xB4 => "'",
        0x2010..=0x2015 | 0x2212 => "-",
        0x2026 => "...",
        0x2022 | 0x2023 | 0x25CF | 0x25E6 | 0xB7 | 0x2043 => "*",
        0xB0 => " deg",
        0xD7 => "x",
        0xF7 => "/",
        0xBD => "1/2",
        0xBC => "1/4",
        0xBE => "3/4",
        0xA3 => "GBP",
        0x20AC => "EUR",
        0xA5 => "JPY",
        0xA2 => "c",
        0xA7 => "S",
        0xB6 => "P",
        0xB1 => "+/-",
        0xB2 => "2",
        0xB3 => "3",
        0xB9 => "1",
        0xBF => "?",
        0xA1 => "!",
        0x2039 => "<",
        0x203A => ">",
        0x2190 => "<-",
        0x2192 => "->",
        0x2264 => "<=",
        0x2265 => ">=",
        0x2260 => "!=",
        0xC0..=0xFF => LATIN1[(u - 0xC0) as usize],
        0x100..=0x17F => {
            let i = (u - 0x100) as usize;
            &EXT_A[i.min(EXT_A.len() - 1)..i.min(EXT_A.len() - 1) + 1]
        }
        _ => "?",
    };
    out.push_str(s);
}

/// Text as the device shows it (`fold_into`), escaped for the text view: its marks shown
/// as they are.
pub fn escape_into(out: &mut String, text: &str) {
    for c in text.chars() {
        if matches!(c, '\\' | '*' | '[' | ']' | '{' | '}') { // braces: the OS's spans (revision 35)
            out.push('\\');
        }
        fold_into(out, c);
    }
}

/// Text as the device shows it (`fold_into`), not escaped (titles).
pub fn fold(text: &str) -> String {
    let mut s = String::new();
    for c in text.chars() {
        fold_into(&mut s, c);
    }
    s
}

pub fn escape(text: &str) -> String {
    let mut s = String::new();
    escape_into(&mut s, text);
    s
}

/// A block whose text could be read as a mark at its start ("# ", "- ", "1. ", "> ",
/// "---", and revision 35's ": ") gets a backslash before it.
pub fn guard_start(block: &str) -> String {
    match block.chars().next() {
        Some(c) if matches!(c, '#' | '>' | '-' | '+' | ':') || c.is_ascii_digit() => format!("\\{}", block),
        _ => String::from(block),
    }
}

impl Doc {
    /// Shows form field (fi, ii)'s value again in its control's link (after the user
    /// changed it). Returns whether the control was found.
    pub fn refresh_control(&mut self, fi: usize, ii: usize) -> bool {
        let Some(f) = self.forms.get(fi).and_then(|f| f.fields.get(ii)) else {
            return false;
        };
        let mut text = String::new();
        escape_into(&mut text, &crate::form::shown(f));
        let target = alloc::format!("](f:{}.{})", fi, ii);
        for b in self.blocks.iter_mut() {
            let Some(end) = b.find(&target) else { continue };
            // the link's '[': the nearest one before that no backslash escapes
            let bytes = b.as_bytes();
            let mut i = end;
            while i > 0 {
                i -= 1;
                if bytes[i] == b'[' && (i == 0 || bytes[i - 1] != b'\\') {
                    b.replace_range(i + 1..end, &text);
                    return true;
                }
            }
        }
        false
    }

    pub fn link(&mut self, url: String) -> usize {
        self.links.push(url);
        self.links.len() - 1
    }

    /// A block of plain text (escaped).
    pub fn text(&mut self, t: &str) {
        let t = t.trim();
        if !t.is_empty() {
            self.blocks.push(guard_start(&escape(t)));
        }
    }

    /// Plain text, a line a block, its marks shown as they are.
    pub fn from_plain(title: String, body: &str) -> Doc {
        let mut d = Doc { title, ..Doc::default() };
        for line in body.lines() {
            d.text(line);
        }
        d
    }

    /// Where each part starts (block indexes): blocks up to PART_MAX bytes a part.
    pub fn parts(&self) -> Vec<usize> {
        let mut starts = alloc::vec![0];
        let mut size = 0;
        for (i, b) in self.blocks.iter().enumerate() {
            let n = b.len().min(PART_MAX) + 2;
            if size > 0 && size + n > PART_MAX {
                starts.push(i);
                size = 0;
            }
            size += n;
        }
        starts
    }

    /// Part `p` (from 0) as the text view's text, with links to the parts around it.
    pub fn part_text(&self, p: usize) -> String {
        let starts = self.parts();
        let p = p.min(starts.len() - 1);
        let end = starts.get(p + 1).copied().unwrap_or(self.blocks.len());
        let mut out = String::new();
        if p > 0 {
            out.push_str(&format!("[Previous part](p:{})\n\n", p - 1));
        }
        for b in &self.blocks[starts[p]..end] {
            if b.len() > PART_MAX {
                let mut cut = PART_MAX;
                while !b.is_char_boundary(cut) {
                    cut -= 1;
                }
                out.push_str(&b[..cut]);
            } else {
                out.push_str(b);
            }
            out.push_str("\n\n");
        }
        if p + 1 < starts.len() {
            out.push_str(&format!("---\n\n[Next part ({} of {})](p:{})", p + 2, starts.len(), p + 1));
        }
        out
    }

    /// The whole page for Reader: headings and lists kept, links as their text,
    /// escapes taken away.
    pub fn plain_text(&self, url: &str) -> String {
        let mut out = format!("# {}\n\n{}\n\n", self.title, url);
        for b in &self.blocks {
            out.push_str(&unmark(b));
            out.push_str("\n\n");
        }
        out
    }
}

/// A block's text without link targets, spans and escapes; bold marks are left (Markdown).
pub(crate) fn unmark(b: &str) -> String {
    let mut out = String::new();
    let mut it = b.chars().peekable();
    let mut in_link = false;
    let mut spans = 0;
    while let Some(c) = it.next() {
        match c {
            '\\' => {
                if let Some(n) = it.next() {
                    out.push(n);
                }
            }
            '{' if matches!(it.clone().nth(1), Some('|')) => {
                it.next(); // a span's start: "{r|"
                it.next();
                spans += 1;
            }
            '}' if spans > 0 => spans -= 1,
            '[' => in_link = true,
            ']' if in_link => {
                in_link = false;
                if it.peek() == Some(&'(') {
                    for c in it.by_ref() {
                        if c == ')' {
                            break;
                        }
                    }
                }
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn showing() {
        assert_eq!(fold("Crème “brûlée” – 5 € Łódź Ωμέγα Жук"), "Crème “brûlée” – 5 € Łódź Ωμέγα Жук");
        assert_eq!(fold("a\u{A0}b\u{200B}c\u{2010}d \u{2264} \u{1F600}"), "a bc-d <= ?");
        assert_eq!(escape("*é*"), "\\*é\\*");
        assert_eq!(search_key("Crème BRÛLÉE Straße"), "creme brulee strasse");
    }
}
