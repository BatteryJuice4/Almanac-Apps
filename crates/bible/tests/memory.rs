//! The importer's heap use, with its files on disk (as on the device): run with
//! `BIBLE_ZIP=path/to/eBible_usfm.zip cargo test --release --test memory -- --nocapture`
//! (any source the importer reads: a zip, an OSIS, Zefania or USX file, a VPL text).
//! `BIBLE_OUT=file.bible` keeps the file made.

use std::alloc::{GlobalAlloc, Layout, System};
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use bible::convert::{self, Import, Step, Store};

struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let n = NOW.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(n, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static A: Counting = Counting;

struct Disk(std::path::PathBuf);

impl Store for Disk {
    fn size(&mut self, n: &str) -> Option<u32> {
        std::fs::metadata(self.0.join(n)).ok().map(|m| m.len() as u32)
    }
    fn read(&mut self, n: &str, off: u32, len: usize) -> Option<Vec<u8>> {
        let mut f = std::fs::File::open(self.0.join(n)).ok()?;
        f.seek(SeekFrom::Start(off as u64)).ok()?;
        let mut v = Vec::with_capacity(len);
        f.take(len as u64).read_to_end(&mut v).ok()?;
        Some(v)
    }
    fn write(&mut self, n: &str, d: &[u8]) -> bool {
        std::fs::write(self.0.join(n), d).is_ok()
    }
    fn append(&mut self, n: &str, d: &[u8]) -> bool {
        std::fs::OpenOptions::new().append(true).create(true).open(self.0.join(n)).and_then(|mut f| f.write_all(d)).is_ok()
    }
    fn rename(&mut self, a: &str, b: &str) -> bool {
        std::fs::rename(self.0.join(a), self.0.join(b)).is_ok()
    }
    fn remove(&mut self, n: &str) {
        let _ = std::fs::remove_file(self.0.join(n));
    }
}

/// What the app gives: its heap is 1.5 MB on the smallest device.
const BUDGET: u32 = 640 * 1024;

#[test]
fn peak_heap() {
    let Ok(path) = std::env::var("BIBLE_ZIP") else { return };
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("bible-memory");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let name = std::path::Path::new(&path).file_name().unwrap().to_string_lossy().into_owned();
    std::fs::copy(&path, dir.join(&name)).unwrap();
    let mut store = Disk(dir.clone());
    let srcs = convert::sources(&mut store, &[name]);
    assert!(!srcs.is_empty(), "not a source");
    let mut imp = Import::new(&mut store, srcs, &[("title", "T")], "b.bible");
    let base = NOW.load(Relaxed);
    let mut worst = (0usize, String::new());
    let mut reading = 0usize;
    let mut steps = 0;
    loop {
        PEAK.store(NOW.load(Relaxed), Relaxed);
        let r = imp.step(&mut store, BUDGET);
        let peak = PEAK.load(Relaxed) - base;
        steps += 1;
        match r {
            Step::Working(_, what) => {
                if what.starts_with("Reading") {
                    reading = reading.max(peak);
                }
                if peak > worst.0 {
                    worst = (peak, what);
                }
            }
            Step::Done => break,
            Step::Failed(w) => panic!("{w}"),
        }
    }
    eprintln!("{steps} steps; peak heap {} KB ({}); reading books {} KB; {} books, {} verses", worst.0 / 1024, worst.1, reading / 1024, imp.books(), imp.verses());
    if let Ok(out) = std::env::var("BIBLE_OUT") {
        std::fs::copy(dir.join("b.bible"), out).unwrap();
    }
    assert!(std::fs::metadata(dir.join("b.bible")).unwrap().len() > 1_000_000);
    assert!(worst.0 < 1024 * 1024, "over 1 MB");
    let _ = std::fs::remove_dir_all(&dir);
}
