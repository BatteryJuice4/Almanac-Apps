//! How much memory each stage of turning a big page into text takes (the Browser's styled
//! path), with a counting allocator. Uses build/speed/pages from tests/speed/mkpages.py;
//! skipped if they are not there. `cargo test --release --test memory -- --nocapture`
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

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

fn kb(n: usize) -> usize {
    n / 1024
}

/// Runs `f`, printing the memory kept after it and the most reached during it.
fn stage<T>(name: &str, f: impl FnOnce() -> T) -> T {
    let before = IN_USE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let t = f();
    let after = IN_USE.load(Ordering::Relaxed);
    println!("{:28} kept {:6} KB  most {:6} KB  (in use {:6} KB)", name, kb(after.saturating_sub(before)),
             kb(PEAK.load(Ordering::Relaxed) - before), kb(after));
    t
}

#[test]
fn big_page() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/speed/pages");
    let (Ok(html), Ok(css)) = (std::fs::read(format!("{dir}/big.html")), std::fs::read_to_string(format!("{dir}/big.css"))) else {
        println!("no pages: run tests/speed/mkpages.py build/speed/pages");
        return;
    };
    let start = IN_USE.load(Ordering::Relaxed);
    let text = stage("decode", || webtext::html::decode(&html, "text/html; charset=utf-8"));
    let tree = stage("dom::parse", || webtext::dom::parse(&text));
    println!("  {} nodes", tree.nodes.len());
    let mut sheet = stage("css sheet", || {
        let mut s = webtext::css::Sheet::default();
        s.add(&css);
        s
    });
    stage("inline sheets", || {
        let (inline, _) = webtext::css::sheets_in(&tree, "https://www.test/big.html");
        sheet.add(&inline);
    });
    let styles = stage("css::compute", || webtext::css::compute(&tree, &sheet));
    let doc = stage("tree_to_doc", || webtext::html::tree_to_doc("https://www.test/big.html", &tree, Some(&styles), false, None));
    let all = IN_USE.load(Ordering::Relaxed) - start + html.len();
    println!("  styled path: {} KB held at the end with the page's bytes, {}x the page", all / 1024, all / html.len());
    println!("  {} blocks, {} links", doc.blocks.len(), doc.links.len());
    drop(styles);
    stage("streaming to_doc", || webtext::html::to_doc("https://www.test/big.html", &text));
    if let Some(n) = webtext::article::find(&tree) {
        stage("article_doc", || webtext::html::article_doc("https://www.test/big.html", &tree, n, None));
    }
}
