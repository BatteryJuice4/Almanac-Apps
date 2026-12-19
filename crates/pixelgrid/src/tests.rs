extern crate std;

use super::*;

// PNG files made by Python's zlib (tools: a few lines of struct + zlib.compress at level 9):
// RGBA 3 x 3 with the Sub, Up and Paeth filters and a Latin-1 title; grey 1-bit 10 x 2; a 4-bit
// palette with a transparent entry; an interlaced one; one 65 pixels wide.
const RGBA: &[u8] = &[137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 3, 0, 0, 0, 3, 8, 6, 0, 0, 0, 86, 40, 181, 191, 0, 0, 0, 15, 116, 69, 88, 116, 84, 105, 116, 108, 101, 0, 84, 105, 110, 121, 32, 99, 97, 102, 233, 190, 249, 68, 52, 0, 0, 0, 48, 73, 68, 65, 84, 120, 218, 99, 252, 207, 192, 240, 159, 241, 23, 3, 3, 39, 63, 39, 35, 19, 35, 195, 127, 134, 255, 172, 255, 25, 190, 127, 255, 254, 159, 229, 87, 19, 55, 195, 239, 202, 45, 12, 245, 245, 245, 12, 0, 14, 194, 15, 54, 8, 33, 248, 102, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];
const GREY1: &[u8] = &[137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 10, 0, 0, 0, 2, 1, 0, 0, 0, 0, 73, 26, 112, 125, 0, 0, 0, 14, 73, 68, 65, 84, 120, 218, 99, 88, 213, 192, 192, 126, 0, 0, 6, 38, 1, 242, 204, 29, 52, 144, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];
const PAL4: &[u8] = &[137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 1, 4, 3, 0, 0, 0, 11, 18, 18, 254, 0, 0, 0, 12, 80, 76, 84, 69, 255, 255, 0, 0, 255, 255, 255, 0, 255, 0, 0, 0, 151, 119, 52, 178, 0, 0, 0, 4, 116, 82, 78, 83, 255, 255, 255, 0, 64, 42, 169, 244, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 96, 84, 6, 0, 0, 40, 0, 37, 169, 103, 98, 8, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];
const INTERLACED: &[u8] = &[137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 0, 0, 0, 1, 32, 218, 98, 110, 0, 0, 0, 14, 73, 68, 65, 84, 120, 218, 99, 96, 96, 96, 248, 255, 31, 0, 3, 3, 1, 255, 47, 239, 77, 28, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];
const BIG: &[u8] = &[137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 65, 0, 0, 0, 1, 8, 0, 0, 0, 0, 164, 196, 156, 245, 0, 0, 0, 12, 73, 68, 65, 84, 120, 218, 99, 96, 160, 20, 0, 0, 0, 66, 0, 1, 222, 124, 169, 132, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];

fn rows(a: &Art) -> std::vec::Vec<std::string::String> {
    (0..a.h)
        .map(|y| (0..a.w).map(|x| char::from_digit(a.get(x as i32, y as i32) as u32, 16).unwrap()).collect())
        .collect()
}

fn art(lines: &[&str]) -> Art {
    let mut a = Art::new(lines[0].len(), lines.len());
    for (y, l) in lines.iter().enumerate() {
        for (x, c) in l.chars().enumerate() {
            a.set(x as i32, y as i32, c.to_digit(16).unwrap() as u8);
        }
    }
    a
}

#[test]
fn inks() {
    assert_eq!(lightness(BLACK), 0);
    assert_eq!(lightness(WHITE), 4);
    assert_eq!(lightness(3), 2);
    assert_eq!(lightness(8), 4); // yellow is light
    assert_eq!(lightness(12), 0); // blue is dark
    // grey: half the pixels white, in a checker
    let cells: std::vec::Vec<Panel> = [(0, 0), (1, 0), (0, 1), (1, 1)].iter().map(|&(x, y)| shade(3, x, y, false)).collect();
    assert_eq!(cells, [Panel::White, Panel::Black, Panel::Black, Panel::White]);
    // dark grey: one in four white; light grey three
    assert_eq!((0..4).filter(|&k| shade(2, k % 2, k / 2, false) == Panel::White).count(), 1);
    assert_eq!((0..4).filter(|&k| shade(4, k % 2, k / 2, false) == Panel::White).count(), 3);
    // orange on a colour screen: red and yellow
    assert_eq!(shade(7, 0, 0, true), Panel::Yellow);
    assert_eq!(shade(7, 1, 0, true), Panel::Red);
    assert_eq!(shade(TRANSPARENT, 4, 8, false), Panel::Black);
    assert_eq!(shade(TRANSPARENT, 5, 8, false), Panel::White);
    assert_eq!(solid(6, true), Some(Panel::Red));
    assert_eq!(solid(6, false), None);
    assert_eq!(solid(12, false), Some(Panel::Black));
    assert_eq!(solid(7, true), None);
    assert_eq!(nearest(250, 10, 10, 255), 6);
    assert_eq!(nearest(240, 240, 240, 255), WHITE);
    assert_eq!(nearest(240, 240, 240, 100), TRANSPARENT);
    assert_eq!(nearest(90, 90, 90, 255), 2);
}

#[test]
fn drawing() {
    let mut a = Art::new(5, 5);
    a.line(0, 0, 4, 2, 1, false);
    assert_eq!(rows(&a), ["10000", "01100", "00011", "00000", "00000"]);
    let mut a = Art::new(5, 4);
    a.rect(1, 3, 3, 0, 2, false, false);
    assert_eq!(rows(&a), ["02220", "02020", "02020", "02220"]);
    a.rect(0, 0, 4, 3, 3, true, false);
    assert!(a.px.iter().all(|&p| p == 3));
    let mut a = Art::new(7, 7);
    a.oval(0, 0, 6, 6, 1, false, false);
    assert_eq!(rows(&a), ["0011100", "0100010", "1000001", "1000001", "1000001", "0100010", "0011100"]);
    let mut a = Art::new(7, 5);
    a.oval(0, 0, 6, 4, 1, true, false);
    assert_eq!(rows(&a), ["0111110", "1111111", "1111111", "1111111", "0111110"]);
    let mut a = Art::new(3, 3);
    a.oval(0, 1, 2, 1, 1, false, false); // one row: all of it
    assert_eq!(rows(&a), ["000", "111", "000"]);
    // mirror
    let mut a = Art::new(6, 2);
    a.line(0, 0, 1, 1, 5, true);
    assert_eq!(rows(&a), ["500005", "050050"]);
    // fill stops at other inks, round corners not crossed
    let mut a = art(&["0010", "0101", "1000", "0000"]);
    a.fill(0, 0, 6, false);
    assert_eq!(rows(&a), ["6610", "6101", "1000", "0000"]);
    a.fill(3, 3, 7, false);
    assert_eq!(rows(&a), ["6610", "6171", "1777", "7777"]); // the corner is walled off
    a.fill(0, 0, 6, false); // the same ink: nothing
    let mut a = art(&["0100", "0100"]);
    a.fill(0, 0, 3, true);
    assert_eq!(rows(&a), ["3133", "3133"]); // the mirror side filled too
    a.fill(9, 9, 1, false); // outside: nothing
}

#[test]
fn changing() {
    let mut a = art(&["120", "345"]);
    a.flip_across();
    assert_eq!(rows(&a), ["021", "543"]);
    a.flip_down();
    assert_eq!(rows(&a), ["543", "021"]);
    let mut a = art(&["12", "34", "56"]);
    a.turn_right();
    assert_eq!(rows(&a), ["531", "642"]);
    let mut a = art(&["123", "456"]);
    a.shift(1, 0);
    assert_eq!(rows(&a), ["312", "645"]);
    a.shift(0, -1);
    assert_eq!(rows(&a), ["645", "312"]);
    assert_eq!(a.replace(4, 9), 1);
    assert_eq!(rows(&a), ["695", "312"]);
    assert_eq!(rows(&a.resized(4, 1)), ["6950"]);
    assert_eq!(a.counts()[9], 1);
    assert_eq!(Art::new(99, 0).w, MAX);
}

#[test]
fn undoing() {
    let mut h = History::default();
    let mut a = Art::new(2, 1);
    h.save(&a);
    a.set(0, 0, 1);
    h.save(&a);
    a.set(1, 0, 2);
    assert!(h.undo(&mut a));
    assert_eq!(rows(&a), ["10"]);
    assert!(h.undo(&mut a));
    assert_eq!(rows(&a), ["00"]);
    assert!(!h.undo(&mut a));
    assert!(h.redo(&mut a) && h.redo(&mut a));
    assert_eq!(rows(&a), ["12"]);
    assert!(!h.can_redo());
    h.save(&a);
    h.drop_if_same(&a); // a change that changed nothing
    assert!(h.undo(&mut a));
    assert_eq!(rows(&a), ["10"]);
    h.save(&a);
    assert!(!h.can_redo()); // a new change ends Redo
    for k in 0..60 {
        a.set(0, 0, (k % 15) as u8 + 1);
        h.save(&a);
    }
    let mut n = 0;
    while h.undo(&mut a) {
        n += 1;
    }
    assert_eq!(n, UNDO_STEPS);
}

#[test]
fn png_files() {
    let a = art(&["0123", "4567", "89ab", "cdef"]);
    let file = to_png(&a, "Sun & moon", 1);
    let (b, title) = from_png(&file).unwrap();
    assert_eq!(b, a);
    assert_eq!(title.as_deref(), Some("Sun & moon"));
    // a title that Latin-1 cannot hold goes in iTXt
    let (_, title) = from_png(&to_png(&a, "Ёлка", 1)).unwrap();
    assert_eq!(title.as_deref(), Some("Ёлка"));
    // a bigger copy: each pixel 3 x 3
    let (big, _) = from_png(&to_png(&art(&["12"]), "", 3)).unwrap();
    assert_eq!(rows(&big), ["111222", "111222", "111222"]);
    let (b, _) = from_png(&to_png(&Art::new(64, 64), "", 1)).unwrap();
    assert_eq!((b.w, b.h), (64, 64));
    assert!(read_png(&file).unwrap().2); // only our inks
    assert!(read_png(GREY1).unwrap().2);
    assert!(!read_png(RGBA).unwrap().2); // colours we would lose
    // other programs' files
    let (b, title) = from_png(RGBA).unwrap();
    assert_eq!(rows(&b), ["690", "c51", "7f3"]);
    assert_eq!(title.as_deref(), Some("Tiny café"));
    let (b, title) = from_png(GREY1).unwrap();
    assert_eq!(rows(&b), ["5151515151", "1111155555"]);
    assert_eq!(title, None);
    let (b, _) = from_png(PAL4).unwrap();
    assert_eq!(rows(&b), ["8bd0"]);
    assert_eq!(from_png(INTERLACED).unwrap_err(), "Interlaced PNG files are not read.");
    assert_eq!(from_png(BIG).unwrap_err(), "Pictures can be at most 64 x 64 pixels.");
    assert_eq!(from_png(b"GIF89a").unwrap_err(), "Not a PNG file.");
    assert!(from_png(&RGBA[..60]).is_err());
}

#[test]
fn names() {
    assert_eq!(file_name("Little ship"), "Little_ship.png");
    assert_eq!(file_name("Ёлка"), "picture.png");
    assert!(file_name("A very long name for a little picture indeed").len() <= 31);
    let taken = |f: &str| f == "picture.png";
    assert_eq!(free_file_name("", &taken), "picture-2.png");
    assert_eq!(title_of("Little_ship.png"), "Little ship");
}
