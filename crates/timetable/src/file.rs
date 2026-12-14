//! Reading the file: pages of it kept in memory, and a reader of its numbers and strings.
use alloc::string::String;
use alloc::vec::Vec;

/// Reads the file: `len` bytes from `off`, fewer at its end; None if it can't be read.
pub trait Source {
    fn read(&mut self, off: u32, len: usize) -> Option<Vec<u8>>;
}

impl Source for &[u8] {
    fn read(&mut self, off: u32, len: usize) -> Option<Vec<u8>> {
        let s = self.get(off as usize..)?;
        Some(s[..len.min(s.len())].to_vec())
    }
}

/// A page is read from the card in one go and kept, up to 640 KB of them: all of a town's
/// file, a good part of a city's. The device's app heap is 1.5 MB or more.
pub const PAGE: u32 = 8192;
const KEEP: usize = 80;

struct Page {
    no: u32,
    bytes: Vec<u8>,
}

pub struct Pages<S: Source> {
    src: S,
    kept: Vec<Page>,
    seed: u32,
}

impl<S: Source> Pages<S> {
    pub fn new(src: S) -> Pages<S> {
        Pages { src, kept: Vec::new(), seed: 1 }
    }

    /// `len` bytes from `off`, fewer at the file's end.
    pub fn read(&mut self, off: u32, len: usize) -> Option<Vec<u8>> {
        if len > (KEEP / 2) * PAGE as usize {
            return self.src.read(off, len); // it would push everything else out
        }
        let mut out = Vec::with_capacity(len);
        while out.len() < len {
            let at = off.checked_add(out.len() as u32)?;
            let i = self.page(at / PAGE)?;
            let b = self.kept[i].bytes.get((at % PAGE) as usize..).unwrap_or(&[]);
            let n = b.len().min(len - out.len());
            if n == 0 {
                break;
            }
            out.extend_from_slice(&b[..n]);
        }
        Some(out)
    }

    fn page(&mut self, no: u32) -> Option<usize> {
        if let Some(i) = self.kept.iter().position(|p| p.no == no) {
            return Some(i);
        }
        let bytes = self.src.read(no.checked_mul(PAGE)?, PAGE as usize)?;
        let page = Page { no, bytes };
        if self.kept.len() < KEEP {
            self.kept.push(page);
            return Some(self.kept.len() - 1);
        }
        // Any page makes room: planning goes through the file in order again and again, and
        // taking out the oldest would take out just what is needed next.
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let i = (self.seed >> 16) as usize % KEEP;
        self.kept[i] = page;
        Some(i)
    }
}

/// Reads numbers and strings one after another; None past the end.
pub struct Scan<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Scan<'a> {
    pub fn new(b: &'a [u8]) -> Scan<'a> {
        Scan { b, i: 0 }
    }

    pub fn at(b: &'a [u8], i: usize) -> Scan<'a> {
        Scan { b, i }
    }

    pub fn done(&self) -> bool {
        self.i >= self.b.len()
    }

    pub fn u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.i)?;
        self.i += 1;
        Some(v)
    }

    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.i..self.i.checked_add(n)?)?;
        self.i += n;
        Some(s)
    }

    pub fn u32(&mut self) -> Option<u32> {
        let b = self.bytes(4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn varint(&mut self) -> Option<u32> {
        let mut v = 0u32;
        for shift in (0..35).step_by(7) {
            let c = self.u8()?;
            v |= ((c & 0x7F) as u32).checked_shl(shift)?;
            if c < 0x80 {
                return Some(v);
            }
        }
        None
    }

    pub fn string(&mut self) -> Option<String> {
        let n = self.varint()? as usize;
        Some(String::from_utf8_lossy(self.bytes(n)?).into_owned())
    }

    /// A string whose length is one byte.
    pub fn short(&mut self) -> Option<String> {
        let n = self.u8()? as usize;
        Some(String::from_utf8_lossy(self.bytes(n)?).into_owned())
    }
}
