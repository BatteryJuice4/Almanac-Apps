//! What laying out the big page graphically costs, against turning it into text (the
//! Browser's way): time on this PC and memory, on build/speed/pages from
//! tests/speed/mkpages.py (skipped if they are not there).
//!
//!   cargo test --release --test bench -- --nocapture
//!
//! The device's time is this PC's times its slowness: the simulator's `speed show` says
//! how much slower the device is than this PC (docs/browser-speed.md).
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use webtext::{css, dom, html};

struct Counted;
static IN_USE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let now = IN_USE.fetch_add(l.size(), Ordering::Relaxed) + l.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        IN_USE.fetch_sub(l.size(), Ordering::Relaxed);
    }
}

#[global_allocator]
static A: Counted = Counted;

/// Runs `f` `runs` times: the fastest run's ms, the memory most in use beyond `base`.
fn measure<T>(runs: u32, f: impl Fn() -> T) -> (f64, usize, T) {
    let base = IN_USE.load(Ordering::Relaxed);
    PEAK.store(base, Ordering::Relaxed);
    let mut best = f64::MAX;
    let mut last = None;
    for _ in 0..runs {
        let t = Instant::now();
        let r = f();
        best = best.min(t.elapsed().as_secs_f64() * 1000.0);
        last = Some(r);
    }
    (best, PEAK.load(Ordering::Relaxed) - base, last.unwrap())
}

#[test]
fn big_page() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/speed/pages");
    let (Ok(page), Ok(sheet_text)) = (std::fs::read_to_string(format!("{dir}/big.html")), std::fs::read_to_string(format!("{dir}/big.css"))) else {
        println!("no pages: run tests/speed/mkpages.py build/speed/pages");
        return;
    };
    let base = "https://www.test/big.html";
    // the Browser's way: tree, the sheet's text-changing rules, styles, text
    let (ms_text, mem_text, doc) = measure(5, || {
        let tree = dom::parse(&page);
        let mut s = css::Sheet::default();
        s.add(&sheet_text);
        let st = css::compute(&tree, &s);
        html::tree_to_doc(base, &tree, Some(&st), false, None)
    });
    // laid out: tree, every rule, styles, boxes and lines
    let (ms_layout, mem_layout, laid) = measure(5, || {
        let tree = dom::parse(&page);
        let mut s = css::Sheet::keeping_all();
        s.add(&sheet_text);
        layout::lay_out(&tree, &s, 240.0)
    });
    // the layout alone, the tree and sheet made already
    let tree = dom::parse(&page);
    let mut s = css::Sheet::keeping_all();
    s.add(&sheet_text);
    let (ms_alone, mem_alone, _) = measure(5, || layout::lay_out(&tree, &s, 240.0));
    println!("page {} KB, {} nodes", page.len() / 1024, tree.nodes.len());
    println!("as text (the Browser):    {:7.1} ms here, {:5} KB at most; {} blocks", ms_text, mem_text / 1024, doc.blocks.len());
    println!("laid out (all of it):     {:7.1} ms here, {:5} KB at most", ms_layout, mem_layout / 1024);
    println!("  the layout alone:       {:7.1} ms here, {:5} KB at most", ms_alone, mem_alone / 1024);
    println!(
        "  {} boxes, {} lines, {} letters, {} items, {:.0} px tall ({:.0} screens of 240x240)",
        laid.boxes,
        laid.lines,
        laid.glyphs,
        laid.items.len(),
        laid.height,
        laid.height / 240.0
    );
    assert!(laid.lines > 100 && laid.height > 2000.0);
}
