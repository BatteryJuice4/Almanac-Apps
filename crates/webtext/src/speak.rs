//! A page read aloud (the Browser's Read Aloud, pda.h revisions 75 and 76): each block of a
//! part as the text view shows it, without its marks, cut into pieces a sentence or so long;
//! and, for a word heard, which match of it a search of the text view finds
//! (`pda::ctl::find_nth`), counting as the view does: case and accents ignored.
use alloc::string::String;
use alloc::vec::Vec;

use crate::doc::{search_key, Doc};

/// A block as the text view shows it: link targets, spans, escapes and marks left out
/// (a heading's `#`s, a quote's `>`, a list item's `-`, bold's `*`).
pub fn shown(block: &str) -> String {
    let t = crate::doc::unmark(block);
    let mut rest = t.as_str();
    let raw = block.trim_start();
    if raw.starts_with('#') || raw.starts_with('>') || raw.starts_with("- ") || raw.starts_with("* ") {
        rest = rest.trim_start_matches(|c| matches!(c, '#' | '>' | '-' | '*')).trim_start();
    }
    if raw.starts_with("---") && raw.trim_matches('-').is_empty() {
        return String::new(); // a rule
    }
    rest.chars().filter(|&c| c != '*').collect()
}

/// One piece to say: the block (its index in the part), the words, where they start in the
/// block's shown text.
pub struct Piece {
    pub block: usize,
    pub text: String,
    pub at: usize,
}

/// The pieces of part `p` of a page, each at most `max` bytes, cut after a sentence where it
/// can be, else a comma or a space.
pub fn pieces(doc: &Doc, p: usize, max: usize) -> Vec<Piece> {
    let mut out = Vec::new();
    let starts = doc.parts();
    let p = p.min(starts.len() - 1);
    let end = starts.get(p + 1).copied().unwrap_or(doc.blocks.len());
    for (i, b) in doc.blocks[starts[p]..end].iter().enumerate() {
        let s = shown(b);
        let mut from = 0;
        while from < s.len() {
            let rest = &s[from..];
            let lead = rest.len() - rest.trim_start().len();
            let rest = rest.trim_start();
            if rest.is_empty() {
                break;
            }
            let n = cut(rest, max);
            let words = rest[..n].trim_end();
            if words.chars().any(|c| c.is_alphanumeric()) {
                out.push(Piece { block: i, text: String::from(words), at: from + lead });
            }
            from += lead + n;
        }
    }
    out
}

/// Where to end a piece of `t` at most `max` bytes long.
fn cut(t: &str, max: usize) -> usize {
    if t.len() <= max {
        return t.len();
    }
    let mut win = max;
    while !t.is_char_boundary(win) {
        win -= 1;
    }
    for marks in [&['.', '!', '?'][..], &[';', ':'][..], &[','][..], &[' '][..]] {
        let at = t[..win]
            .char_indices()
            .filter(|(_, c)| marks.contains(c))
            .map(|(i, c)| i + c.len_utf8())
            .filter(|&i| i > max / 4)
            .last();
        if let Some(at) = at {
            return at;
        }
    }
    win.max(1)
}

/// Which match `word` (at `at` in block `block` of part `p`, as `shown` gives it) is in the text
/// view showing that part: for `pda::ctl::find_nth`. The part's text begins with a link to
/// the one before it when it is not the first.
pub fn word_nth(doc: &Doc, p: usize, block: usize, at: usize, word: &str) -> Option<usize> {
    let w = search_key(word);
    if w.is_empty() {
        return None;
    }
    let starts = doc.parts();
    let p = p.min(starts.len() - 1);
    let mut before = String::new();
    if p > 0 {
        before.push_str("Previous part\n");
    }
    for b in doc.blocks.get(starts[p]..starts[p] + block)? {
        before.push_str(&shown(b));
        before.push('\n');
    }
    let s = shown(doc.blocks.get(starts[p] + block)?);
    let mut at = at.min(s.len());
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    before.push_str(&s[..at]);
    Some(search_key(&before).matches(w.as_str()).count() + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(blocks: &[&str]) -> Doc {
        Doc { blocks: blocks.iter().map(|b| String::from(*b)).collect(), ..Doc::default() }
    }

    #[test]
    fn shown_without_marks() {
        assert_eq!(shown("## The **big** day"), "The big day");
        assert_eq!(shown("- one [link](l:3) here"), "one link here");
        assert_eq!(shown("> said \\*so\\*"), "said so");
        assert_eq!(shown("---"), "");
    }

    #[test]
    fn pieces_and_matches() {
        let d = doc(&["# The page", "The keeper climbed the stair. The lamp was lit.", "---", "the end"]);
        let ps = pieces(&d, 0, 20);
        assert_eq!(ps[0].text, "The page");
        assert_eq!((ps[1].block, ps[1].text.as_str(), ps[1].at), (1, "The keeper climbed", 0));
        assert!(ps.iter().all(|p| p.block != 2)); // the rule says nothing
        let last = ps.last().unwrap();
        assert_eq!((last.block, last.text.as_str()), (3, "the end"));
        // "the" in "the stair": after "The" (page), "The" (keeper) and "the" in "climbed the"?
        let at = "The keeper climbed the stair".find("the stair").unwrap();
        assert_eq!(word_nth(&d, 0, 1, at, "the"), Some(3));
        assert_eq!(word_nth(&d, 0, 3, 0, "the"), Some(5));
    }
}
