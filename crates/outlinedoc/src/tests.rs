extern crate std;

use super::*;
use alloc::vec;

const GARDEN: &str = "- Garden\n  - [x] Order seeds\n  - [ ] Dig the beds\n    Two by four metres,\n    by the fence.\n\n    Ask Sam.\n  - Plant\n    - Beans\n- Kitchen\n";

fn texts(o: &Outline) -> Vec<(usize, &str)> {
    o.nodes.iter().map(|n| (n.depth, n.text.as_str())).collect()
}

fn sample() -> Outline {
    // A
    //   B
    //     C
    //   D
    // E
    //   F
    let mut o = Outline::default();
    for (d, t) in [(0, "A"), (1, "B"), (2, "C"), (1, "D"), (0, "E"), (1, "F")] {
        o.nodes.push(Node::new(d, t));
    }
    o
}

#[test]
fn markdown() {
    let o = parse_md(GARDEN);
    assert_eq!(texts(&o), vec![(0, "Garden"), (1, "Order seeds"), (1, "Dig the beds"), (1, "Plant"), (2, "Beans"), (0, "Kitchen")]);
    assert_eq!(o.nodes[1].task, Some(true));
    assert_eq!(o.nodes[2].task, Some(false));
    assert_eq!(o.nodes[0].task, None);
    assert_eq!(o.nodes[2].note, "Two by four metres,\nby the fence.\n\nAsk Sam.");
    assert_eq!(to_md(&o), GARDEN);
    // other ways of writing lists, headings, tabs, an empty item
    let o = parse_md("## Notes\n- n\n# Week\n\n* one\n\t* two\n1. three\n2) four\n-\n+ [X] five\n");
    assert_eq!(texts(&o), vec![(0, "Notes"), (1, "n"), (0, "Week"), (1, "one"), (2, "two"), (1, "three"), (1, "four"), (1, ""), (1, "five")]);
    assert_eq!(o.nodes[8].task, Some(true));
    // a note under a heading's item; a paragraph stays in the heading's section
    let o = parse_md("# A
## B
- c
  more
plain
");
    assert_eq!(texts(&o), vec![(0, "A"), (1, "B"), (2, "c"), (2, "plain")]);
    assert_eq!(o.nodes[2].note, "more");
    // four-space indents read the same as two
    let o = parse_md("- a\n    - b\n        - c\n    - d\n");
    assert_eq!(texts(&o), vec![(0, "a"), (1, "b"), (2, "c"), (1, "d")]);
    // an empty item and an empty box survive a round trip
    let mut o = Outline::default();
    o.nodes.push(Node::new(0, ""));
    o.nodes.push(Node { depth: 1, task: Some(false), ..Node::default() });
    assert_eq!(parse_md(&to_md(&o)), o);
    assert!(parse_md("").is_empty());
}

#[test]
fn tree() {
    let o = sample();
    assert_eq!(o.end(0), 4);
    assert_eq!(o.end(1), 3);
    assert!(o.has_children(1) && !o.has_children(2));
    assert_eq!(o.parent(2), Some(1));
    assert_eq!(o.parent(4), None);
    assert_eq!(o.prev_sibling(3), Some(1));
    assert_eq!(o.prev_sibling(1), None);
    assert_eq!(o.next_sibling(0), Some(4));
    assert_eq!(o.next_sibling(3), None);
    assert_eq!(o.path(2), vec![0, 1]);
}

#[test]
fn showing() {
    let mut o = sample();
    assert_eq!(o.visible(None, false), vec![0, 1, 2, 3, 4, 5]);
    o.nodes[1].folded = true;
    assert_eq!(o.visible(None, false), vec![0, 1, 3, 4, 5]);
    assert_eq!(o.visible(Some(0), false), vec![1, 3]);
    assert_eq!(o.base(Some(0)), 1);
    o.nodes[4].task = Some(true);
    assert_eq!(o.visible(None, true), vec![0, 1, 3]);
    o.reveal(2);
    assert!(!o.nodes[1].folded);
    o.fold_all(true, None);
    assert_eq!(o.visible(None, false), vec![0, 4]);
    assert!(!o.nodes[2].folded); // no children: never folded
    o.fold_all(false, None);
    o.nodes[1].folded = true;
    o.nodes[4].folded = true;
    assert_eq!(o.folds(), "1,4");
    let mut p = sample();
    p.set_folds("1, 4,2,99");
    assert_eq!(p.folds(), "1,4");
}

#[test]
fn adding() {
    let mut o = sample();
    // after a leaf: its next sibling
    assert_eq!(o.add_after(Some(2), None), 3);
    assert_eq!(o.nodes[3].depth, 2);
    // after an open parent: its first child
    let mut o = sample();
    assert_eq!(o.add_after(Some(0), None), 1);
    assert_eq!(o.nodes[1].depth, 1);
    // after a folded parent: after its branch
    let mut o = sample();
    o.nodes[0].folded = true;
    assert_eq!(o.add_after(Some(0), None), 4);
    assert_eq!(o.nodes[4].depth, 0);
    // a box after a box
    let mut o = sample();
    o.nodes[5].task = Some(true);
    let k = o.add_after(Some(5), None);
    assert_eq!(o.nodes[k].task, Some(false));
    // nothing chosen: the end of the view
    let mut o = sample();
    assert_eq!(o.add_after(None, Some(0)), 4);
    assert_eq!(o.nodes[4].depth, 1);
    assert_eq!(o.add_after(None, None), 7);
    let mut o = sample();
    o.nodes[1].folded = true;
    assert_eq!(o.add_child(1), 3);
    assert_eq!(o.nodes[3].depth, 2);
    assert!(!o.nodes[1].folded);
}

#[test]
fn moving() {
    let mut o = sample();
    assert!(!o.indent(0));
    assert!(o.indent(3)); // D under B
    assert_eq!(texts(&o), vec![(0, "A"), (1, "B"), (2, "C"), (2, "D"), (0, "E"), (1, "F")]);
    assert!(o.indent(4)); // E (and F) under A
    assert_eq!(texts(&o), vec![(0, "A"), (1, "B"), (2, "C"), (2, "D"), (1, "E"), (2, "F")]);
    // B out: after A's branch, with C and D
    let mut o = sample();
    assert_eq!(o.outdent(1, None), Some(2));
    assert_eq!(texts(&o), vec![(0, "A"), (1, "D"), (0, "B"), (1, "C"), (0, "E"), (1, "F")]);
    let mut o = sample();
    assert_eq!(o.outdent(0, None), None);
    assert_eq!(o.outdent(1, Some(0)), None); // not out of the branch shown
    assert_eq!(o.outdent(2, Some(0)), Some(2)); // C: after B's branch, before D
    assert_eq!(texts(&o), vec![(0, "A"), (1, "B"), (1, "C"), (1, "D"), (0, "E"), (1, "F")]);
    // up and down by branches
    let mut o = sample();
    assert_eq!(o.move_up(4), Some(0));
    assert_eq!(texts(&o), vec![(0, "E"), (1, "F"), (0, "A"), (1, "B"), (2, "C"), (1, "D")]);
    assert_eq!(o.move_up(0), None);
    assert_eq!(o.move_down(3), Some(4));
    assert_eq!(texts(&o), vec![(0, "E"), (1, "F"), (0, "A"), (1, "D"), (1, "B"), (2, "C")]);
    assert_eq!(o.move_down(4), None);
    let mut o = sample();
    assert_eq!(o.move_down(0), Some(2));
    assert_eq!(texts(&o), vec![(0, "E"), (1, "F"), (0, "A"), (1, "B"), (2, "C"), (1, "D")]);
}

#[test]
fn deleting_and_ticking() {
    let mut o = sample();
    let r = o.delete(1);
    assert_eq!(texts(&o), vec![(0, "A"), (1, "D"), (0, "E"), (1, "F")]);
    assert_eq!(r.nodes.len(), 2);
    o.restore(r);
    assert_eq!(o, sample());
    o.toggle(2);
    assert_eq!(o.nodes[2].task, Some(false));
    o.toggle(2);
    assert_eq!(o.nodes[2].task, Some(true));
    o.nodes[3].task = Some(false);
    assert_eq!(o.progress(0), Some((1, 2)));
    assert_eq!(o.progress(4), None);
}

#[test]
fn finding() {
    let mut o = sample();
    o.nodes[3].note = "see the Beans".into();
    assert_eq!(o.find("beans", None), Some(3));
    assert_eq!(o.find("b", None), Some(1));
    assert_eq!(o.find("b", Some(1)), Some(3));
    assert_eq!(o.find("b", Some(3)), Some(1)); // round again
    assert_eq!(o.find("zz", None), None);
    assert_eq!(o.find("  ", None), None);
    assert_eq!(o.find("É", None), None);
    o.nodes[5].text = "Église".into();
    assert_eq!(o.find("égl", None), Some(5));
}

#[test]
fn opml() {
    let o = parse_md(GARDEN);
    let x = to_opml(&o, "Home & garden");
    assert!(x.contains("<title>Home &amp; garden</title>"));
    assert!(x.contains("_note=\"Two by four metres,&#10;by the fence.&#10;&#10;Ask Sam.\""));
    let (title, back) = parse_opml(&x).unwrap();
    assert_eq!(title, "Home & garden");
    assert_eq!(back, o);
    // other programs' files: attributes in any order, quotes, comments, _complete, entities
    let other = r#"<?xml version="1.0"?>
<!-- made elsewhere -->
<opml version='1.0'><head><title>Trip</title></head>
<body>
  <outline _complete="true" text='Pack &lt;bags&gt;'>
     <outline text="Socks &#x26; shoes"/>
  </outline>
  <outline title="Book" text="Book the train" _status="unchecked"></outline>
</body></opml>"#;
    let (title, o) = parse_opml(other).unwrap();
    assert_eq!(title, "Trip");
    assert_eq!(texts(&o), vec![(0, "Pack <bags>"), (1, "Socks & shoes"), (0, "Book the train")]);
    assert_eq!(o.nodes[0].task, Some(true));
    assert_eq!(o.nodes[2].task, Some(false));
    assert!(parse_opml("<html><body>no</body></html>").is_none());
}

#[test]
fn names_and_text() {
    assert_eq!(file_name("Garden plan"), "Garden_plan.md");
    assert_eq!(file_name("a/b: c?  d"), "ab_c_d.md");
    assert_eq!(file_name("Wochenplan für Mai"), "Wochenplan_fr_Mai.md");
    assert_eq!(file_name("  ..."), "outline.md");
    assert_eq!(file_name("Смета"), "outline.md");
    assert_eq!(file_name("An outline with a very long name indeed"), "An_outline_with_a_very_long.md");
    let taken = |f: &str| f == "Week.md" || f == "Week-2.md";
    assert_eq!(free_file_name("Week", &taken), "Week-3.md");
    assert_eq!(free_file_name("Day", &taken), "Day.md");
    assert_eq!(name_of("Garden_plan.md"), Some("Garden_plan"));
    assert_eq!(name_of("state.txt"), None);
    assert_eq!(name_of(".md"), None);
    assert_eq!(split_title("# Wochenplan für Mai\n\n- a\n", "x.md"), ("Wochenplan für Mai".to_string(), "\n- a\n"));
    assert_eq!(split_title("- a\n", "Garden_plan.md"), ("Garden plan".to_string(), "- a\n"));
    let o = parse_md("- a\n  - b\n");
    let t = with_title("Plan", &o);
    assert_eq!(t, "# Plan\n\n- a\n  - b\n");
    let (title, rest) = split_title(&t, "Plan.md");
    assert_eq!((title.as_str(), parse_md(rest)), ("Plan", o));
    let o = parse_md(GARDEN);
    assert_eq!(o.plain(Some(2)), "[ ] Dig the beds\n  Two by four metres,\n  by the fence.\n  Ask Sam.\n");
    // wrap by characters as 6 pixels each
    let m = |s: &str| s.chars().count() as i32 * 6;
    assert_eq!(wrap("one two three four", 60, 4, &m), vec!["one two", "three four"]);
    assert_eq!(wrap("abcdefghijklmn", 36, 4, &m), vec!["abcdef", "ghijkl", "mn"]);
    assert_eq!(wrap("a b c d e f g h", 18, 2, &m), vec!["a b", "..."]);
    assert_eq!(wrap("aaa bbb ccc ddd eee", 42, 2, &m), vec!["aaa bbb", "ccc..."]);
    assert_eq!(wrap("aaa bbb ccc ddd", 42, 2, &m), vec!["aaa bbb", "ccc ddd"]);
    assert_eq!(wrap("", 60, 3, &m), vec![""]);
}
