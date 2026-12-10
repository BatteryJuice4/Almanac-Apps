//! The books of the Bible by their USFM codes (Paratext's book list), in the order the
//! app lists them: the Old Testament, the deuterocanonical books, the New Testament.
//! A book a file has that is not here is kept, with the file's own names, after these.

/// Where a book is listed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Old = 0,
    Deutero = 1,
    New = 2,
    Other = 3,
}

impl Group {
    pub fn from_u8(v: u8) -> Group {
        match v {
            0 => Group::Old,
            1 => Group::Deutero,
            2 => Group::New,
            _ => Group::Other,
        }
    }
}

/// A known book: its code, group, English name, short name and abbreviation.
pub struct Known {
    pub code: &'static str,
    pub group: Group,
    pub name: &'static str,
    pub short: &'static str,
    pub abbr: &'static str,
}

const fn k(code: &'static str, group: Group, name: &'static str, short: &'static str, abbr: &'static str) -> Known {
    Known { code, group, name, short, abbr }
}

use Group::*;

/// In listing order.
pub static KNOWN: &[Known] = &[
    k("GEN", Old, "Genesis", "Genesis", "Gen"),
    k("EXO", Old, "Exodus", "Exodus", "Exod"),
    k("LEV", Old, "Leviticus", "Leviticus", "Lev"),
    k("NUM", Old, "Numbers", "Numbers", "Num"),
    k("DEU", Old, "Deuteronomy", "Deuteronomy", "Deut"),
    k("JOS", Old, "Joshua", "Joshua", "Josh"),
    k("JDG", Old, "Judges", "Judges", "Judg"),
    k("RUT", Old, "Ruth", "Ruth", "Ruth"),
    k("1SA", Old, "1 Samuel", "1 Samuel", "1 Sam"),
    k("2SA", Old, "2 Samuel", "2 Samuel", "2 Sam"),
    k("1KI", Old, "1 Kings", "1 Kings", "1 Kgs"),
    k("2KI", Old, "2 Kings", "2 Kings", "2 Kgs"),
    k("1CH", Old, "1 Chronicles", "1 Chronicles", "1 Chr"),
    k("2CH", Old, "2 Chronicles", "2 Chronicles", "2 Chr"),
    k("EZR", Old, "Ezra", "Ezra", "Ezra"),
    k("NEH", Old, "Nehemiah", "Nehemiah", "Neh"),
    k("EST", Old, "Esther", "Esther", "Esth"),
    k("JOB", Old, "Job", "Job", "Job"),
    k("PSA", Old, "Psalms", "Psalms", "Ps"),
    k("PRO", Old, "Proverbs", "Proverbs", "Prov"),
    k("ECC", Old, "Ecclesiastes", "Ecclesiastes", "Eccl"),
    k("SNG", Old, "Song of Songs", "Song of Songs", "Song"),
    k("ISA", Old, "Isaiah", "Isaiah", "Isa"),
    k("JER", Old, "Jeremiah", "Jeremiah", "Jer"),
    k("LAM", Old, "Lamentations", "Lamentations", "Lam"),
    k("EZK", Old, "Ezekiel", "Ezekiel", "Ezek"),
    k("DAN", Old, "Daniel", "Daniel", "Dan"),
    k("HOS", Old, "Hosea", "Hosea", "Hos"),
    k("JOL", Old, "Joel", "Joel", "Joel"),
    k("AMO", Old, "Amos", "Amos", "Amos"),
    k("OBA", Old, "Obadiah", "Obadiah", "Obad"),
    k("JON", Old, "Jonah", "Jonah", "Jonah"),
    k("MIC", Old, "Micah", "Micah", "Mic"),
    k("NAM", Old, "Nahum", "Nahum", "Nah"),
    k("HAB", Old, "Habakkuk", "Habakkuk", "Hab"),
    k("ZEP", Old, "Zephaniah", "Zephaniah", "Zeph"),
    k("HAG", Old, "Haggai", "Haggai", "Hag"),
    k("ZEC", Old, "Zechariah", "Zechariah", "Zech"),
    k("MAL", Old, "Malachi", "Malachi", "Mal"),
    k("TOB", Deutero, "Tobit", "Tobit", "Tob"),
    k("JDT", Deutero, "Judith", "Judith", "Jdt"),
    k("ESG", Deutero, "Esther (Greek)", "Esther (Greek)", "Esg"),
    k("WIS", Deutero, "Wisdom of Solomon", "Wisdom", "Wis"),
    k("SIR", Deutero, "Sirach", "Sirach", "Sir"),
    k("BAR", Deutero, "Baruch", "Baruch", "Bar"),
    k("LJE", Deutero, "Letter of Jeremiah", "Letter of Jeremiah", "Let Jer"),
    k("S3Y", Deutero, "Song of the Three Young Men", "Song of the Three", "Sg Three"),
    k("SUS", Deutero, "Susanna", "Susanna", "Sus"),
    k("BEL", Deutero, "Bel and the Dragon", "Bel and the Dragon", "Bel"),
    k("1MA", Deutero, "1 Maccabees", "1 Maccabees", "1 Macc"),
    k("2MA", Deutero, "2 Maccabees", "2 Maccabees", "2 Macc"),
    k("3MA", Deutero, "3 Maccabees", "3 Maccabees", "3 Macc"),
    k("4MA", Deutero, "4 Maccabees", "4 Maccabees", "4 Macc"),
    k("1ES", Deutero, "1 Esdras", "1 Esdras", "1 Esd"),
    k("2ES", Deutero, "2 Esdras", "2 Esdras", "2 Esd"),
    k("MAN", Deutero, "Prayer of Manasseh", "Prayer of Manasseh", "Pr Man"),
    k("PS2", Deutero, "Psalm 151", "Psalm 151", "Ps 151"),
    k("ODA", Deutero, "Odes", "Odes", "Odes"),
    k("PSS", Deutero, "Psalms of Solomon", "Psalms of Solomon", "Pss Sol"),
    k("DAG", Deutero, "Daniel (Greek)", "Daniel (Greek)", "Dag"),
    k("LAO", Deutero, "Laodiceans", "Laodiceans", "Laod"),
    k("MAT", New, "Matthew", "Matthew", "Matt"),
    k("MRK", New, "Mark", "Mark", "Mark"),
    k("LUK", New, "Luke", "Luke", "Luke"),
    k("JHN", New, "John", "John", "John"),
    k("ACT", New, "Acts", "Acts", "Acts"),
    k("ROM", New, "Romans", "Romans", "Rom"),
    k("1CO", New, "1 Corinthians", "1 Corinthians", "1 Cor"),
    k("2CO", New, "2 Corinthians", "2 Corinthians", "2 Cor"),
    k("GAL", New, "Galatians", "Galatians", "Gal"),
    k("EPH", New, "Ephesians", "Ephesians", "Eph"),
    k("PHP", New, "Philippians", "Philippians", "Phil"),
    k("COL", New, "Colossians", "Colossians", "Col"),
    k("1TH", New, "1 Thessalonians", "1 Thessalonians", "1 Thess"),
    k("2TH", New, "2 Thessalonians", "2 Thessalonians", "2 Thess"),
    k("1TI", New, "1 Timothy", "1 Timothy", "1 Tim"),
    k("2TI", New, "2 Timothy", "2 Timothy", "2 Tim"),
    k("TIT", New, "Titus", "Titus", "Titus"),
    k("PHM", New, "Philemon", "Philemon", "Phlm"),
    k("HEB", New, "Hebrews", "Hebrews", "Heb"),
    k("JAS", New, "James", "James", "Jas"),
    k("1PE", New, "1 Peter", "1 Peter", "1 Pet"),
    k("2PE", New, "2 Peter", "2 Peter", "2 Pet"),
    k("1JN", New, "1 John", "1 John", "1 John"),
    k("2JN", New, "2 John", "2 John", "2 John"),
    k("3JN", New, "3 John", "3 John", "3 John"),
    k("JUD", New, "Jude", "Jude", "Jude"),
    k("REV", New, "Revelation", "Revelation", "Rev"),
];

/// Codes that hold no Bible text (front and back matter, glossaries, introductions).
pub fn is_peripheral(code: &str) -> bool {
    matches!(code, "FRT" | "BAK" | "OTH" | "INT" | "CNC" | "GLO" | "TDX" | "NDX" | "XXA" | "XXB" | "XXC" | "XXD" | "XXE" | "XXF" | "XXG")
}

pub fn known(code: &str) -> Option<(usize, &'static Known)> {
    KNOWN.iter().enumerate().find(|(_, b)| b.code == code)
}

/// The listing position of a book: known books in table order, others after.
pub fn order(code: &str) -> usize {
    known(code).map(|(i, _)| i).unwrap_or(KNOWN.len())
}
