//! ZIM files, the format Kiwix keeps offline wikis in (wiki.openzim.org/wiki/ZIM_file_format),
//! read in parts for the Almanac's Wiki app: no device calls, so it is tested on the PC
//! (`cargo test` here). Our own reader; zstd clusters are unpacked by ruzstd (MIT), xz ones
//! by `xz` (our own).
//!
//! A ZIM file holds entries (an article, a picture, a style sheet, a piece of metadata or a
//! redirect to another entry), each with a namespace letter, an address ("url") and a title.
//! Two lists of pointers sort them by address and by title, so both are found by halving.
//! The contents are in clusters, each packed as a whole: an entry names its cluster and its
//! blob in it.
//!
//! Namespaces: files made with libzim 7 and later (minor version 1) keep everything shown in
//! `C`, metadata in `M` and the main page in `W`; older ones articles in `A`, pictures in
//! `I`, style sheets and scripts in `-`, metadata in `M`.
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod tidy;
pub mod xz;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Ordering;

/// Where the file's bytes come from (the app reads the card a part at a time).
pub trait Source {
    /// Up to `len` bytes from `off` (fewer only at the end), or None on an error.
    fn read(&mut self, off: u64, len: usize) -> Option<Vec<u8>>;
}

#[derive(Debug, PartialEq)]
pub enum Error {
    /// Not a ZIM file (or damaged).
    NotZim,
    /// The card could not be read, or the file ends early.
    Unreadable,
    /// A packing this reader doesn't know (zlib or bzip2, from very old files).
    Packing(u8),
    /// The contents are damaged.
    Damaged,
    /// An entry, or the part of its cluster before it, bigger than `Zim::room`.
    TooBig,
    /// No such entry.
    Missing,
}

pub const MAGIC: u32 = 72_173_914;
/// The biggest blob read (an article's HTML, a picture).
pub const BLOB_MAX: usize = 4 << 20;
const REDIRECT: u16 = 0xFFFF;
const LINK_TARGET: u16 = 0xFFFE;
const DELETED: u16 = 0xFFFD;

pub struct Header {
    pub major: u16,
    pub minor: u16,
    pub entries: u32,
    pub clusters: u32,
    pub url_ptrs: u64,
    pub title_ptrs: u64,
    pub cluster_ptrs: u64,
    pub mime_list: u64,
    /// The main page's entry (an index in address order), if there is one.
    pub main_page: Option<u32>,
    pub checksum: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    /// To the entry with this index.
    Redirect(u32),
    Blob { cluster: u32, blob: u32 },
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub index: u32,
    /// An index into the file's MIME types (None for a redirect).
    pub mime: Option<u16>,
    pub ns: u8,
    pub url: String,
    /// As shown: the title, or the address when it has none.
    pub title: String,
    pub content: Content,
}

pub struct Zim {
    pub head: Header,
    pub mimes: Vec<String>,
    /// The namespace articles are in: b'C' (new files) or b'A'.
    pub content_ns: u8,
    /// The most memory unpacking a cluster may take (the app sets it from the free memory):
    /// a zstd cluster is held whole, an xz one up to the blob read.
    pub room: usize,
    titles: Titles,
}

/// The entries in title order: entry indexes of 4 bytes each, from the header's list (older
/// files: every entry), or the `X/listing/titleOrdered/v1` entry (newer files: articles
/// only), read in place when its cluster isn't packed, else kept.
enum Titles {
    At { off: u64, count: u32 },
    Kept(Vec<u8>),
}

fn le16(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn le32(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}
fn le64(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3], b[i + 4], b[i + 5], b[i + 6], b[i + 7]])
}

fn read_exact(src: &mut dyn Source, off: u64, len: usize) -> Result<Vec<u8>, Error> {
    let b = src.read(off, len).ok_or(Error::Unreadable)?;
    if b.len() < len {
        return Err(Error::Unreadable);
    }
    Ok(b)
}

/// Compares an entry's (namespace, text) with a key's, by bytes as the lists are sorted.
fn cmp_key(ns: u8, text: &str, key_ns: u8, key: &str) -> Ordering {
    ns.cmp(&key_ns).then_with(|| text.as_bytes().cmp(key.as_bytes()))
}

/// `%XX` escapes in a link turned back into the bytes they stand for.
pub fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = |c: u8| (c as char).to_digit(16);
            if let (Some(a), Some(c)) = (h(b[i + 1]), h(b[i + 2])) {
                out.push((a * 16 + c) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).to_string())
}

impl Zim {
    pub fn open(src: &mut dyn Source) -> Result<Zim, Error> {
        let h = src.read(0, 80).ok_or(Error::Unreadable)?;
        if h.len() < 80 || le32(&h, 0) != MAGIC {
            return Err(Error::NotZim);
        }
        let main = le32(&h, 64);
        let head = Header {
            major: le16(&h, 4),
            minor: le16(&h, 6),
            entries: le32(&h, 24),
            clusters: le32(&h, 28),
            url_ptrs: le64(&h, 32),
            title_ptrs: le64(&h, 40),
            cluster_ptrs: le64(&h, 48),
            mime_list: le64(&h, 56),
            main_page: if main == 0xFFFF_FFFF { None } else { Some(main) },
            checksum: le64(&h, 72),
        };
        if !(5..=6).contains(&head.major) {
            return Err(Error::NotZim);
        }
        // the MIME types: strings ending with NUL, then an empty one
        let mut mimes = Vec::new();
        let mut at = head.mime_list;
        'list: loop {
            let b = src.read(at, 1024).ok_or(Error::Unreadable)?;
            if b.is_empty() {
                return Err(Error::NotZim);
            }
            let mut i = 0;
            while let Some(n) = b[i..].iter().position(|&c| c == 0) {
                if n == 0 {
                    break 'list;
                }
                mimes.push(String::from_utf8_lossy(&b[i..i + n]).to_string());
                i += n + 1;
                if mimes.len() > 1000 {
                    return Err(Error::NotZim);
                }
            }
            if i == 0 {
                return Err(Error::NotZim);
            }
            at += i as u64;
        }
        let mut z = Zim { head, mimes, content_ns: b'A', room: usize::MAX, titles: Titles::Kept(Vec::new()) };
        // new files keep articles in C: a file of version 6.1 or later, or one with a C entry
        if z.head.major == 6 && z.head.minor >= 1 {
            z.content_ns = b'C';
        } else if z.head.entries > 0 {
            if let Ok(e) = z.entry(src, z.head.entries - 1) {
                if e.ns >= b'C' && z.find(src, b'C', "").is_some() {
                    z.content_ns = b'C';
                }
            }
        }
        z.titles = z.title_list(src);
        Ok(z)
    }

    fn title_list(&self, src: &mut dyn Source) -> Titles {
        for name in ["listing/titleOrdered/v1", "listing/titleOrdered/v0"] {
            let Some(e) = self.lookup(src, b'X', name) else { continue };
            let Content::Blob { cluster, blob } = e.content else { continue };
            if let Some((off, len)) = self.blob_place(src, cluster, blob) {
                return Titles::At { off, count: (len / 4).min(u32::MAX as u64) as u32 };
            }
            if let Ok(b) = self.blob(src, &e) {
                return Titles::Kept(b);
            }
        }
        let h = &self.head;
        if h.title_ptrs != u64::MAX && h.title_ptrs != 0 {
            return Titles::At { off: h.title_ptrs, count: h.entries };
        }
        Titles::Kept(Vec::new())
    }

    fn title_count(&self) -> u32 {
        match &self.titles {
            Titles::At { count, .. } => *count,
            Titles::Kept(b) => (b.len() / 4) as u32,
        }
    }

    /// Where a blob of a cluster that isn't packed lies in the file: (offset, length).
    pub fn blob_place(&self, src: &mut dyn Source, cluster: u32, blob: u32) -> Option<(u64, u64)> {
        if cluster >= self.head.clusters {
            return None;
        }
        let p = read_exact(src, self.head.cluster_ptrs + 8 * cluster as u64, 8).ok()?;
        let start = le64(&p, 0);
        let info = read_exact(src, start, 1).ok()?[0];
        if info & 0x0F > 1 {
            return None;
        }
        let w = if info & 0x10 != 0 { 8 } else { 4 };
        let o = read_exact(src, start + 1 + blob as u64 * w, 2 * w as usize).ok()?;
        let (a, b) = if w == 8 { (le64(&o, 0), le64(&o, 8)) } else { (le32(&o, 0) as u64, le32(&o, 4) as u64) };
        (b >= a).then_some((start + 1 + a, b - a))
    }

    /// The type of an entry (`text/html` ...), empty for a redirect.
    pub fn mime_of(&self, e: &Entry) -> &str {
        e.mime.and_then(|m| self.mimes.get(m as usize)).map_or("", |s| s.as_str())
    }

    pub fn is_article(&self, e: &Entry) -> bool {
        e.ns == self.content_ns && (matches!(e.content, Content::Redirect(_)) || self.mime_of(e).starts_with("text/html"))
    }

    /// The entry with index `i` (address order).
    pub fn entry(&self, src: &mut dyn Source, i: u32) -> Result<Entry, Error> {
        if i >= self.head.entries {
            return Err(Error::Missing);
        }
        let p = read_exact(src, self.head.url_ptrs + 8 * i as u64, 8)?;
        let off = le64(&p, 0);
        let mut len = 512;
        loop {
            let b = src.read(off, len).ok_or(Error::Unreadable)?;
            if b.len() < 12 {
                return Err(Error::Damaged);
            }
            let mime = le16(&b, 0);
            let ns = b[3];
            let (content, start) = match mime {
                REDIRECT => {
                    if b.len() < 12 {
                        return Err(Error::Damaged);
                    }
                    (Content::Redirect(le32(&b, 8)), 12)
                }
                LINK_TARGET | DELETED => (Content::Redirect(u32::MAX), 8),
                _ => {
                    if b.len() < 16 {
                        return Err(Error::Damaged);
                    }
                    (Content::Blob { cluster: le32(&b, 8), blob: le32(&b, 12) }, 16)
                }
            };
            let rest = &b[start.min(b.len())..];
            let Some(u) = rest.iter().position(|&c| c == 0) else {
                if b.len() < len || len >= 8192 {
                    return Err(Error::Damaged);
                }
                len *= 4;
                continue;
            };
            let Some(t) = rest[u + 1..].iter().position(|&c| c == 0) else {
                if b.len() < len || len >= 8192 {
                    return Err(Error::Damaged);
                }
                len *= 4;
                continue;
            };
            let url = String::from_utf8_lossy(&rest[..u]).to_string();
            let title = String::from_utf8_lossy(&rest[u + 1..u + 1 + t]).to_string();
            return Ok(Entry {
                index: i,
                mime: if mime >= DELETED { None } else { Some(mime) },
                ns,
                title: if title.is_empty() { url.clone() } else { title },
                url,
                content,
            });
        }
    }

    /// The index of the entry with this address in namespace `ns` (with an empty address,
    /// the namespace's first entry).
    pub fn find(&self, src: &mut dyn Source, ns: u8, url: &str) -> Option<u32> {
        let i = self.lower_url(src, ns, url).ok()?;
        let e = self.entry(src, i).ok()?;
        (e.ns == ns && (e.url == url || url.is_empty())).then_some(i)
    }

    /// The entry with this address in namespace `ns`.
    pub fn lookup(&self, src: &mut dyn Source, ns: u8, url: &str) -> Option<Entry> {
        let i = self.find(src, ns, url)?;
        self.entry(src, i).ok()
    }

    /// The first index whose (namespace, address) is not before (ns, url).
    fn lower_url(&self, src: &mut dyn Source, ns: u8, url: &str) -> Result<u32, Error> {
        let (mut lo, mut hi) = (0u32, self.head.entries);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let e = self.entry(src, mid)?;
            if cmp_key(e.ns, &e.url, ns, url) == Ordering::Less {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        Ok(lo)
    }

    /// The entry index at title position `t`.
    fn title_at(&self, src: &mut dyn Source, t: u32) -> Result<u32, Error> {
        match &self.titles {
            Titles::At { off, .. } => Ok(le32(&read_exact(src, off + 4 * t as u64, 4)?, 0)),
            Titles::Kept(b) => b.get(4 * t as usize..4 * t as usize + 4).map(|x| le32(x, 0)).ok_or(Error::Damaged),
        }
    }

    /// The first title position whose (namespace, title) is not before (ns, title).
    fn lower_title(&self, src: &mut dyn Source, ns: u8, title: &str) -> Result<u32, Error> {
        let (mut lo, mut hi) = (0u32, self.title_count());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let i = self.title_at(src, mid)?;
            let e = self.entry(src, i)?;
            if cmp_key(e.ns, &e.title, ns, title) == Ordering::Less {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        Ok(lo)
    }

    /// Articles whose titles start with `prefix` (as typed, with a capital first letter,
    /// and with every word capitalised), sorted by title, at most `max`.
    pub fn search(&self, src: &mut dyn Source, prefix: &str, max: usize) -> Vec<Entry> {
        let prefix = prefix.trim();
        let mut tries: Vec<String> = Vec::new();
        let cap_first = |s: &str| {
            let mut c = s.chars();
            match c.next() {
                Some(f) => f.to_uppercase().chain(c).collect::<String>(),
                None => String::new(),
            }
        };
        let words: String = prefix.split(' ').map(cap_first).collect::<Vec<_>>().join(" ");
        for t in [prefix.to_string(), cap_first(prefix), words, prefix.to_lowercase()] {
            if !tries.contains(&t) {
                tries.push(t);
            }
        }
        let mut out: Vec<Entry> = Vec::new();
        for t in &tries {
            let Ok(mut pos) = self.lower_title(src, self.content_ns, t) else { continue };
            let mut looked = 0;
            while pos < self.title_count() && looked < 400 && out.len() < max * 2 {
                looked += 1;
                let Ok(i) = self.title_at(src, pos) else { break };
                let Ok(e) = self.entry(src, i) else { break };
                if e.ns != self.content_ns || !e.title.starts_with(t.as_str()) {
                    break;
                }
                pos += 1;
                if self.is_article(&e) && !out.iter().any(|o| o.index == e.index) {
                    out.push(e);
                }
            }
        }
        out.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()).then_with(|| a.title.cmp(&b.title)));
        out.truncate(max);
        out
    }

    /// An article chosen by `r` (a random number), redirects followed.
    pub fn random(&self, src: &mut dyn Source, r: u32) -> Option<Entry> {
        let n = self.title_count();
        if n == 0 {
            return None;
        }
        let mut pos = r % n;
        for _ in 0..64 {
            let i = self.title_at(src, pos).ok()?;
            let e = self.entry(src, i).ok()?;
            if self.is_article(&e) && e.content != Content::Redirect(u32::MAX) {
                if let Ok(e) = self.resolve(src, e) {
                    return Some(e);
                }
            }
            pos = (pos + 7919) % n;
        }
        None
    }

    /// Follows redirects (a few at most) to an entry with contents.
    pub fn resolve(&self, src: &mut dyn Source, mut e: Entry) -> Result<Entry, Error> {
        for _ in 0..8 {
            match e.content {
                Content::Redirect(i) => e = self.entry(src, i)?,
                Content::Blob { .. } => return Ok(e),
            }
        }
        Err(Error::Damaged)
    }

    /// The main page (from the header, else `W/mainPage`), redirects followed.
    pub fn main_page(&self, src: &mut dyn Source) -> Option<Entry> {
        let i = self.head.main_page.or_else(|| self.find(src, b'W', "mainPage"))?;
        let e = self.entry(src, i).ok()?;
        self.resolve(src, e).ok()
    }

    /// A metadata text (`Title`, `Description`, `Language`, `Creator`, `Date`, ...).
    pub fn metadata(&self, src: &mut dyn Source, name: &str) -> Option<String> {
        let i = self.find(src, b'M', name)?;
        let e = self.entry(src, i).ok()?;
        let b = self.blob(src, &e).ok()?;
        Some(String::from_utf8_lossy(&b).trim().to_string())
    }

    /// The number of articles, from `M/Counter` ("text/html=123;image/png=4"), if it says.
    pub fn article_count(&self, src: &mut dyn Source) -> Option<u32> {
        let c = self.metadata(src, "Counter")?;
        c.split(';').find_map(|p| p.strip_prefix("text/html=")).and_then(|n| n.trim().parse().ok())
    }

    /// The article at a link's address (as written in the page, from article `from`), or
    /// None when it isn't in the file (an outside address: see `outside`).
    pub fn follow(&self, src: &mut dyn Source, from: &Entry, link: &str) -> Option<Entry> {
        let to = link_target(from, link)?;
        let (ns, url) = to;
        let i = self.find(src, ns, &url)?;
        let e = self.entry(src, i).ok()?;
        self.resolve(src, e).ok()
    }

    /// The blob of an entry with contents.
    pub fn blob(&self, src: &mut dyn Source, e: &Entry) -> Result<Vec<u8>, Error> {
        let Content::Blob { cluster, blob } = e.content else {
            return Err(Error::Missing);
        };
        self.cluster_blob(src, cluster, blob)
    }

    pub fn cluster_blob(&self, src: &mut dyn Source, cluster: u32, blob: u32) -> Result<Vec<u8>, Error> {
        if cluster >= self.head.clusters {
            return Err(Error::Damaged);
        }
        let p = read_exact(src, self.head.cluster_ptrs + 8 * cluster as u64, 16.min(8 * (self.head.clusters - cluster) as usize))?;
        let start = le64(&p, 0);
        let end = if p.len() >= 16 { le64(&p, 8) } else { self.head.checksum };
        if end <= start {
            return Err(Error::Damaged);
        }
        let info = read_exact(src, start, 1)?[0];
        let wide = info & 0x10 != 0;
        let w = if wide { 8 } else { 4 };
        let mut u = match info & 0x0F {
            0 | 1 => Unpack::Plain { at: start + 1 },
            4 => Unpack::Xz(xz::XzDec::new(), 0),
            5 => Unpack::Zstd(None),
            n => return Err(Error::Packing(n)),
        };
        let mut s = Stream { src, at: start + 1, end, buf: Vec::new(), i: 0 };
        if let Unpack::Zstd(dec) = &mut u {
            let mut f = ruzstd::decoding::FrameDecoder::new();
            f.set_max_window_size(ZSTD_WINDOW_MAX);
            f.init(&mut s).map_err(|_| Error::Damaged)?;
            // a window as big as the cluster (as libzim writes them) holds it all
            let whole = f.content_size().max(1);
            if whole as usize > self.room {
                return Err(Error::TooBig);
            }
            *dec = Some(f);
        }
        let first = u.next(&mut s, w)?;
        let off0 = if wide { le64(&first, 0) } else { le32(&first, 0) as u64 };
        let count = off0 / w as u64; // offsets, one more than blobs
        if off0 % w as u64 != 0 || count < 2 || blob as u64 + 1 >= count {
            return Err(if count >= 2 && blob as u64 + 1 >= count { Error::Missing } else { Error::Damaged });
        }
        // the offsets up to the blob's end
        let need = (blob as usize + 2) * w;
        let rest = u.next(&mut s, need - w)?;
        let mut offs = first;
        offs.extend_from_slice(&rest);
        let at = |k: usize| if wide { le64(&offs, k * 8) } else { le32(&offs, k * 4) as u64 };
        let (b0, b1) = (at(blob as usize), at(blob as usize + 1));
        if b1 < b0 || b0 < need as u64 {
            return Err(Error::Damaged);
        }
        if b1 - b0 > BLOB_MAX as u64 || (matches!(u, Unpack::Xz(..)) && b1 as usize > self.room) || (b1 - b0) as usize > self.room {
            return Err(Error::TooBig);
        }
        u.skip(&mut s, (b0 - need as u64) as usize)?;
        u.next(&mut s, (b1 - b0) as usize)
    }
}

/// What a link in article `from` points to inside the file: (namespace, address), or None
/// for an address outside it (http:, mailto: ...).
pub fn link_target(from: &Entry, link: &str) -> Option<(u8, String)> {
    let link = link.trim();
    let link = link.split('#').next().unwrap_or("");
    let link = link.split('?').next().unwrap_or("");
    if link.is_empty() || link.contains("://") || link.starts_with("mailto:") || link.starts_with("javascript:") || link.starts_with("//") {
        return None;
    }
    if let Some(c) = link.find(':') {
        // a scheme ("tel:", "geo:") comes before any '/'
        if !link[..c].contains('/') && link[..c].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'-' || b == b'.') {
            return None;
        }
    }
    // the entry's place as a path: /C/Some/Page (new) or /A/Page (old)
    let base: Vec<&str> = core::iter::once("").chain(core::iter::once(core::str::from_utf8(core::slice::from_ref(&from.ns)).unwrap_or("A"))).chain(from.url.split('/')).collect();
    let mut parts: Vec<String> = if link.starts_with('/') {
        Vec::new()
    } else {
        base[1..base.len() - 1].iter().map(|s| s.to_string()).collect()
    };
    for seg in link.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(unescape(s)),
        }
    }
    if parts.is_empty() {
        return None;
    }
    let first = parts.remove(0);
    if first.len() == 1 && !parts.is_empty() {
        // an old-style namespace: ../A/Page, ../I/picture.png
        return Some((first.as_bytes()[0], parts.join("/")));
    }
    // a link that left the namespace's folder: back in the article's own
    parts.insert(0, first);
    Some((from.ns, parts.join("/")))
}

/// Reads a cluster's packed bytes from the file in pieces.
struct Stream<'a> {
    src: &'a mut dyn Source,
    at: u64,
    end: u64,
    buf: Vec<u8>,
    i: usize,
}

const PIECE: usize = 16 * 1024;

impl Stream<'_> {
    fn refill(&mut self) -> bool {
        if self.at >= self.end {
            return false;
        }
        let n = PIECE.min((self.end - self.at) as usize);
        match self.src.read(self.at, n) {
            Some(b) if !b.is_empty() => {
                self.at += b.len() as u64;
                self.buf = b;
                self.i = 0;
                true
            }
            _ => false,
        }
    }
}

impl xz::Input for Stream<'_> {
    fn byte(&mut self) -> Option<u8> {
        if self.i >= self.buf.len() && !self.refill() {
            return None;
        }
        self.i += 1;
        Some(self.buf[self.i - 1])
    }
}

impl ruzstd::io::Read for Stream<'_> {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, ruzstd::io::Error> {
        if self.i >= self.buf.len() && !self.refill() {
            return Ok(0);
        }
        let n = out.len().min(self.buf.len() - self.i);
        out[..n].copy_from_slice(&self.buf[self.i..self.i + n]);
        self.i += n;
        Ok(n)
    }
}

/// A cluster being unpacked, read in order from its start.
enum Unpack {
    Plain { at: u64 },
    /// The decoder and how much of its output was handed out.
    Xz(xz::XzDec, usize),
    Zstd(Option<ruzstd::decoding::FrameDecoder>),
}

/// The largest zstd window accepted (a cluster is a few MB).
const ZSTD_WINDOW_MAX: u64 = 16 << 20;

impl Unpack {
    /// The next `n` bytes of the unpacked cluster.
    fn next(&mut self, s: &mut Stream<'_>, n: usize) -> Result<Vec<u8>, Error> {
        match self {
            Unpack::Plain { at } => {
                let b = read_exact(s.src, *at, n)?;
                *at += n as u64;
                Ok(b)
            }
            Unpack::Xz(d, used) => {
                d.fill(s, *used + n).map_err(|_| Error::Damaged)?;
                if d.out.len() < *used + n {
                    return Err(Error::Damaged);
                }
                let b = d.out[*used..*used + n].to_vec();
                *used += n;
                Ok(b)
            }
            Unpack::Zstd(dec) => {
                use ruzstd::io::Read;
                let f = dec.as_mut().ok_or(Error::Damaged)?;
                let mut out = alloc::vec![0u8; n];
                let mut got = 0;
                while got < n {
                    if f.can_collect() == 0 {
                        if f.is_finished() {
                            return Err(Error::Damaged);
                        }
                        f.decode_blocks(&mut *s, ruzstd::decoding::BlockDecodingStrategy::UptoBlocks(1)).map_err(|_| Error::Damaged)?;
                        continue;
                    }
                    match f.read(&mut out[got..]) {
                        Ok(0) if f.is_finished() => return Err(Error::Damaged),
                        Ok(k) => got += k,
                        Err(_) => return Err(Error::Damaged),
                    }
                }
                Ok(out)
            }
        }
    }

    fn skip(&mut self, s: &mut Stream<'_>, mut n: usize) -> Result<(), Error> {
        match self {
            Unpack::Plain { at } => {
                *at += n as u64;
                Ok(())
            }
            Unpack::Xz(d, used) => {
                d.fill(s, *used + n).map_err(|_| Error::Damaged)?;
                *used += n;
                if d.out.len() < *used {
                    return Err(Error::Damaged);
                }
                Ok(())
            }
            Unpack::Zstd(_) => {
                while n > 0 {
                    let k = n.min(PIECE);
                    self.next(s, k)?;
                    n -= k;
                }
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests;
