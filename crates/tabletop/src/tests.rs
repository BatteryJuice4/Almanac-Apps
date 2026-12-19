extern crate std;
use crate::*;
use std::vec::Vec;

#[test]
fn reversi_counts() {
    // the published number of games of each length
    fn perft(b: &reversi::Board, depth: u32) -> u64 {
        if depth == 0 {
            return 1;
        }
        let m = b.moves();
        if m == 0 {
            return 1;
        }
        (0..64u8).filter(|s| m >> s & 1 == 1).map(|s| {
            let mut n = *b;
            assert!(n.play(s));
            perft(&n, depth - 1)
        }).sum()
    }
    let b = reversi::Board::default();
    for (d, want) in [4, 12, 56, 244, 1396, 8200, 55092, 390_216].into_iter().enumerate() {
        assert_eq!(perft(&b, d as u32 + 1), want);
    }
    assert!(!b.clone().play(0) && !b.clone().play(27));
    assert_eq!(reversi::Board::from_text(&b.to_text()), Some(b));
    assert_eq!(reversi::Board::from_text("3 1 0 64"), None);
}

#[test]
fn reversi_player() {
    let mut rng = Rng::new(5);
    let mut won = [0; 2];
    for game in 0..12 {
        let mut b = reversi::Board::default();
        let mut n = 0;
        while !b.over() {
            let strong = (b.turn == 0) == (game % 2 == 0);
            let m = reversi::best_move(&b, if strong { 2 } else { 0 }, &mut rng).unwrap();
            assert!(b.play(m));
            n += 1;
            assert!(n <= 60);
        }
        let strong = game % 2;
        won[(b.count(strong) < b.count(1 - strong)) as usize] += 1;
    }
    assert!(won[0] >= 10, "{won:?}");
    let b = reversi::Board { discs: [1 << 1 | 1 << 2, 1 << 3], turn: 0, last: None };
    let mut b2 = b;
    assert!(b2.play(4) && b2.over() && b2.count(0) == 4);
}

#[test]
fn checkers_counts() {
    fn perft(b: &checkers::Board, depth: u32) -> u64 {
        let m = b.moves();
        if depth == 1 {
            return m.len() as u64;
        }
        m.iter().map(|m| {
            let mut n = b.clone();
            n.play(m);
            perft(&n, depth - 1)
        }).sum()
    }
    let b = checkers::Board::default();
    for (d, want) in [7, 49, 302, 1469, 7361, 36768, 179_740, 845_931].into_iter().enumerate() {
        assert_eq!(perft(&b, d as u32 + 1), want);
    }
}

#[test]
fn checkers_rules() {
    use checkers::*;
    let set = |v: &[(u8, usize, u8)], turn| {
        let mut b = Board::default();
        b.at = [0; 64];
        b.turn = turn;
        v.iter().for_each(|(s, p, k)| b.at[*s as usize] = piece(*p, *k));
        b
    };
    // a double jump must be finished, and comes before any other move
    let b = set(&[(56, 0, MAN), (62, 0, MAN), (49, 1, MAN), (35, 1, MAN)], 0);
    let m = b.moves();
    assert_eq!(m.len(), 1);
    assert_eq!((m[0].path.as_slice(), m[0].taken), (&[56u8, 42, 28][..], 1 << 49 | 1 << 35));
    // crowned by a jump: it stops there though it could go on as a king
    let b = set(&[(17, 0, MAN), (10, 1, MAN), (12, 1, MAN)], 0);
    let m = b.moves();
    assert_eq!(m[0].path, [17, 3]);
    let mut n = b.clone();
    n.play(&m[0]);
    assert_eq!(n.at[3], piece(0, KING));
    // a king may go round and end where it began
    let b = set(&[(10, 0, KING), (19, 1, MAN), (35, 1, MAN), (33, 1, MAN), (17, 1, MAN)], 0);
    assert!(b.moves().iter().any(|m| m.path == [10, 28, 42, 24, 10]));
    // nobody left to move loses
    assert_eq!(set(&[(1, 1, MAN)], 0).result(), Some(Some(1)));
    // coming back a third time is a draw
    let mut b = set(&[(1, 0, KING), (62, 1, KING)], 0);
    for (k, (f, t)) in [(1, 8), (62, 55), (8, 1), (55, 62), (1, 8), (62, 55), (8, 1), (55, 62)].into_iter().enumerate() {
        assert_eq!(b.result(), None, "{k}");
        b.play(&Move { path: std::vec![f, t], taken: 0 });
    }
    assert_eq!(b.result(), Some(None));
    assert_eq!(Board::from_text(&b.to_text()), Some(b));
}

#[test]
fn checkers_player() {
    let mut rng = Rng::new(9);
    let mut points = 0;
    for game in 0..10 {
        let mut b = checkers::Board::default();
        let strong = game % 2;
        let r = loop {
            if let Some(r) = b.result() {
                break r;
            }
            let m = checkers::best_move(&b, if b.turn == strong { 2 } else { 0 }, &mut rng).unwrap();
            b.play(&m);
        };
        points += match r {
            Some(w) if w == strong => 2,
            None => 1,
            _ => 0,
        };
    }
    assert!(points >= 17, "{points}");
}

#[test]
fn backgammon_rules() {
    use backgammon::*;
    let game = |a: &[(usize, u8)], b: &[(usize, u8)], roll: (u8, u8)| {
        let side = |v: &[(usize, u8)]| {
            let mut s = [0u8; 26];
            v.iter().for_each(|(p, n)| s[*p] = *n);
            s[0] = 15 - s.iter().sum::<u8>();
            s
        };
        let mut g = Game::new(1, [0, 0]);
        g.men = Men { at: [side(a), side(b)] };
        g.turn = 0;
        g.roll = Some(roll);
        g.dice = if roll.0 == roll.1 { std::vec![roll.0; 4] } else { std::vec![roll.0.max(roll.1), roll.0.min(roll.1)] };
        g
    };
    // on the bar: in first, and only where there is room (the other holds my 24 and 20)
    let g = game(&[(25, 1), (6, 5)], &[(1, 2), (5, 2)], (5, 3));
    assert_eq!(g.steps(), [Step { from: 25, to: 22, die: 3 }]);
    // either die could be played but not both: the higher must be
    let g = game(&[(12, 1)], &[(25 - 2, 2)], (6, 4)); // 12-6, 12-8; then 2 is held
    assert_eq!(g.steps(), [Step { from: 12, to: 6, die: 6 }]);
    // a die played first that would stop the second is not allowed
    let g = game(&[(10, 1), (3, 1)], &[(25 - 5, 2), (25 - 9, 2)], (5, 1));
    assert!(g.steps().iter().all(|s| s.from == 3 || s.die != 1), "{:?}", g.steps());
    // off: the exact place, or the farthest man with a higher die
    let g = game(&[(4, 2), (2, 1)], &[(1, 1)], (6, 2));
    let s = g.steps();
    assert!(s.contains(&Step { from: 4, to: 0, die: 6 }) && s.contains(&Step { from: 2, to: 0, die: 2 }) && !s.contains(&Step { from: 2, to: 0, die: 6 }));
    // not while one is still outside
    let g = game(&[(7, 1), (2, 2)], &[(1, 1)], (2, 2));
    assert!(g.steps().iter().all(|s| s.to != 0 || s.from == 2) && g.steps().iter().all(|s| s.to != 0));
    // a hit sends the man to the bar
    let mut g = game(&[(8, 2)], &[(25 - 5, 1)], (3, 1));
    assert!(g.step(Step { from: 8, to: 5, die: 3 }));
    assert_eq!((g.men.at[1][25], g.men.at[1][20], g.dice.as_slice()), (1, 0, &[1u8][..]));
    // what a win is worth
    assert_eq!(game(&[], &[(3, 14)], (1, 2)).winner(), Some((0, 1)));
    assert_eq!(game(&[], &[(3, 15)], (1, 2)).winner(), Some((0, 2)));
    assert_eq!(game(&[], &[(3, 14), (22, 1)], (1, 2)).winner(), Some((0, 3)));
    let g = Game::new(77, [2, 1]);
    assert_eq!(Game::from_text(&g.to_text()), Some(g));
}

#[test]
fn backgammon_player() {
    use backgammon::*;
    let mut rng = Rng::new(3);
    let mut play = |strong: usize, weak: usize, games: u32| {
        let mut won = 0;
        for k in 0..games {
            let mut g = Game::new(k * 7 + 1, [0; 2]);
            let me = (k % 2) as usize;
            let mut turns = 0;
            while g.winner().is_none() {
                if g.roll.is_none() {
                    g.throw();
                }
                for s in best_play(&g, if g.turn == me { strong } else { weak }, &mut rng) {
                    assert!(g.steps().contains(&s));
                    g.step(s);
                }
                assert!(g.steps().is_empty() || g.winner().is_some());
                if g.winner().is_none() {
                    g.end_turn();
                }
                assert_eq!((g.men.at[0].iter().sum::<u8>(), g.men.at[1].iter().sum::<u8>()), (15, 15));
                turns += 1;
                assert!(turns < 600);
            }
            won += (g.winner().unwrap().0 == me) as u32;
        }
        won
    };
    let easy = play(1, 0, 200);
    let hard = play(2, 1, 300);
    std::println!("medium beats easy {easy} of 200, hard beats medium {hard} of 300");
    assert!(easy > 120 && hard > 150);
}

fn go_board(rows: &[&str], turn: usize) -> go::Game {
    // laid by turns, passing where one side has more
    let n = rows.len();
    let mut g = go::Game::new(n, 0);
    for (r, l) in rows.iter().enumerate() {
        for (c, ch) in l.bytes().enumerate() {
            let who = match ch {
                b'X' => 0,
                b'O' => 1,
                _ => continue,
            };
            g.board.turn = who;
            let p = g.board.point(r, c);
            assert!(g.board.legal(p), "{r} {c}");
            g.board.play(p);
        }
    }
    g.board.turn = turn;
    g
}

#[test]
fn go_rules() {
    use go::*;
    // a ko: taken, and not taken back at once
    let mut g = Game::new(9, 0);
    let p = |r: u16, c: u16| (r + 1) * 11 + c + 1u16;
    for (r, c) in [(0, 1), (0, 2), (1, 0), (1, 3), (2, 1), (2, 2), (1, 2), (1, 1)] {
        assert!(g.play(p(r, c)), "{r} {c}");
    }
    assert_eq!(g.board.taken, [0, 1]);
    assert!(g.board.stone(p(1, 2)).is_none() && !g.legal(p(1, 2)));
    assert!(g.play(p(8, 8)) && g.play(p(8, 0)) && g.legal(p(1, 2)));
    let t = g.to_text();
    assert_eq!(Game::from_text(&t).unwrap().to_text(), t);
    // no suicide, but a move that takes is not one
    let g = go_board(&["..O......", "OOO......", ".........", ".........", ".........", ".........", ".........", ".........", "........."], 0);
    assert!(g.legal(p(0, 1)) && g.legal(p(0, 0)));
    let g = go_board(&[".O.......", "O........", ".........", ".........", ".........", ".........", ".........", ".........", "........."], 0);
    assert!(!g.legal(p(0, 0)));
    let g = go_board(&[".OX......", "OX.......", "X........", ".........", ".........", ".........", ".........", ".........", "........."], 0);
    assert!(g.legal(p(0, 0)));
    // the count: a wall down the middle
    let rows = ["...XO....", "...XO....", "...XO....", "...XO....", "...XO....", "...XO....", ".O.XO....", "...XO....", "...XO...."];
    let mut g = go_board(&rows, 0);
    assert_eq!(g.board.area(&[]), 9 - 1 - 45 + 0);
    assert!(g.play(PASS) && g.play(PASS) && g.passed() && !g.play(p(0, 0)));
    g.guess_dead(&mut Rng::new(1));
    assert_eq!(g.dead, [p(6, 1)]);
    assert_eq!(g.margin2(), (36 - 45) * 2 - 15);
    g.toggle_dead(p(6, 1));
    assert!(g.dead.is_empty());
    assert_eq!(Game::new(19, 9).board.turn, 1);
    assert_eq!(stars(&Board::new(9), 5).len(), 5);
}

#[test]
fn go_chains() {
    // random games: the liberties kept as it goes are the ones there, and nothing stands without
    use go::*;
    let mut rng = Rng::new(11);
    for n in [9, 13, 19] {
        let mut g = Game::new(n, 0);
        for _ in 0..n * n * 2 {
            let moves: Vec<u16> = (0..n * n).map(|k| g.board.point(k / n, k % n)).filter(|p| g.legal(*p)).collect();
            if moves.is_empty() {
                break;
            }
            assert!(g.play(moves[rng.below(moves.len() as u32) as usize]));
            for k in 0..n * n {
                let p = g.board.point(k / n, k % n);
                if g.board.stone(p).is_some() {
                    let w = n as u16 + 2;
                    let all = g.board.stones(p);
                    let libs = all.iter().flat_map(|q| [q - w, q - 1, q + 1, q + w]).filter(|q| {
                        let (r, c) = ((*q / w) as usize, (*q % w) as usize);
                        (1..=n).contains(&r) && (1..=n).contains(&c) && g.board.stone(*q).is_none()
                    }).count();
                    assert!(libs > 0);
                    assert_eq!(libs as u16, g.board.kept_libs(p));
                }
            }
        }
    }
}

#[test]
fn go_player() {
    use go::*;
    let think = |g: &Game, level, seed| {
        let mut t = Thinker::new(g, level, Rng::new(seed));
        while !t.slice(20) {}
        t.answer(g)
    };
    let p = |r: u16, c: u16| (r + 1) * 11 + c + 1u16;
    // takes stones that are about to fall, and saves its own
    let rows = [".........", "...XX....", "..XOOX...", "..XOOX...", "...X.....", ".........", ".........", ".........", "........."];
    // at once, or by closing the way out first
    assert!([p(4, 4), p(4, 5), p(5, 4)].map(Some).contains(&think(&go_board(&rows, 0), 1, 2)));
    let mut points = 0;
    for k in 0..6 {
        let mut g = Game::new(9, 0);
        let strong = k % 2;
        while !g.passed() && g.resigned.is_none() && g.moves.len() < 200 {
            match think(&g, if g.board.turn == strong { 1 } else { 0 }, g.moves.len() as u32 + k as u32 * 1000) {
                Some(m) => assert!(g.play(m)),
                None => g.resigned = Some(g.board.turn),
            }
        }
        g.guess_dead(&mut Rng::new(1));
        let winner = g.resigned.map_or((g.margin2() < 0) as usize, |r| 1 - r);
        std::println!("game {k}: {} moves, {:?} resigned, margin {}", g.moves.len(), g.resigned, g.margin2());
        points += (winner == strong) as u32;
    }
    assert!(points >= 5, "{points}");
}

/// Counts what a move costs, for guessing at the device's time: `cargo test --release -- --ignored
/// --nocapture cost`.
#[test]
#[ignore]
fn cost() {
    for n in [9, 13, 19] {
        for level in 0..3 {
            let g = go::Game::new(n, 0);
            let t0 = std::time::Instant::now();
            let mut t = go::Thinker::new(&g, level, Rng::new(1));
            let mut slices = 0;
            while !t.slice(10) {
                slices += 1;
            }
            let all = t0.elapsed();
            std::println!("go {n} level {level}: {} ms, a slice of 10 {} us, {} KB", all.as_millis(), all.as_micros() / (slices + 1), t.bytes() / 1024);
        }
    }
    let mut rng = Rng::new(1);
    let mut b = checkers::Board::default();
    let mut top = 0;
    while b.result().is_none() {
        let t0 = std::time::Instant::now();
        let m = checkers::best_move(&b, 2, &mut rng).unwrap();
        top = top.max(t0.elapsed().as_micros());
        b.play(&m);
    }
    std::println!("checkers hard: at most {top} us");
    let mut b = reversi::Board::default();
    let mut top = 0;
    while !b.over() {
        let t0 = std::time::Instant::now();
        let m = reversi::best_move(&b, 2, &mut rng).unwrap();
        top = top.max(t0.elapsed().as_micros());
        b.play(m);
    }
    std::println!("reversi hard: at most {top} us");
    let mut top = 0;
    let mut g = backgammon::Game::new(4, [0; 2]);
    while g.winner().is_none() {
        if g.roll.is_none() {
            g.throw();
        }
        let t0 = std::time::Instant::now();
        let v = backgammon::best_play(&g, 2, &mut rng);
        top = top.max(t0.elapsed().as_micros());
        v.into_iter().for_each(|s| { g.step(s); });
        g.end_turn();
    }
    std::println!("backgammon hard: at most {top} us");
}
