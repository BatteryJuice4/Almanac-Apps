//! Text as the app compares it: lower case, accents off (Latin, Greek, Cyrillic's ё and
//! й kept apart as the OS does), so "Éphèse" finds "ephese". Like the OS's
//! `ui_char_fold`, but it needs no tables from the OS.

use alloc::string::String;

/// One character folded.
pub fn fold_char(c: char) -> char {
    let lc = c.to_lowercase().next().unwrap_or(c);
    match lc {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ĥ' | 'ħ' => 'h',
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => 's',
        'ţ' | 'ť' | 'ŧ' | 'ț' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ŵ' => 'w',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        'ά' => 'α',
        'έ' => 'ε',
        'ή' => 'η',
        'ί' | 'ϊ' | 'ΐ' => 'ι',
        'ό' => 'ο',
        'ύ' | 'ϋ' | 'ΰ' => 'υ',
        'ώ' => 'ω',
        'ς' => 'σ',
        '’' | '‘' | 'ʼ' => '\'',
        _ => lc,
    }
}

pub fn fold(s: &str) -> String {
    s.chars().map(fold_char).collect()
}

/// A letter or digit: part of a word.
pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

/// The words of a text, folded. An apostrophe ends a word ("LORD’s" is "lord" and "s"),
/// so a search for "lord" finds it.
pub fn words(s: &str) -> impl Iterator<Item = String> + '_ {
    let mut it = s.chars().peekable();
    core::iter::from_fn(move || {
        let mut w = String::new();
        while let Some(&c) = it.peek() {
            if is_word_char(c) {
                break;
            }
            it.next();
        }
        while let Some(c) = it.next() {
            if is_word_char(c) {
                w.push(fold_char(c));
            } else {
                break;
            }
        }
        (!w.is_empty()).then_some(w)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn folds() {
        assert_eq!(fold("Éphèse"), "ephese");
        assert_eq!(fold("ΆΓΙΟΣ"), "αγιοσ");
        let w: Vec<String> = words("“Don’t fear,” said the LORD’s angel—go!").collect();
        assert_eq!(w, ["don", "t", "fear", "said", "the", "lord", "s", "angel", "go"]);
    }
}
