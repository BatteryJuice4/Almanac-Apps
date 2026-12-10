//! Inflate (RFC 1951), for zipped translations: our own small decoder (the OS's
//! `os/inflate.c` does the same in C): whole buffers, or streamed to a sink.

use alloc::vec::Vec;

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
    nbits: u32,
}

impl<'a> Bits<'a> {
    fn need(&mut self, n: u32) -> Option<u32> {
        while self.nbits < n {
            let b = *self.data.get(self.pos)? as u32;
            self.pos += 1;
            self.bit |= b << self.nbits;
            self.nbits += 8;
        }
        let v = self.bit & ((1u32 << n) - 1);
        self.bit >>= n;
        self.nbits -= n;
        Some(v)
    }
}

/// A canonical Huffman code: counts per length and the symbols in order.
struct Huff {
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huff {
    fn new(lengths: &[u8]) -> Option<Huff> {
        let mut count = [0u16; 16];
        for &l in lengths {
            count[l as usize] += 1;
        }
        count[0] = 0;
        let mut left: i32 = 1;
        for len in 1..16 {
            left <<= 1;
            left -= count[len] as i32;
            if left < 0 {
                return None; // over-subscribed
            }
        }
        let mut offs = [0u16; 16];
        for len in 1..15 {
            offs[len + 1] = offs[len] + count[len];
        }
        let mut symbol = alloc::vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbol[offs[l as usize] as usize] = s as u16;
                offs[l as usize] += 1;
            }
        }
        Some(Huff { count, symbol })
    }

    fn decode(&self, b: &mut Bits) -> Option<u16> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= b.need(1)? as i32;
            let count = self.count[len] as i32;
            if code - count < first {
                return self.symbol.get((index + (code - first)) as usize).copied();
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        None
    }
}

const LBASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEXT: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DBASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DEXT: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

/// Inflated bytes: kept whole, or handed to a sink as they come with the last 32 KB kept
/// for back-references.
struct Out<'s> {
    buf: Vec<u8>,
    done: usize,
    sink: Option<&'s mut dyn FnMut(&[u8]) -> bool>,
}

const WINDOW: usize = 32768;
const FLUSH: usize = 64 * 1024 + WINDOW;

impl Out<'_> {
    fn flush(&mut self) -> Result<(), Stop> {
        if let Some(sink) = self.sink.as_mut() {
            if self.buf.len() >= FLUSH {
                let n = self.buf.len() - WINDOW;
                if !sink(&self.buf[..n]) {
                    return Err(Stop::Bad);
                }
                self.buf.drain(..n);
                self.done += n;
            }
        }
        Ok(())
    }

    fn end(&mut self) -> Result<(), Stop> {
        if let Some(sink) = self.sink.as_mut() {
            if !self.buf.is_empty() && !sink(&self.buf) {
                return Err(Stop::Bad);
            }
            self.done += self.buf.len();
            self.buf.clear();
        }
        Ok(())
    }
}

/// Why decoding stopped early: damaged data, or `limit` bytes reached.
enum Stop {
    Bad,
    Full,
}

fn codes(b: &mut Bits, out: &mut Out, lit: &Huff, dist: &Huff, limit: usize) -> Result<(), Stop> {
    loop {
        let sym = lit.decode(b).ok_or(Stop::Bad)?;
        if sym < 256 {
            out.buf.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else {
            let s = (sym - 257) as usize;
            if s >= 29 {
                return Err(Stop::Bad);
            }
            let len = LBASE[s] as usize + b.need(LEXT[s] as u32).ok_or(Stop::Bad)? as usize;
            let d = dist.decode(b).ok_or(Stop::Bad)? as usize;
            if d >= 30 {
                return Err(Stop::Bad);
            }
            let back = DBASE[d] as usize + b.need(DEXT[d] as u32).ok_or(Stop::Bad)? as usize;
            if back > out.buf.len() {
                return Err(Stop::Bad);
            }
            let start = out.buf.len() - back;
            for i in 0..len {
                let c = out.buf[start + i];
                out.buf.push(c);
            }
        }
        if out.done + out.buf.len() >= limit {
            return Err(Stop::Full);
        }
        out.flush()?;
    }
}

/// Inflates raw deflate data (no zlib or gzip header). `None` if it is damaged or longer
/// than `limit`.
pub fn inflate(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    match run(data, limit.saturating_add(1)) {
        Ok(v) if v.len() <= limit => Some(v),
        _ => None,
    }
}

/// The first `n` bytes of deflate data (fewer if it is shorter, or if only its start
/// is given): to read a file's beginning without inflating all of it.
pub fn inflate_start(data: &[u8], n: usize) -> Option<Vec<u8>> {
    match run(data, n) {
        Ok(v) => Some(v),
        Err((Stop::Full, mut v)) => {
            v.truncate(n);
            Some(v)
        }
        // data cut short (only its start was read) gives what came before the cut
        Err((Stop::Bad, mut v)) if !v.is_empty() => {
            v.truncate(n);
            Some(v)
        }
        Err(_) => None,
    }
}

fn run(data: &[u8], limit: usize) -> Result<Vec<u8>, (Stop, Vec<u8>)> {
    let mut out = Out { buf: Vec::new(), done: 0, sink: None };
    match blocks(data, &mut out, limit) {
        Ok(()) => Ok(out.buf),
        Err(e) => Err((e, out.buf)),
    }
}

/// Inflates to `sink` in pieces of about 64 KB, holding only 96 KB: the number of bytes,
/// or `None` if the data is damaged, longer than `limit` or the sink said stop (false).
pub fn inflate_to(data: &[u8], limit: usize, sink: &mut dyn FnMut(&[u8]) -> bool) -> Option<usize> {
    let mut out = Out { buf: Vec::with_capacity(FLUSH + 300), done: 0, sink: Some(sink) };
    blocks(data, &mut out, limit.saturating_add(1)).ok()?;
    out.end().ok()?;
    if out.done > limit {
        return None;
    }
    Some(out.done)
}

fn blocks(data: &[u8], out: &mut Out, limit: usize) -> Result<(), Stop> {
    let mut b = Bits { data, pos: 0, bit: 0, nbits: 0 };
    loop {
        let last = b.need(1).ok_or(Stop::Bad)?;
        match b.need(2).ok_or(Stop::Bad)? {
            0 => {
                b.bit = 0;
                b.nbits = 0; // to a byte boundary
                let h = data.get(b.pos..b.pos + 4).ok_or(Stop::Bad)?;
                let len = u16::from_le_bytes([h[0], h[1]]) as usize;
                if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
                    return Err(Stop::Bad);
                }
                b.pos += 4;
                out.buf.extend_from_slice(data.get(b.pos..b.pos + len).ok_or(Stop::Bad)?);
                b.pos += len;
                if out.done + out.buf.len() >= limit {
                    return Err(Stop::Full);
                }
                out.flush()?;
            }
            1 => {
                let mut l = [0u8; 288];
                for (i, v) in l.iter_mut().enumerate() {
                    *v = match i {
                        0..=143 => 8,
                        144..=255 => 9,
                        256..=279 => 7,
                        _ => 8,
                    };
                }
                let lit = Huff::new(&l).ok_or(Stop::Bad)?;
                let dist = Huff::new(&[5u8; 30]).ok_or(Stop::Bad)?;
                codes(&mut b, out, &lit, &dist, limit)?;
            }
            2 => {
                let nlen = b.need(5).ok_or(Stop::Bad)? as usize + 257;
                let ndist = b.need(5).ok_or(Stop::Bad)? as usize + 1;
                let ncode = b.need(4).ok_or(Stop::Bad)? as usize + 4;
                const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                let mut cl = [0u8; 19];
                for &o in ORDER.iter().take(ncode) {
                    cl[o] = b.need(3).ok_or(Stop::Bad)? as u8;
                }
                let lencode = Huff::new(&cl).ok_or(Stop::Bad)?;
                let mut lengths = alloc::vec![0u8; nlen + ndist];
                let mut i = 0;
                while i < nlen + ndist {
                    let sym = lencode.decode(&mut b).ok_or(Stop::Bad)?;
                    if sym < 16 {
                        lengths[i] = sym as u8;
                        i += 1;
                    } else {
                        let (val, rep) = match sym {
                            16 => (*lengths.get(i.checked_sub(1).ok_or(Stop::Bad)?).ok_or(Stop::Bad)?, 3 + b.need(2).ok_or(Stop::Bad)? as usize),
                            17 => (0, 3 + b.need(3).ok_or(Stop::Bad)? as usize),
                            _ => (0, 11 + b.need(7).ok_or(Stop::Bad)? as usize),
                        };
                        if i + rep > nlen + ndist {
                            return Err(Stop::Bad);
                        }
                        for _ in 0..rep {
                            lengths[i] = val;
                            i += 1;
                        }
                    }
                }
                let lit = Huff::new(&lengths[..nlen]).ok_or(Stop::Bad)?;
                let dist = Huff::new(&lengths[nlen..]).ok_or(Stop::Bad)?;
                codes(&mut b, out, &lit, &dist, limit)?;
            }
            _ => return Err(Stop::Bad),
        }
        if last == 1 {
            return Ok(());
        }
    }
}
