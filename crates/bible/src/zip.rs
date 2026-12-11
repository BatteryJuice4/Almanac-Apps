//! Reading zip files (as eBible.org gives translations) through a `Store`: the central
//! directory, then one file at a time, stored or deflated. No Zip64, no encryption.

use alloc::string::String;
use alloc::vec::Vec;

use crate::convert::Store;
use crate::inflate;

/// A file in a zip.
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    method: u16,
    packed: u32,
    pub size: u32,
    header: u32,
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// The files in a zip (folders left out), or `None` if it isn't one we can read.
pub fn list(store: &mut dyn Store, zip: &str) -> Option<Vec<Entry>> {
    let size = store.size(zip)?;
    if size < 22 {
        return None;
    }
    // the end record is in the last 22 bytes plus a comment of up to 64 KB
    let tail_len = size.min(22 + 65535);
    let tail = store.read(zip, size - tail_len, tail_len as usize)?;
    let end = (0..=tail.len() - 22).rev().find(|&i| tail[i..i + 4] == *b"PK\x05\x06")?;
    let count = u16_at(&tail, end + 10) as usize;
    let dir_len = u32_at(&tail, end + 12);
    let dir_off = u32_at(&tail, end + 16);
    if dir_off == 0xFFFF_FFFF || dir_off.checked_add(dir_len)? > size {
        return None;
    }
    let dir = store.read(zip, dir_off, dir_len as usize)?;
    let mut out = Vec::new();
    let mut i = 0;
    for _ in 0..count {
        if i + 46 > dir.len() || dir[i..i + 4] != *b"PK\x01\x02" {
            return None;
        }
        let flags = u16_at(&dir, i + 8);
        let method = u16_at(&dir, i + 10);
        let packed = u32_at(&dir, i + 20);
        let unpacked = u32_at(&dir, i + 24);
        let nlen = u16_at(&dir, i + 28) as usize;
        let elen = u16_at(&dir, i + 30) as usize;
        let clen = u16_at(&dir, i + 32) as usize;
        let header = u32_at(&dir, i + 42);
        let name = String::from_utf8_lossy(dir.get(i + 46..i + 46 + nlen)?).into_owned();
        i += 46 + nlen + elen + clen;
        if name.ends_with('/') || flags & 1 != 0 || (method != 0 && method != 8) {
            continue;
        }
        out.push(Entry { name, method, packed, size: unpacked, header });
    }
    Some(out)
}

fn packed_data(store: &mut dyn Store, zip: &str, e: &Entry, len: u32) -> Option<Vec<u8>> {
    let h = store.read(zip, e.header, 30)?;
    if h.len() < 30 || h[0..4] != *b"PK\x03\x04" {
        return None;
    }
    let start = e.header + 30 + u16_at(&h, 26) as u32 + u16_at(&h, 28) as u32;
    let d = store.read(zip, start, len as usize)?;
    if d.len() != len as usize {
        return None;
    }
    Some(d)
}

/// A file's data as stored in the zip (deflated unless `is_stored`).
pub fn packed(store: &mut dyn Store, zip: &str, e: &Entry) -> Option<Vec<u8>> {
    packed_data(store, zip, e, e.packed)
}

/// Where a file's data starts in the zip, and its packed length.
pub fn data_range(store: &mut dyn Store, zip: &str, e: &Entry) -> Option<(u32, u32)> {
    let h = store.read(zip, e.header, 30)?;
    if h.len() < 30 || h[0..4] != *b"PK\x03\x04" {
        return None;
    }
    Some((e.header + 30 + u16_at(&h, 26) as u32 + u16_at(&h, 28) as u32, e.packed))
}

pub fn is_stored(e: &Entry) -> bool {
    e.method == 0
}

/// A file's contents, if it is no bigger than `limit`.
pub fn read(store: &mut dyn Store, zip: &str, e: &Entry, limit: usize) -> Option<Vec<u8>> {
    if e.size as usize > limit {
        return None;
    }
    let d = packed_data(store, zip, e, e.packed)?;
    match e.method {
        0 => Some(d),
        _ => inflate::inflate(&d, limit).filter(|v| v.len() == e.size as usize),
    }
}

/// A file's first `n` bytes.
pub fn read_start(store: &mut dyn Store, zip: &str, e: &Entry, n: usize) -> Option<Vec<u8>> {
    match e.method {
        0 => packed_data(store, zip, e, e.packed.min(n as u32)),
        // the start of deflate data inflates to the start of the file; a few KB is enough
        _ => inflate::inflate_start(&packed_data(store, zip, e, e.packed.min(n as u32 * 4 + 1024))?, n),
    }
}
