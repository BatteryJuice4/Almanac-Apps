extern crate std;
use crate::*;

/// Counts answers by trying, to two: nothing of the reasoning is used.
fn answers(p: &Puzzle) -> u32 {
    fn go(p: &Puzzle, u: &[Vec<u8>], cells: &mut Vec<u8>, found: &mut u32) {
        let n = p.kind.n() as u8;
        let fits = |cells: &[u8], c: usize, v: u8| {
            !u.iter().filter(|u| u.contains(&(c as u8))).flatten().any(|q| cells[*q as usize] == v)
                && p.signs.iter().all(|s| {
                    let (l, h) = (s.low as usize, s.high as usize);
                    !(l == c && cells[h] > 0 && v >= cells[h]) && !(h == c && cells[l] > 0 && v <= cells[l])
                })
        };
        let next = (0..cells.len()).filter(|c| cells[*c] == 0).map(|c| (c, (1..=n).filter(|v| fits(cells, c, *v)).collect::<Vec<u8>>())).min_by_key(|x| x.1.len());
        let Some((c, vs)) = next else {
            *found += 1;
            return;
        };
        for v in vs {
            cells[c] = v;
            go(p, u, cells, found);
            cells[c] = 0;
            if *found > 1 {
                return;
            }
        }
    }
    let mut found = 0;
    go(p, &units(p.kind), &mut p.given.clone(), &mut found);
    found
}

#[test]
fn puzzles() {
    for kind in KINDS {
        for level in 0..3 {
            let t0 = std::time::Instant::now();
            let (mut given, mut signs, mut harder, mut top) = (0, 0, 0, 0);
            const MANY: u32 = 60;
            for seed in 1..=MANY {
                let t = std::time::Instant::now();
                let p = make(kind, level, seed);
                top = top.max(t.elapsed().as_micros());
                assert_eq!(answers(&p), 1, "{kind:?} {level} {seed}");
                let g = Game { cells: p.answer.clone(), ..Game::new(p.clone()) };
                assert!(g.solved() && !g.clashes().contains(&true));
                given += p.given.iter().filter(|v| **v > 0).count();
                signs += p.signs.len();
                let u = Rules::new(kind);
                harder += Solver::new(kind.n(), &u, &p.signs, &p.given).solve(false).is_none() as u32;
                if level < 2 {
                    assert_eq!(harder, 0);
                }
            }
            let m = MANY as usize;
            std::println!("{kind:?} level {level}: {} given, {} signs, {harder} of {MANY} need harder reasoning, at most {top} us to make ({} ms with checks)", given / m, signs / m, t0.elapsed().as_millis());
            if level == 2 && kind == Kind::Sudoku9 {
                assert_eq!(harder, MANY);
            }
        }
    }
    assert_eq!(make(Kind::Sudoku9, 2, 7), make(Kind::Sudoku9, 2, 7));
    assert_ne!(make(Kind::Sudoku9, 1, 7).given, make(Kind::Sudoku9, 1, 8).given);
}

#[test]
fn playing() {
    let mut g = Game::new(make(Kind::Sudoku9, 0, 1));
    let fixed = (0..81).find(|c| g.is_given(*c)).unwrap();
    assert!(!g.write(fixed, 5));
    let (c, v, _, _) = g.hint().unwrap();
    assert_eq!(v, g.puzzle.answer[c]);
    // a cell with an empty one beside it in its row
    let c = (0..80).find(|c| c % 9 < 8 && g.cells[*c] == 0 && g.cells[c + 1] == 0).unwrap();
    let v = g.puzzle.answer[c + 1];
    g.note_all();
    assert!(g.notes[c + 1] >> v & 1 == 1);
    let noted = g.notes.clone();
    assert!(g.write(c, v) && g.notes[c] == 0 && g.notes[c + 1] == noted[c + 1] & !(1 << v));
    assert_eq!(g.undo(), Some(c));
    assert_eq!(g.notes, noted);
    // the same number twice in a row shows, and is wrong
    let row = c / 9 * 9;
    let twice = (row..row + 9).map(|k| g.cells[k]).find(|v| *v > 0).unwrap();
    assert!(g.write(c, twice) && g.clashes()[c] && g.wrong() == [c]);
    assert!(g.write(c, 0) && !g.clashes().contains(&true));
    g.note(c, 3);
    let back = Game::from_text(&g.to_text()).unwrap();
    assert_eq!((&back.cells, &back.notes, &back.puzzle), (&g.cells, &g.notes, &g.puzzle));
    assert!(Game::from_text("sudoku9 0 1 0\n123\n").is_none());
    // following the hints solves it
    while let Some((c, v, _, _)) = g.hint() {
        g.write(c, v);
    }
    assert!(g.solved() && (1..=9).all(|v| g.left(v) == 0));
}

#[test]
fn signs() {
    let g = Game::new(make(Kind::More5, 1, 3));
    for s in &g.puzzle.signs {
        assert!(g.puzzle.answer[s.low as usize] < g.puzzle.answer[s.high as usize]);
    }
    let mut g = g;
    let s = *g.puzzle.signs.iter().find(|s| !g.is_given(s.low as usize) && !g.is_given(s.high as usize)).unwrap();
    g.write(s.low as usize, 4);
    g.write(s.high as usize, 2);
    assert!(g.clashes()[s.low as usize] && g.clashes()[s.high as usize]);
}

/// Prints a puzzle's file for the app's screen tests: `KIND=0 LEVEL=1 SEED=7 LEFT=60 cargo test
/// --release -- --ignored --nocapture a_file` (LEFT: cells still empty, the rest filled in).
#[test]
#[ignore]
fn a_file() {
    let n = |k: &str| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(0u32);
    let mut g = Game::new(make(KINDS[n("KIND") as usize], n("LEVEL") as usize, n("SEED")));
    while g.cells.iter().filter(|c| **c == 0).count() > n("LEFT") as usize {
        let (c, v, _, _) = g.hint().unwrap();
        g.write(c, v);
    }
    std::print!("\n>>>\n{}<<<\n", g.to_text());
}
