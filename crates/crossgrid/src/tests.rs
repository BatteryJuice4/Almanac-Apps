use super::*;

const SRC: &str = r##"ipuz({"version":"http://ipuz.org/v2","kind":["http://ipuz.org/crossword#1"],
"title":"T &amp; <b>co</b>","dimensions":{"width":3,"height":3},
"puzzle":[[1,{"cell":2,"style":{"shapebg":"circle"}},"#"],[3,0,"4"],[null,5,{"cell":0,"value":"e"}]],
"solution":[["a","B","#"],["C",{"value":"DX"},"E"],[null,"F","E"]],
"clues":{"Across:Over":[[1,"One &lt; two"],{"number":3,"clue":"Three","enumeration":"3"},["5","Five"]],"Down":[["1","d1"],[2,"d2"],[4,"d4"]],"Zones":[]}});"##;

fn p() -> Puzzle {
    Puzzle::parse(SRC).unwrap()
}

#[test]
fn reads_ipuz() {
    let p = p();
    assert_eq!(p.title, "T & co");
    let w: Vec<_> = p.words.iter().map(|w| (w.across, w.label.as_str(), w.clue.as_str(), w.cells.clone())).collect();
    assert_eq!(
        w,
        [
            (true, "1", "One < two", vec![0, 1]),
            (true, "3", "Three (3)", vec![3, 4, 5]),
            (true, "5", "Five", vec![7, 8]),
            (false, "1", "d1", vec![0, 3]),
            (false, "2", "d2", vec![1, 4, 7]),
            (false, "4", "d4", vec![5, 8]),
        ]
    );
    assert!(p.cells[1].circle && p.cells[6].void && !p.cells[2].void && !p.cells[2].open);
    assert_eq!((p.cells[8].given, p.cells[4].answer, p.squares(), p.has_solution()), (Some('E'), Some('D'), 7, true));
}

#[test]
fn refuses() {
    for (s, e) in [
        ("", Bad::Format),
        ("{}", Bad::Format),
        ("}{", Bad::Format),
        (r#"{"kind":["http://ipuz.org/sudoku#1"]}"#, Bad::NotCrossword),
        (r#"{"kind":"http://ipuz.org/crossword#1","dimensions":{"width":99,"height":3}}"#, Bad::TooBig),
        (r#"{"kind":"http://ipuz.org/crossword#1","dimensions":{"width":2,"height":2},"puzzle":[]}"#, Bad::Format),
        (r#"{"kind":"crossword","dimensions":{"width":2,"height":2},"puzzle":[[0,0],[0,"\q"]]}"#, Bad::Format),
    ] {
        assert_eq!(Puzzle::parse(s), Err(e), "{}", s);
    }
    for i in 0..SRC.len() {
        let _ = Puzzle::parse(&SRC[..i]); // cut anywhere: no panic
        let _ = Puzzle::parse(&SRC[i..]);
    }
    let deep = "[".repeat(5000);
    assert_eq!(Json::parse(&deep), None);
}

#[test]
fn bars_and_numbers() {
    let p = Puzzle::parse(
        r#"{"kind":["http://ipuz.org/crossword#1"],"dimensions":{"width":4,"height":2},"styles":{"b":{"barred":"R"}},
        "puzzle":[[0,{"cell":0,"style":"b"},0,0],[0,0,{"cell":0,"style":{"barred":"T"}},0]],"clues":{"Across":["a","b","c"]}}"#,
    )
    .unwrap();
    let w: Vec<_> = p.words.iter().map(|w| (w.label.as_str(), w.clue.as_str(), w.cells.clone())).collect();
    assert_eq!(
        w,
        [("1", "a", vec![0, 1]), ("3", "b", vec![2, 3]), ("5", "c", vec![4, 5, 6, 7]), ("1", "", vec![0, 4]), ("2", "", vec![1, 5]), ("4", "", vec![3, 7])]
    );
    assert!(!p.has_solution());
}

#[test]
fn json_strings() {
    // "~" stands for a backslash and a "u"
    let j = |s: &str| Json::parse(&s.replace('~', "\\u"));
    assert_eq!(j(r#""a~00e9~d83d~de00\n\/""#), Some(Json::Str("a\u{e9}\u{1F600}\n/".into())));
    assert_eq!(j(r#""~d83dx""#), Some(Json::Str("\u{FFFD}x".into()))); // half a pair
    for bad in [r#""~d83d~0041""#, r#""~00""#, r#""\x""#, "[1,]", "{\"a\" 1}", "tru", "1 2"] {
        assert_eq!(j(bad), None, "{}", bad);
    }
    assert_eq!(plain("a <i>b</i> &#233; &nope; 1 < 2 & 3"), "a b \u{e9} &nope; 1 < 2 & 3");
}

#[test]
fn play() {
    let p = p();
    let mut g = Game::new(&p);
    assert_eq!((g.at, g.across), (0, true));
    assert!(g.write(&p, 'a') && g.write(&p, 'x'));
    assert!(!g.write(&p, ' '));
    assert_eq!(g.at, 1);
    g.next_word(&p, false);
    assert_eq!((g.at, g.across), (3, true));
    g.next_word(&p, true);
    assert_eq!(g.at, 0); // full: its first square
    assert_eq!(g.check(&p, Scope::All), 1);
    assert_eq!(g.marks[1], Mark::Wrong);
    let kept = Game::parse(&g.text(&p), &p).unwrap();
    assert_eq!(kept, g);
    g.tap(&p, 1);
    g.erase(&p);
    assert_eq!((g.letters[1], g.marks[1], g.at), (None, Mark::None, 1));
    g.erase(&p);
    assert_eq!((g.letters[0], g.at), (None, 0));
    g.reveal(&p, Scope::Word);
    assert_eq!((g.letters[0], g.letters[1], g.shown()), (Some('A'), Some('B'), 2));
    g.write(&p, 'z'); // a letter shown stays
    assert_eq!(g.letters[0], Some('A'));
    assert!(!g.tap(&p, 2) && !g.tap(&p, 6) && !g.tap(&p, 900));
    for (i, c) in [(3, 'c'), (4, 'd'), (5, 'e')] {
        g.at = i;
        g.write(&p, c);
    }
    assert_eq!(g.state(&p), State::Open);
    g.at = 7;
    g.write(&p, 'g');
    assert_eq!(g.state(&p), State::Full { wrong: true });
    g.at = 7;
    g.write(&p, 'f');
    assert_eq!(g.state(&p), State::Solved);
    g.at = 8;
    g.write(&p, 'q'); // given
    assert_eq!(g.letters[8], Some('E'));
}

#[test]
fn moves_and_kept() {
    let p = p();
    let mut g = Game::new(&p);
    g.arrow(&p, 0, 1);
    assert_eq!((g.at, g.across), (0, false)); // turns first
    g.arrow(&p, 0, 1);
    assert_eq!(g.at, 3);
    g.arrow(&p, 0, 1); // left out below: stays
    assert_eq!(g.at, 3);
    g.arrow(&p, -1, 0);
    g.arrow(&p, -1, 0);
    assert_eq!((g.at, g.across), (3, true));
    // the word's other squares are filled: write goes to the empty one
    g.letters[4] = Some('D');
    g.write(&p, 'c');
    assert_eq!(g.at, 5);
    for bad in ["", "crossword 2\nat 0 across\ndone 0 of 7\n", "crossword 1\nat 2 across\ndone 0 of 7\n", "crossword 1\nat 0 across\ndone 0 of 7\nAB.\n"] {
        assert_eq!(Game::parse(bad, &p), None);
    }
    assert_eq!(Game::parse("crossword 1\nat 0 across\ndone 0 of 7\nABC\n...\n...\n...\n...\n...\n", &p), None); // a letter on a block
    assert!(Game::parse("crossword 1\nat 0 across\ndone 0 of 7\nAé.\n...\n...\n...\n...\n...\n", &p).is_some());
}

#[test]
fn progress_words() {
    let p = p();
    let mut g = Game::new(&p);
    assert_eq!(progress(&g.text(&p)).as_deref(), Some("14%")); // the letter given
    g.reveal(&p, Scope::All);
    assert_eq!(progress(&g.text(&p)).as_deref(), Some("Solved"));
    assert_eq!(progress("crossword 1\nat 0 across\ndone 0 of 7\n"), None);
    assert!(right('É', 'E') && right('E', 'É') && !right('E', 'F'));
}

/// The app's own puzzles can be read, and their solutions fit their clues.
#[test]
fn own_puzzles() {
    extern crate std;
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/crossword.pda/puzzles");
    let mut n = 0;
    for f in std::fs::read_dir(dir).unwrap() {
        let p = Puzzle::parse(&std::fs::read_to_string(f.unwrap().path()).unwrap()).unwrap();
        assert!(p.has_solution() && p.words.iter().all(|w| !w.clue.is_empty()));
        assert!(p.cells.iter().enumerate().all(|(i, c)| !c.open || (p.word_at(i, true).is_some() && p.word_at(i, false).is_some())));
        n += 1;
    }
    assert_eq!(n, 4);
}
